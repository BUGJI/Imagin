use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use rayon::prelude::*;
use rusqlite::{params, Connection, OptionalExtension};
use tauri::{AppHandle, Emitter, Manager};
use walkdir::WalkDir;

use crate::cache::budget::DecodeBudget;
use crate::cache::db::{self as cache_db, rel_to_os_path, thumb_path, thumbs_dir};
use crate::cache::fingerprint::FileFingerprint;
use crate::cache::scan::{probe_dimensions, scan_root, ScannedFile};
use crate::cache::thumb::{encode_thumbnail, is_browser_decodable, ThumbErr, ThumbOk};
use crate::db::now_ms;
use crate::models::{CacheSettings, JobDone, JobProgress, LibraryChanged, RunningJob};
use crate::state::AppState;

pub const EVENT_JOB_PROGRESS: &str = "job-progress";
pub const EVENT_JOB_DONE: &str = "job-done";
pub const EVENT_LIBRARY_CHANGED: &str = "library-changed";

/// 缓存维护模式（对齐 image_browser 的四个维护工具）：
/// - update     ：增量扫描新增/修改/删除的图片，并补齐缺失缩略图
/// - rebuild    ：忽略已有缩略图，按当前设置全部重新生成
/// - scan-cache ：扫描已有缓存缩略图并回填索引，不重新生成缩略图
/// - clean      ：移除源图已不存在的索引记录，并清理孤儿缩略图文件
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheJobMode {
    Update,
    Rebuild,
    ScanCache,
    Clean,
}

impl CacheJobMode {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "update" => Ok(Self::Update),
            "rebuild" => Ok(Self::Rebuild),
            "scan-cache" => Ok(Self::ScanCache),
            "clean" => Ok(Self::Clean),
            other => Err(format!("未知的缓存维护模式: {other}")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Update => "update",
            Self::Rebuild => "rebuild",
            Self::ScanCache => "scan-cache",
            Self::Clean => "clean",
        }
    }

    fn initial_phase(self) -> &'static str {
        match self {
            Self::ScanCache => "scan-cache",
            Self::Clean => "clean",
            _ => "scan",
        }
    }
}

const UPDATE_OK_SQL: &str = "UPDATE files SET
    thumb_state = 'ok',
    thumb_cache_state = 'valid',
    width = ?1, height = ?2,
    thumb_width = ?3, thumb_height = ?4, thumb_bytes = ?5,
    thumb_error = NULL, updated_at = ?6
    WHERE rel = ?7";

const UPDATE_ERR_SQL: &str = "UPDATE files SET
    thumb_state = 'failed', thumb_cache_state = ?1, thumb_error = ?2, updated_at = ?3
    WHERE rel = ?4";

const UPDATE_SKIP_SQL: &str = "UPDATE files SET
    thumb_state = 'skipped', thumb_cache_state = 'missing',
    thumb_width = NULL, thumb_height = NULL,
    thumb_bytes = NULL, thumb_error = NULL, updated_at = ?1
    WHERE rel = ?2";

struct ActiveJob {
    info: RunningJob,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
struct JobState {
    active: Option<ActiveJob>,
    /// 正在执行移除流程的根目录 id：期间拒绝为该根目录启动新任务。
    removing: HashSet<i64>,
}

struct StartPlan {
    root: PathBuf,
    cancel: Arc<AtomicBool>,
}

/// 全局单任务管理器：同一时间只允许一个扫描/缩略图/维护任务运行。
/// 根目录移除与任务启动共用同一把状态锁，保证检查+移除/启动的原子性。
pub struct JobManager {
    state: Mutex<JobState>,
}

impl JobManager {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(JobState::default()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, JobState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn status(&self) -> Option<RunningJob> {
        self.lock().active.as_ref().map(|a| a.info.clone())
    }

    pub fn cancel(&self) -> bool {
        match self.lock().active.as_ref() {
            Some(active) => {
                active.cancel.store(true, Ordering::SeqCst);
                true
            }
            None => false,
        }
    }

    pub fn set_phase(&self, root_id: i64, phase: &str) {
        if let Some(active) = self.lock().active.as_mut() {
            if active.info.root_id == root_id {
                active.info.phase = phase.to_string();
            }
        }
    }

    pub fn finish(&self, root_id: i64) {
        let mut guard = self.lock();
        if guard
            .active
            .as_ref()
            .is_some_and(|a| a.info.root_id == root_id)
        {
            guard.active = None;
        }
    }

    /// 在同一把锁内完成「检查活跃任务 / 解析根目录 / 登记任务」，
    /// 避免与根目录移除流程交错。
    fn reserve_job(
        &self,
        root_id: i64,
        mode: CacheJobMode,
        resolve_root: impl FnOnce() -> Option<PathBuf>,
    ) -> Result<StartPlan, String> {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut guard = self.lock();
        if guard.removing.contains(&root_id) {
            return Err("该文件夹正在移除".to_string());
        }
        if let Some(active) = guard.active.as_ref() {
            let msg = if active.info.root_id == root_id {
                "该文件夹正在执行缓存任务"
            } else {
                "已有缓存任务正在运行，请等待完成或先取消"
            };
            return Err(msg.to_string());
        }
        let Some(root) = resolve_root() else {
            return Err("文件夹不存在或已被移除".to_string());
        };
        guard.active = Some(ActiveJob {
            info: RunningJob {
                root_id,
                mode: mode.as_str().to_string(),
                phase: mode.initial_phase().to_string(),
            },
            cancel: cancel.clone(),
        });
        Ok(StartPlan { root, cancel })
    }

    /// 原子执行根目录移除：存在该根目录的活跃任务时拒绝；
    /// 移除期间阻止为该根目录启动新任务。`f` 内完成数据库删除与内存注销。
    pub fn remove_root_atomic<T>(
        &self,
        root_id: i64,
        f: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let mut guard = self.lock();
        if guard.removing.contains(&root_id) {
            return Err("该文件夹正在移除".to_string());
        }
        if guard
            .active
            .as_ref()
            .is_some_and(|a| a.info.root_id == root_id)
        {
            return Err("该文件夹正在执行缓存任务，请先取消任务".to_string());
        }
        guard.removing.insert(root_id);
        let result = f();
        guard.removing.remove(&root_id);
        result
    }

    pub fn start(
        &self,
        app: &AppHandle,
        root_id: i64,
        resolve_root: impl FnOnce() -> Option<PathBuf>,
        settings: CacheSettings,
        mode: CacheJobMode,
    ) -> Result<(), String> {
        let StartPlan { root, cancel } = self.reserve_job(root_id, mode, resolve_root)?;

        let app_handle = app.clone();
        let spawned = std::thread::Builder::new()
            .name("imagin-cache-job".to_string())
            .spawn(move || {
                let started = Instant::now();
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    run_job(
                        &app_handle,
                        root_id,
                        &root,
                        mode,
                        &settings,
                        &cancel,
                        started,
                    )
                }));
                let done = match outcome {
                    Ok(Ok(done)) => done,
                    Ok(Err(err)) => failure_done(root_id, mode, err, started),
                    Err(_) => failure_done(root_id, mode, "缓存任务异常中止".to_string(), started),
                };

                app_handle.state::<AppState>().jobs.finish(root_id);
                // 先通知前端刷新图库，再发出任务完成事件：前端在关闭遮罩前等待列表刷新完成，
                // 避免遮罩关闭瞬间新条目仍以旧状态（无缩略图）请求原图。
                if job_changed_library(&done) {
                    emit_library_changed(&app_handle, root_id);
                }
                let _ = app_handle.emit(EVENT_JOB_DONE, &done);
            });

        if let Err(err) = spawned {
            self.finish(root_id);
            return Err(format!("启动缓存任务失败: {err}"));
        }
        Ok(())
    }
}

fn emit_library_changed(app: &AppHandle, root_id: i64) {
    let _ = app.emit(EVENT_LIBRARY_CHANGED, &LibraryChanged { root_id });
}

/// 任务结束后是否需要通知前端刷新图库。
/// 无任何变化的增量更新（索引已是最新）以及没有产生实际改动的维护任务不再触发刷新，
/// 避免每次任务都全量拉取图片列表与目录树。
fn job_changed_library(done: &JobDone) -> bool {
    if done.error.is_some() {
        return true;
    }
    match done.mode.as_str() {
        "update" | "rebuild" => {
            done.processed > 0
                || done.added > 0
                || done.updated > 0
                || done.removed > 0
        }
        _ => {
            done.added > 0
                || done.updated > 0
                || done.removed > 0
                || done.cleaned_thumbs > 0
        }
    }
}

/// 线程数仅按 CPU 并行能力决定；实际并行解码数量由解码内存预算控制。
fn worker_count() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .max(1)
}

fn decode_budget_bytes(settings: &CacheSettings) -> u64 {
    u64::from(settings.decode_memory_budget_mb) * 1024 * 1024
}

