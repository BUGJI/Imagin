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
}
