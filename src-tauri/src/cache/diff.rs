use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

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
}

pub(super) struct ExistingRow {
    pub(super) fingerprint: FileFingerprint,
    pub(super) width: Option<u32>,
    pub(super) height: Option<u32>,
    pub(super) thumb_state: String,
    pub(super) thumb_cache_state: String,
}

#[derive(Default)]
pub(super) struct ThumbInventory {
    /// 磁盘上存在 .webp 文件的源图 rel
    pub(super) present: HashSet<String>,
    /// 通过轻量 WebP 头校验的源图 rel
    pub(super) valid: HashSet<String>,
}

/// 遍历 thumbs 目录，对 `needed` 中的源图路径检查缩略图是否存在及 WebP 头是否有效。
/// 只读取文件头，不做完整像素解码；不收集 PathBuf、不排序，供增量更新的热路径使用。
pub(super) fn collect_thumb_inventory(dir: &Path, needed: &HashSet<String>) -> ThumbInventory {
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

/// 收集缓存目录下的文件（`needed` 中的源图对应缩略图是否存在及 WebP 头是否有效）。
pub(super) fn load_existing_rows(
    conn: &Connection,
) -> rusqlite::Result<HashMap<String, ExistingRow>> {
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
pub(super) fn apply_scan(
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
                                let (cache_state, message) =
                                    if inventory.present.contains(file.rel.as_str()) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::db;
    use crate::cache::scan::probe_dimensions;
    use crate::cache::test_util::write_valid_webp_header;
    use crate::cache::thumbnail::query_pending;
    use tempfile::tempdir;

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
        )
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
        )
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
        let diff = apply_scan(
            &mut conn,
            root,
            existing,
            std::slice::from_ref(&file),
            false,
            false,
        )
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
}