fn failure_done(root_id: i64, mode: CacheJobMode, error: String, started: Instant) -> JobDone {
    JobDone {
        root_id,
        mode: mode.as_str().to_string(),
        cancelled: false,
        error: Some(error),
        total: 0,
        processed: 0,
        succeeded: 0,
        failed: 0,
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

#[derive(Default)]
struct DiffCounts {
    added: u64,
    updated: u64,
    removed: u64,
    unchanged: u64,
}

struct ExistingRow {
    fingerprint: FileFingerprint,
    width: Option<u32>,
    height: Option<u32>,
    thumb_state: String,
    thumb_cache_state: String,
}

struct PendingTask {
    rel: String,
    ext: String,
    size: u64,
    width: Option<u32>,
}

/// 小图跳过压缩：原图宽度不超过缩略图宽度、文件不超过阈值，
/// 且格式可被浏览器直接显示时才允许跳过。
fn should_skip_small_thumbnail(settings: &CacheSettings, task: &PendingTask) -> bool {
    settings.thumb_skip_max_bytes > 0
        && is_browser_decodable(&task.ext)
        && task.width.is_some_and(|w| w <= settings.thumb_width)
        && task.size <= settings.thumb_skip_max_bytes
}

enum WorkerOutcome {
    Ok(ThumbOk),
    Err(ThumbErr),
    /// 小图跳过压缩：不生成缩略图，前端直接回退显示原图
    Skipped,
}

#[allow(clippy::too_many_arguments)]
fn run_job(
    app: &AppHandle,
    root_id: i64,
    root: &Path,
    mode: CacheJobMode,
    settings: &CacheSettings,
    cancel: &AtomicBool,
    started: Instant,
) -> Result<JobDone, String> {
    let mode_str = mode.as_str();
    if mode == CacheJobMode::ScanCache {
        return run_scan_cache_job(app, root_id, root, mode_str, cancel, started);
    }
    if mode == CacheJobMode::Clean {
        return run_clean_job(app, root_id, root, mode_str, cancel, started);
    }

    let force = mode == CacheJobMode::Rebuild;
    let mut conn = cache_db::open_job_conn(root).map_err(|e| format!("无法创建缓存数据库: {e}"))?;

    // ---------- 阶段一：扫描目录并与索引对比 ----------
    let existing =
        load_existing_rows(&conn).map_err(|e| format!("读取现有索引失败: {e}"))?;
    let scan_payload = |found: u64, scan_errors: u64| JobProgress {
        root_id,
        phase: "scan".to_string(),
        mode: mode_str.to_string(),
        total: 0,
        processed: found,
        succeeded: 0,
        failed: 0,
        thumb_skipped: 0,
        unchanged: 0,
        added: 0,
        updated: 0,
        removed: 0,
        cleaned_thumbs: 0,
        scan_errors,
        elapsed_ms: started.elapsed().as_millis() as u64,
    };
    let _ = app.emit(EVENT_JOB_PROGRESS, scan_payload(0, 0));

    let mut last_scan_emit = Instant::now();
    let report = scan_root(
        root,
        settings.scan_exclude_hidden,
        cancel,
        |progress| {
            if progress.cancelled || last_scan_emit.elapsed() >= Duration::from_millis(120) {
                last_scan_emit = Instant::now();
                let _ = app.emit(
                    EVENT_JOB_PROGRESS,
                    scan_payload(progress.found, progress.errors),
                );
            }
        },
    );
    let scan_complete = report.is_complete();
    let scan_errors = report.errors.len() as u64;
    let scan_error_samples = report.error_samples(10);
    let scan_cancelled = report.cancelled;
    let mut scanned = report.files;
    let _ = app.emit(
        EVENT_JOB_PROGRESS,
        scan_payload(scanned.len() as u64, scan_errors),
    );

    if scan_cancelled || cancel.load(Ordering::SeqCst) {
        return Ok(JobDone {
            root_id,
            mode: mode_str.to_string(),
            cancelled: true,
            error: None,
            total: 0,
            processed: 0,
            succeeded: 0,
            failed: 0,
            thumb_skipped: 0,
            unchanged: 0,
            added: 0,
            updated: 0,
            removed: 0,
            cleaned_thumbs: 0,
            scan_errors,
            scan_complete,
            scan_error_samples,
            elapsed_ms: started.elapsed().as_millis() as u64,
        });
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
            .map_err(|e| format!("创建尺寸探测线程池失败: {e}"))?;
        let results: Vec<(usize, (Option<u32>, Option<u32>))> = probe_pool.install(|| {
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
        return Ok(JobDone {
            root_id,
            mode: mode_str.to_string(),
            cancelled: true,
            error: None,
            total: 0,
            processed: 0,
            succeeded: 0,
            failed: 0,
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
        });
    }

    // 不完整或被取消的扫描只应用已发现的新增/变化，不推断未访问文件已删除。
    let diff = apply_scan(&mut conn, root, existing, &scanned, force, scan_complete)
        .map_err(|e| format!("更新索引失败: {e}"))?;

    let pending = query_pending(&conn).map_err(|e| format!("读取待处理列表失败: {e}"))?;
    // 进度语义：total = 待处理缩略图任务数；processed = 已完成任务数
    // （succeeded + failed + thumb_skipped）；unchanged 是未入队的未变化源文件数，
    // 不属于缩略图任务，不计入 total/processed。
    let total = pending.len() as u64;
    let unchanged = diff.unchanged;

    app.state::<AppState>().jobs.set_phase(root_id, "thumb");

    let thumb_payload = |processed: u64,
                         succeeded: u64,
                         failed: u64,
                         thumb_skipped_total: u64|
     -> JobProgress {
        JobProgress {
            root_id,
            phase: "thumb".to_string(),
            mode: mode_str.to_string(),
            total,
            processed,
            succeeded,
            failed,
            thumb_skipped: thumb_skipped_total,
            unchanged,
            added: diff.added,
            updated: diff.updated,
            removed: diff.removed,
            cleaned_thumbs: 0,
            scan_errors,
            elapsed_ms: started.elapsed().as_millis() as u64,
        }
    };
    let _ = app.emit(EVENT_JOB_PROGRESS, thumb_payload(0, 0, 0, 0));

    if total == 0 || cancel.load(Ordering::SeqCst) {
        return Ok(JobDone {
            root_id,
            mode: mode_str.to_string(),
            cancelled: cancel.load(Ordering::SeqCst),
            error: None,
            total,
            processed: 0,
            succeeded: 0,
            failed: 0,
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

    // ---------- 阶段二：并行生成缩略图，主线程批量落库 ----------
    // 使用共享原子下标实现 work-stealing：worker 完成任意一张即通过 channel 回传，
    // 主线程按数量/时间批量写入 SQLite。相比按 chunk 同步等待，不会在混合尺寸图片时
    // 让线程在 chunk 边界互相等待，同时保留取消与实时进度。
    // 解码并发由内存预算控制：每张图解码前按估算峰值内存申请预算，超出后排队等待。
    let workers = worker_count();
    let batch_limit = (workers * 8).clamp(32, 256);
    let decode_budget = DecodeBudget::new(decode_budget_bytes(settings));
    let next_index = AtomicUsize::new(0);
    let (tx, rx) = mpsc::channel::<(String, WorkerOutcome)>();
    let mut succeeded: u64 = 0;
    let mut failed: u64 = 0;
    let mut thumb_skipped: u64 = 0;
    let mut processed: u64 = 0;
    let mut fatal_error: Option<String> = None;
    let mut last_emit = Instant::now();

    std::thread::scope(|scope| {
        let pending = &pending;
        let decode_budget = &decode_budget;
        for _ in 0..workers {
            let worker_tx = tx.clone();
            let next_index = &next_index;
            scope.spawn(move || loop {
                if cancel.load(Ordering::SeqCst) {
                    break;
                }
                let index = next_index.fetch_add(1, Ordering::Relaxed);
                let Some(task) = pending.get(index) else {
                    break;
                };
                // 小图跳过压缩：仅浏览器可直接显示的格式才直接使用原图
                let outcome = if should_skip_small_thumbnail(settings, task) {
                    let _ = fs::remove_file(thumb_path(root, &task.rel));
                    WorkerOutcome::Skipped
                } else {
                    let src = root.join(cache_db::rel_to_os_path(&task.rel));
                    let dst = thumb_path(root, &task.rel);
                    match encode_thumbnail(
                        &src,
                        &dst,
                        settings.thumb_width,
                        settings.thumb_quality,
                        settings.thumb_filter,
                        decode_budget,
                        cancel,
                    ) {
                        Ok(ok) => WorkerOutcome::Ok(ok),
                        // 等待预算期间被取消：放弃该任务，不写失败状态，下次增量更新继续
                        Err(err) if err.is_cancelled() => break,
                        Err(err) => WorkerOutcome::Err(err),
                    }
                };
                if worker_tx.send((task.rel.clone(), outcome)).is_err() {
                    break;
                }
            });
        }
        // 关闭主线程持有的发送端，全部 worker 退出后 recv 才会返回 Disconnected。
        drop(tx);

        let mut batch: Vec<(String, WorkerOutcome)> = Vec::with_capacity(batch_limit);
        let mut last_flush = Instant::now();
        loop {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(item) => {
                    batch.push(item);
                    let due = batch.len() >= batch_limit
                        || last_flush.elapsed() >= Duration::from_millis(150);
                    if due {
                        if let Err(err) = flush_thumb_batch(
                            &mut conn,
                            root,
                            &mut batch,
                            &mut succeeded,
                            &mut failed,
                            &mut thumb_skipped,
                            &mut processed,
                        ) {
                            fatal_error = Some(err);
                            cancel.store(true, Ordering::SeqCst);
                            break;
                        }
                        last_flush = Instant::now();
                    }
                    if last_emit.elapsed() >= Duration::from_millis(100) {
                        last_emit = Instant::now();
                        let _ = app.emit(
                            EVENT_JOB_PROGRESS,
                            thumb_payload(processed, succeeded, failed, thumb_skipped),
                        );
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    if !batch.is_empty() {
                        if let Err(err) = flush_thumb_batch(
                            &mut conn,
                            root,
                            &mut batch,
                            &mut succeeded,
                            &mut failed,
                            &mut thumb_skipped,
                            &mut processed,
                        ) {
                            fatal_error = Some(err);
                            cancel.store(true, Ordering::SeqCst);
                            break;
                        }
                        last_flush = Instant::now();
                    }
                    if last_emit.elapsed() >= Duration::from_millis(100) {
                        last_emit = Instant::now();
                        let _ = app.emit(
                            EVENT_JOB_PROGRESS,
                            thumb_payload(processed, succeeded, failed, thumb_skipped),
                        );
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    if let Err(err) = flush_thumb_batch(
                        &mut conn,
                        root,
                        &mut batch,
                        &mut succeeded,
                        &mut failed,
                        &mut thumb_skipped,
                        &mut processed,
                    ) {
                        fatal_error = Some(err);
                    }
                    break;
                }
            }
        }
    });

    if let Some(err) = fatal_error {
        return Err(err);
    }
    // 若取消信号在最后一张完成后才到达，全部任务已处理完毕，不应标记为已取消。
    let cancelled = cancel.load(Ordering::SeqCst) && processed < total;

    let _ = app.emit(
        EVENT_JOB_PROGRESS,
        thumb_payload(processed, succeeded, failed, thumb_skipped),
    );

    Ok(JobDone {
        root_id,
        mode: mode_str.to_string(),
        cancelled,
        error: None,
        total,
        processed,
        succeeded,
        failed,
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

/// 把一个批次的缩略图结果写入索引并更新统计计数。
fn flush_thumb_batch(
    conn: &mut Connection,
    root: &Path,
    batch: &mut Vec<(String, WorkerOutcome)>,
    succeeded: &mut u64,
    failed: &mut u64,
    thumb_skipped: &mut u64,
    processed: &mut u64,
) -> Result<(), String> {
    if batch.is_empty() {
        return Ok(());
    }
    let tx = conn
        .transaction()
        .map_err(|e| format!("写入缩略图状态失败: {e}"))?;
    {
        let mut ok_stmt = tx
            .prepare_cached(UPDATE_OK_SQL)
            .map_err(|e| format!("准备写入语句失败: {e}"))?;
        let mut err_stmt = tx
            .prepare_cached(UPDATE_ERR_SQL)
            .map_err(|e| format!("准备写入语句失败: {e}"))?;
        let mut skip_stmt = tx
            .prepare_cached(UPDATE_SKIP_SQL)
            .map_err(|e| format!("准备写入语句失败: {e}"))?;
        let now = now_ms();
        for (rel, outcome) in batch.iter() {
            match outcome {
                WorkerOutcome::Ok(ok) => {
                    ok_stmt
                        .execute(params![
                            ok.orig_width,
                            ok.orig_height,
                            ok.thumb_width,
                            ok.thumb_height,
                            ok.thumb_bytes as i64,
                            now,
                            rel
                        ])
                        .map_err(|e| format!("写入缩略图状态失败: {e}"))?;
                }
                WorkerOutcome::Err(err) => {
                    let message: String = format!("{}: {}", err.kind, err.message)
                        .chars()
                        .take(300)
                        .collect();
                    let cache_state = failure_cache_state(root, rel);
                    err_stmt
                        .execute(params![cache_state, message, now, rel])
                        .map_err(|e| format!("写入缩略图状态失败: {e}"))?;
                }
                WorkerOutcome::Skipped => {
                    skip_stmt
                        .execute(params![now, rel])
                        .map_err(|e| format!("写入缩略图状态失败: {e}"))?;
                }
            }
        }
    }
    tx.commit()
        .map_err(|e| format!("提交缩略图状态失败: {e}"))?;

    for (_, outcome) in batch.drain(..) {
        match outcome {
            WorkerOutcome::Ok(_) => {
                *succeeded += 1;
                *processed += 1;
            }
            WorkerOutcome::Err(_) => {
                *failed += 1;
                *processed += 1;
            }
            WorkerOutcome::Skipped => {
                *thumb_skipped += 1;
                *processed += 1;
            }
        }
    }
    Ok(())
}

/// 生成失败后根据磁盘上实际残留的缩略图文件判断缓存有效性状态。
fn failure_cache_state(root: &Path, rel: &str) -> &'static str {
    let path = thumb_path(root, rel);
    match fs::metadata(&path) {
        Ok(meta) if meta.is_file() => {
            if crate::cache::thumb::validate_webp_file(&path).is_ok() {
                cache_db::THUMB_CACHE_VALID
            } else {
                cache_db::THUMB_CACHE_CORRUPT
            }
        }
        Ok(_) => cache_db::THUMB_CACHE_CORRUPT,
        Err(err) if err.kind() == io::ErrorKind::NotFound => cache_db::THUMB_CACHE_MISSING,
        Err(_) => cache_db::THUMB_CACHE_UNKNOWN,
    }
}

// ---------------------------- 扫描缓存 / 清理缓存 ----------------------------

const MAX_MAINTENANCE_ERROR_SAMPLES: usize = 20;

#[derive(Debug, Clone, Default)]
struct MaintenanceStats {
    added: u64,
    updated: u64,
    removed: u64,
    thumbs: u64,
    cleaned_thumbs: u64,
    processed: u64,
    errors: u64,
    error_samples: Vec<String>,
}

impl MaintenanceStats {
    fn record_error(&mut self, path: &Path, message: &str) {
        self.errors += 1;
        if self.error_samples.len() < MAX_MAINTENANCE_ERROR_SAMPLES {
            let text = format!("{}: {message}", path.display());
            self.error_samples.push(text.chars().take(300).collect());
        }
    }
}

/// 源文件存在性检查结果：只有明确的 `NotFound` 才能视为已删除，
/// 权限错误、IO 错误或非普通文件都保守保留现有索引与缓存。
enum SourceState {
    Present(fs::Metadata),
    Missing,
    Inaccessible(String),
}

fn classify_source_metadata(result: io::Result<fs::Metadata>) -> SourceState {
    match result {
        Ok(meta) if meta.is_file() => SourceState::Present(meta),
        Ok(_) => SourceState::Inaccessible("路径不是普通文件".to_string()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => SourceState::Missing,
        Err(err) => SourceState::Inaccessible(err.to_string()),
    }
}

/// 相对目录路径转为 '/' 分隔字符串（与索引中的 rel 保持一致）。
fn rel_slash(base: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(base).ok()?;
    let mut parts = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(s) => parts.push(s.to_string_lossy().into_owned()),
            _ => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

#[derive(Default)]
struct ThumbInventory {
    /// 磁盘上存在 .webp 文件的源图 rel
    present: HashSet<String>,
    /// 通过轻量 WebP 头校验的源图 rel
    valid: HashSet<String>,
}

/// 遍历 thumbs 目录，对 `needed` 中的源图路径检查缩略图是否存在及 WebP 头是否有效。
/// 只读取文件头，不做完整像素解码；不收集 PathBuf、不排序，供增量更新的热路径使用。
fn collect_thumb_inventory(dir: &Path, needed: &HashSet<String>) -> ThumbInventory {
    let mut inventory = ThumbInventory::default();
    if needed.is_empty() || !dir.is_dir() {
        return inventory;
    }
    for entry in WalkDir::new(dir).into_iter().filter_map(Result::ok) {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let is_webp = path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("webp"));
        if !is_webp {
            continue;
        }
        let Some(rel) = rel_slash(dir, path) else {
            continue;
        };
        let bytes = rel.as_bytes();
        if bytes.len() <= 5 || !bytes[bytes.len() - 5..].eq_ignore_ascii_case(b".webp") {
            continue;
        }
        let stem = &rel[..rel.len() - 5];
        if stem.is_empty() || !needed.contains(stem) {
            continue;
        }
        inventory.present.insert(stem.to_string());
        if crate::cache::thumb::validate_webp_file(path).is_ok() {
            inventory.valid.insert(stem.to_string());
        }
    }
    inventory
}

/// 收集缓存目录下的文件（`only_webp` 为真时只收集 `.webp` 缩略图）。
fn collect_cache_files(dir: &Path, only_webp: bool) -> Vec<(String, PathBuf)> {
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut files = Vec::new();
    for entry in WalkDir::new(dir).into_iter().filter_map(Result::ok) {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if only_webp {
            let is_webp = path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("webp"));
            if !is_webp {
                continue;
            }
        }
        let Some(rel) = rel_slash(dir, path) else {
            continue;
        };
        files.push((rel, path.to_path_buf()));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

/// 扫描已有缩略图文件并回填索引：
/// - 源图存在且缩略图为有效 WebP：新增或更新为 `ok + valid` 并回填缩略图信息
/// - 源图存在但缩略图损坏/截断：标记为 `pending + corrupt`，等待下次增量更新自动重生成
/// - 源图已不存在：删除孤儿缩略图与对应索引记录
/// - 源图状态无法确认：保留缩略图与索引并记录错误
fn scan_cache_into_index<F: FnMut(&MaintenanceStats, u64)>(
    conn: &mut Connection,
    root: &Path,
    cancel: &AtomicBool,
    on_progress: &mut F,
) -> anyhow::Result<(MaintenanceStats, u64, bool)> {
    let thumb_files: Vec<(String, PathBuf)> = collect_cache_files(&thumbs_dir(root), true)
        .into_iter()
        .filter(|(rel, _)| rel.ends_with(".webp") && rel.len() > ".webp".len())
        .collect();
    let total = thumb_files.len() as u64;
    let mut stats = MaintenanceStats::default();
    let mut cancelled = false;
    let mut last_emit = Instant::now();

    let tx = conn.transaction()?;
    {
        let mut state_stmt =
            tx.prepare("SELECT thumb_state, thumb_cache_state FROM files WHERE rel = ?1")?;
        let mut insert_valid_stmt = tx.prepare(
            "INSERT INTO files (rel, name, ext, size, mtime, mtime_ns, width, height,
                thumb_state, thumb_cache_state, thumb_width, thumb_height, thumb_bytes,
                thumb_error, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'ok', 'valid', ?9, ?10, ?11, NULL, ?12)",
        )?;
        let mut insert_corrupt_stmt = tx.prepare(
            "INSERT INTO files (rel, name, ext, size, mtime, mtime_ns, width, height,
                thumb_state, thumb_cache_state, thumb_width, thumb_height, thumb_bytes,
                thumb_error, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'pending', 'corrupt', NULL, NULL, NULL, ?9, ?10)",
        )?;
        let mut update_valid_stmt = tx.prepare(
            "UPDATE files SET thumb_state = 'ok', thumb_cache_state = 'valid',
                thumb_width = ?1, thumb_height = ?2, thumb_bytes = ?3,
                thumb_error = NULL, updated_at = ?4
             WHERE rel = ?5",
        )?;
        let mut mark_corrupt_stmt = tx.prepare(
            "UPDATE files SET thumb_state = 'pending', thumb_cache_state = 'corrupt',
                thumb_width = NULL, thumb_height = NULL, thumb_bytes = NULL,
                thumb_error = ?1, updated_at = ?2
             WHERE rel = ?3",
        )?;
        let mut delete_stmt = tx.prepare("DELETE FROM files WHERE rel = ?1")?;

        for (rel_thumb, thumb_abs) in &thumb_files {
            if cancel.load(Ordering::SeqCst) {
                cancelled = true;
                break;
            }
            let src_rel = &rel_thumb[..rel_thumb.len() - ".webp".len()];
            let src_path = root.join(rel_to_os_path(src_rel));
            let meta = match classify_source_metadata(fs::metadata(&src_path)) {
                SourceState::Present(meta) => meta,
                SourceState::Missing => {
                    // 源图明确不存在（NotFound）→ 孤儿缩略图，删除并移除对应索引
                    if fs::remove_file(thumb_abs).is_ok() {
                        stats.cleaned_thumbs += 1;
                    }
                    if delete_stmt.execute(params![src_rel])? > 0 {
                        stats.removed += 1;
                    }
                    stats.processed += 1;
                    if last_emit.elapsed() >= Duration::from_millis(100) || stats.processed == total
                    {
                        last_emit = Instant::now();
                        on_progress(&stats, total);
                    }
                    continue;
                }
                SourceState::Inaccessible(message) => {
                    // 无法确认源图状态（权限/IO/离线等）：保留缩略图与索引
                    stats.record_error(&src_path, &message);
                    stats.processed += 1;
                    if last_emit.elapsed() >= Duration::from_millis(100) || stats.processed == total
                    {
                        last_emit = Instant::now();
                        on_progress(&stats, total);
                    }
                    continue;
                }
            };

            let now = now_ms();
            let source_fp = FileFingerprint::from_metadata(&meta);
            let existing: Option<(String, String)> = state_stmt
                .query_row(params![src_rel], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;

            match crate::cache::thumb::validate_webp_file(thumb_abs) {
                Ok((thumb_width, thumb_height)) => {
                    let thumb_bytes = fs::metadata(thumb_abs).map(|m| m.len()).unwrap_or(0);
                    match existing {
                        None => {
                            let (width, height) = probe_dimensions(&src_path);
                            let name = src_rel.rsplit('/').next().unwrap_or(src_rel);
                            let ext = Path::new(name)
                                .extension()
                                .and_then(|s| s.to_str())
                                .unwrap_or("")
                                .to_ascii_lowercase();
                            insert_valid_stmt.execute(params![
                                src_rel,
                                name,
                                ext,
                                source_fp.size as i64,
                                source_fp.mtime_ms(),
                                source_fp.mtime_ns,
                                width,
                                height,
                                thumb_width,
                                thumb_height,
                                thumb_bytes as i64,
                                now
                            ])?;
                            stats.added += 1;
                            stats.thumbs += 1;
                        }
                        Some((state, cache_state)) => {
                            if state != cache_db::THUMB_STATE_OK
                                || cache_state != cache_db::THUMB_CACHE_VALID
                            {
                                update_valid_stmt.execute(params![
                                    thumb_width,
                                    thumb_height,
                                    thumb_bytes as i64,
                                    now,
                                    src_rel
                                ])?;
                                stats.updated += 1;
                            }
                            stats.thumbs += 1;
                        }
                    }
                }
                Err(reason) => {
                    // 缩略图损坏/截断：不标记有效；安排下一次增量更新重新生成
                    let message: String = format!("corrupt: {reason}").chars().take(300).collect();
                    match existing {
                        None => {
                            let (width, height) = probe_dimensions(&src_path);
                            let name = src_rel.rsplit('/').next().unwrap_or(src_rel);
                            let ext = Path::new(name)
                                .extension()
                                .and_then(|s| s.to_str())
                                .unwrap_or("")
                                .to_ascii_lowercase();
                            insert_corrupt_stmt.execute(params![
                                src_rel,
                                name,
                                ext,
                                source_fp.size as i64,
                                source_fp.mtime_ms(),
                                source_fp.mtime_ns,
                                width,
                                height,
                                message,
                                now
                            ])?;
                            stats.added += 1;
                        }
                        Some((state, cache_state)) => {
                            if state != cache_db::THUMB_STATE_PENDING
                                || cache_state != cache_db::THUMB_CACHE_CORRUPT
                            {
                                mark_corrupt_stmt.execute(params![message, now, src_rel])?;
                                stats.updated += 1;
                            }
                        }
                    }
                }
            }

            stats.processed += 1;
            if last_emit.elapsed() >= Duration::from_millis(100) || stats.processed == total {
                last_emit = Instant::now();
                on_progress(&stats, total);
            }
        }
    }
    tx.commit()?;
    on_progress(&stats, total);
    Ok((stats, total, cancelled))
}

/// 清理失效缓存：
/// - 索引中源图已不存在的记录：删除记录及其缩略图
/// - 缩略图目录中未被任何 `ok` 记录引用的孤儿文件：删除
fn clean_cache_into_index<F: FnMut(&MaintenanceStats, u64)>(
    conn: &mut Connection,
    root: &Path,
    cancel: &AtomicBool,
    on_progress: &mut F,
) -> anyhow::Result<(MaintenanceStats, u64, bool)> {
    let rows: Vec<String> = {
        let mut stmt = conn.prepare("SELECT rel FROM files ORDER BY rel")?;
        let mapped = stmt.query_map([], |r| r.get::<_, String>(0))?;
        mapped.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let cache_files = collect_cache_files(&thumbs_dir(root), false);
    let total = rows.len() as u64 + cache_files.len() as u64;
    let mut stats = MaintenanceStats::default();
    let mut cancelled = false;
    let mut last_emit = Instant::now();

    let tx = conn.transaction()?;
    {
        let mut delete_stmt = tx.prepare("DELETE FROM files WHERE rel = ?1")?;
        for rel in &rows {
            if cancel.load(Ordering::SeqCst) {
                cancelled = true;
                break;
            }
            let src = root.join(rel_to_os_path(rel));
            match classify_source_metadata(fs::metadata(&src)) {
                SourceState::Missing => {
                    delete_stmt.execute(params![rel])?;
                    stats.removed += 1;
                    let thumb = thumb_path(root, rel);
                    if thumb.is_file() && fs::remove_file(&thumb).is_ok() {
                        stats.cleaned_thumbs += 1;
                    }
                }
                SourceState::Inaccessible(message) => {
                    // 仅 NotFound 证明源图被删除；其他错误保守保留记录与缩略图
                    stats.record_error(&src, &message);
                }
                SourceState::Present(_) => {}
            }
            stats.processed += 1;
            if last_emit.elapsed() >= Duration::from_millis(100) || stats.processed == total {
                last_emit = Instant::now();
                on_progress(&stats, total);
            }
        }

        if !cancelled {
            let mut valid: HashSet<String> = HashSet::new();
            {
                let mut stmt = tx.prepare(
                    "SELECT rel FROM files WHERE thumb_state = 'ok'
                     AND thumb_cache_state IN ('valid', 'unknown')",
                )?;
                let mapped = stmt.query_map([], |r| r.get::<_, String>(0))?;
                for rel in mapped {
                    valid.insert(format!("{}.webp", rel?));
                }
            }
            for (rel_thumb, abs) in &cache_files {
                if cancel.load(Ordering::SeqCst) {
                    cancelled = true;
                    break;
                }
                if !valid.contains(rel_thumb)
                    && abs.is_file()
                    && fs::remove_file(abs).is_ok()
                {
                    stats.cleaned_thumbs += 1;
                }
                stats.processed += 1;
                if last_emit.elapsed() >= Duration::from_millis(100) || stats.processed == total {
                    last_emit = Instant::now();
                    on_progress(&stats, total);
                }
            }
        }
    }
    tx.commit()?;
    on_progress(&stats, total);
    Ok((stats, total, cancelled))
}

fn run_scan_cache_job(
    app: &AppHandle,
    root_id: i64,
    root: &Path,
    mode: &str,
    cancel: &AtomicBool,
    started: Instant,
) -> Result<JobDone, String> {
    let mut conn =
        cache_db::open_job_conn(root).map_err(|e| format!("无法创建缓存数据库: {e}"))?;
    let emit_progress = |stats: &MaintenanceStats, total: u64| {
        let _ = app.emit(
            EVENT_JOB_PROGRESS,
            JobProgress {
                root_id,
                phase: "scan-cache".to_string(),
                mode: mode.to_string(),
                total,
                processed: stats.processed,
                succeeded: stats.thumbs,
                failed: 0,
                thumb_skipped: 0,
                unchanged: 0,
                added: stats.added,
                updated: stats.updated,
                removed: stats.removed,
                cleaned_thumbs: stats.cleaned_thumbs,
                scan_errors: stats.errors,
                elapsed_ms: started.elapsed().as_millis() as u64,
            },
        );
    };
    let (stats, total, cancelled) =
        scan_cache_into_index(&mut conn, root, cancel, &mut |s, total| {
            emit_progress(s, total)
        })
        .map_err(|e| format!("扫描缓存失败: {e}"))?;
    emit_progress(&stats, total);

    Ok(JobDone {
        root_id,
        mode: mode.to_string(),
        cancelled,
        error: None,
        total,
        processed: stats.processed,
        succeeded: stats.thumbs,
        failed: 0,
        thumb_skipped: 0,
        unchanged: 0,
        added: stats.added,
        updated: stats.updated,
        removed: stats.removed,
        cleaned_thumbs: stats.cleaned_thumbs,
        scan_errors: stats.errors,
        scan_complete: true,
        scan_error_samples: stats.error_samples,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

fn run_clean_job(
    app: &AppHandle,
    root_id: i64,
    root: &Path,
    mode: &str,
    cancel: &AtomicBool,
    started: Instant,
) -> Result<JobDone, String> {
    let mut conn =
        cache_db::open_job_conn(root).map_err(|e| format!("无法创建缓存数据库: {e}"))?;
    let emit_progress = |stats: &MaintenanceStats, total: u64| {
        let _ = app.emit(
            EVENT_JOB_PROGRESS,
            JobProgress {
                root_id,
                phase: "clean".to_string(),
                mode: mode.to_string(),
                total,
                processed: stats.processed,
                succeeded: 0,
                failed: 0,
                thumb_skipped: 0,
                unchanged: 0,
                added: 0,
                updated: 0,
                removed: stats.removed,
                cleaned_thumbs: stats.cleaned_thumbs,
                scan_errors: stats.errors,
                elapsed_ms: started.elapsed().as_millis() as u64,
            },
        );
    };
    let (stats, total, cancelled) =
        clean_cache_into_index(&mut conn, root, cancel, &mut |s, total| {
            emit_progress(s, total)
        })
        .map_err(|e| format!("清理缓存失败: {e}"))?;
    emit_progress(&stats, total);

    Ok(JobDone {
        root_id,
        mode: mode.to_string(),
        cancelled,
        error: None,
        total,
        processed: stats.processed,
        succeeded: 0,
        failed: 0,
        thumb_skipped: 0,
        unchanged: 0,
        added: 0,
        updated: 0,
        removed: stats.removed,
        cleaned_thumbs: stats.cleaned_thumbs,
        scan_errors: stats.errors,
        scan_complete: true,
        scan_error_samples: stats.error_samples,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

fn load_existing_rows(conn: &Connection) -> rusqlite::Result<HashMap<String, ExistingRow>> {
    let mut stmt = conn.prepare(
        "SELECT rel, size, mtime, width, height, thumb_state, thumb_cache_state, mtime_ns
         FROM files",
    )?;
    let rows = stmt.query_map([], |r| {
        let size = r.get::<_, i64>(1)?.max(0) as u64;
        let mtime_ms: i64 = r.get(2)?;
        let mtime_ns: i64 = r.get(7)?;
        // 兼容未写入 mtime_ns 的旧记录/测试数据：回退为毫秒精度。
        let fingerprint = if mtime_ns == 0 && mtime_ms != 0 {
            FileFingerprint::from_legacy_ms(size, mtime_ms)
        } else {
            FileFingerprint::from_parts(size, mtime_ns)
        };
        Ok((
            r.get::<_, String>(0)?,
            ExistingRow {
                fingerprint,
                width: r.get(3)?,
                height: r.get(4)?,
                thumb_state: r.get(5)?,
                thumb_cache_state: r.get(6)?,
            },
        ))
    })?;
    rows.collect()
}

/// 对比扫描结果与索引：
/// - 新文件 → 入索引并排队生成缩略图
/// - 尺寸/mtime 变化或 rebuild → 清除缩略图状态并重新排队
/// - 未变化 → 保留；若生成成功但缩略图缺失/损坏则标记缓存有效性并重新排队（等待自动修复）；失败项不自动重试（需重建缓存）
/// - 已不存在的文件 → 仅在扫描完整且无错误时移除索引记录与缩略图
///
/// `existing` 由扫描前读取并同时用于决定扫描时是否需要解析图片头部，
/// 因此未变化文件不会重复打开，且整个流程只遍历一次目录、只查一次索引表。
fn apply_scan(
    conn: &mut Connection,
    root: &Path,
    mut existing: HashMap<String, ExistingRow>,
    scanned: &[ScannedFile],
    force: bool,
    scan_complete: bool,
) -> anyhow::Result<DiffCounts> {
    let now = now_ms();
    let mut diff = DiffCounts::default();
    let mut thumbs_to_remove: Vec<PathBuf> = Vec::new();

    // 未变化且生成状态为 ok 的条目需要确认缩略图文件仍然存在且 WebP 头有效。
    // 一次性遍历一次 thumbs 目录并只对需要的文件做轻量头校验（不完整解码）；
    // 重建模式不需要检查。
    let needed: HashSet<String> = if force {
        HashSet::new()
    } else {
        existing
            .iter()
            .filter(|(_, row)| row.thumb_state == cache_db::THUMB_STATE_OK)
            .map(|(rel, _)| rel.clone())
            .collect()
    };
    let inventory = if force {
        ThumbInventory::default()
    } else {
        collect_thumb_inventory(&thumbs_dir(root), &needed)
    };

    let tx = conn.transaction()?;
    {
        let mut insert_stmt = tx.prepare_cached(
            "INSERT INTO files (rel, name, ext, size, mtime, mtime_ns, width, height,
                thumb_state, thumb_cache_state, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'pending', 'missing', ?9)",
        )?;
        let mut update_stmt = tx.prepare_cached(
            "UPDATE files SET name = ?1, ext = ?2, size = ?3, mtime = ?4, mtime_ns = ?5,
                width = ?6, height = ?7,
                thumb_state = 'pending', thumb_cache_state = 'missing',
                thumb_width = NULL, thumb_height = NULL,
                thumb_bytes = NULL, thumb_error = NULL, updated_at = ?8
             WHERE rel = ?9",
        )?;
        let mut dims_stmt = tx.prepare_cached(
            "UPDATE files SET width = ?1, height = ?2
             WHERE rel = ?3 AND (width IS NULL OR height IS NULL)",
        )?;
        let mut set_cache_valid_stmt = tx.prepare_cached(
            "UPDATE files SET thumb_cache_state = 'valid' WHERE rel = ?1",
        )?;
        let mut requeue_stmt = tx.prepare_cached(
            "UPDATE files SET thumb_state = 'pending', thumb_cache_state = ?1,
                thumb_width = NULL, thumb_height = NULL,
                thumb_bytes = NULL, thumb_error = ?2, updated_at = ?3
             WHERE rel = ?4",
        )?;
        let mut delete_stmt = tx.prepare_cached("DELETE FROM files WHERE rel = ?1")?;

        for file in scanned {
            match existing.remove(&file.rel) {
                None => {
                    insert_stmt.execute(params![
                        file.rel,
                        file.name,
                        file.ext,
                        file.fingerprint.size as i64,
                        file.mtime_ms(),
                        file.fingerprint.mtime_ns,
                        file.width,
                        file.height,
                        now
                    ])?;
                    diff.added += 1;
                }
                Some(old) => {
                    let content_changed = old.fingerprint.changed_from(&file.fingerprint);
                    if force || content_changed {
                        // 旧缩略图在事务提交后统一删除：事务内不做文件 IO，
                        // 文件删除失败也不会回滚索引。
                        thumbs_to_remove.push(thumb_path(root, &file.rel));
                        let (width, height) = if content_changed
                            || old.width.is_none()
                            || old.height.is_none()
                        {
                            (file.width, file.height)
                        } else {
                            (old.width, old.height)
                        };
                        update_stmt.execute(params![
                            file.name,
                            file.ext,
                            file.fingerprint.size as i64,
                            file.mtime_ms(),
                            file.fingerprint.mtime_ns,
                            width,
                            height,
                            now,
                            file.rel
                        ])?;
                        diff.updated += 1;
                    } else {
                        diff.unchanged += 1;
                        let mut requeued = false;
                        if old.thumb_state == cache_db::THUMB_STATE_OK {
                            if inventory.valid.contains(file.rel.as_str()) {
                                // 旧库 unknown 状态经轻量校验后升级为 valid，不触发重新生成。
                                if old.thumb_cache_state != cache_db::THUMB_CACHE_VALID {
                                    set_cache_valid_stmt.execute(params![file.rel])?;
                                }
                            } else {
                                // 缩略图缺失或损坏：记录缓存有效性并重新排队自动修复；
                                // 重新生成前前端会降级显示原图。
                                let (cache_state, message) = if inventory
                                    .present
                                    .contains(file.rel.as_str())
                                {
                                    (cache_db::THUMB_CACHE_CORRUPT, "缩略图文件损坏")
                                } else {
                                    (cache_db::THUMB_CACHE_MISSING, "缩略图文件缺失")
                                };
                                requeue_stmt.execute(params![cache_state, message, now, file.rel])?;
                                diff.updated += 1;
                                requeued = true;
                            }
                        }
                        if !requeued && (old.width.is_none() || old.height.is_none()) {
                            if file.width.is_some() && file.height.is_some() {
                                dims_stmt.execute(params![file.width, file.height, file.rel])?;
                                // 尺寸是此次增量更新产生的真实变更，计入 updated 以便任务结束时刷新列表。
                                diff.updated += 1;
                            }
                        }
                    }
                }
            }
        }

        // 只有完整扫描才能确认剩余索引记录对应的文件已从磁盘删除；
        // 扫描不完整（存在无权限目录/IO 错误等）时保留未访问到的索引与缩略图。
        if scan_complete {
            for (rel, _) in existing {
                thumbs_to_remove.push(thumb_path(root, &rel));
                delete_stmt.execute(params![rel])?;
                diff.removed += 1;
            }
        }
    }

    tx.commit()?;

    for thumb in thumbs_to_remove {
        let _ = fs::remove_file(thumb);
    }

    Ok(diff)
}

fn query_pending(conn: &Connection) -> rusqlite::Result<Vec<PendingTask>> {
    let mut stmt = conn.prepare(
        "SELECT rel, size, width, ext FROM files WHERE thumb_state = 'pending' ORDER BY rel",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(PendingTask {
            rel: r.get(0)?,
            size: r.get::<_, i64>(1)?.max(0) as u64,
            width: r.get(2)?,
            ext: r.get(3)?,
        })
    })?;
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::db;
    use tempfile::tempdir;

    fn write_valid_webp_header(path: &Path) {
        let mut data = Vec::new();
        data.extend_from_slice(b"RIFF");
        data.extend_from_slice(&22u32.to_le_bytes());
        data.extend_from_slice(b"WEBP");
        data.extend_from_slice(b"VP8 ");
        data.extend_from_slice(&10u32.to_le_bytes());
        data.extend_from_slice(&[0, 0, 0]); // frame tag
        data.extend_from_slice(&[0x9D, 0x01, 0x2A]); // VP8 start code
        data.extend_from_slice(&1u16.to_le_bytes()); // width
        data.extend_from_slice(&1u16.to_le_bytes()); // height
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, data).unwrap();
    }

    #[test]
    fn parses_all_maintenance_modes() {
        for (raw, mode) in [
            ("update", CacheJobMode::Update),
            ("rebuild", CacheJobMode::Rebuild),
            ("scan-cache", CacheJobMode::ScanCache),
            ("clean", CacheJobMode::Clean),
        ] {
            assert_eq!(CacheJobMode::parse(raw).unwrap(), mode);
            assert_eq!(mode.as_str(), raw);
        }
        assert!(CacheJobMode::parse("unknown").is_err());
    }

    #[test]
    fn root_removal_refuses_active_job() {
        let jobs = JobManager::new();
        let _plan = jobs
            .reserve_job(1, CacheJobMode::Update, || Some(PathBuf::from("/tmp/a")))
            .unwrap();

        let called = Arc::new(AtomicBool::new(false));
        let called_clone = called.clone();
        let err = jobs
            .remove_root_atomic(1, || {
                called_clone.store(true, Ordering::SeqCst);
                Ok::<(), String>(())
            })
            .unwrap_err();
        assert!(err.contains("正在执行缓存任务"));
        assert!(!called.load(Ordering::SeqCst));

        // 其他根目录不受影响
        jobs.remove_root_atomic(2, || Ok::<(), String>(())).unwrap();
        jobs.finish(1);
    }

    #[test]
    fn root_removal_blocks_concurrent_start_until_root_is_gone() {
        let jobs = Arc::new(JobManager::new());
        let removed = Arc::new(AtomicBool::new(false));
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();

        let jobs_remove = jobs.clone();
        let removed_remove = removed.clone();
        let remove_handle = std::thread::spawn(move || {
            jobs_remove.remove_root_atomic(1, || {
                entered_tx.send(()).unwrap();
                release_rx.recv().unwrap();
                removed_remove.store(true, Ordering::SeqCst);
                Ok::<(), String>(())
            })
        });
        entered_rx.recv().unwrap();

        let jobs_start = jobs.clone();
        let removed_start = removed.clone();
        let (start_tx, start_rx) = mpsc::channel();
        let start_handle = std::thread::spawn(move || {
            let ok = jobs_start
                .reserve_job(1, CacheJobMode::Update, || {
                    if removed_start.load(Ordering::SeqCst) {
                        None
                    } else {
                        Some(PathBuf::from("/tmp/a"))
                    }
                })
                .is_ok();
            start_tx.send(ok).unwrap();
        });

        // 移除流程尚未完成时，新任务启动必须被阻塞，不能与移除交错
        assert!(start_rx.recv_timeout(Duration::from_millis(80)).is_err());
        release_tx.send(()).unwrap();
        remove_handle.join().unwrap().unwrap();
        assert!(!start_rx.recv_timeout(Duration::from_secs(2)).unwrap());
        start_handle.join().unwrap();
        assert!(jobs.status().is_none());
    }

    #[test]
    fn scan_cache_reuses_existing_thumbs_and_cleans_orphans() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let src = root.join("album").join("a.png");
        fs::create_dir_all(src.parent().unwrap()).unwrap();
        fs::write(&src, b"not real png").unwrap();
        let thumb = thumb_path(root, "album/a.png");
        write_valid_webp_header(&thumb);

        let orphan_thumb = thumbs_dir(root).join("album").join("gone.png.webp");
        fs::create_dir_all(orphan_thumb.parent().unwrap()).unwrap();
        fs::write(&orphan_thumb, b"fake webp").unwrap();

        let mut conn = db::open_job_conn(root).unwrap();
        conn.execute(
            "INSERT INTO files (rel, name, ext, size, mtime, width, height, thumb_state, updated_at)
             VALUES ('album/gone.png', 'gone.png', 'png', 1, 1, NULL, NULL, 'pending', 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO files (rel, name, ext, size, mtime, width, height, thumb_state, updated_at)
             VALUES ('album/a.png', 'a.png', 'png', 1, 1, NULL, NULL, 'failed', 0)",
            [],
        )
        .unwrap();

        let cancel = AtomicBool::new(false);
        let (stats, total, cancelled) =
            scan_cache_into_index(&mut conn, root, &cancel, &mut |_, _| {}).unwrap();
        assert!(!cancelled);
        assert_eq!(total, 2);
        assert_eq!(stats.added, 0);
        assert_eq!(stats.updated, 1);
        assert_eq!(stats.removed, 1);
        assert_eq!(stats.thumbs, 1);
        assert_eq!(stats.cleaned_thumbs, 1);
        assert!(!orphan_thumb.exists());

        let state: (String, String) = conn
            .query_row(
                "SELECT thumb_state, thumb_cache_state FROM files WHERE rel = 'album/a.png'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(state, ("ok".to_string(), "valid".to_string()));
        let gone: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM files WHERE rel = 'album/gone.png'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(gone, 0);

        // 新增的已有缩略图可直接回填索引（源图探测失败时尺寸为 NULL）
        let b = root.join("album").join("b.jpg");
        fs::write(&b, b"x").unwrap();
        let b_thumb = thumb_path(root, "album/b.jpg");
        write_valid_webp_header(&b_thumb);
        let (stats2, _, _) =
            scan_cache_into_index(&mut conn, root, &cancel, &mut |_, _| {}).unwrap();
        assert_eq!(stats2.added, 1);
        assert_eq!(stats2.thumbs, 2);
    }

    #[test]
    fn scan_cache_marks_corrupt_thumbnails_for_repair() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("album")).unwrap();
        fs::write(root.join("album").join("c.png"), b"not real png").unwrap();
        fs::write(root.join("album").join("d.png"), b"not real png").unwrap();
        let c_thumb = thumb_path(root, "album/c.png");
        let d_thumb = thumb_path(root, "album/d.png");
        fs::create_dir_all(c_thumb.parent().unwrap()).unwrap();
        fs::write(&c_thumb, b"truncated").unwrap();
        fs::write(&d_thumb, b"truncated").unwrap();

        let mut conn = db::open_job_conn(root).unwrap();
        conn.execute(
            "INSERT INTO files (rel, name, ext, size, mtime, width, height,
                thumb_state, thumb_cache_state, updated_at)
             VALUES ('album/c.png', 'c.png', 'png', 1, 1, NULL, NULL, 'ok', 'valid', 0)",
            [],
        )
        .unwrap();

        let cancel = AtomicBool::new(false);
        let (stats, _, _) = scan_cache_into_index(&mut conn, root, &cancel, &mut |_, _| {})
            .unwrap();
        assert_eq!(stats.thumbs, 0);
        assert_eq!(stats.updated, 1);
        assert_eq!(stats.added, 1);

        let row = |rel: &str| -> (String, String) {
            conn.query_row(
                "SELECT thumb_state, thumb_cache_state FROM files WHERE rel = ?1",
                params![rel],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        };
        assert_eq!(
            row("album/c.png"),
            ("pending".to_string(), "corrupt".to_string())
        );
        assert_eq!(
            row("album/d.png"),
            ("pending".to_string(), "corrupt".to_string())
        );

        // 已进入待生成队列，并由列表接口报告为没有可用缩略图
        let pending = query_pending(&conn).unwrap();
        assert!(pending.iter().any(|t| t.rel == "album/c.png"));
        assert!(pending.iter().any(|t| t.rel == "album/d.png"));
        let items = db::list_images(root, 1, "").unwrap();
        assert!(items.iter().all(|i| !i.has_thumb));
    }

    #[test]
    fn apply_scan_probes_new_files_and_cleans_old_thumbs_after_commit() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let src = root.join("album").join("a.png");
        fs::create_dir_all(src.parent().unwrap()).unwrap();
        let mut img = image::RgbImage::new(100, 50);
        for p in img.pixels_mut() {
            *p = image::Rgb([10, 20, 30]);
        }
        img.save_with_format(&src, image::ImageFormat::Png).unwrap();

        let meta = fs::metadata(&src).unwrap();
        let fingerprint = FileFingerprint::from_metadata(&meta);
        let (width, height) = probe_dimensions(&src);
        let file = ScannedFile {
            rel: "album/a.png".to_string(),
            name: "a.png".to_string(),
            ext: "png".to_string(),
            fingerprint,
            width,
            height,
        };

        let mut conn = db::open_job_conn(root).unwrap();
        let existing = load_existing_rows(&conn).unwrap();
        let diff =
            apply_scan(&mut conn, root, existing, std::slice::from_ref(&file), false, true).unwrap();
        assert_eq!((diff.added, diff.updated), (1, 0));
        let (w, h, state): (Option<u32>, Option<u32>, String) = conn
            .query_row(
                "SELECT width, height, thumb_state FROM files WHERE rel = 'album/a.png'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((w, h), (Some(100), Some(50)));
        assert_eq!(state, "pending");

        let thumb = thumb_path(root, "album/a.png");
        write_valid_webp_header(&thumb);
        conn.execute(
            "UPDATE files SET thumb_state = 'ok' WHERE rel = 'album/a.png'",
            [],
        )
        .unwrap();

        // 未变化：保留索引与缩略图，不重新排队
        let existing = load_existing_rows(&conn).unwrap();
        let diff2 =
            apply_scan(&mut conn, root, existing, std::slice::from_ref(&file), false, true).unwrap();
        assert_eq!(diff2.unchanged, 1);
        assert!(thumb.is_file());

        // 变化：重新排队，旧缩略图在事务完成后被清理
        let mut changed = file.clone();
        changed.fingerprint = FileFingerprint::from_parts(
            file.fingerprint.size + 1,
            file.fingerprint.mtime_ns + 1_000_000,
        );
        let existing = load_existing_rows(&conn).unwrap();
        let diff3 = apply_scan(&mut conn, root, existing, &[changed], false, true).unwrap();
        assert_eq!(diff3.updated, 1);
        assert!(!thumb.exists());
        let state: String = conn
            .query_row(
                "SELECT thumb_state FROM files WHERE rel = 'album/a.png'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(state, "pending");
    }

    #[test]
    fn apply_scan_preserves_unvisited_rows_when_scan_incomplete() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("album")).unwrap();
        let file = ScannedFile {
            rel: "album/a.png".to_string(),
            name: "a.png".to_string(),
            ext: "png".to_string(),
            fingerprint: FileFingerprint::from_legacy_ms(1, 1),
            width: Some(1),
            height: Some(1),
        };

        let mut conn = db::open_job_conn(root).unwrap();
        for rel in ["album/a.png", "album/gone.png"] {
            conn.execute(
                "INSERT INTO files (rel, name, ext, size, mtime, width, height, thumb_state, updated_at)
                 VALUES (?1, ?1, 'png', 1, 1, 1, 1, 'ok', 0)",
                params![rel],
            )
            .unwrap();
        }
        let a_thumb = thumb_path(root, "album/a.png");
        let gone_thumb = thumb_path(root, "album/gone.png");
        fs::create_dir_all(a_thumb.parent().unwrap()).unwrap();
        fs::write(&a_thumb, b"a").unwrap();
        fs::write(&gone_thumb, b"gone").unwrap();

        // 不完整扫描：只保留未访问记录，不删除索引与缩略图
        let existing = load_existing_rows(&conn).unwrap();
        let diff =
            apply_scan(&mut conn, root, existing, std::slice::from_ref(&file), false, false)
                .unwrap();
        assert_eq!((diff.unchanged, diff.removed), (1, 0));
        assert!(gone_thumb.is_file());
        let remain: i64 = conn
            .query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))
            .unwrap();
        assert_eq!(remain, 2);

        // 完整扫描：确认未出现的记录已删除
        let existing = load_existing_rows(&conn).unwrap();
        let diff = apply_scan(&mut conn, root, existing, &[file], false, true).unwrap();
        assert_eq!(diff.removed, 1);
        assert!(!gone_thumb.exists());
        let remain: i64 = conn
            .query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))
            .unwrap();
        assert_eq!(remain, 1);
    }

    #[test]
    fn source_metadata_errors_only_treat_not_found_as_missing() {
        let missing = classify_source_metadata(Err(io::Error::new(
            io::ErrorKind::NotFound,
            "gone",
        )));
        assert!(matches!(missing, SourceState::Missing));

        let denied = classify_source_metadata(Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "denied",
        )));
        match denied {
            SourceState::Inaccessible(msg) => assert!(msg.contains("denied")),
            _ => panic!("PermissionDenied must be treated as indeterminate"),
        }

        let other = classify_source_metadata(Err(io::Error::new(
            io::ErrorKind::Other,
            "disk error",
        )));
        assert!(matches!(other, SourceState::Inaccessible(_)));
    }

    #[test]
    fn small_image_skip_only_applies_to_browser_decodable_formats() {
        let mut settings = CacheSettings::default();
        settings.thumb_width = 512;
        settings.thumb_skip_max_bytes = 1024 * 1024;
        let task = |ext: &str| PendingTask {
            rel: format!("a.{ext}"),
            ext: ext.to_string(),
            size: 1024,
            width: Some(300),
        };

        assert!(should_skip_small_thumbnail(&settings, &task("png")));
        assert!(should_skip_small_thumbnail(&settings, &task("webp")));
        for ext in ["tif", "tiff", "tga", "pnm", "qoi", "hdr", "dds"] {
            assert!(
                !should_skip_small_thumbnail(&settings, &task(ext)),
                "{ext} must still get a thumbnail"
            );
        }

        // 超出尺寸或大小阈值时不跳过
        let mut large = task("png");
        large.width = Some(1024);
        assert!(!should_skip_small_thumbnail(&settings, &large));
        let mut big_file = task("png");
        big_file.size = settings.thumb_skip_max_bytes + 1;
        assert!(!should_skip_small_thumbnail(&settings, &big_file));
    }

    #[test]
    fn clean_removes_missing_rows_and_orphan_thumbs() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("keep")).unwrap();
        fs::write(root.join("keep").join("k.png"), b"x").unwrap();
        let keep_thumb = thumb_path(root, "keep/k.png");
        fs::create_dir_all(keep_thumb.parent().unwrap()).unwrap();
        fs::write(&keep_thumb, b"x").unwrap();
        let gone_thumb = thumb_path(root, "keep/gone.png");
        fs::write(&gone_thumb, b"x").unwrap();
        let orphan_thumb = thumbs_dir(root).join("old").join("stale.png.webp");
        fs::create_dir_all(orphan_thumb.parent().unwrap()).unwrap();
        fs::write(&orphan_thumb, b"x").unwrap();

        let mut conn = db::open_job_conn(root).unwrap();
        for (rel, state) in [
            ("keep/k.png", "ok"),
            ("keep/gone.png", "ok"),
            ("keep/pending.png", "pending"),
        ] {
            conn.execute(
                "INSERT INTO files (rel, name, ext, size, mtime, thumb_state, updated_at)
                 VALUES (?1, ?1, 'png', 1, 1, ?2, 0)",
                params![rel, state],
            )
            .unwrap();
        }

        let cancel = AtomicBool::new(false);
        let (stats, total, cancelled) =
            clean_cache_into_index(&mut conn, root, &cancel, &mut |_, _| {}).unwrap();
        assert!(!cancelled);
        assert_eq!(total, 6);
        assert_eq!(stats.processed, 6);
        assert_eq!(stats.removed, 2);
        assert_eq!(stats.cleaned_thumbs, 2);
        assert!(keep_thumb.exists());
        assert!(!gone_thumb.exists());
        assert!(!orphan_thumb.exists());
        let remain: i64 = conn
            .query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))
            .unwrap();
        assert_eq!(remain, 1);
    }

    #[test]
    fn clean_preserves_rows_with_indeterminate_source_errors() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let mut conn = db::open_job_conn(root).unwrap();
        let rel = "bad\0name.png";
        conn.execute(
            "INSERT INTO files (rel, name, ext, size, mtime, thumb_state, updated_at)
             VALUES (?1, 'bad.png', 'png', 1, 1, 'ok', 0)",
            params![rel],
        )
        .unwrap();

        let cancel = AtomicBool::new(false);
        let (stats, _, _) =
            clean_cache_into_index(&mut conn, root, &cancel, &mut |_, _| {}).unwrap();
        // 非法路径导致 InvalidInput（非 NotFound）：保留记录并报告错误
        assert_eq!(stats.removed, 0);
        assert_eq!(stats.errors, 1);
        assert_eq!(stats.error_samples.len(), 1);
        let remain: i64 = conn
            .query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))
            .unwrap();
        assert_eq!(remain, 1);
    }

    #[test]
    fn maintenance_preserves_entries_when_source_is_indeterminate() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        // 源路径存在但不是普通文件：无法确认源图状态，应保留索引与缩略图
        fs::create_dir_all(root.join("album").join("x.png")).unwrap();
        let thumb = thumb_path(root, "album/x.png");
        fs::create_dir_all(thumb.parent().unwrap()).unwrap();
        fs::write(&thumb, b"fake webp").unwrap();

        let mut conn = db::open_job_conn(root).unwrap();
        conn.execute(
            "INSERT INTO files (rel, name, ext, size, mtime, width, height, thumb_state, updated_at)
             VALUES ('album/x.png', 'x.png', 'png', 1, 1, NULL, NULL, 'ok', 0)",
            [],
        )
        .unwrap();

        let cancel = AtomicBool::new(false);
        let (scan_stats, _, _) =
            scan_cache_into_index(&mut conn, root, &cancel, &mut |_, _| {}).unwrap();
        assert_eq!(scan_stats.errors, 1);
        assert_eq!(scan_stats.removed, 0);
        assert_eq!(scan_stats.cleaned_thumbs, 0);
        assert!(thumb.is_file());

        let (clean_stats, _, _) =
            clean_cache_into_index(&mut conn, root, &cancel, &mut |_, _| {}).unwrap();
        assert_eq!(clean_stats.errors, 1);
        assert_eq!(clean_stats.removed, 0);
        assert_eq!(clean_stats.cleaned_thumbs, 0);
        assert!(thumb.is_file());
        let remain: i64 = conn
            .query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))
            .unwrap();
        assert_eq!(remain, 1);
    }

    fn job_done(mode: &str) -> JobDone {
        JobDone {
            root_id: 1,
            mode: mode.to_string(),
            cancelled: false,
            error: None,
            total: 0,
            processed: 0,
            succeeded: 0,
            failed: 0,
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
        done.error = Some("boom".into());
        assert!(job_changed_library(&done));
    }

    #[test]
    fn collect_thumb_inventory_reads_nested_webp_names_and_validates_header() {
        let dir = tempdir().unwrap();
        let thumbs = dir.path().join("thumbs");
        for rel in ["a/b.png.webp", "A.PNG.WEBP", "c/d.jpg.webp", "e/note.txt"] {
            let path = thumbs.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"x").unwrap();
        }
        let needed: HashSet<String> = ["a/b.png", "A.PNG", "c/d.jpg"]
            .into_iter()
            .map(String::from)
            .collect();
        let inventory = collect_thumb_inventory(&thumbs, &needed);
        assert_eq!(inventory.present.len(), 3);
        assert!(inventory.present.contains("a/b.png"));
        assert!(inventory.present.contains("A.PNG"));
        assert!(inventory.present.contains("c/d.jpg"));
        assert!(!inventory.present.contains("a/b.png.webp"));
        assert!(inventory.valid.is_empty());

        write_valid_webp_header(&thumbs.join("a/b.png.webp"));
        let inventory = collect_thumb_inventory(&thumbs, &needed);
        assert!(inventory.valid.contains("a/b.png"));
        assert!(!inventory.valid.contains("A.PNG"));
    }

    #[test]
    fn apply_scan_detects_same_size_sub_millisecond_change() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("album")).unwrap();
        let file = |mtime_ns| ScannedFile {
            rel: "album/a.png".to_string(),
            name: "a.png".to_string(),
            ext: "png".to_string(),
            fingerprint: FileFingerprint::from_parts(10, mtime_ns),
            width: Some(10),
            height: Some(10),
        };
        let mut conn = db::open_job_conn(root).unwrap();
        let first = file(1_700_000_000_123_000_001);
        let existing = load_existing_rows(&conn).unwrap();
        apply_scan(
            &mut conn,
            root,
            existing,
            std::slice::from_ref(&first),
            false,
            true,
        )
        .unwrap();

        let second = file(1_700_000_000_123_000_002);
        let existing = load_existing_rows(&conn).unwrap();
        let diff = apply_scan(&mut conn, root, existing, &[second], false, true).unwrap();
        assert_eq!(diff.updated, 1);
        assert_eq!(diff.unchanged, 0);
        let stored_ns: i64 = conn
            .query_row(
                "SELECT mtime_ns FROM files WHERE rel = 'album/a.png'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stored_ns, 1_700_000_000_123_000_002);
    }

    #[test]
    fn apply_scan_repairs_corrupt_thumbnail_cache() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("album")).unwrap();
        let file = ScannedFile {
            rel: "album/a.png".to_string(),
            name: "a.png".to_string(),
            ext: "png".to_string(),
            fingerprint: FileFingerprint::from_legacy_ms(1, 1),
            width: Some(10),
            height: Some(10),
        };
        let mut conn = db::open_job_conn(root).unwrap();
        conn.execute(
            "INSERT INTO files (rel, name, ext, size, mtime, width, height,
                thumb_state, thumb_cache_state, updated_at)
             VALUES ('album/a.png', 'a.png', 'png', 1, 1, 10, 10, 'ok', 'valid', 5)",
            [],
        )
        .unwrap();
        let thumb = thumb_path(root, "album/a.png");
        fs::create_dir_all(thumb.parent().unwrap()).unwrap();
        fs::write(&thumb, b"corrupt").unwrap();

        let existing = load_existing_rows(&conn).unwrap();
        let diff = apply_scan(&mut conn, root, existing, &[file], false, true).unwrap();
        assert_eq!(diff.updated, 1);
        let row: (String, String) = conn
            .query_row(
                "SELECT thumb_state, thumb_cache_state FROM files WHERE rel = 'album/a.png'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(row, ("pending".to_string(), "corrupt".to_string()));
        assert!(!db::list_images(root, 1, "").unwrap()[0].has_thumb);
        let pending = query_pending(&conn).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].rel, "album/a.png");
    }

    #[test]
    fn flush_thumb_batch_updates_states_and_counts() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let mut conn = db::open_job_conn(root).unwrap();
        for rel in ["a.png", "b.png", "c.png"] {
            conn.execute(
                "INSERT INTO files (rel, name, ext, size, mtime, thumb_state, updated_at)
                 VALUES (?1, ?1, 'png', 1, 1, 'pending', 0)",
                params![rel],
            )
            .unwrap();
        }
        let broken_thumb = thumb_path(root, "b.png");
        fs::create_dir_all(broken_thumb.parent().unwrap()).unwrap();
        fs::write(&broken_thumb, b"broken").unwrap();
        let mut batch = vec![
            (
                "a.png".to_string(),
                WorkerOutcome::Ok(ThumbOk {
                    orig_width: 100,
                    orig_height: 50,
                    thumb_width: 100,
                    thumb_height: 50,
                    thumb_bytes: 123,
                }),
            ),
            (
                "b.png".to_string(),
                WorkerOutcome::Err(ThumbErr {
                    kind: "decode",
                    message: "bad".to_string(),
                }),
            ),
            ("c.png".to_string(), WorkerOutcome::Skipped),
        ];
        let (mut succeeded, mut failed, mut thumb_skipped, mut processed) = (0, 0, 2, 0);
        flush_thumb_batch(
            &mut conn,
            root,
            &mut batch,
            &mut succeeded,
            &mut failed,
            &mut thumb_skipped,
            &mut processed,
        )
        .unwrap();
        assert!(batch.is_empty());
        assert_eq!((succeeded, failed, thumb_skipped, processed), (1, 1, 3, 3));
        let state_of = |rel: &str| -> (String, String) {
            conn.query_row(
                "SELECT thumb_state, thumb_cache_state FROM files WHERE rel = ?1",
                params![rel],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        };
        assert_eq!(state_of("a.png"), ("ok".to_string(), "valid".to_string()));
        assert_eq!(
            state_of("b.png"),
            ("failed".to_string(), "corrupt".to_string())
        );
        assert_eq!(
            state_of("c.png"),
            ("skipped".to_string(), "missing".to_string())
        );
        let err: String = conn
            .query_row("SELECT thumb_error FROM files WHERE rel = 'b.png'", [], |r| r.get(0))
            .unwrap();
        assert!(err.starts_with("decode:"));
    }
}
