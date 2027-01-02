use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rusqlite::{params, Connection, OptionalExtension};
use tauri::{AppHandle, Emitter};
use walkdir::WalkDir;

use crate::cache::db::{self as cache_db, rel_to_os_path, thumbs_dir};
use crate::cache::fingerprint::FileFingerprint;
use crate::cache::job::EVENT_JOB_PROGRESS;
use crate::cache::paths::rel_slash;
use crate::cache::scan::probe_dimensions;
use crate::db::now_ms;
use crate::error::AppError;
use crate::models::{JobDone, JobProgress};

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

// 仅在索引事务提交后调用。文件删除失败可在下次维护时重试。
fn remove_thumb(path: &Path, stats: &mut MaintenanceStats) {
    match fs::remove_file(path) {
        Ok(()) => stats.cleaned_thumbs += 1,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => stats.record_error(path, &err.to_string()),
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
        Ok(_) => SourceState::Inaccessible("path is not a regular file".to_string()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => SourceState::Missing,
        Err(err) => SourceState::Inaccessible(err.to_string()),
    }
}

fn collect_cache_files(
    dir: &Path,
    only_webp: bool,
    stats: &mut MaintenanceStats,
) -> Vec<(String, PathBuf)> {
    let mut files = Vec::new();
    for entry in WalkDir::new(dir) {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => {
                stats.record_error(err.path().unwrap_or(dir), &err.to_string());
                continue;
            }
        };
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
            stats.record_error(path, "path is not valid UTF-8");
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
    let mut stats = MaintenanceStats::default();
    let thumb_files: Vec<(String, PathBuf)> =
        collect_cache_files(&thumbs_dir(root), true, &mut stats)
            .into_iter()
            .filter(|(rel, _)| rel.ends_with(".webp") && rel.len() > ".webp".len())
            .collect();
    let total = thumb_files.len() as u64;
    let mut orphan_thumbs = Vec::new();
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
                    if delete_stmt.execute(params![src_rel])? > 0 {
                        stats.removed += 1;
                    }
                    orphan_thumbs.push(thumb_abs.as_path());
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
    for path in orphan_thumbs {
        if cancel.load(Ordering::SeqCst) {
            cancelled = true;
            break;
        }
        remove_thumb(path, &mut stats);
    }
    on_progress(&stats, total);
    Ok((stats, total, cancelled))
}

/// 清理失效缓存：
/// - 索引中源图已不存在的记录：删除记录及其缩略图
/// - 源图状态无法确认时保留缓存，其余未被可用记录引用的孤儿文件在提交后删除
fn clean_cache_into_index<F: FnMut(&MaintenanceStats, u64)>(
    conn: &mut Connection,
    root: &Path,
    cancel: &AtomicBool,
    on_progress: &mut F,
) -> anyhow::Result<(MaintenanceStats, u64, bool)> {
    let mut stats = MaintenanceStats::default();
    let cache_files = collect_cache_files(&thumbs_dir(root), false, &mut stats);
    let tx = conn.transaction()?;
    let rows: Vec<(String, bool)> = {
        let mut stmt = tx.prepare(&format!(
            "SELECT rel, {} FROM files ORDER BY rel",
            cache_db::THUMB_AVAILABLE_SQL
        ))?;
        let mapped = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        mapped.collect::<rusqlite::Result<_>>()?
    };
    let total = rows.len() as u64 + cache_files.len() as u64;
    let mut cancelled = false;
    let mut last_emit = Instant::now();
    // 复用行中的相对路径，不再二次查询并为每条有效记录拼接 .webp。
    let mut keep = HashSet::new();
    {
        let mut delete_stmt = tx.prepare("DELETE FROM files WHERE rel = ?1")?;
        for (rel, available) in &rows {
            if cancel.load(Ordering::SeqCst) {
                cancelled = true;
                break;
            }
            let src = root.join(rel_to_os_path(rel));
            match classify_source_metadata(fs::metadata(&src)) {
                SourceState::Missing => {
                    stats.removed += delete_stmt.execute(params![rel])? as u64;
                }
                SourceState::Inaccessible(message) => {
                    stats.record_error(&src, &message);
                    keep.insert(rel.as_str());
                }
                SourceState::Present(_) if *available => {
                    keep.insert(rel.as_str());
                }
                SourceState::Present(_) => {}
            }
            stats.processed += 1;
            if last_emit.elapsed() >= Duration::from_millis(100) || stats.processed == total {
                last_emit = Instant::now();
                on_progress(&stats, total);
            }
        }
    }
    tx.commit()?;

    if !cancelled {
        for (rel_thumb, abs) in &cache_files {
            if cancel.load(Ordering::SeqCst) {
                cancelled = true;
                break;
            }
            if !rel_thumb
                .strip_suffix(".webp")
                .is_some_and(|rel| keep.contains(rel))
            {
                remove_thumb(abs, &mut stats);
            }
            stats.processed += 1;
            if last_emit.elapsed() >= Duration::from_millis(100) || stats.processed == total {
                last_emit = Instant::now();
                on_progress(&stats, total);
            }
        }
    }
    on_progress(&stats, total);
    Ok((stats, total, cancelled))
}

pub(super) fn run_scan_cache_job(
    app: &AppHandle,
    root_id: i64,
    root: &Path,
    mode: &str,
    cancel: &AtomicBool,
    started: Instant,
) -> Result<JobDone, AppError> {
    let mut conn = cache_db::open_job_conn(root)
        .map_err(|e| AppError::with_detail("cacheDbCreateFailed", e))?;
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
                skipped: 0,
                thumb_skipped: 0,
                unchanged: 0,
                added: stats.added,
                updated: stats.updated,
                removed: stats.removed,
                cleaned_thumbs: stats.cleaned_thumbs,
                scan_errors: stats.errors,
                paused: false,
                elapsed_ms: started.elapsed().as_millis() as u64,
            },
        );
    };
    let (stats, total, cancelled) =
        scan_cache_into_index(&mut conn, root, cancel, &mut |s, total| {
            emit_progress(s, total)
        })
        .map_err(|e| AppError::with_detail("scanCacheFailed", e))?;
    emit_progress(&stats, total);

    Ok(JobDone {
        root_id,
        mode: mode.to_string(),
        target: None,
        update_id: None,
        cancelled,
        error: None,
        outcome: crate::models::JobOutcome::for_counts(cancelled, stats.thumbs, 0),
        total,
        processed: stats.processed,
        succeeded: stats.thumbs,
        failed: 0,
        skipped: 0,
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

pub(super) fn run_clean_job(
    app: &AppHandle,
    root_id: i64,
    root: &Path,
    mode: &str,
    cancel: &AtomicBool,
    started: Instant,
) -> Result<JobDone, AppError> {
    let mut conn = cache_db::open_job_conn(root)
        .map_err(|e| AppError::with_detail("cacheDbCreateFailed", e))?;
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
                skipped: 0,
                thumb_skipped: 0,
                unchanged: 0,
                added: 0,
                updated: 0,
                removed: stats.removed,
                cleaned_thumbs: stats.cleaned_thumbs,
                scan_errors: stats.errors,
                paused: false,
                elapsed_ms: started.elapsed().as_millis() as u64,
            },
        );
    };
    let (stats, total, cancelled) =
        clean_cache_into_index(&mut conn, root, cancel, &mut |s, total| {
            emit_progress(s, total)
        })
        .map_err(|e| AppError::with_detail("cleanCacheFailed", e))?;
    // Clean also removes orphan vector/attempt rows; missing embedding tables are a no-op.
    if let Err(err) = crate::embedding::index::clean_orphans(&conn) {
        return Err(AppError::with_detail("cleanCacheFailed", err));
    }
    emit_progress(&stats, total);

    Ok(JobDone {
        root_id,
        mode: mode.to_string(),
        target: None,
        update_id: None,
        cancelled,
        error: None,
        outcome: crate::models::JobOutcome::for_counts(cancelled, 0, 0),
        total,
        processed: stats.processed,
        succeeded: 0,
        failed: 0,
        skipped: 0,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::db::{self, thumb_path};
    use crate::cache::test_util::write_valid_webp_header;
    use crate::cache::thumbnail::query_pending;
    use tempfile::tempdir;

    // 需要文件系统允许创建非 UTF-8 文件名。
    #[cfg(target_os = "linux")]
    #[test]
    fn scan_cache_does_not_adopt_non_utf8_thumbs_for_other_images() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let dir = tempdir().unwrap();
        let root = dir.path();
        let mut conn = db::open_job_conn(root).unwrap();
        fs::write(root.join("bad-�.png"), b"x").unwrap();
        let thumb = thumbs_dir(root).join(OsStr::from_bytes(b"bad-\x80.png.webp"));
        write_valid_webp_header(&thumb);

        let (stats, _, _) =
            scan_cache_into_index(&mut conn, root, &AtomicBool::new(false), &mut |_, _| {})
                .unwrap();
        assert_eq!(stats.added, 0);
        assert_eq!(stats.errors, 1);
        assert!(thumb.is_file());
        assert_eq!(db::root_stats(root), (0, 0));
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
        let (stats, _, _) =
            scan_cache_into_index(&mut conn, root, &cancel, &mut |_, _| {}).unwrap();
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
    fn source_metadata_errors_only_treat_not_found_as_missing() {
        let missing =
            classify_source_metadata(Err(io::Error::new(io::ErrorKind::NotFound, "gone")));
        assert!(matches!(missing, SourceState::Missing));

        let denied = classify_source_metadata(Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "denied",
        )));
        match denied {
            SourceState::Inaccessible(msg) => assert!(msg.contains("denied")),
            _ => panic!("PermissionDenied must be treated as indeterminate"),
        }

        let other = classify_source_metadata(Err(io::Error::other("disk error")));
        assert!(matches!(other, SourceState::Inaccessible(_)));
    }

    fn check_maintenance_rollback(scan: bool) {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let mut conn = db::open_job_conn(root).unwrap();
        for rel in ["a.png", "z.png"] {
            write_valid_webp_header(&thumb_path(root, rel));
            conn.execute(
                "INSERT INTO files (rel, name, ext, size, mtime, thumb_state, updated_at)
                 VALUES (?1, ?1, 'png', 1, 1, 'ok', 0)",
                params![rel],
            )
            .unwrap();
        }
        conn.execute_batch(
            "CREATE TEMP TRIGGER reject_delete BEFORE DELETE ON files WHEN OLD.rel = 'z.png'
             BEGIN SELECT RAISE(ABORT, 'reject delete'); END;",
        )
        .unwrap();
        let cancel = AtomicBool::new(false);
        let run = |conn: &mut Connection| {
            if scan {
                scan_cache_into_index(conn, root, &cancel, &mut |_, _| {})
            } else {
                clean_cache_into_index(conn, root, &cancel, &mut |_, _| {})
            }
        };

        assert!(run(&mut conn).is_err());
        assert_eq!(db::root_stats(root), (2, 2));
        for rel in ["a.png", "z.png"] {
            assert!(thumb_path(root, rel).is_file());
        }

        conn.execute_batch("DROP TRIGGER reject_delete").unwrap();
        let (stats, _, _) = run(&mut conn).unwrap();
        assert_eq!((stats.removed, stats.cleaned_thumbs), (2, 2));
        assert_eq!(db::root_stats(root), (0, 0));
    }

    #[test]
    fn scan_cache_keeps_thumbs_on_rollback() {
        check_maintenance_rollback(true);
    }

    #[test]
    fn clean_keeps_thumbs_on_rollback() {
        check_maintenance_rollback(false);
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
        // 缩略图状态不是 ok 时，孤儿清理阶段也应保留无法判断的源图缓存。
        conn.execute("UPDATE files SET thumb_state = 'pending'", [])
            .unwrap();
        let (retry, _, _) =
            clean_cache_into_index(&mut conn, root, &cancel, &mut |_, _| {}).unwrap();
        assert_eq!((retry.errors, retry.cleaned_thumbs), (1, 0));
        assert!(thumb.is_file());
    }
}
