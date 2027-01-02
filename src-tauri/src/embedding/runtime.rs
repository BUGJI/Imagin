use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::embedding::local::{LocalEngine, LocalPackManifest};
use crate::embedding::vector_cache::VectorCache;
use crate::error::AppError;
use crate::models::ImageItem;

pub const SEARCH_SNAPSHOT_TTL: Duration = Duration::from_secs(300);

#[derive(Debug, Clone)]
pub struct SnapshotCandidate {
    pub root_id: i64,
    pub root_scope: String,
    pub rel: String,
    pub size: u64,
    pub mtime_ns: i64,
    pub item: ImageItem,
    pub score: f32,
}

#[derive(Debug, Clone)]
pub struct SearchSnapshotView {
    pub query: String,
    pub profile_id: String,
    pub profile_revision: i64,
    pub image_key: String,
    pub candidates: Vec<SnapshotCandidate>,
}

struct SearchSnapshot {
    id: String,
    created: Instant,
    query: String,
    profile_id: String,
    profile_revision: i64,
    image_key: String,
    candidates: Vec<SnapshotCandidate>,
    auto_rerank_started: AtomicBool,
}

struct SearchState {
    current: Option<Arc<SearchSnapshot>>,
}

struct QueryEntry {
    key: (String, String),
    vector: Arc<[f32]>,
    last_used: u64,
}

struct QueryCache {
    entries: Vec<QueryEntry>,
    capacity: usize,
    tick: u64,
    enabled: bool,
}

impl Default for QueryCache {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            capacity: 128,
            tick: 0,
            enabled: true,
        }
    }
}

struct LocalEntry {
    pack_id: String,
    version: String,
    engine: Arc<LocalEngine>,
}

const LOCAL_ENGINE_CACHE: usize = 2;

/// Process-wide embedding runtime caches: vector blocks, text query vectors
/// and a small LRU of loaded local ONNX packs.
pub struct EmbeddingRuntime {
    pub vectors: VectorCache,
    query: Mutex<QueryCache>,
    local: Mutex<Vec<LocalEntry>>,
    search: Mutex<SearchState>,
}

impl Default for EmbeddingRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl EmbeddingRuntime {
    pub fn new() -> Self {
        Self {
            vectors: VectorCache::new(),
            query: Mutex::new(QueryCache::default()),
            local: Mutex::new(Vec::new()),
            search: Mutex::new(SearchState { current: None }),
        }
    }

