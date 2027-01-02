use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::{params, Connection};
use walkdir::WalkDir;

use crate::cache::db::{self as cache_db, thumb_path, thumbs_dir};
use crate::cache::fingerprint::FileFingerprint;
use crate::cache::paths::rel_slash;
use crate::cache::scan::ScannedFile;
use crate::db::now_ms;

#[derive(Default)]
pub(super) struct DiffCounts {
    pub(super) added: u64,
    pub(super) updated: u64,
    pub(super) removed: u64,
    pub(super) unchanged: u64,
    /// Newly added or content-changed files with their fingerprints, used by
    /// update jobs to build the incremental embedding manifest.
    pub(super) changed: Vec<crate::embedding::profile::UpdateManifestEntry>,
}

pub(super) struct ExistingRow {
    pub(super) fingerprint: FileFingerprint,
    pub(super) width: Option<u32>,
    pub(super) height: Option<u32>,
    pub(super) thumb_state: String,
    thumb_was_valid: bool,
    checked_thumb: CheckedThumb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CheckedThumb {
    Skip,
    Missing,
    Corrupt,
    Valid,
}

/// 只检查本轮扫描到、指纹未变且生成成功的图片。结果直接写回已加载的行，
/// 避免为待校验、已找到、校验通过三个集合重复复制整库路径。
fn collect_thumb_inventory(
    dir: &Path,
    existing: &mut HashMap<String, ExistingRow>,
    scanned: &[ScannedFile],
    cancel: &AtomicBool,
) {
    let mut remaining = 0;
    for file in scanned {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        if let Some(row) = existing.get_mut(&file.rel) {
            if row.thumb_state == cache_db::THUMB_STATE_OK
                && !row.fingerprint.changed_from(&file.fingerprint)
            {
                row.checked_thumb = CheckedThumb::Missing;
                remaining += 1;
            }
        }
    }
    if remaining == 0 || !dir.is_dir() {
        return;
    }
    for entry in WalkDir::new(dir) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(entry) = entry else { continue };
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
        let Some(row) = existing.get_mut(stem) else {
            continue;
        };
        if matches!(row.checked_thumb, CheckedThumb::Skip | CheckedThumb::Valid) {
            continue;
        }
        if crate::cache::thumb::validate_webp_file(path).is_ok() {
            row.checked_thumb = CheckedThumb::Valid;
            remaining -= 1;
            if remaining == 0 {
                break;
            }
        } else {
            row.checked_thumb = CheckedThumb::Corrupt;
        }
    }
}

