use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use rusqlite::functions::FunctionFlags;
use rusqlite::{params, params_from_iter, Connection, OpenFlags, OptionalExtension};

use crate::models::{FolderInfo, ImageItem};

pub const CACHE_DIR_NAME: &str = ".imagin_cache";
pub const CACHE_DB_NAME: &str = "cache.db";
pub const THUMBS_DIR_NAME: &str = "thumbs";

/// 缩略图缓存有效性状态（files.thumb_cache_state）：
/// - `unknown`：尚未校验（旧库迁移后的默认值，读取时按可用处理，下次扫描/更新时校验）
/// - `valid`：轻量 WebP 头校验通过，可作为缩略图提供
/// - `missing`：缓存文件不存在（或格式跳过压缩没有缓存）
/// - `corrupt`：缓存文件存在但损坏/截断/尺寸异常，等待重新生成
pub const THUMB_CACHE_UNKNOWN: &str = "unknown";
pub const THUMB_CACHE_VALID: &str = "valid";
pub const THUMB_CACHE_MISSING: &str = "missing";
pub const THUMB_CACHE_CORRUPT: &str = "corrupt";

/// 缩略图生成状态（files.thumb_state）：
/// - `pending`：等待生成（进程中断后遗留的任务在打开数据库时恢复为 pending）
/// - `ok`：生成流程已完成；磁盘缓存是否有效由 thumb_cache_state 单独表达
/// - `failed`：生成失败，记录 thumb_error；增量更新不自动重试，重建缓存时重试
/// - `skipped`：按小图跳过策略不生成缩略图，前端直接显示原图
pub const THUMB_STATE_PENDING: &str = "pending";
pub const THUMB_STATE_OK: &str = "ok";
/// 若未来引入瞬态 processing 状态，打开数据库时会恢复为 pending。
pub const THUMB_STATE_PROCESSING: &str = "processing";

/// 前端/DTO 可用的缩略图条件：生成完成且缓存未被判定缺失/损坏。
pub(super) const THUMB_AVAILABLE_SQL: &str =
    "thumb_state = 'ok' AND thumb_cache_state IN ('valid', 'unknown')";

fn table_has_column(conn: &Connection, column: &str) -> bool {
    conn.prepare("PRAGMA table_info(files)")
        .and_then(|mut stmt| {
            let names = stmt
                .query_map([], |r| r.get::<_, String>(1))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(names.iter().any(|name| name == column))
        })
        .unwrap_or(false)
}

/// 旧缓存库可能尚未添加 thumb_cache_state 列（只读打开时无法迁移），
/// 此时退回仅按 thumb_state 判断，保持升级前行为。
fn thumb_available_sql(conn: &Connection) -> String {
    if table_has_column(conn, "thumb_cache_state") {
        THUMB_AVAILABLE_SQL.to_string()
    } else {
        "thumb_state = 'ok'".to_string()
    }
}

pub(crate) fn image_columns(conn: &Connection) -> String {
    let available = thumb_available_sql(conn);
    // 旧库在迁移前可能缺少 mtime_ns 列，缺失时按 0 返回（版本退化为毫秒精度）。
    let mtime_ns = if table_has_column(conn, "mtime_ns") {
        "mtime_ns"
    } else {
        "0"
    };
    format!(
        "rel, name, ext, size, mtime, width, height,
         ({available}),
         CASE WHEN {available} THEN updated_at ELSE 0 END,
         {mtime_ns}"
    )
}

pub fn cache_dir(root: &Path) -> PathBuf {
    root.join(CACHE_DIR_NAME)
}

pub fn cache_db_path(root: &Path) -> PathBuf {
    cache_dir(root).join(CACHE_DB_NAME)
}

pub fn thumbs_dir(root: &Path) -> PathBuf {
    cache_dir(root).join(THUMBS_DIR_NAME)
}

/// 把相对路径（'/' 分隔）还原为当前平台的 PathBuf。
pub fn rel_to_os_path(rel: &str) -> PathBuf {
    rel.split('/').collect()
}

