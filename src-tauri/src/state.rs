use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use anyhow::Result;

use crate::cache::budget::DecodeBudget;
use crate::cache::db::{self as cache_db, image_is_indexed_with};
use crate::cache::job::JobManager;
use crate::db::AppDb;
use crate::models::CacheSettings;

/// 单个根目录的运行时入口：规范化路径 + 懒加载的只读索引连接。
/// 协议层每个图片请求都要确认文件已入库，复用只读连接避免逐请求打开/关闭 SQLite。
struct RootEntry {
    path: PathBuf,
    index_conn: Mutex<Option<rusqlite::Connection>>,
    canonical_thumbs_dir: Mutex<Option<PathBuf>>,
}

impl RootEntry {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            index_conn: Mutex::new(None),
            canonical_thumbs_dir: Mutex::new(None),
        }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn is_image_indexed(&self, rel: &str) -> bool {
        let mut guard = self.index_conn.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            // 缓存库尚未建立时保持 None，下次请求再尝试打开。
            *guard = cache_db::open_readonly(&self.path);
        }
        let Some(conn) = guard.as_ref() else {
            return false;
        };
        image_is_indexed_with(conn, rel)
    }

    /// 缩略图允许目录的规范化路径。缓存结果只会收紧校验：
    /// 目录之后若被删除或替换，目标文件的新规范化路径不会匹配旧目录。
    fn canonical_thumbs_dir(&self) -> Option<PathBuf> {
        let mut guard = self
            .canonical_thumbs_dir
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = dunce::canonicalize(cache_db::thumbs_dir(&self.path)).ok();
        }
        guard.clone()
    }
}

pub struct AppState {
    pub db: AppDb,
    /// 已注册文件夹 id -> 规范化绝对路径（同时用于协议请求的快速校验）。
    roots: RwLock<HashMap<i64, Arc<RootEntry>>>,
    pub jobs: JobManager,
    /// 复制图片内容等非缓存任务解码共享的内存预算（按启动时的「解码内存预算」设置初始化）。
    pub(crate) copy_budget: DecodeBudget,
}

impl AppState {
    pub fn new(db: AppDb) -> Result<Self> {
        let mut roots = HashMap::new();
        for row in db.list_root_rows()? {
            if let Ok(path) = dunce::canonicalize(&row.path) {
                roots.insert(row.id, Arc::new(RootEntry::new(path)));
            }
        }
        let decode_budget_mb = db
            .get_cache_settings()
            .map(|settings| settings.decode_memory_budget_mb)
            .unwrap_or(CacheSettings::default().decode_memory_budget_mb);
        Ok(Self {
            db,
            roots: RwLock::new(roots),
            jobs: JobManager::new(),
            copy_budget: DecodeBudget::new(u64::from(decode_budget_mb) * 1024 * 1024),
        })
    }

