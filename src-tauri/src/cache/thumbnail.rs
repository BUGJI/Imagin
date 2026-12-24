use std::fs;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use rusqlite::{params, Connection};

use crate::cache::budget::DecodeBudget;
use crate::cache::db::{self as cache_db, rel_to_os_path, thumb_path};
use crate::cache::thumb::{encode_thumbnail, is_browser_decodable, ThumbErr, ThumbOk};
use crate::db::now_ms;
use crate::models::CacheSettings;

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

pub(super) struct PendingTask {
    pub(super) rel: String,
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

/// 线程数仅按 CPU 并行能力决定；实际并行解码数量由解码内存预算控制。
pub(super) fn worker_count() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .max(1)
}

fn decode_budget_bytes(settings: &CacheSettings) -> u64 {
    u64::from(settings.decode_memory_budget_mb) * 1024 * 1024
}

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

pub(super) fn query_pending(conn: &Connection) -> rusqlite::Result<Vec<PendingTask>> {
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

pub(super) struct ThumbPhaseProgress {
    pub processed: u64,
    pub succeeded: u64,
    pub failed: u64,
    pub thumb_skipped: u64,
}

pub(super) struct ThumbPhaseOutcome {
    pub processed: u64,
    pub succeeded: u64,
    pub failed: u64,
    pub thumb_skipped: u64,
}

/// 执行缩略图生成阶段：共享原子下标 work-stealing，主线程批量落库并回调进度。
pub(super) fn run_thumbnail_phase<F: FnMut(ThumbPhaseProgress)>(
    conn: &mut Connection,
    root: &Path,
    settings: &CacheSettings,
    cancel: &AtomicBool,
    pending: &[PendingTask],
    on_progress: &mut F,
) -> Result<ThumbPhaseOutcome, String> {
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
                    let src = root.join(rel_to_os_path(&task.rel));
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
                            conn,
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
                        on_progress(ThumbPhaseProgress {
                            processed,
                            succeeded,
                            failed,
                            thumb_skipped,
                        });
                    }
                }
                Err(RecvTimeoutError::Timeout) => {
                    if !batch.is_empty() {
                        if let Err(err) = flush_thumb_batch(
                            conn,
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
                        on_progress(ThumbPhaseProgress {
                            processed,
                            succeeded,
                            failed,
                            thumb_skipped,
                        });
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    if let Err(err) = flush_thumb_batch(
                        conn,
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
    Ok(ThumbPhaseOutcome {
        processed,
        succeeded,
        failed,
        thumb_skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::db;
    use tempfile::tempdir;

    #[test]
    fn small_image_skip_only_applies_to_browser_decodable_formats() {
        let settings = CacheSettings {
            thumb_width: 512,
            thumb_skip_max_bytes: 1024 * 1024,
            ..CacheSettings::default()
        };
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
            .query_row(
                "SELECT thumb_error FROM files WHERE rel = 'b.png'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(err.starts_with("decode:"));
    }
}