/// 缩略图路径：`.imagin_cache/thumbs/<rel>.webp`，保留原文件名与扩展名再追加 `.webp`。
pub fn thumb_path(root: &Path, rel: &str) -> PathBuf {
    let mut out = thumbs_dir(root).join(rel_to_os_path(rel));
    let mut name = out
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(".webp");
    out.set_file_name(name);
    out
}

fn configure(conn: &Connection) -> rusqlite::Result<()> {
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.execute_batch("PRAGMA synchronous=NORMAL;")?;
    Ok(())
}

/// 只补齐缓存一侧缺少的目录。source 是图库根路径或正在编码的原图路径。
/// 排队或编码期间图库可能已被移动，不能用 create_dir_all 重建它或它的祖先。
pub(super) fn ensure_cache_dir(source: &Path, dir: &Path) -> std::io::Result<()> {
    let mut missing = Vec::new();
    for path in dir.ancestors() {
        if path.is_dir() {
            break;
        }
        if source.starts_with(path) {
            return Err(std::io::ErrorKind::NotFound.into());
        }
        missing.push(path);
    }
    for path in missing.into_iter().rev() {
        match fs::create_dir(path) {
            // 多个缩略图线程可能同时创建同一目录。
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists && path.is_dir() => {}
            result => result?,
        }
    }
    Ok(())
}

/// 任务线程独占写连接：自动创建缓存目录与数据库结构。
pub fn open_job_conn(root: &Path) -> Result<Connection> {
    ensure_cache_dir(root, &thumbs_dir(root))
        .with_context(|| format!("创建缓存目录失败: {}", cache_dir(root).display()))?;
    let path = cache_db_path(root);
    let conn = Connection::open(&path)
        .with_context(|| format!("打开缓存数据库失败: {}", path.display()))?;
    let _: String = conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
    configure(&conn)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS files (
            rel TEXT PRIMARY KEY NOT NULL,
            name TEXT NOT NULL,
            ext TEXT NOT NULL,
            size INTEGER NOT NULL,
            mtime INTEGER NOT NULL,
            mtime_ns INTEGER NOT NULL DEFAULT 0,
            width INTEGER,
            height INTEGER,
            thumb_state TEXT NOT NULL DEFAULT 'pending',
            thumb_cache_state TEXT NOT NULL DEFAULT 'unknown',
            thumb_width INTEGER,
            thumb_height INTEGER,
            thumb_bytes INTEGER,
            thumb_error TEXT,
            updated_at INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS idx_files_state ON files(thumb_state);",
    )?;
    migrate_files_schema(&conn)?;
    Ok(conn)
}

/// 兼容旧缓存数据库：补充 thumb_cache_state 列，并恢复中断遗留的瞬态状态。
fn migrate_files_schema(conn: &Connection) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare("PRAGMA table_info(files)")?;
    let columns: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if !columns.iter().any(|name| name == "thumb_cache_state") {
        conn.execute_batch(
            "ALTER TABLE files ADD COLUMN thumb_cache_state TEXT NOT NULL DEFAULT 'unknown';",
        )?;
        conn.execute(
            "UPDATE files SET thumb_cache_state = CASE
                WHEN thumb_state = 'ok' THEN 'unknown'
                ELSE 'missing'
             END",
            [],
        )?;
    }
    if !columns.iter().any(|name| name == "mtime_ns") {
        conn.execute_batch("ALTER TABLE files ADD COLUMN mtime_ns INTEGER NOT NULL DEFAULT 0;")?;
        // 旧记录只保存毫秒时间戳，迁移为纳秒；后续扫描能识别亚毫秒变化。
        conn.execute("UPDATE files SET mtime_ns = mtime * 1000000", [])?;
    }
    conn.execute(
        "UPDATE files SET thumb_state = 'pending' WHERE thumb_state = ?1",
        params![THUMB_STATE_PROCESSING],
    )?;
    Ok(())
}