    fn root_entry(&self, id: i64) -> Option<Arc<RootEntry>> {
        self.roots
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&id)
            .cloned()
    }

    pub fn root_path(&self, id: i64) -> Option<PathBuf> {
        self.root_entry(id).map(|entry| entry.path().to_path_buf())
    }

    pub(crate) fn is_image_indexed(&self, id: i64, rel: &str) -> bool {
        self.root_entry(id)
            .is_some_and(|entry| entry.is_image_indexed(rel))
    }

    pub(crate) fn canonical_thumbs_dir(&self, id: i64) -> Option<PathBuf> {
        self.root_entry(id)
            .and_then(|entry| entry.canonical_thumbs_dir())
    }

    pub fn register_root(&self, id: i64, path: PathBuf) {
        self.roots
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, Arc::new(RootEntry::new(path)));
    }

    pub fn unregister_root(&self, id: i64) {
        self.roots
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
    }

    pub fn cache_settings(&self) -> Result<CacheSettings> {
        self.db.get_cache_settings()
    }

    /// 移除已注册根目录：基于持久化记录执行，因此存储离线时也能移除。
    /// 缓存目录清理是尽力而为的后续步骤，不会影响数据库中的移除结果。
    pub fn remove_root(&self, root_id: i64, delete_cache: bool) -> Result<(), String> {
        let root_path = self.jobs.remove_root_atomic(root_id, || {
            let row = self
                .db
                .get_root_row(root_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "文件夹不存在或已被移除".to_string())?;
            let removed = self.db.delete_root(root_id).map_err(|e| e.to_string())?;
            if !removed {
                return Err("文件夹不存在或已被移除".to_string());
            }
            self.unregister_root(root_id);
            Ok(PathBuf::from(row.path))
        })?;

        if delete_cache {
            let dir = crate::cache::db::cache_dir(&root_path);
            if dir.is_dir() {
                if let Err(err) = std::fs::remove_dir_all(&dir) {
                    return Err(format!(
                        "文件夹已移除，但删除缓存目录失败（可能被占用）: {err}"
                    ));
                }
            } else if !root_path.is_dir() {
                return Err("文件夹已移除，但存储当前不可用，未清理缓存目录".to_string());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::AppDb;
    use rusqlite::params;

    fn insert_indexed(conn: &rusqlite::Connection, rel: &str) {
        conn.execute(
            "INSERT INTO files (rel, name, ext, size, mtime, thumb_state, updated_at)
             VALUES (?1, ?1, 'png', 1, 1, 'ok', 0)",
            params![rel],
        )
        .unwrap();
    }

    #[test]
    fn root_entry_reuses_readonly_index_connection_and_sees_new_rows() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        std::fs::create_dir_all(&root).unwrap();
        let root = dunce::canonicalize(&root).unwrap();
        {
            let conn = cache_db::open_job_conn(&root).unwrap();
            insert_indexed(&conn, "a.png");
        }

        let entry = RootEntry::new(root.clone());
        assert!(entry.is_image_indexed("a.png"));
        assert!(!entry.is_image_indexed("b.png"));
        // 只读连接已缓存，后续请求复用同一连接。
        assert!(entry.index_conn.lock().unwrap().is_some());

        // 任务线程写入新记录后，已缓存的只读连接能看到最新提交。
        {
            let conn = cache_db::open_job_conn(&root).unwrap();
            insert_indexed(&conn, "b.png");
        }
        assert!(entry.is_image_indexed("b.png"));
    }

    #[test]
    fn root_entry_caches_canonical_thumbs_dir_once_available() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let entry = RootEntry::new(root.clone());
        assert!(entry.canonical_thumbs_dir().is_none());

        std::fs::create_dir_all(cache_db::thumbs_dir(&root)).unwrap();
        let canonical = entry.canonical_thumbs_dir().unwrap();
        assert_eq!(
            canonical,
            dunce::canonicalize(cache_db::thumbs_dir(&root)).unwrap()
        );
    }

    #[test]
    fn removes_registered_root_even_when_storage_is_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let db = AppDb::open(&dir.path().join("app.db")).unwrap();
        let offline = dir.path().join("unplugged-drive").join("library");
        let root_id = db
            .insert_root(&offline.to_string_lossy(), "library", 1)
            .unwrap();
        let state = AppState::new(db).unwrap();
        assert!(state.root_path(root_id).is_none());

        state.remove_root(root_id, false).unwrap();
        assert!(state.db.get_root_row(root_id).unwrap().is_none());
        assert!(state.root_path(root_id).is_none());

        // 请求清理不可用存储的缓存：仍完成移除，并明确报告清理未完成
        let root_id2 = state
            .db
            .insert_root(&offline.to_string_lossy(), "library2", 2)
            .unwrap();
        let err = state.remove_root(root_id2, true).unwrap_err();
        assert!(err.contains("存储当前不可用"));
        assert!(state.db.get_root_row(root_id2).unwrap().is_none());
    }
}