/// 加载上次索引快照，供尺寸探测与增量对比复用。
pub(super) fn load_existing_rows(
    conn: &Connection,
) -> rusqlite::Result<HashMap<String, ExistingRow>> {
    let mut stmt = conn.prepare(
        "SELECT rel, size, mtime, width, height, thumb_state, thumb_cache_state = 'valid', mtime_ns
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
                thumb_was_valid: r.get(6)?,
                checked_thumb: CheckedThumb::Skip,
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
/// 事务提交前收到取消信号时返回 None，回滚索引且不清理缩略图。
pub(super) fn apply_scan(
    conn: &mut Connection,
    root: &Path,
    mut existing: HashMap<String, ExistingRow>,
    scanned: &[ScannedFile],
    force: bool,
    scan_complete: bool,
    cancel: &AtomicBool,
) -> anyhow::Result<Option<DiffCounts>> {
    let now = now_ms();
    let mut diff = DiffCounts::default();
    let mut thumbs_to_remove: Vec<PathBuf> = Vec::new();

    if !force {
        collect_thumb_inventory(&thumbs_dir(root), &mut existing, scanned, cancel);
    }
    if cancel.load(Ordering::SeqCst) {
        return Ok(None);
    }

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
        let mut set_cache_valid_stmt =
            tx.prepare_cached("UPDATE files SET thumb_cache_state = 'valid' WHERE rel = ?1")?;
        let mut requeue_stmt = tx.prepare_cached(
            "UPDATE files SET thumb_state = 'pending', thumb_cache_state = ?1,
                thumb_width = NULL, thumb_height = NULL,
                thumb_bytes = NULL, thumb_error = ?2, updated_at = ?3
             WHERE rel = ?4",
        )?;
        let mut delete_stmt = tx.prepare_cached("DELETE FROM files WHERE rel = ?1")?;

        for file in scanned {
            if cancel.load(Ordering::Relaxed) {
                return Ok(None);
            }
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
                    diff.changed
                        .push(crate::embedding::profile::UpdateManifestEntry {
                            rel: file.rel.clone(),
                            size: file.fingerprint.size,
                            mtime_ns: file.fingerprint.mtime_ns,
                        });
                }
                Some(old) => {
                    let content_changed = old.fingerprint.changed_from(&file.fingerprint);
                    if force || content_changed {
                        // 旧缩略图在事务提交后统一删除：事务内不做文件 IO，
                        // 文件删除失败也不会回滚索引。
                        thumbs_to_remove.push(thumb_path(root, &file.rel));
                        let (width, height) =
                            if content_changed || old.width.is_none() || old.height.is_none() {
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
                        if content_changed {
                            diff.changed
                                .push(crate::embedding::profile::UpdateManifestEntry {
                                    rel: file.rel.clone(),
                                    size: file.fingerprint.size,
                                    mtime_ns: file.fingerprint.mtime_ns,
                                });
                        }
                    } else {
                        diff.unchanged += 1;
                        let mut requeued = false;
                        if old.thumb_state == cache_db::THUMB_STATE_OK {
                            if old.checked_thumb == CheckedThumb::Valid {
                                // 旧库 unknown 状态经轻量校验后升级为 valid，不触发重新生成。
                                if !old.thumb_was_valid {
                                    set_cache_valid_stmt.execute(params![file.rel])?;
                                }
                            } else {
                                // 缩略图缺失或损坏：记录缓存有效性并重新排队自动修复；
                                // 重新生成前前端会降级显示原图。
                                let (cache_state, message) =
                                    if old.checked_thumb == CheckedThumb::Corrupt {
                                        (cache_db::THUMB_CACHE_CORRUPT, "缩略图文件损坏")
                                    } else {
                                        (cache_db::THUMB_CACHE_MISSING, "缩略图文件缺失")
                                    };
                                requeue_stmt.execute(params![
                                    cache_state,
                                    message,
                                    now,
                                    file.rel
                                ])?;
                                diff.updated += 1;
                                requeued = true;
                            }
                        }
                        if !requeued
                            && (old.width.is_none() || old.height.is_none())
                            && file.width.is_some()
                            && file.height.is_some()
                        {
                            dims_stmt.execute(params![file.width, file.height, file.rel])?;
                            // 尺寸是此次增量更新产生的真实变更，计入 updated 以便任务结束时刷新列表。
                            diff.updated += 1;
                        }
                    }
                }
            }
        }

        // 只有完整扫描才能确认剩余索引记录对应的文件已从磁盘删除；
        // 扫描不完整（存在无权限目录/IO 错误等）时保留未访问到的索引与缩略图。
        if scan_complete {
            for (rel, _) in existing {
                if cancel.load(Ordering::Relaxed) {
                    return Ok(None);
                }
                thumbs_to_remove.push(thumb_path(root, &rel));
                delete_stmt.execute(params![rel])?;
                diff.removed += 1;
            }
        }
    }

    if cancel.load(Ordering::SeqCst) {
        return Ok(None);
    }
    tx.commit()?;

    for thumb in thumbs_to_remove {
        let _ = fs::remove_file(thumb);
    }

    Ok(Some(diff))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::db;
    use crate::cache::scan::probe_dimensions;
    use crate::cache::test_util::write_valid_webp_header;
    use crate::cache::thumbnail::query_pending;
    use tempfile::tempdir;

    static NOT_CANCELLED: AtomicBool = AtomicBool::new(false);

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
        let diff = apply_scan(
            &mut conn,
            root,
            existing,
            std::slice::from_ref(&file),
            false,
            true,
            &NOT_CANCELLED,
        )
        .unwrap()
        .unwrap();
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
        let diff2 = apply_scan(
            &mut conn,
            root,
            existing,
            std::slice::from_ref(&file),
            false,
            true,
            &NOT_CANCELLED,
        )
        .unwrap()
        .unwrap();
        assert_eq!(diff2.unchanged, 1);
        assert!(thumb.is_file());

        // 变化：重新排队，旧缩略图在事务完成后被清理
        let mut changed = file.clone();
        changed.fingerprint = FileFingerprint::from_parts(
            file.fingerprint.size + 1,
            file.fingerprint.mtime_ns + 1_000_000,
        );
        let existing = load_existing_rows(&conn).unwrap();
        let diff3 = apply_scan(
            &mut conn,
            root,
            existing,
            &[changed],
            false,
            true,
            &NOT_CANCELLED,
        )
        .unwrap()
        .unwrap();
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
        let diff = apply_scan(
            &mut conn,
            root,
            existing,
            std::slice::from_ref(&file),
            false,
            false,
            &NOT_CANCELLED,
        )
        .unwrap()
        .unwrap();
        assert_eq!((diff.unchanged, diff.removed), (1, 0));
        assert!(gone_thumb.is_file());
        let remain: i64 = conn
            .query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))
            .unwrap();
        assert_eq!(remain, 2);

        // 完整扫描：确认未出现的记录已删除
        let existing = load_existing_rows(&conn).unwrap();
        let diff = apply_scan(
            &mut conn,
            root,
            existing,
            &[file],
            false,
            true,
            &NOT_CANCELLED,
        )
        .unwrap()
        .unwrap();
        assert_eq!(diff.removed, 1);
        assert!(!gone_thumb.exists());
        let remain: i64 = conn
            .query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))
            .unwrap();
        assert_eq!(remain, 1);
    }

    #[test]
    fn cancellation_before_commit_preserves_index_and_thumbnail() {
        use rusqlite::functions::FunctionFlags;
        use std::sync::Arc;

        let dir = tempdir().unwrap();
        let root = dir.path();
        let mut conn = db::open_job_conn(root).unwrap();
        conn.execute(
            "INSERT INTO files (rel, name, ext, size, mtime, thumb_state)
             VALUES ('gone.png', 'gone.png', 'png', 1, 1, 'ok')",
            [],
        )
        .unwrap();
        let thumb = thumb_path(root, "gone.png");
        write_valid_webp_header(&thumb);

        // 在删除索引记录后、事务提交前确定性地模拟点下取消，无需依赖计时。
        let cancel = Arc::new(AtomicBool::new(false));
        let signal = Arc::clone(&cancel);
        conn.create_scalar_function("stop_scan", 0, FunctionFlags::SQLITE_UTF8, move |_| {
            signal.store(true, Ordering::SeqCst);
            Ok(0)
        })
        .unwrap();
        conn.execute_batch(
            "CREATE TEMP TRIGGER stop_on_delete AFTER DELETE ON files
             BEGIN SELECT stop_scan(); END;",
        )
        .unwrap();
        let existing = load_existing_rows(&conn).unwrap();
        let result = apply_scan(&mut conn, root, existing, &[], false, true, &cancel).unwrap();
        assert!(cancel.load(Ordering::SeqCst));
        assert!(db::image_is_indexed_with(&conn, "gone.png"));
        assert!(thumb.is_file());
        assert!(result.is_none());
    }

    #[test]
    fn collect_thumb_inventory_checks_only_unchanged_images_and_validates_headers() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let thumbs = thumbs_dir(root);
        let conn = db::open_job_conn(root).unwrap();
        let mut scanned = Vec::new();
        for rel in ["a/b.png", "A.PNG", "missing.jpg", "changed.jpg", "gone.jpg"] {
            conn.execute(
                "INSERT INTO files (rel, name, ext, size, mtime, thumb_state)
                 VALUES (?1, ?1, 'png', 1, 1, 'ok')",
                [rel],
            )
            .unwrap();
            if rel != "gone.jpg" {
                scanned.push(ScannedFile {
                    rel: rel.to_string(),
                    name: rel.to_string(),
                    ext: "png".to_string(),
                    fingerprint: FileFingerprint::from_legacy_ms(
                        if rel == "changed.jpg" { 2 } else { 1 },
                        1,
                    ),
                    width: None,
                    height: None,
                });
            }
        }
        for rel in [
            "a/b.png.webp",
            "changed.jpg.webp",
            "gone.jpg.webp",
            "orphan.webp",
        ] {
            write_valid_webp_header(&thumbs.join(rel));
        }
        fs::write(thumbs.join("A.PNG.WEBP"), b"corrupt").unwrap();
        fs::write(thumbs.join("missing.jpg.txt"), b"unrelated").unwrap();

        let mut existing = load_existing_rows(&conn).unwrap();
        collect_thumb_inventory(&thumbs, &mut existing, &scanned, &AtomicBool::new(false));
        assert_eq!(existing["a/b.png"].checked_thumb, CheckedThumb::Valid);
        assert_eq!(existing["A.PNG"].checked_thumb, CheckedThumb::Corrupt);
        assert_eq!(existing["missing.jpg"].checked_thumb, CheckedThumb::Missing);
        assert_eq!(existing["changed.jpg"].checked_thumb, CheckedThumb::Skip);
        assert_eq!(existing["gone.jpg"].checked_thumb, CheckedThumb::Skip);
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
            &NOT_CANCELLED,
        )
        .unwrap()
        .unwrap();

        let second = file(1_700_000_000_123_000_002);
        let existing = load_existing_rows(&conn).unwrap();
        let diff = apply_scan(
            &mut conn,
            root,
            existing,
            &[second],
            false,
            true,
            &NOT_CANCELLED,
        )
        .unwrap()
        .unwrap();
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
        let diff = apply_scan(
            &mut conn,
            root,
            existing,
            &[file],
            false,
            true,
            &NOT_CANCELLED,
        )
        .unwrap()
        .unwrap();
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
}