/// 只读打开（查询列表/统计用）。缓存尚未建立时返回 None，不会创建任何文件。
pub fn open_readonly(root: &Path) -> Option<Connection> {
    let path = cache_db_path(root);
    if !path.is_file() {
        return None;
    }
    let conn = Connection::open_with_flags(
        &path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    conn.busy_timeout(Duration::from_secs(2)).ok()?;
    Some(conn)
}

/// 返回 (图片总数, 已有缩略图数)。
pub fn root_stats(root: &Path) -> (u64, u64) {
    let Some(conn) = open_readonly(root) else {
        return (0, 0);
    };
    let available = thumb_available_sql(&conn);
    let result: rusqlite::Result<(i64, i64)> = conn.query_row(
        &format!(
            "SELECT COUNT(*), COALESCE(SUM(CASE WHEN {available} THEN 1 ELSE 0 END), 0) FROM files"
        ),
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    );
    match result {
        Ok((images, thumbs)) => (images.max(0) as u64, thumbs.max(0) as u64),
        Err(_) => (0, 0),
    }
}

/// 一次返回目录（含子目录）下的全部图片，不分页。
pub fn list_images(root: &Path, root_id: i64, folder: &str) -> Result<Vec<ImageItem>> {
    let Some(conn) = open_readonly(root) else {
        return Ok(Vec::new());
    };
    let folder = folder.trim_matches('/');

    // rel 主键使用 BINARY 排序。'/' 的下一个字节是 '0'，因此 [目录/, 目录0)
    // 精确覆盖该目录及其子目录，不把 %、_ 等路径字符解释为通配符。
    let (filter, arg) = if folder.is_empty() {
        ("", None)
    } else {
        ("WHERE rel >= ?1 || '/' AND rel < ?1 || '0'", Some(folder))
    };
    let columns = image_columns(&conn);
    let mut stmt = conn.prepare(&format!(
        "SELECT {columns} FROM files {filter} ORDER BY rel COLLATE NOCASE ASC, rel ASC"
    ))?;
    let items = stmt
        .query_map(params_from_iter(arg), |r| map_image(r, root_id))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(items)
}

pub(crate) fn map_image(r: &rusqlite::Row<'_>, root_id: i64) -> rusqlite::Result<ImageItem> {
    let mtime_ns: i64 = r.get(9)?;
    Ok(ImageItem {
        root_id,
        rel: r.get(0)?,
        name: r.get(1)?,
        ext: r.get(2)?,
        size: r.get::<_, i64>(3)?.max(0) as u64,
        mtime: r.get(4)?,
        mtime_rem_ns: mtime_ns.rem_euclid(1_000_000) as u32,
        width: r.get(5)?,
        height: r.get(6)?,
        has_thumb: r.get::<_, i64>(7)? != 0,
        thumb_version: r.get(8)?,
    })
}

/// 在已打开的只读连接上判断图片是否存在于缓存索引中。
pub fn image_is_indexed_with(conn: &Connection, rel: &str) -> bool {
    conn.query_row("SELECT 1 FROM files WHERE rel = ?1", params![rel], |_| {
        Ok(())
    })
    .optional()
    .ok()
    .flatten()
    .is_some()
}

/// 判断相对路径对应的图片是否存在于该根目录的缓存索引中。
/// 协议处理器用它限制只能访问已索引的图片资源。
pub fn image_is_indexed(root: &Path, rel: &str) -> bool {
    let Some(conn) = open_readonly(root) else {
        return false;
    };
    image_is_indexed_with(&conn, rel)
}

/// 按给定的相对路径顺序取出图片元数据（不存在的条目会被忽略，例如已被删除的文件）。
pub fn list_images_by_rels(root: &Path, root_id: i64, rels: &[String]) -> Result<Vec<ImageItem>> {
    if rels.is_empty() {
        return Ok(Vec::new());
    }
    let Some(mut conn) = open_readonly(root) else {
        return Ok(Vec::new());
    };
    // 同一批收藏或标签共用一个只读快照，避免每条路径单独开始和结束事务。
    let tx = conn.transaction()?;
    let columns = image_columns(&tx);
    let mut stmt = tx.prepare(&format!("SELECT {columns} FROM files WHERE rel = ?1"))?;
    let mut items = Vec::with_capacity(rels.len());
    for rel in rels {
        if let Some(item) = stmt
            .query_row(params![rel], |r| map_image(r, root_id))
            .optional()?
        {
            items.push(item);
        }
    }
    drop(stmt);
    tx.commit()?;
    Ok(items)
}

/// 通配符匹配：`*` 任意长度，`?` 单个字符；用于文件名整体匹配。
fn wildcard_match(mut text: &str, mut pattern: &[char]) -> bool {
    // 在 UTF-8 字符边界保留回溯位置，不为每个候选文件名分配 Vec<char>。
    let mut star = None;
    while let Some(ch) = text.chars().next() {
        if pattern.first().is_some_and(|&p| p == '?' || p == ch) {
            text = &text[ch.len_utf8()..];
            pattern = &pattern[1..];
        } else if pattern.first() == Some(&'*') {
            pattern = &pattern[1..];
            star = Some((text, pattern));
        } else if let Some((rest, after_star)) = star {
            let mut chars = rest.chars();
            if chars.next().is_none() {
                return false;
            }
            text = chars.as_str();
            pattern = after_star;
            star = Some((text, pattern));
        } else {
            return false;
        }
    }
    pattern.iter().all(|&p| p == '*')
}

/// 在取图片列之前只匹配 name。沿用 Rust 的 Unicode 小写转换及通配符语义，
/// 避免 SQLite 内置 lower/LIKE 对非 ASCII 字符和 %、_ 的处理差异。
fn register_name_filter(conn: &Connection, query: &str, wildcard: bool) -> rusqlite::Result<()> {
    let needle = query.to_owned();
    let pattern: Vec<_> = needle.chars().collect();
    let flags = FunctionFlags::SQLITE_UTF8
        | FunctionFlags::SQLITE_DETERMINISTIC
        | FunctionFlags::SQLITE_DIRECTONLY;
    conn.create_scalar_function("imagin_match", 1, flags, move |ctx| {
        let Ok(name) = ctx.get_raw(0).as_str() else {
            return Ok(false);
        };
        let lower = name.to_lowercase();
        Ok(if wildcard {
            wildcard_match(&lower, &pattern)
        } else {
            lower.contains(&needle)
        })
    })
}

/// 跨根目录按文件名搜索（仅匹配文件名，不匹配路径）：
/// - 含 `*` / `?` 时按通配符整体匹配，命中统一权重 60
/// - 否则按子串匹配：完全相等 100 > 前缀 80 > 子串 60
///
/// 结果按权重降序、文件名升序排列。
pub fn search_images(roots: &[(i64, PathBuf)], query: &str) -> Result<Vec<ImageItem>> {
    search_with(roots, query, |_, _, _| {})
}

/// 使每个根目录的文字和文件名共享同一只读快照。
pub(crate) fn search_with(
    roots: &[(i64, PathBuf)],
    query: &str,
    mut search_text: impl FnMut(&Connection, i64, &str),
) -> Result<Vec<ImageItem>> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let q_lower = q.to_lowercase();
    let is_wildcard = q_lower.contains('*') || q_lower.contains('?');

    let mut matched = Vec::new();
    for (root_id, root_path) in roots {
        let Some(conn) = open_readonly(root_path) else {
            continue;
        };
        let columns = image_columns(&conn);
        register_name_filter(&conn, &q_lower, is_wildcard)?;
        let snapshot = conn.unchecked_transaction()?;
        if !is_wildcard {
            search_text(&snapshot, *root_id, &columns);
        }
        let sql = format!("SELECT {columns} FROM files WHERE imagin_match(name)");
        let Ok(mut stmt) = conn.prepare(&sql) else {
            continue;
        };
        let Ok(rows) = stmt.query_map([], |r| map_image(r, *root_id)) else {
            continue;
        };
        for item in rows.flatten() {
            let name_lower = item.name.to_lowercase();
            let score = if is_wildcard {
                60
            } else if name_lower == q_lower {
                100
            } else if name_lower.starts_with(&q_lower) {
                80
            } else {
                60
            };
            matched.push((score, name_lower, item));
        }
    }

    matched.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    // 只有同分且同名的条目才需要比较完整路径和根目录 id。
    for group in matched.chunk_by_mut(|a, b| a.0 == b.0 && a.1 == b.1) {
        if group.len() > 1 {
            group.sort_by_cached_key(|(_, _, item)| (item.rel.to_lowercase(), item.root_id));
        }
    }
    Ok(matched.into_iter().map(|(_, _, item)| item).collect())
}