    /// Load or reuse a cached local engine for a pack id/version. Model loading
    /// happens outside the lock so concurrent searches are not serialized.
    pub fn local_engine(
        &self,
        pack: &LocalPackManifest,
        dir: &Path,
    ) -> Result<Arc<LocalEngine>, AppError> {
        {
            let mut guard = self.local.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(index) = guard
                .iter()
                .position(|entry| entry.pack_id == pack.id && entry.version == pack.version)
            {
                let entry = guard.remove(index);
                let engine = entry.engine.clone();
                guard.insert(0, entry);
                return Ok(engine);
            }
        }
        let engine = Arc::new(LocalEngine::load(pack, dir)?);
        let mut guard = self.local.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|entry| !(entry.pack_id == pack.id && entry.version == pack.version));
        guard.insert(
            0,
            LocalEntry {
                pack_id: pack.id.clone(),
                version: pack.version.clone(),
                engine: engine.clone(),
            },
        );
        guard.truncate(LOCAL_ENGINE_CACHE);
        Ok(engine)
    }

    pub fn clear_local_engine(&self) {
        self.local.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    fn query_lock(&self) -> MutexGuard<'_, QueryCache> {
        self.query.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn configure_query_cache(&self, capacity: usize) {
        let mut guard = self.query_lock();
        guard.capacity = capacity.min(512);
        guard.enabled = capacity > 0;
        if guard.entries.len() > guard.capacity {
            let capacity = guard.capacity;
            // Drop least recently used entries.
            guard.entries.sort_by_key(|entry| entry.last_used);
            let excess = guard.entries.len().saturating_sub(capacity);
            guard.entries.drain(..excess);
        }
    }

    pub fn query_get(&self, text_key: &str, query: &str) -> Option<Arc<[f32]>> {
        let mut guard = self.query_lock();
        guard.tick = guard.tick.wrapping_add(1);
        let tick = guard.tick;
        let entry = guard
            .entries
            .iter_mut()
            .find(|entry| entry.key.0 == text_key && entry.key.1 == query)?;
        entry.last_used = tick;
        Some(entry.vector.clone())
    }

    pub fn query_put(&self, text_key: &str, query: &str, vector: Arc<[f32]>) {
        let mut guard = self.query_lock();
        if !guard.enabled || guard.capacity == 0 {
            return;
        }
        guard.tick = guard.tick.wrapping_add(1);
        let tick = guard.tick;
        if let Some(entry) = guard
            .entries
            .iter_mut()
            .find(|entry| entry.key.0 == text_key && entry.key.1 == query)
        {
            entry.vector = vector;
            entry.last_used = tick;
            return;
        }
        if guard.entries.len() >= guard.capacity {
            if let Some((index, _)) = guard
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, entry)| entry.last_used)
            {
                guard.entries.swap_remove(index);
            }
        }
        guard.entries.push(QueryEntry {
            key: (text_key.to_string(), query.to_string()),
            vector,
            last_used: tick,
        });
    }

    pub fn clear_query_cache(&self) {
        self.query_lock().entries.clear();
    }

    pub fn release_all(&self) {
        self.vectors.clear();
        self.clear_query_cache();
        self.clear_local_engine();
        self.clear_search();
    }

    fn search_lock(&self) -> MutexGuard<'_, SearchState> {
        self.search.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn current_snapshot(&self, guard: &SearchState, id: &str) -> Option<Arc<SearchSnapshot>> {
        let snapshot = guard.current.as_ref()?;
        if snapshot.id != id {
            return None;
        }
        if snapshot.created.elapsed() > SEARCH_SNAPSHOT_TTL {
            return None;
        }
        Some(snapshot.clone())
    }

    /// Replace the short-lived semantic search snapshot and return its opaque id.
    pub fn set_search_snapshot(
        &self,
        query: String,
        profile_id: String,
        profile_revision: i64,
        image_key: String,
        candidates: Vec<SnapshotCandidate>,
    ) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        let snapshot = Arc::new(SearchSnapshot {
            id: id.clone(),
            created: Instant::now(),
            query,
            profile_id,
            profile_revision,
            image_key,
            candidates,
            auto_rerank_started: AtomicBool::new(false),
        });
        self.search_lock().current = Some(snapshot);
        id
    }

    pub fn search_snapshot(&self, id: &str) -> Option<SearchSnapshotView> {
        let guard = self.search_lock();
        let snapshot = self.current_snapshot(&guard, id)?;
        Some(SearchSnapshotView {
            query: snapshot.query.clone(),
            profile_id: snapshot.profile_id.clone(),
            profile_revision: snapshot.profile_revision,
            image_key: snapshot.image_key.clone(),
            candidates: snapshot.candidates.clone(),
        })
    }

    pub fn search_snapshot_exists(&self, id: &str) -> bool {
        let mut guard = self.search_lock();
        if self.current_snapshot(&guard, id).is_some() {
            return true;
        }
        if guard.current.as_ref().is_some_and(|s| s.id == id) {
            guard.current = None;
        }
        false
    }

    /// Atomically mark that an automatic rerank was already initiated for the
    /// snapshot. Returns false when the snapshot is missing/expired or already used.
    pub fn mark_auto_rerank(&self, id: &str) -> bool {
        let guard = self.search_lock();
        let Some(snapshot) = self.current_snapshot(&guard, id) else {
            return false;
        };
        !snapshot.auto_rerank_started.swap(true, Ordering::SeqCst)
    }

    pub fn clear_search(&self) {
        self.search_lock().current = None;
    }

    pub fn clear_search_if(&self, id: &str) {
        let mut guard = self.search_lock();
        if guard
            .current
            .as_ref()
            .is_some_and(|snapshot| snapshot.id == id)
        {
            guard.current = None;
        }
    }

    pub fn invalidate_root(&self, root_id: i64) {
        self.vectors.invalidate_root(root_id);
        self.clear_search();
    }

    pub fn remove_root(&self, root_id: i64) {
        self.vectors.remove_root(root_id);
        self.clear_search();
    }

    #[cfg(test)]
    pub fn query_cache_len(&self) -> usize {
        self.query_lock().entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_candidate() -> SnapshotCandidate {
        SnapshotCandidate {
            root_id: 1,
            root_scope: "1:scope".into(),
            rel: "a.jpg".into(),
            size: 10,
            mtime_ns: 20,
            item: ImageItem {
                root_id: 1,
                rel: "a.jpg".into(),
                name: "a.jpg".into(),
                ext: "jpg".into(),
                size: 10,
                mtime: 0,
                mtime_rem_ns: 20,
                width: Some(10),
                height: Some(10),
                has_thumb: true,
                thumb_version: 1,
            },
            score: 0.75,
        }
    }

    #[test]
    fn search_snapshot_auto_rerank_is_single_shot_and_replaced_by_new_query() {
        let runtime = EmbeddingRuntime::new();
        let id = runtime.set_search_snapshot(
            "cat".into(),
            "profile".into(),
            1,
            "space".into(),
            vec![test_candidate()],
        );
        let snapshot = runtime.search_snapshot(&id).unwrap();
        assert_eq!(snapshot.query, "cat");
        assert_eq!(snapshot.candidates.len(), 1);
        assert!(runtime.mark_auto_rerank(&id));
        assert!(!runtime.mark_auto_rerank(&id));
        assert!(runtime.search_snapshot_exists(&id));

        let next = runtime.set_search_snapshot(
            "dog".into(),
            "profile".into(),
            1,
            "space".into(),
            vec![test_candidate()],
        );
        assert!(runtime.search_snapshot(&id).is_none());
        assert!(!runtime.search_snapshot_exists(&id));
        assert!(!runtime.mark_auto_rerank(&id));
        assert!(runtime.search_snapshot_exists(&next));
        runtime.clear_search_if(&next);
        assert!(runtime.search_snapshot(&next).is_none());
    }

    #[test]
    fn query_cache_respects_capacity_and_key() {
        let runtime = EmbeddingRuntime::new();
        runtime.configure_query_cache(2);
        runtime.query_put("k1", "a", vec![1.0].into());
        runtime.query_put("k1", "b", vec![2.0].into());
        assert_eq!(runtime.query_get("k1", "a").as_deref(), Some(&[1.0][..]));
        runtime.query_put("k1", "c", vec![3.0].into());
        assert_eq!(runtime.query_cache_len(), 2);
        assert_eq!(runtime.query_get("k1", "b"), None);
        assert_eq!(runtime.query_get("k2", "a"), None);
        runtime.configure_query_cache(0);
        runtime.query_put("k1", "d", vec![4.0].into());
        assert_eq!(runtime.query_get("k1", "d"), None);
        runtime.clear_query_cache();
        assert_eq!(runtime.query_cache_len(), 0);
    }
}
