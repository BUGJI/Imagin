use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rayon::prelude::*;
use tauri::{AppHandle, Emitter, Manager};

use crate::cache::db::{self as cache_db, rel_to_os_path};
use crate::cache::diff::{apply_scan, load_existing_rows};
use crate::cache::maintenance::{run_clean_job, run_scan_cache_job};
use crate::cache::scan::{probe_dimensions, scan_root};
use crate::cache::thumbnail::{query_pending, worker_count};
use crate::embedding::EmbeddingJobTarget;
use crate::error::AppError;
use crate::models::{CacheSettings, JobDone, JobProgress, LibraryChanged};
use crate::state::AppState;

pub use super::manager::{CacheJobMode, JobManager};

fn member_embed_mode(mode: CacheJobMode) -> bool {
    matches!(
        mode,
        CacheJobMode::Embed
            | CacheJobMode::EmbedRetry
            | CacheJobMode::EmbedRebuild
            | CacheJobMode::EmbedClear
    )
}

pub const EVENT_JOB_PROGRESS: &str = "job-progress";
pub const EVENT_JOB_DONE: &str = "job-done";
pub const EVENT_LIBRARY_CHANGED: &str = "library-changed";

pub(super) fn emit_library_changed(app: &AppHandle, root_id: i64) {
    let _ = app.emit(EVENT_LIBRARY_CHANGED, &LibraryChanged { root_id });
}

/// 任务结束后是否需要通知前端刷新图库。
/// 无任何变化的增量更新（索引已是最新）以及没有产生实际改动的维护任务不再触发刷新，
/// 避免每次任务都全量拉取图片列表与目录树。
pub(super) fn job_changed_library(done: &JobDone) -> bool {
    if done.error.is_some() {
        return true;
    }
    match done.mode.as_str() {
        "update" | "rebuild" => {
            done.processed > 0 || done.added > 0 || done.updated > 0 || done.removed > 0
        }
        _ => done.added > 0 || done.updated > 0 || done.removed > 0 || done.cleaned_thumbs > 0,
    }
}

/// 将任务线程的 `catch_unwind` 结果统一映射为 `JobDone`。
/// 所有 profile 均启用 unwind，因此 panic 会被转为失败结果并触发正常收尾。
pub(super) fn resolve_job_outcome(
    root_id: i64,
    mode: CacheJobMode,
    outcome: std::thread::Result<Result<JobDone, AppError>>,
    started: Instant,
) -> JobDone {
    match outcome {
        Ok(Ok(done)) => done,
        Ok(Err(err)) => failure_done(root_id, mode, err, started),
        Err(_) => failure_done(root_id, mode, AppError::new("jobCrashed"), started),
    }
}

