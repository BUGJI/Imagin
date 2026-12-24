use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::RwLock;

use anyhow::Result;

use crate::cache::job::JobManager;
use crate::db::AppDb;
use crate::models::CacheSettings;

pub struct AppState {
    pub db: AppDb,
    /// 已注册文件夹 id -> 规范化绝对路径（同时用于协议请求的快速校验）。
    roots: RwLock<HashMap<i64, PathBuf>>,
    pub jobs: JobManager,
}

impl AppState {
    pub fn new(db: AppDb) -> Result<Self> {
        let mut roots = HashMap::new();
        for row in db.list_root_rows()? {
            if let Ok(path) = dunce::canonicalize(&row.path) {
                roots.insert(row.id, path);
            }
        }
        Ok(Self {
            db,
            roots: RwLock::new(roots),
            jobs: JobManager::new(),
        })
    }

    pub fn root_path(&self, id: i64) -> Option<PathBuf> {
        self.roots
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&id)
            .cloned()
    }

    pub fn register_root(&self, id: i64, path: PathBuf) {
        self.roots
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, path);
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
