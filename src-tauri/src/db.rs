use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::models::{
    CacheSettings, TagInfo, ThumbFilter, CACHE_DECODE_MEMORY_BUDGET_MB_KEY, CACHE_THUMB_FILTER_KEY,
    CACHE_THUMB_QUALITY_KEY, CACHE_THUMB_SKIP_MAX_BYTES_KEY, CACHE_THUMB_WIDTH_KEY,
    LEGACY_CACHE_SETTINGS_KEY, MAX_DECODE_MEMORY_BUDGET_MB, MAX_THUMB_SKIP_MAX_BYTES,
    MIN_DECODE_MEMORY_BUDGET_MB, SCAN_EXCLUDE_HIDDEN_KEY,
};

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub struct RootRow {
    pub id: i64,
    pub path: String,
    pub name: String,
    pub added_at: i64,
}

/// 应用级数据库：保存已添加的文件夹和用户设置。
pub struct AppDb {
    conn: Mutex<Connection>,
}

const TAG_SELECT: &str = "SELECT t.id, t.name, t.created_at,
        (SELECT COUNT(*) FROM image_tags it WHERE it.tag_id = t.id)
     FROM tags t";

impl AppDb {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)
            .with_context(|| format!("打开应用数据库失败: {}", path.display()))?;
        // WAL 返回一行结果，必须用 query_row 读取。
        let _: String = conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
        conn.execute_batch("PRAGMA synchronous=NORMAL; PRAGMA busy_timeout=5000;")?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS roots (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                path TEXT NOT NULL UNIQUE,
                name TEXT NOT NULL,
                added_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY NOT NULL,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS favorites (
                root_id INTEGER NOT NULL,
                rel TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                PRIMARY KEY (root_id, rel)
            );
            CREATE TABLE IF NOT EXISTS tags (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                root_id INTEGER NOT NULL,
                name TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                UNIQUE (root_id, name)
            );
            CREATE TABLE IF NOT EXISTS image_tags (
                tag_id INTEGER NOT NULL,
                rel TEXT NOT NULL,
                PRIMARY KEY (tag_id, rel)
            );",
        )?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.migrate_legacy_settings()?;
        Ok(db)
    }

    /// 旧版 `cache_settings` JSON 迁移为独立设置键：已存在的独立键优先，不覆盖。
    fn migrate_legacy_settings(&self) -> Result<()> {
        let Some(text) = self.get_setting(LEGACY_CACHE_SETTINGS_KEY)? else {
            return Ok(());
        };
        let legacy = serde_json::from_str::<CacheSettings>(&text).unwrap_or_default();
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt =
                tx.prepare("INSERT OR IGNORE INTO settings (key, value) VALUES (?1, ?2)")?;
            stmt.execute(params![
                CACHE_THUMB_WIDTH_KEY,
                legacy.thumb_width.to_string()
            ])?;
            stmt.execute(params![
                CACHE_THUMB_QUALITY_KEY,
                legacy.thumb_quality.to_string()
            ])?;
        }
        tx.execute(
            "DELETE FROM settings WHERE key = ?1",
            params![LEGACY_CACHE_SETTINGS_KEY],
        )?;
        tx.commit()?;
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn list_root_rows(&self) -> Result<Vec<RootRow>> {
        let conn = self.lock();
        let mut stmt = conn
            .prepare("SELECT id, path, name, added_at FROM roots ORDER BY added_at ASC, id ASC")?;
        let rows = stmt
            .query_map([], |r| {
                Ok(RootRow {
                    id: r.get(0)?,
                    path: r.get(1)?,
                    name: r.get(2)?,
                    added_at: r.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn get_root_row(&self, id: i64) -> Result<Option<RootRow>> {
        let conn = self.lock();
        let row = conn
            .query_row(
                "SELECT id, path, name, added_at FROM roots WHERE id = ?1",
                params![id],
                |r| {
                    Ok(RootRow {
                        id: r.get(0)?,
                        path: r.get(1)?,
                        name: r.get(2)?,
                        added_at: r.get(3)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn insert_root(&self, path: &str, name: &str, added_at: i64) -> Result<i64> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO roots (path, name, added_at) VALUES (?1, ?2, ?3)",
            params![path, name, added_at],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn delete_root(&self, id: i64) -> Result<bool> {
        let conn = self.lock();
        conn.execute(
            "DELETE FROM image_tags WHERE tag_id IN (SELECT id FROM tags WHERE root_id = ?1)",
            params![id],
        )?;
        conn.execute("DELETE FROM tags WHERE root_id = ?1", params![id])?;
        conn.execute("DELETE FROM favorites WHERE root_id = ?1", params![id])?;
        let affected = conn.execute("DELETE FROM roots WHERE id = ?1", params![id])?;
        Ok(affected > 0)
    }

    // ---------- 收藏 ----------

    pub fn set_favorite(&self, root_id: i64, rel: &str, favorite: bool) -> Result<()> {
        let conn = self.lock();
        if favorite {
            conn.execute(
                "INSERT OR IGNORE INTO favorites (root_id, rel, created_at) VALUES (?1, ?2, ?3)",
                params![root_id, rel, now_ms()],
            )?;
        } else {
            conn.execute(
                "DELETE FROM favorites WHERE root_id = ?1 AND rel = ?2",
                params![root_id, rel],
            )?;
        }
        Ok(())
    }

    pub fn list_favorite_rels(&self, root_id: i64) -> Result<Vec<String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT rel FROM favorites WHERE root_id = ?1 ORDER BY created_at DESC, rel ASC",
        )?;
        let rows = stmt
            .query_map(params![root_id], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn clear_favorites(&self, root_id: i64) -> Result<u64> {
        let conn = self.lock();
        let deleted = conn.execute("DELETE FROM favorites WHERE root_id = ?1", params![root_id])?;
        Ok(deleted as u64)
    }

    // ---------- 标签 ----------

    fn map_tag(row: &Row<'_>) -> rusqlite::Result<TagInfo> {
        Ok(TagInfo {
            id: row.get(0)?,
            name: row.get(1)?,
            created_at: row.get(2)?,
            count: row.get::<_, i64>(3)?.max(0) as u64,
        })
    }

    pub fn list_tags(&self, root_id: i64) -> Result<Vec<TagInfo>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "{TAG_SELECT} WHERE t.root_id = ?1 ORDER BY t.name COLLATE NOCASE ASC, t.id ASC"
        ))?;
        let rows = stmt
            .query_map(params![root_id], Self::map_tag)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn create_tag(&self, root_id: i64, name: &str) -> Result<TagInfo> {
        let conn = self.lock();
        conn.execute(
            "INSERT OR IGNORE INTO tags (root_id, name, created_at) VALUES (?1, ?2, ?3)",
            params![root_id, name, now_ms()],
        )?;
        let tag = conn.query_row(
            &format!("{TAG_SELECT} WHERE t.root_id = ?1 AND t.name = ?2"),
            params![root_id, name],
            Self::map_tag,
        )?;
        Ok(tag)
    }

    fn tag_info_by_id(conn: &Connection, tag_id: i64) -> Result<TagInfo> {
        let tag = conn.query_row(
            &format!("{TAG_SELECT} WHERE t.id = ?1"),
            params![tag_id],
            Self::map_tag,
        )?;
        Ok(tag)
    }

    pub fn rename_tag(&self, tag_id: i64, name: &str) -> Result<TagInfo> {
        let conn = self.lock();
        let root_id: Option<i64> = conn
            .query_row(
                "SELECT root_id FROM tags WHERE id = ?1",
                params![tag_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(root_id) = root_id else {
            bail!("标签不存在");
        };
        let duplicate: Option<i64> = conn
            .query_row(
                "SELECT id FROM tags WHERE root_id = ?1 AND name = ?2 AND id != ?3",
                params![root_id, name, tag_id],
                |r| r.get(0),
            )
            .optional()?;
        if duplicate.is_some() {
            bail!("已存在同名标签");
        }
        conn.execute(
            "UPDATE tags SET name = ?1 WHERE id = ?2",
            params![name, tag_id],
        )?;
        Self::tag_info_by_id(&conn, tag_id)
    }

    pub fn delete_tag(&self, tag_id: i64) -> Result<()> {
        let conn = self.lock();
        conn.execute("DELETE FROM image_tags WHERE tag_id = ?1", params![tag_id])?;
        let affected = conn.execute("DELETE FROM tags WHERE id = ?1", params![tag_id])?;
        if affected == 0 {
            bail!("标签不存在");
        }
        Ok(())
    }

    pub fn tag_belongs_to_root(&self, tag_id: i64, root_id: i64) -> Result<bool> {
        let conn = self.lock();
        let found: Option<i64> = conn
            .query_row(
                "SELECT id FROM tags WHERE id = ?1 AND root_id = ?2",
                params![tag_id, root_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    pub fn list_tag_rels(&self, tag_id: i64) -> Result<Vec<String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT rel FROM image_tags WHERE tag_id = ?1 ORDER BY rel COLLATE NOCASE ASC, rel ASC",
        )?;
        let rows = stmt
            .query_map(params![tag_id], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn get_image_tag_names(&self, root_id: i64, rel: &str) -> Result<Vec<String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT t.name FROM tags t
             JOIN image_tags it ON it.tag_id = t.id
             WHERE t.root_id = ?1 AND it.rel = ?2
             ORDER BY t.name COLLATE NOCASE ASC, t.id ASC",
        )?;
        let rows = stmt
            .query_map(params![root_id, rel], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn set_image_tag_names(&self, root_id: i64, rel: &str, names: &[String]) -> Result<()> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let root_exists: Option<i64> = tx
            .query_row(
                "SELECT id FROM roots WHERE id = ?1",
                params![root_id],
                |r| r.get(0),
            )
            .optional()?;
        if root_exists.is_none() {
            bail!("文件夹不存在或已被移除");
        }

        let now = now_ms();
        let mut tag_ids: Vec<i64> = Vec::with_capacity(names.len());
        for name in names {
            tx.execute(
                "INSERT OR IGNORE INTO tags (root_id, name, created_at) VALUES (?1, ?2, ?3)",
                params![root_id, name, now],
            )?;
            let id: i64 = tx.query_row(
                "SELECT id FROM tags WHERE root_id = ?1 AND name = ?2",
                params![root_id, name],
                |r| r.get(0),
            )?;
            tag_ids.push(id);
        }
        tx.execute(
            "DELETE FROM image_tags WHERE rel = ?1 AND tag_id IN (SELECT id FROM tags WHERE root_id = ?2)",
            params![rel, root_id],
        )?;
        for id in tag_ids {
            tx.execute(
                "INSERT OR IGNORE INTO image_tags (tag_id, rel) VALUES (?1, ?2)",
                params![id, rel],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        let conn = self.lock();
        let value = conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        Ok(value)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn list_settings(&self) -> Result<HashMap<String, String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT key, value FROM settings")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut map = HashMap::new();
        for row in rows {
            let (key, value) = row?;
            map.insert(key, value);
        }
        Ok(map)
    }

    pub fn set_settings(&self, entries: &HashMap<String, String>) -> Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            )?;
            for (key, value) in entries {
                stmt.execute(params![key, value])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_cache_settings(&self) -> Result<CacheSettings> {
        let defaults = CacheSettings::default();
        let thumb_width = self
            .get_setting(CACHE_THUMB_WIDTH_KEY)?
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|v| (64..=4096).contains(v))
            .unwrap_or(defaults.thumb_width);
        let thumb_quality = self
            .get_setting(CACHE_THUMB_QUALITY_KEY)?
            .and_then(|v| v.parse::<u8>().ok())
            .filter(|v| (1..=100).contains(v))
            .unwrap_or(defaults.thumb_quality);
        let decode_memory_budget_mb = self
            .get_setting(CACHE_DECODE_MEMORY_BUDGET_MB_KEY)?
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|v| (MIN_DECODE_MEMORY_BUDGET_MB..=MAX_DECODE_MEMORY_BUDGET_MB).contains(v))
            .unwrap_or(defaults.decode_memory_budget_mb);
        let thumb_filter = self
            .get_setting(CACHE_THUMB_FILTER_KEY)?
            .and_then(|v| ThumbFilter::from_db(&v))
            .unwrap_or_default();
        let thumb_skip_max_bytes = self
            .get_setting(CACHE_THUMB_SKIP_MAX_BYTES_KEY)?
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|v| *v <= MAX_THUMB_SKIP_MAX_BYTES)
            .unwrap_or(defaults.thumb_skip_max_bytes);
        let scan_exclude_hidden = match self.get_setting(SCAN_EXCLUDE_HIDDEN_KEY)?.as_deref() {
            Some("true") => true,
            Some("false") => false,
            _ => defaults.scan_exclude_hidden,
        };
        Ok(CacheSettings {
            thumb_width,
            thumb_quality,
            decode_memory_budget_mb,
            thumb_filter,
            thumb_skip_max_bytes,
            scan_exclude_hidden,
        })
    }

    pub fn set_cache_settings(&self, settings: &CacheSettings) -> Result<()> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            )?;
            stmt.execute(params![
                CACHE_THUMB_WIDTH_KEY,
                settings.thumb_width.to_string()
            ])?;
            stmt.execute(params![
                CACHE_THUMB_QUALITY_KEY,
                settings.thumb_quality.to_string()
            ])?;
            stmt.execute(params![
                CACHE_DECODE_MEMORY_BUDGET_MB_KEY,
                settings.decode_memory_budget_mb.to_string()
            ])?;
            stmt.execute(params![
                CACHE_THUMB_FILTER_KEY,
                settings.thumb_filter.as_str()
            ])?;
            stmt.execute(params![
                CACHE_THUMB_SKIP_MAX_BYTES_KEY,
                settings.thumb_skip_max_bytes.to_string()
            ])?;
            stmt.execute(params![
                SCAN_EXCLUDE_HIDDEN_KEY,
                settings.scan_exclude_hidden.to_string()
            ])?;
        }
        tx.execute(
            "DELETE FROM settings WHERE key = ?1",
            params![LEGACY_CACHE_SETTINGS_KEY],
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_db() -> (tempfile::TempDir, AppDb) {
        let dir = tempfile::tempdir().unwrap();
        let db = AppDb::open(&dir.path().join("app.db")).unwrap();
        (dir, db)
    }

    #[test]
    fn favorites_set_list_clear_and_cleanup() {
        let (_dir, db) = open_db();
        let root_id = db.insert_root("/tmp/a", "a", 1).unwrap();
        db.set_favorite(root_id, "a/1.png", true).unwrap();
        db.set_favorite(root_id, "a/2.png", true).unwrap();
        db.set_favorite(root_id, "a/1.png", true).unwrap();
        let rels = db.list_favorite_rels(root_id).unwrap();
        assert_eq!(rels.len(), 2);
        assert!(rels.contains(&"a/1.png".to_string()));

        db.set_favorite(root_id, "a/1.png", false).unwrap();
        assert_eq!(db.list_favorite_rels(root_id).unwrap(), vec!["a/2.png"]);

        assert_eq!(db.clear_favorites(root_id).unwrap(), 1);
        assert!(db.list_favorite_rels(root_id).unwrap().is_empty());

        db.set_favorite(root_id, "a/3.png", true).unwrap();
        assert!(db.delete_root(root_id).unwrap());
        assert!(db.list_favorite_rels(root_id).unwrap().is_empty());
    }

    #[test]
    fn tags_create_assign_rename_delete_and_cleanup() {
        let (_dir, db) = open_db();
        let root_id = db.insert_root("/tmp/a", "a", 1).unwrap();
        let other_root = db.insert_root("/tmp/b", "b", 2).unwrap();

        let scenic = db.create_tag(root_id, "风景").unwrap();
        let again = db.create_tag(root_id, "风景").unwrap();
        assert_eq!(scenic.id, again.id);
        let _other = db.create_tag(other_root, "风景").unwrap();

        db.set_image_tag_names(
            root_id,
            "a/1.png",
            &["风景".to_string(), "夜景".to_string()],
        )
        .unwrap();
        db.set_image_tag_names(root_id, "a/2.png", &["风景".to_string()])
            .unwrap();

        let tags = db.list_tags(root_id).unwrap();
        assert_eq!(tags.len(), 2);
        let scenic_info = tags.iter().find(|t| t.name == "风景").unwrap();
        assert_eq!(scenic_info.count, 2);
        let night = tags.iter().find(|t| t.name == "夜景").unwrap();
        assert_eq!(night.count, 1);

        assert_eq!(
            db.get_image_tag_names(root_id, "a/1.png").unwrap(),
            vec!["夜景".to_string(), "风景".to_string()]
        );
        assert_eq!(db.list_tag_rels(night.id).unwrap(), vec!["a/1.png"]);
        assert!(db.tag_belongs_to_root(night.id, root_id).unwrap());
        assert!(!db.tag_belongs_to_root(night.id, other_root).unwrap());

        // 重命名 & 重名拒绝
        let renamed = db.rename_tag(scenic.id, "旅行").unwrap();
        assert_eq!(renamed.name, "旅行");
        assert_eq!(renamed.count, 2);
        assert!(db.rename_tag(night.id, "旅行").is_err());

        // 覆盖图片的标签集合
        db.set_image_tag_names(root_id, "a/1.png", &[]).unwrap();
        assert!(db
            .get_image_tag_names(root_id, "a/1.png")
            .unwrap()
            .is_empty());
        let after = db.list_tags(root_id).unwrap();
        assert_eq!(after.iter().find(|t| t.name == "旅行").unwrap().count, 1);
        assert_eq!(after.iter().find(|t| t.name == "夜景").unwrap().count, 0);

        // 删除标签会清掉关联
        db.delete_tag(night.id).unwrap();
        assert!(db.get_image_tag_names(root_id, "a/2.png").unwrap().len() == 1);

        // 删除根目录会清理其标签
        assert!(db.delete_root(root_id).unwrap());
        assert!(db.list_tags(root_id).unwrap().is_empty());
        assert_eq!(db.list_tags(other_root).unwrap().len(), 1);
    }

    #[test]
    fn tag_replacement_is_atomic_and_requires_existing_root() {
        let (_dir, db) = open_db();
        let root_id = db.insert_root("/tmp/a", "a", 1).unwrap();
        db.set_image_tag_names(root_id, "a/1.png", &["风景".to_string()])
            .unwrap();

        // 不存在的根目录不能创建标签或关联
        assert!(db
            .set_image_tag_names(9999, "a/1.png", &["夜景".to_string()])
            .is_err());
        assert_eq!(db.list_tags(root_id).unwrap().len(), 1);
        assert!(db.list_tags(9999).unwrap().is_empty());

        // 插入关联失败时，此前已执行的旧关联删除与新建标签一并回滚
        db.lock()
            .execute(
                "CREATE TRIGGER fail_image_tags BEFORE INSERT ON image_tags
                 WHEN NEW.rel = 'a/1.png'
                 BEGIN SELECT RAISE(ABORT, 'boom'); END;",
                [],
            )
            .unwrap();
        assert!(db
            .set_image_tag_names(root_id, "a/1.png", &["夜景".to_string()])
            .is_err());
        assert_eq!(
            db.get_image_tag_names(root_id, "a/1.png").unwrap(),
            vec!["风景".to_string()]
        );
        let tags = db.list_tags(root_id).unwrap();
        assert_eq!(tags.len(), 1);
        assert_eq!(tags[0].name, "风景");
    }

    #[test]
    fn settings_list_batch_write_and_cache_roundtrip() {
        let (_dir, db) = open_db();
        let mut entries = HashMap::new();
        entries.insert("viewMode".to_string(), "grid".to_string());
        entries.insert("zoomMax".to_string(), "4".to_string());
        db.set_settings(&entries).unwrap();

        let listed = db.list_settings().unwrap();
        assert_eq!(listed.get("viewMode").map(String::as_str), Some("grid"));
        assert_eq!(listed.get("zoomMax").map(String::as_str), Some("4"));

        let defaults = db.get_cache_settings().unwrap();
        assert_eq!(defaults.thumb_width, 512);
        assert_eq!(defaults.thumb_quality, 80);
        assert_eq!(defaults.decode_memory_budget_mb, 1024);

        db.set_cache_settings(&CacheSettings {
            thumb_width: 1024,
            thumb_quality: 90,
            decode_memory_budget_mb: 2048,
            thumb_filter: ThumbFilter::Lanczos3,
            thumb_skip_max_bytes: 524288,
            scan_exclude_hidden: false,
        })
        .unwrap();
        let listed = db.list_settings().unwrap();
        assert_eq!(listed.get("thumbWidth").map(String::as_str), Some("1024"));
        assert_eq!(listed.get("thumbQuality").map(String::as_str), Some("90"));
        assert_eq!(
            listed
                .get(CACHE_DECODE_MEMORY_BUDGET_MB_KEY)
                .map(String::as_str),
            Some("2048")
        );
        assert_eq!(
            listed.get("thumbFilter").map(String::as_str),
            Some("lanczos3")
        );
        assert_eq!(
            listed.get("thumbSkipMaxBytes").map(String::as_str),
            Some("524288")
        );
        assert_eq!(
            listed.get(SCAN_EXCLUDE_HIDDEN_KEY).map(String::as_str),
            Some("false")
        );
        assert!(!listed.contains_key(LEGACY_CACHE_SETTINGS_KEY));
        let stored = db.get_cache_settings().unwrap();
        assert_eq!(stored.decode_memory_budget_mb, 2048);
        assert_eq!(stored.thumb_filter, ThumbFilter::Lanczos3);
        assert_eq!(stored.thumb_skip_max_bytes, 524288);
        assert!(!stored.scan_exclude_hidden);

        // 非法值回退到默认值
        db.set_setting("thumbWidth", "1").unwrap();
        db.set_setting("thumbQuality", "0").unwrap();
        db.set_setting(CACHE_DECODE_MEMORY_BUDGET_MB_KEY, "999999")
            .unwrap();
        db.set_setting("thumbFilter", "unknown").unwrap();
        db.set_setting("thumbSkipMaxBytes", "999999999").unwrap();
        db.set_setting(SCAN_EXCLUDE_HIDDEN_KEY, "unknown").unwrap();
        let fallback = db.get_cache_settings().unwrap();
        assert_eq!(fallback.thumb_width, 512);
        assert_eq!(fallback.thumb_quality, 80);
        assert_eq!(fallback.decode_memory_budget_mb, 1024);
        assert_eq!(fallback.thumb_filter, ThumbFilter::Triangle);
        assert_eq!(fallback.thumb_skip_max_bytes, 0);
        assert!(fallback.scan_exclude_hidden);
    }

    #[test]
    fn legacy_cache_settings_blob_is_migrated_on_open() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.db");
        {
            let db = AppDb::open(&path).unwrap();
            db.set_setting(
                LEGACY_CACHE_SETTINGS_KEY,
                r#"{"thumbWidth":768,"thumbQuality":72,"workers":4}"#,
            )
            .unwrap();
        }
        let db = AppDb::open(&path).unwrap();
        let listed = db.list_settings().unwrap();
        assert!(!listed.contains_key(LEGACY_CACHE_SETTINGS_KEY));
        let migrated = db.get_cache_settings().unwrap();
        assert_eq!(migrated.thumb_width, 768);
        assert_eq!(migrated.thumb_quality, 72);
        // 旧版 workers 不再沿用，内存预算使用默认值
        assert_eq!(migrated.decode_memory_budget_mb, 1024);
    }
}