/// 列出根目录下的所有文件夹（含多级子目录）及各自（递归）图片数量。
pub fn list_folders(root: &Path) -> Result<Vec<FolderInfo>> {
    let Some(conn) = open_readonly(root) else {
        return Ok(Vec::new());
    };
    let mut stmt = conn.prepare("SELECT rel FROM files")?;
    let mut rows = stmt.query([])?;
    let mut counts: HashMap<String, u64> = HashMap::new();
    // 借用当前行，只在首次遇到目录时复制路径，不保留整库的文件名。
    while let Some(row) = rows.next()? {
        let rel = row.get_ref(0)?.as_str()?;
        for (idx, _) in rel.match_indices('/') {
            let folder = &rel[..idx];
            if let Some(count) = counts.get_mut(folder) {
                *count += 1;
            } else if !folder.is_empty() {
                counts.insert(folder.to_owned(), 1);
            }
        }
    }

    let mut folders: Vec<FolderInfo> = counts
        .into_iter()
        .map(|(rel, count)| {
            let name = rel.rsplit('/').next().unwrap_or(&rel).to_string();
            FolderInfo { rel, name, count }
        })
        .collect();
    // 先按原路径打破同名排序的平局，再稳定排序，每个目录仅转小写一次。
    folders.sort_unstable_by(|a, b| a.rel.cmp(&b.rel));
    folders.sort_by_cached_key(|f| f.rel.to_lowercase());
    Ok(folders)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn cache_job_must_not_recreate_a_moved_library() {
        let dir = tempdir().unwrap();
        let root = dir.path().join("album");
        let moved = dir.path().join("moved");
        fs::create_dir(&root).unwrap();
        drop(open_job_conn(&root).unwrap());
        fs::rename(&root, &moved).unwrap();

        assert!(open_job_conn(&root).is_err());
        assert!(!root.exists());
        assert!(cache_db_path(&moved).is_file());

        fs::rename(&moved, &root).unwrap();
        assert!(open_job_conn(&root).is_ok());
    }

    fn insert_paths(root: &Path, paths: &[&str]) {
        let conn = open_job_conn(root).unwrap();
        for rel in paths {
            let name = rel.rsplit('/').next().unwrap();
            conn.execute(
                "INSERT INTO files (rel, name, ext, size, mtime) VALUES (?1, ?2, 'png', 1, 1)",
                params![rel, name],
            )
            .unwrap();
        }
    }

    #[test]
    fn search_keeps_unicode_case_wildcards_and_literal_punctuation() {
        let dir = tempdir().unwrap();
        insert_paths(
            dir.path(),
            &[
                "cat/other.png",
                "a/Kite.png",
                "b/CAFÉ.png",
                "c/📷_100%.png",
                "d/图_100%.png",
                "e/图X1000.png",
                "f/İzmir.png",
            ],
        );
        let roots = [(42, dir.path().to_owned())];
        let names = |q| {
            search_images(&roots, q)
                .unwrap()
                .into_iter()
                .map(|item| item.name)
                .collect::<Vec<_>>()
        };
        assert!(names("cat").is_empty());
        assert_eq!(names(" kite "), ["Kite.png"]);
        assert_eq!(names("café"), ["CAFÉ.png"]);
        assert_eq!(names("i"), ["İzmir.png", "Kite.png"]);
        assert_eq!(names("?_100%.png"), ["图_100%.png", "📷_100%.png"]);
        assert_eq!(names("**图?1*%.PNG"), ["图_100%.png"]);
        assert!(names("*.jpg").is_empty());
    }

    #[test]
    fn duplicate_names_keep_path_then_root_order() {
        let a = tempdir().unwrap();
        let b = tempdir().unwrap();
        insert_paths(a.path(), &["z/Pic.png", "a/pic.png"]);
        insert_paths(b.path(), &["A/PIC.png", "b/pic.png"]);
        let roots = [(8, a.path().to_owned()), (2, b.path().to_owned())];
        for query in ["PiC", "p?c.*"] {
            let items = search_images(&roots, query).unwrap();
            let order: Vec<_> = items.iter().map(|i| (i.root_id, i.rel.as_str())).collect();
            assert_eq!(
                order,
                [
                    (2, "A/PIC.png"),
                    (8, "a/pic.png"),
                    (2, "b/pic.png"),
                    (8, "z/Pic.png"),
                ]
            );
        }
    }

    #[test]
    fn recursive_folder_counts_keep_case_and_directory_boundaries() {
        let dir = tempdir().unwrap();
        insert_paths(
            dir.path(),
            &[
                "top.png",
                "a/0.png",
                "a/子/深/1.png",
                "a/子/2.png",
                "a/末.png",
                "a-/3.png",
                "A/4.png",
                "a0/5.png",
            ],
        );
        let folders = list_folders(dir.path()).unwrap();
        let result: Vec<_> = folders.iter().map(|f| (f.rel.as_str(), f.count)).collect();
        assert_eq!(
            result,
            [
                ("A", 1),
                ("a", 4),
                ("a-", 1),
                ("a/子", 2),
                ("a/子/深", 1),
                ("a0", 1),
            ]
        );
        assert_eq!(folders[4].name, "深");
    }

    #[test]
    fn selected_paths_preserve_input_order_and_skip_missing_entries() {
        let dir = tempdir().unwrap();
        insert_paths(dir.path(), &["a.png", "b.png"]);
        let rels = ["b.png", "missing.png", "a.png", "b.png"].map(String::from);
        let items = list_images_by_rels(dir.path(), 7, &rels).unwrap();
        let names: Vec<_> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["b.png", "a.png", "b.png"]);
        assert!(items.iter().all(|i| i.root_id == 7));
    }

    #[test]
    fn filters_images_by_folder_and_lists_folders() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        {
            let conn = open_job_conn(root).unwrap();
            for (rel, name) in [
                ("a/1.png", "1.png"),
                ("a/sub/2.png", "2.png"),
                ("b/3.jpg", "3.jpg"),
                ("top.gif", "top.gif"),
            ] {
                conn.execute(
                    "INSERT INTO files (rel, name, ext, size, mtime, width, height, thumb_state, updated_at)
                     VALUES (?1, ?2, ?3, 100, 1, 10, 10, 'ok', 5)",
                    params![rel, name, name.rsplit('.').next().unwrap()],
                )
                .unwrap();
            }
        }

        let all = list_images(root, 7, "").unwrap();
        assert_eq!(all.len(), 4);
        assert!(all.iter().all(|i| i.root_id == 7));
        assert!(image_is_indexed(root, "a/1.png"));
        assert!(!image_is_indexed(root, "a/missing.png"));
        assert!(!image_is_indexed(root, "../outside.png"));

        let folder_a = list_images(root, 7, "a").unwrap();
        assert_eq!(folder_a.len(), 2);
        assert!(folder_a.iter().all(|i| i.rel.starts_with("a/")));

        let folder_sub = list_images(root, 7, "a/sub").unwrap();
        assert_eq!(folder_sub.len(), 1);
        assert_eq!(folder_sub[0].rel, "a/sub/2.png");

        let folders = list_folders(root).unwrap();
        let map: HashMap<String, u64> = folders.into_iter().map(|f| (f.rel, f.count)).collect();
        assert_eq!(map.get("a"), Some(&2));
        assert_eq!(map.get("a/sub"), Some(&1));
        assert_eq!(map.get("b"), Some(&1));
        assert!(!map.contains_key(""));
    }

    #[test]
    fn folder_prefix_is_literal_case_sensitive_and_keeps_display_order() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        let conn = open_job_conn(root).unwrap();
        for rel in [
            "图_A%/z.jpg",
            "图_A%/a.jpg",
            "图_A%/A.jpg",
            "图_A%/子目录/1.jpg",
            "图_A%0/other.jpg",
            "图_A%-/other.jpg",
            "图_a%/other.jpg",
            "图xABC/other.jpg",
        ] {
            conn.execute(
                "INSERT INTO files (rel, name, ext, size, mtime) VALUES (?1, ?1, 'jpg', 1, 1)",
                params![rel],
            )
            .unwrap();
        }
        let items = list_images(root, 7, "/图_A%/").unwrap();
        let paths: Vec<_> = items.iter().map(|i| i.rel.as_str()).collect();
        assert_eq!(
            paths,
            [
                "图_A%/A.jpg",
                "图_A%/a.jpg",
                "图_A%/z.jpg",
                "图_A%/子目录/1.jpg",
            ]
        );
        assert_eq!(list_images(root, 7, "/").unwrap().len(), 8);
        assert!(list_images(root, 7, "图").unwrap().is_empty());
    }

    #[test]
    fn exposes_sub_millisecond_mtime_remainder_for_orig_cache_version() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        {
            let conn = open_job_conn(root).unwrap();
            conn.execute(
                "INSERT INTO files (rel, name, ext, size, mtime, mtime_ns, thumb_state, updated_at)
                 VALUES ('a.png', 'a.png', 'png', 42, 1000, 1000000456789, 'ok', 5)",
                [],
            )
            .unwrap();
        }

        let items = list_images(root, 1, "").unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].mtime, 1000);
        assert_eq!(items[0].mtime_rem_ns, 456_789);
        assert_eq!(items[0].size, 42);
    }

    #[test]
    fn migrates_legacy_schema_and_tracks_thumb_cache_validity_separately() {
        let dir = tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(cache_dir(root)).unwrap();
        {
            let conn = Connection::open(cache_db_path(root)).unwrap();
            conn.execute_batch(
                "CREATE TABLE files (
                    rel TEXT PRIMARY KEY NOT NULL,
                    name TEXT NOT NULL,
                    ext TEXT NOT NULL,
                    size INTEGER NOT NULL,
                    mtime INTEGER NOT NULL,
                    width INTEGER,
                    height INTEGER,
                    thumb_state TEXT NOT NULL DEFAULT 'pending',
                    thumb_width INTEGER,
                    thumb_height INTEGER,
                    thumb_bytes INTEGER,
                    thumb_error TEXT,
                    updated_at INTEGER NOT NULL DEFAULT 0
                );
                INSERT INTO files (rel, name, ext, size, mtime, width, height, thumb_state, updated_at)
                VALUES ('legacy.png', 'legacy.png', 'png', 1, 1, 10, 10, 'ok', 5);
                INSERT INTO files (rel, name, ext, size, mtime, width, height, thumb_state, updated_at)
                VALUES ('proc.png', 'proc.png', 'png', 1, 1, 10, 10, 'processing', 0);",
            )
            .unwrap();
        }

        // 旧库在尚未迁移前通过只读连接查询也不能报错，并按旧规则显示可用缩略图
        let legacy_items = list_images(root, 1, "").unwrap();
        assert_eq!(legacy_items.len(), 2);
        let legacy_item = legacy_items.iter().find(|i| i.rel == "legacy.png").unwrap();
        assert!(legacy_item.has_thumb);
        assert_eq!(legacy_item.mtime_rem_ns, 0);
        assert_eq!(root_stats(root), (2, 1));

        let conn = open_job_conn(root).unwrap();
        let legacy: (String, String) = conn
            .query_row(
                "SELECT thumb_state, thumb_cache_state FROM files WHERE rel = 'legacy.png'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(legacy, ("ok".to_string(), "unknown".to_string()));
        let legacy_ns: i64 = conn
            .query_row(
                "SELECT mtime_ns FROM files WHERE rel = 'legacy.png'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(legacy_ns, 1_000_000);
        let recovered: String = conn
            .query_row(
                "SELECT thumb_state FROM files WHERE rel = 'proc.png'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(recovered, "pending");

        for (rel, gen, cache) in [
            ("bad.png", "ok", "corrupt"),
            ("missing.png", "ok", "missing"),
            ("good.png", "ok", "valid"),
            ("skip.png", "skipped", "missing"),
        ] {
            conn.execute(
                "INSERT INTO files (rel, name, ext, size, mtime, width, height,
                    thumb_state, thumb_cache_state, updated_at)
                 VALUES (?1, ?1, 'png', 1, 1, 10, 10, ?2, ?3, 7)",
                params![rel, gen, cache],
            )
            .unwrap();
        }

        let items = list_images(root, 1, "").unwrap();
        let has_thumb = |rel: &str| items.iter().find(|i| i.rel == rel).unwrap().has_thumb;
        assert!(has_thumb("legacy.png")); // 旧库 unknown 按可用处理，等待校验
        assert!(!has_thumb("proc.png"));
        assert!(!has_thumb("bad.png"));
        assert!(!has_thumb("missing.png"));
        assert!(has_thumb("good.png"));
        assert!(!has_thumb("skip.png"));
        assert_eq!(root_stats(root), (6, 2));
    }

    #[test]
    fn searches_across_roots_with_ranking_and_wildcards() {
        let dir_a = tempdir().unwrap();
        let dir_b = tempdir().unwrap();
        for (root, entries) in [
            (
                dir_a.path(),
                vec![
                    ("x/cat.png", "cat.png"),
                    ("x/cat-2.png", "cat-2.png"),
                    ("x/my-cat.jpg", "my-cat.jpg"),
                    ("x/dog.png", "dog.png"),
                ],
            ),
            (
                dir_b.path(),
                vec![("y/catalog.jpg", "catalog.jpg"), ("y/CAT.webp", "CAT.webp")],
            ),
        ] {
            let conn = open_job_conn(root).unwrap();
            for (rel, name) in entries {
                conn.execute(
                    "INSERT INTO files (rel, name, ext, size, mtime, width, height, thumb_state, updated_at)
                     VALUES (?1, ?2, ?3, 100, 1, 10, 10, 'ok', 5)",
                    params![rel, name, name.rsplit('.').next().unwrap()],
                )
                .unwrap();
            }
        }
        let roots = vec![
            (1, dir_a.path().to_path_buf()),
            (2, dir_b.path().to_path_buf()),
        ];

        let res = search_images(&roots, "cat").unwrap();
        let names: Vec<&str> = res.iter().map(|i| i.name.as_str()).collect();
        // 前缀（80）排在子串（60）之前；同权重按文件名小写升序
        assert_eq!(
            names,
            vec![
                "cat-2.png",
                "cat.png",
                "CAT.webp",
                "catalog.jpg",
                "my-cat.jpg"
            ]
        );
        assert_eq!(res[2].root_id, 2);
        assert_eq!(res[4].root_id, 1);

        // 完全匹配（大小写不敏感）权重 100，排最前
        let exact = search_images(&roots, "CAT.webp").unwrap();
        let exact_names: Vec<&str> = exact.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(exact_names, vec!["CAT.webp"]);
        let exact2 = search_images(&roots, "cat.png").unwrap();
        assert_eq!(exact2.len(), 1);
        assert_eq!(exact2[0].name, "cat.png");

        let wild = search_images(&roots, "cat*").unwrap();
        let wild_names: Vec<&str> = wild.iter().map(|i| i.name.as_str()).collect();
        assert!(wild_names.contains(&"cat.png"));
        assert!(wild_names.contains(&"catalog.jpg"));
        assert!(wild_names.contains(&"CAT.webp"));
        // 通配符整体匹配，不命中 my-cat.jpg
        assert!(!wild_names.contains(&"my-cat.jpg"));

        let wild_q = search_images(&roots, "c?t.png").unwrap();
        assert_eq!(wild_q.len(), 1);
        assert_eq!(wild_q[0].name, "cat.png");

        assert!(search_images(&roots, "   ").unwrap().is_empty());
    }
}