pub(super) fn failure_done(
    root_id: i64,
    mode: CacheJobMode,
    error: AppError,
    started: Instant,
) -> JobDone {
    JobDone {
        root_id,
        mode: mode.as_str().to_string(),
        target: None,
        update_id: None,
        cancelled: false,
        error: Some(error),
        outcome: crate::models::JobOutcome::Failed,
        total: 0,
        processed: 0,
        succeeded: 0,
        failed: 0,
        skipped: 0,
        thumb_skipped: 0,
        unchanged: 0,
        added: 0,
        updated: 0,
        removed: 0,
        cleaned_thumbs: 0,
        scan_errors: 0,
        scan_complete: false,
        scan_error_samples: Vec::new(),
        elapsed_ms: started.elapsed().as_millis() as u64,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_job(
    app: &AppHandle,
    root_id: i64,
    root: &Path,
    mode: CacheJobMode,
    settings: &CacheSettings,
    cancel: &AtomicBool,
    pause: &AtomicBool,
    started: Instant,
    target: Option<&EmbeddingJobTarget>,
) -> Result<JobDone, AppError> {
    // 入队时在线的图库可能已移走或断开。在线程中复核，避免向旧路径写入缓存。
    if !app.state::<AppState>().refresh_root(root_id, root) {
        return Err(AppError::new("folderNotFound"));
    }
    let mode_str = mode.as_str();
    if matches!(
        mode,
        CacheJobMode::Ocr | CacheJobMode::OcrRebuild | CacheJobMode::OcrClear
    ) {
        return crate::ocr::run(app, root_id, root, mode, settings, cancel, started);
    }
    if member_embed_mode(mode) {
        return crate::embedding::job::run(
            app, root_id, root, mode, settings, cancel, pause, started, target,
        );
    }
    if mode == CacheJobMode::ScanCache {
        return run_scan_cache_job(app, root_id, root, mode_str, cancel, started);
    }
    if mode == CacheJobMode::Clean {
        return run_clean_job(app, root_id, root, mode_str, cancel, started);
    }

    let force = mode == CacheJobMode::Rebuild;
    let mut conn = cache_db::open_job_conn(root)
        .map_err(|e| AppError::with_detail("cacheDbCreateFailed", e))?;

    // ---------- 阶段一：扫描目录并与索引对比 ----------
    let existing =
        load_existing_rows(&conn).map_err(|e| AppError::with_detail("loadIndexFailed", e))?;
    let scan_payload = |found: u64, scan_errors: u64| JobProgress {
        root_id,
        phase: "scan".to_string(),
        mode: mode_str.to_string(),
        total: 0,
        processed: found,
        succeeded: 0,
        failed: 0,
        skipped: 0,
        thumb_skipped: 0,
        unchanged: 0,
        added: 0,
        updated: 0,
        removed: 0,
        cleaned_thumbs: 0,
        scan_errors,
        paused: false,
        elapsed_ms: started.elapsed().as_millis() as u64,
    };
    let _ = app.emit(EVENT_JOB_PROGRESS, scan_payload(0, 0));

    let mut last_scan_emit = Instant::now();
    let report = scan_root(root, settings.scan_exclude_hidden, cancel, |progress| {
        if progress.cancelled || last_scan_emit.elapsed() >= Duration::from_millis(120) {
            last_scan_emit = Instant::now();
            let _ = app.emit(
                EVENT_JOB_PROGRESS,
                scan_payload(progress.found, progress.errors),
            );
        }
    });
    let scan_complete = report.is_complete();
    let scan_errors = report.errors.len() as u64;
    let scan_error_samples = report.error_samples(10);
    let scan_cancelled = report.cancelled;
    let mut scanned = report.files;
    let _ = app.emit(
        EVENT_JOB_PROGRESS,
        scan_payload(scanned.len() as u64, scan_errors),
    );

    let cancelled_scan = || JobDone {
        root_id,
        mode: mode_str.to_string(),
        target: None,
        update_id: None,
        cancelled: true,
        error: None,
        outcome: crate::models::JobOutcome::Cancelled,
        total: 0,
        processed: 0,
        succeeded: 0,
        failed: 0,
        skipped: 0,
        thumb_skipped: 0,
        unchanged: 0,
        added: 0,
        updated: 0,
        removed: 0,
        cleaned_thumbs: 0,
        scan_errors,
        scan_complete,
        scan_error_samples: scan_error_samples.clone(),
        elapsed_ms: started.elapsed().as_millis() as u64,
    };
    if scan_cancelled || cancel.load(Ordering::SeqCst) {
        return Ok(cancelled_scan());
    }

    // 只为新增 / 内容变化 / 尺寸缺失（重建时也包括失败项）的文件解析图片头获取尺寸。
    // 探测按 worker 数并行执行，避免大量新图在扫描阶段被单线程逐个打开拖慢。
    let probe_indices: Vec<usize> = scanned
        .iter()
        .enumerate()
        .filter(|(_, file)| match existing.get(&file.rel) {
            None => true,
            Some(old) => {
                let content_changed = old.fingerprint.changed_from(&file.fingerprint);
                let dims_missing = old.width.is_none() || old.height.is_none();
                content_changed || (dims_missing && (force || old.thumb_state != "failed"))
            }
        })
        .map(|(index, _)| index)
        .collect();

    if !probe_indices.is_empty() {
        let workers = worker_count();
        let probe_pool = rayon::ThreadPoolBuilder::new()
            .num_threads(workers)
            .thread_name(|i| format!("imagin-probe-{i}"))
            .build()
            .map_err(|e| AppError::with_detail("probePoolFailed", e))?;
        // 探测结果：(扫描项下标, (宽, 高))
        type ProbeResult = (usize, (Option<u32>, Option<u32>));
        let results: Vec<ProbeResult> = probe_pool.install(|| {
            probe_indices
                .par_iter()
                .map(|&index| {
                    if cancel.load(Ordering::SeqCst) {
                        return (index, (None, None));
                    }
                    let path = root.join(rel_to_os_path(&scanned[index].rel));
                    (index, probe_dimensions(&path))
                })
                .collect()
        });
        for (index, (width, height)) in results {
            scanned[index].width = width;
            scanned[index].height = height;
        }
    }

    if cancel.load(Ordering::SeqCst) {
        return Ok(cancelled_scan());
    }

    // 目录扫描有错误时保留未访问的记录。提交前取消时回滚整个索引事务。
    let Some(mut diff) = apply_scan(
        &mut conn,
        root,
        existing,
        &scanned,
        force,
        scan_complete,
        cancel,
    )
    .map_err(|e| AppError::with_detail("updateIndexFailed", e))?
    else {
        return Ok(cancelled_scan());
    };

    // Record the incremental change manifest for automatic embedding after a
    // complete update. Rebuilds and incomplete scans never produce one.
    let mut update_id: Option<String> = None;
    if mode == CacheJobMode::Update && scan_complete && !diff.changed.is_empty() {
        let state = app.state::<AppState>();
        if let Ok(Some(row)) = state.db.get_root_row(root_id) {
            let scope = crate::embedding::profile::root_scope(row.id, &row.path);
            let changed = std::mem::take(&mut diff.changed);
            update_id = state
                .db
                .save_update_manifest(root_id, &scope, changed)
                .unwrap_or(None);
        }
    }

    let pending =
        query_pending(&conn).map_err(|e| AppError::with_detail("queryPendingFailed", e))?;
    // 进度语义：total = 待处理缩略图任务数；processed = 已完成任务数
    // （succeeded + failed + thumb_skipped）；unchanged 是未入队的未变化源文件数，
    // 不属于缩略图任务，不计入 total/processed。
    let total = pending.len() as u64;
    let unchanged = diff.unchanged;

    app.state::<AppState>().jobs.set_phase(root_id, "thumb");

    let thumb_payload =
        |processed: u64, succeeded: u64, failed: u64, thumb_skipped_total: u64| -> JobProgress {
            JobProgress {
                root_id,
                phase: "thumb".to_string(),
                mode: mode_str.to_string(),
                total,
                processed,
                succeeded,
                failed,
                skipped: 0,
                thumb_skipped: thumb_skipped_total,
                unchanged,
                added: diff.added,
                updated: diff.updated,
                removed: diff.removed,
                cleaned_thumbs: 0,
                scan_errors,
                paused: false,
                elapsed_ms: started.elapsed().as_millis() as u64,
            }
        };
    let _ = app.emit(EVENT_JOB_PROGRESS, thumb_payload(0, 0, 0, 0));

    if total == 0 || cancel.load(Ordering::SeqCst) {
        return Ok(JobDone {
            root_id,
            mode: mode_str.to_string(),
            target: None,
            update_id,
            cancelled: cancel.load(Ordering::SeqCst),
            error: None,
            outcome: crate::models::JobOutcome::for_counts(cancel.load(Ordering::SeqCst), 0, 0),
            total,
            processed: 0,
            succeeded: 0,
            failed: 0,
            skipped: 0,
            thumb_skipped: 0,
            unchanged,
            added: diff.added,
            updated: diff.updated,
            removed: diff.removed,
            cleaned_thumbs: 0,
            scan_errors,
            scan_complete,
            scan_error_samples,
            elapsed_ms: started.elapsed().as_millis() as u64,
        });
    }

    // ---------- 阶段二：并行生成缩略图（实现在 thumbnail.rs） ----------
    let phase = super::thumbnail::run_thumbnail_phase(
        &mut conn,
        root,
        settings,
        cancel,
        &pending,
        &mut |progress| {
            let _ = app.emit(
                EVENT_JOB_PROGRESS,
                thumb_payload(
                    progress.processed,
                    progress.succeeded,
                    progress.failed,
                    progress.thumb_skipped,
                ),
            );
        },
    )
    .map_err(AppError::internal)?;
    let succeeded = phase.succeeded;
    let failed = phase.failed;
    let thumb_skipped = phase.thumb_skipped;
    let processed = phase.processed;
    // 若取消信号在最后一张完成后才到达，全部任务已处理完毕，不应标记为已取消。
    let cancelled = cancel.load(Ordering::SeqCst) && processed < total;

    let _ = app.emit(
        EVENT_JOB_PROGRESS,
        thumb_payload(processed, succeeded, failed, thumb_skipped),
    );

    Ok(JobDone {
        root_id,
        mode: mode_str.to_string(),
        target: None,
        update_id,
        cancelled,
        error: None,
        outcome: crate::models::JobOutcome::for_counts(cancelled, succeeded, failed),
        total,
        processed,
        succeeded,
        failed,
        skipped: 0,
        thumb_skipped,
        unchanged,
        added: diff.added,
        updated: diff.updated,
        removed: diff.removed,
        cleaned_thumbs: 0,
        scan_errors,
        scan_complete,
        scan_error_samples,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job_done(mode: &str) -> JobDone {
        JobDone {
            root_id: 1,
            mode: mode.to_string(),
            target: None,
            update_id: None,
            cancelled: false,
            error: None,
            outcome: Default::default(),
            total: 0,
            processed: 0,
            succeeded: 0,
            failed: 0,
            skipped: 0,
            thumb_skipped: 0,
            unchanged: 0,
            added: 0,
            updated: 0,
            removed: 0,
            cleaned_thumbs: 0,
            scan_errors: 0,
            scan_complete: true,
            scan_error_samples: Vec::new(),
            elapsed_ms: 0,
        }
    }

    #[test]
    fn library_refresh_only_when_job_changed_something() {
        assert!(!job_changed_library(&job_done("update")));
        assert!(!job_changed_library(&job_done("rebuild")));
        assert!(!job_changed_library(&job_done("scan-cache")));
        assert!(!job_changed_library(&job_done("clean")));

        let mut done = job_done("update");
        done.added = 1; // 扫描新增但尚未生成缩略图（如已取消）
        assert!(job_changed_library(&done));

        let mut done = job_done("update");
        done.processed = 1;
        assert!(job_changed_library(&done));

        let mut done = job_done("scan-cache");
        done.succeeded = 10; // 仅复用已有缩略图，索引无变化
        assert!(!job_changed_library(&done));

        let mut done = job_done("clean");
        done.cleaned_thumbs = 1;
        assert!(job_changed_library(&done));

        let mut done = job_done("update");
        done.error = Some(AppError::new("boom"));
        assert!(job_changed_library(&done));
    }

    #[test]
    fn panic_is_caught_and_mapped_to_failure_done() {
        let started = Instant::now();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || -> Result<JobDone, AppError> {
                panic!("simulated worker panic");
            },
        ));
        let done = resolve_job_outcome(1, CacheJobMode::Update, outcome, started);
        assert_eq!(
            done.error.as_ref().map(|e| e.code.as_str()),
            Some("jobCrashed")
        );
        assert_eq!(done.mode, "update");
        assert!(job_changed_library(&done));
    }
}
