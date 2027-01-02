use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use anyhow::Result;

use crate::cache::budget::DecodeBudget;
use crate::cache::db::{self as cache_db, image_is_indexed_with};
use crate::cache::job::JobManager;
use crate::db::AppDb;
use crate::embedding::runtime::EmbeddingRuntime;
use crate::error::AppError;
use crate::models::CacheSettings;

pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}

fn available_path(stored: &Path) -> Option<PathBuf> {
    // 入库时已保存规范路径。重新挂载后不能跟随改指其他目录的链接。
    dunce::canonicalize(stored)
        .ok()
        .filter(|path| path.is_dir() && same_path(stored, path))
}

/// 单个根目录的运行时入口：规范化路径 + 懒加载的只读索引连接。
/// 协议层每个图片请求都要确认文件已入库，复用只读连接避免逐请求打开/关闭 SQLite。
struct RootEntry {
    path: PathBuf,
    index_conn: Mutex<Option<rusqlite::Connection>>,
    reopen_index: AtomicBool,
    canonical_thumbs_dir: Mutex<Option<PathBuf>>,
}

impl RootEntry {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            index_conn: Mutex::new(None),
            reopen_index: AtomicBool::new(false),
            canonical_thumbs_dir: Mutex::new(None),
        }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn is_image_indexed(&self, rel: &str) -> bool {
        let mut guard = self.index_conn.lock().unwrap_or_else(|e| e.into_inner());
        if self.reopen_index.swap(false, Ordering::Relaxed) {
            *guard = None;
        }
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

#[derive(Clone)]
pub struct AppState {
    pub db: AppDb,
    /// 已注册文件夹。离线时保留 id，移除后连同 id 一起删除。
    roots: Arc<RwLock<HashMap<i64, Option<Arc<RootEntry>>>>>,
    pub jobs: Arc<JobManager>,
    /// 语义搜图的向量块缓存与查询向量缓存。
    pub embedding: Arc<EmbeddingRuntime>,
    /// 复制图片内容等非缓存任务解码共享的内存预算（按启动时的「解码内存预算」设置初始化）。
    pub(crate) copy_budget: Arc<DecodeBudget>,
}

impl AppState {
    pub fn new(db: AppDb) -> Result<Self> {
        let mut roots = HashMap::new();
        for row in db.list_root_rows()? {
            let path = available_path(Path::new(&row.path));
            roots.insert(row.id, path.map(|p| Arc::new(RootEntry::new(p))));
        }
        let decode_budget_mb = db
            .get_cache_settings()
            .map(|settings| settings.decode_memory_budget_mb)
            .unwrap_or(CacheSettings::default().decode_memory_budget_mb);
        Ok(Self {
            db,
            roots: Arc::new(RwLock::new(roots)),
            jobs: Arc::new(JobManager::new()),
            embedding: Arc::new(EmbeddingRuntime::new()),
            copy_budget: Arc::new(DecodeBudget::new(u64::from(decode_budget_mb) * 1024 * 1024)),
        })
    }

    fn root_entry(&self, id: i64) -> Option<Arc<RootEntry>> {
        self.roots
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&id)
            .and_then(Option::clone)
    }

    /// 锁外检测磁盘。路径不变时缓存库也可能已被移动或替换。
    /// 留给下一个图片请求重新打开索引，避免持有根目录锁等待 SQLite。
    pub(crate) fn refresh_root(&self, id: i64, stored: &Path) -> bool {
        let path = available_path(stored);
        let mut roots = self.roots.write().unwrap_or_else(|e| e.into_inner());
        let Some(entry) = roots.get_mut(&id) else {
            // 检测期间可能已移除，不能根据旧列表重新注册。
            return false;
        };
        if entry.as_ref().map(|e| e.path()) != path.as_deref() {
            self.embedding.remove_root(id);
            *entry = path.map(|p| Arc::new(RootEntry::new(p)));
        } else if let Some(online) = entry {
            online.reopen_index.store(true, Ordering::Relaxed);
        }
        entry.is_some()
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
            .insert(id, Some(Arc::new(RootEntry::new(path))));
    }

    pub fn unregister_root(&self, id: i64) {
        self.roots
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        self.embedding.remove_root(id);
    }

    pub fn cache_settings(&self) -> Result<CacheSettings> {
        self.db.get_cache_settings()
    }

    /// 移除已注册根目录：基于持久化记录执行，因此存储离线时也能移除。
    /// 缓存目录清理是尽力而为的后续步骤，不会影响数据库中的移除结果。
    pub fn remove_root(&self, root_id: i64, delete_cache: bool) -> Result<(), AppError> {
        let root_path = self.jobs.remove_root_atomic(root_id, || {
            let row = self
                .db
                .get_root_row(root_id)
                .map_err(AppError::internal)?
                .ok_or_else(|| AppError::new("folderNotFound"))?;
            let removed = self.db.delete_root(root_id).map_err(AppError::internal)?;
            if !removed {
                return Err(AppError::new("folderNotFound"));
            }
            self.unregister_root(root_id);
            Ok(PathBuf::from(row.path))
        })?;

        if delete_cache {
            // 移除注册不依赖磁盘，但清理缓存前必须确认路径仍指向原图库。
            let root =
                available_path(&root_path).ok_or_else(|| AppError::new("storageUnavailable"))?;
            let dir = cache_db::cache_dir(&root);
            if dir.is_dir() {
                std::fs::remove_dir_all(dir)
                    .map_err(|err| AppError::with_detail("cacheCleanupFailed", err))?;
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
    fn recheck_restores_offline_root_but_never_revives_removed_root() {
        let dir = tempfile::tempdir().unwrap();
        let db = AppDb::open(&dir.path().join("app.db")).unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap().join("library");
        let path = root.to_string_lossy();
        let id = db.insert_root(&path, "library", 1).unwrap();
        let state = AppState::new(db).unwrap();
        assert!(state.root_path(id).is_none());

        std::fs::create_dir(&root).unwrap();
        assert!(state.refresh_root(id, &root));
        assert_eq!(state.root_path(id).as_deref(), Some(root.as_path()));
        let entry = state.root_entry(id).unwrap();
        assert!(state.refresh_root(id, &root));
        assert!(Arc::ptr_eq(&entry, &state.root_entry(id).unwrap()));

        std::fs::remove_dir(&root).unwrap();
        std::fs::write(&root, b"not a directory").unwrap();
        assert!(!state.refresh_root(id, &root));
        assert!(state.root_path(id).is_none());
        std::fs::remove_file(&root).unwrap();
        std::fs::create_dir(&root).unwrap();
        assert!(state.refresh_root(id, &root));
        assert!(!Arc::ptr_eq(&entry, &state.root_entry(id).unwrap()));
        state.remove_root(id, false).unwrap();
        assert!(!state.refresh_root(id, &root));
        assert!(state.root_path(id).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn removal_skips_cache_cleanup_if_the_registered_path_was_redirected() {
        let dir = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(dir.path()).unwrap();
        let root = base.join("album");
        let other = base.join("other");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir_all(cache_db::cache_dir(&other)).unwrap();
        let marker = cache_db::cache_dir(&other).join("keep");
        std::fs::write(&marker, b"other library").unwrap();
        let db = AppDb::open(&base.join("app.db")).unwrap();
        let id = db.insert_root(&root.to_string_lossy(), "album", 1).unwrap();
        let state = AppState::new(db).unwrap();
        std::fs::rename(&root, base.join("moved")).unwrap();
        std::os::unix::fs::symlink(&other, &root).unwrap();

        let result = state.remove_root(id, true);
        assert!(marker.is_file());
        assert_eq!(result.unwrap_err().code, "storageUnavailable");
        assert!(state.db.get_root_row(id).unwrap().is_none());
        assert!(state.root_path(id).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn recheck_uses_replaced_index_without_restarting_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        let db = AppDb::open(&root.join("app.db")).unwrap();
        let id = db.insert_root(&root.to_string_lossy(), "album", 1).unwrap();
        let state = AppState::new(db).unwrap();
        insert_indexed(&cache_db::open_job_conn(&root).unwrap(), "old.png");
        assert!(state.is_image_indexed(id, "old.png"));

        std::fs::rename(cache_db::cache_dir(&root), root.join("backup")).unwrap();
        insert_indexed(&cache_db::open_job_conn(&root).unwrap(), "new.png");
        assert!(state.refresh_root(id, &root));
        assert!(state.is_image_indexed(id, "new.png"));
        assert!(!state.is_image_indexed(id, "old.png"));
    }

    #[test]
    fn removal_only_cleans_the_selected_cache_when_requested() {
        let dir = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(dir.path()).unwrap();
        let root = base.join("album");
        std::fs::create_dir(&root).unwrap();
        let original = root.join("a.png");
        std::fs::write(&original, b"keep").unwrap();
        let db = AppDb::open(&base.join("app.db")).unwrap();
        let state = AppState::new(db).unwrap();
        for delete_cache in [false, true] {
            let id = state
                .db
                .insert_root(&root.to_string_lossy(), "album", 1)
                .unwrap();
            state.register_root(id, root.clone());
            if !delete_cache {
                insert_indexed(&cache_db::open_job_conn(&root).unwrap(), "a.png");
            }
            assert!(state.is_image_indexed(id, "a.png"));
            state.remove_root(id, delete_cache).unwrap();
            assert_eq!(cache_db::cache_dir(&root).exists(), !delete_cache);
            assert_eq!(std::fs::read(&original).unwrap(), b"keep");
            assert!(state.db.get_root_row(id).unwrap().is_none());
        }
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
        assert_eq!(err.code, "storageUnavailable");
        assert!(state.db.get_root_row(root_id2).unwrap().is_none());
    }
}
