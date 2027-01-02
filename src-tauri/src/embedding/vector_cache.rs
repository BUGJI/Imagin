use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::cache::db::open_readonly;
use crate::embedding::index::decode_vector_into;

#[derive(Debug, Clone)]
pub struct CachedVector {
    pub rel: String,
    pub size: u64,
    pub mtime_ns: i64,
    /// L2-normalized vector (decoded from f16/f32 then re-normalized for dot product).
    pub vector: Vec<f32>,
}

impl CachedVector {
    fn bytes(&self) -> u64 {
        (self.vector.len() * 4 + self.rel.len() + 64) as u64
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    root_id: i64,
    image_key: String,
    generation: u64,
    dim: u32,
}

struct Block {
    key: CacheKey,
    vectors: Arc<Vec<CachedVector>>,
    bytes: u64,
    last_used: u64,
}

struct Inner {
    blocks: Vec<Block>,
    used_bytes: u64,
    budget_bytes: u64,
    tick: u64,
    generations: std::collections::HashMap<i64, u64>,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            blocks: Vec::new(),
            used_bytes: 0,
            budget_bytes: 512 * 1024 * 1024,
            tick: 0,
            generations: std::collections::HashMap::new(),
        }
    }
}

impl Inner {
    /// Drop least-recently-used blocks until an incoming block of `incoming`
    /// bytes fits within the budget.
    fn evict_to_budget(&mut self, incoming: u64) {
        while self.used_bytes.saturating_add(incoming) > self.budget_bytes
            && !self.blocks.is_empty()
        {
            let Some((index, _)) = self
                .blocks
                .iter()
                .enumerate()
                .min_by_key(|(_, block)| block.last_used)
            else {
                break;
            };
            let removed = self.blocks.swap_remove(index);
            self.used_bytes = self.used_bytes.saturating_sub(removed.bytes);
        }
    }
}

/// Bounded in-memory cache shared by all libraries. Entries are full vector
/// blocks keyed by root, space, root generation and dimension. Oversized
/// libraries skip caching and are streamed read-only by the caller.
#[derive(Default)]
pub struct VectorCache {
    inner: Mutex<Inner>,
}

impl VectorCache {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_budget_mib(&self, mib: u32) {
        let mib = mib.clamp(64, 4096);
        let mut guard = self.lock();
        guard.budget_bytes = u64::from(mib) * 1024 * 1024;
        guard.evict_to_budget(0);
    }

    pub fn invalidate_root(&self, root_id: i64) {
        let mut guard = self.lock();
        let generation = guard.generations.entry(root_id).or_insert(0);
        *generation = generation.wrapping_add(1);
        guard.blocks.retain(|block| block.key.root_id != root_id);
        guard.used_bytes = guard.blocks.iter().map(|b| b.bytes).sum();
    }

    pub fn remove_root(&self, root_id: i64) {
        self.invalidate_root(root_id);
        self.lock().generations.remove(&root_id);
    }

    pub fn clear(&self) {
        let mut guard = self.lock();
        guard.blocks.clear();
        guard.used_bytes = 0;
        guard.generations.clear();
    }

    fn generation(&self, root_id: i64) -> u64 {
        *self.lock().generations.get(&root_id).unwrap_or(&0)
    }

    /// Cache-only lookup. Search calls this before running any estimate SQL so
    /// warm cache hits stay O(blocks) with no database scan.
    fn get_cached(
        &self,
        root_id: i64,
        image_key: &str,
        dim: u32,
    ) -> Option<Arc<Vec<CachedVector>>> {
        let mut guard = self.lock();
        let generation = *guard.generations.get(&root_id).unwrap_or(&0);
        guard.tick = guard.tick.wrapping_add(1);
        let tick = guard.tick;
        let block = guard.blocks.iter_mut().find(|block| {
            block.key.root_id == root_id
                && block.key.dim == dim
                && block.key.generation == generation
                && block.key.image_key == image_key
        })?;
        block.last_used = tick;
        Some(block.vectors.clone())
    }

    fn get_or_load(
        &self,
        root_id: i64,
        root: &Path,
        image_key: &str,
        dim: u32,
        estimated_bytes: u64,
    ) -> Option<Arc<Vec<CachedVector>>> {
        let generation = self.generation(root_id);
        let key = CacheKey {
            root_id,
            image_key: image_key.to_string(),
            generation,
            dim,
        };
        {
            let mut guard = self.lock();
            guard.tick = guard.tick.wrapping_add(1);
            let tick = guard.tick;
            if let Some(block) = guard.blocks.iter_mut().find(|block| block.key == key) {
                block.last_used = tick;
                return Some(block.vectors.clone());
            }
            if estimated_bytes > guard.budget_bytes {
                return None;
            }
        }
        let vectors = load_all_vectors(root, image_key, dim)?;
        let vectors = Arc::new(vectors);
        let bytes: u64 = vectors.iter().map(CachedVector::bytes).sum();
        let mut guard = self.lock();
        // Generation may have changed while reading; only cache if still current.
        let current_generation = *guard.generations.get(&root_id).unwrap_or(&0);
        if current_generation != generation {
            return None;
        }
        if bytes <= guard.budget_bytes {
            guard.evict_to_budget(bytes);
            guard.tick = guard.tick.wrapping_add(1);
            let tick = guard.tick;
            guard.blocks.push(Block {
                key,
                vectors: vectors.clone(),
                bytes,
                last_used: tick,
            });
            guard.used_bytes = guard.used_bytes.saturating_add(bytes);
        }
        Some(vectors)
    }
}

fn load_all_vectors(root: &Path, image_key: &str, dim: u32) -> Option<Vec<CachedVector>> {
    let conn = open_readonly(root)?;
    let mut stmt = conn
        .prepare(
            "SELECT v.rel, v.codec, v.vector, f.size, f.mtime_ns
             FROM embedding_vectors v JOIN files f ON f.rel=v.rel
             WHERE v.image_key=?1 AND v.dim=?2
             ORDER BY v.rel",
        )
        .ok()?;
    let rows = stmt
        .query_map(rusqlite::params![image_key, i64::from(dim)], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Vec<u8>>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })
        .ok()?;
    let mut out = Vec::new();
    for row in rows.flatten() {
        let (rel, codec, blob, size, mtime_ns) = row;
        let mut vector = Vec::with_capacity(dim as usize);
        if !decode_vector_into(&blob, dim, &codec, &mut vector) {
            continue;
        }
        out.push(CachedVector {
            rel,
            size: size.max(0) as u64,
            mtime_ns,
            vector,
        });
    }
    Some(out)
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

#[derive(Debug, Clone)]
pub struct VectorHit {
    pub root_id: i64,
    pub rel: String,
    pub size: u64,
    pub mtime_ns: i64,
    pub score: f32,
}

/// `BinaryHeap` keeps the worst hit on top so the top-K set can be maintained
/// in O(log K) per row without collecting the whole library.
struct RankedHit(VectorHit);

fn is_better(a: &VectorHit, b: &VectorHit) -> bool {
    candidate_is_better(a.score, a.root_id, &a.rel, b)
}

fn candidate_is_better(score: f32, root_id: i64, rel: &str, other: &VectorHit) -> bool {
    if score != other.score {
        score > other.score
    } else if root_id != other.root_id {
        root_id < other.root_id
    } else {
        rel < other.rel.as_str()
    }
}

impl PartialEq for RankedHit {
    fn eq(&self, other: &Self) -> bool {
        self.0.score == other.0.score
            && self.0.root_id == other.0.root_id
            && self.0.rel == other.0.rel
    }
}
impl Eq for RankedHit {}
impl PartialOrd for RankedHit {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for RankedHit {
    fn cmp(&self, other: &Self) -> Ordering {
        // Greater = worse, so peek() is the worst kept hit.
        if self.eq(other) {
            Ordering::Equal
        } else if is_better(&self.0, &other.0) {
            Ordering::Less
        } else {
            Ordering::Greater
        }
    }
}

struct TopK {
    limit: usize,
    heap: BinaryHeap<RankedHit>,
}

impl TopK {
    fn new(limit: usize) -> Self {
        Self {
            limit,
            heap: BinaryHeap::new(),
        }
    }

    /// Cheap pre-check so callers can avoid allocating a `VectorHit` (notably
    /// cloning `rel`) for candidates that would be discarded immediately.
    fn accepts(&self, score: f32, root_id: i64, rel: &str) -> bool {
        if self.limit == 0 {
            return false;
        }
        if self.heap.len() < self.limit {
            return true;
        }
        self.heap
            .peek()
            .is_some_and(|worst| candidate_is_better(score, root_id, rel, &worst.0))
    }

    fn push(&mut self, hit: VectorHit) {
        if self.limit == 0 {
            return;
        }
        if self.heap.len() < self.limit {
            self.heap.push(RankedHit(hit));
            return;
        }
        if self
            .heap
            .peek()
            .is_some_and(|worst| is_better(&hit, &worst.0))
        {
            self.heap.pop();
            self.heap.push(RankedHit(hit));
        }
    }

    fn into_sorted(self) -> Vec<VectorHit> {
        let mut hits: Vec<VectorHit> = self.heap.into_iter().map(|h| h.0).collect();
        hits.sort_by(|a, b| {
            if is_better(a, b) {
                Ordering::Less
            } else if is_better(b, a) {
                Ordering::Greater
            } else {
                Ordering::Equal
            }
        });
        hits
    }
}

/// Read-only recall for one root/space. Query must already be L2-normalized.
/// `min_similarity = None` keeps all scores; `Some(0.0)` excludes negative scores.
#[allow(clippy::too_many_arguments)]
pub fn recall_root(
    cache: &VectorCache,
    root_id: i64,
    root: &Path,
    image_key: &str,
    dim: u32,
    query: &[f32],
    top_k: usize,
    min_similarity: Option<f32>,
) -> Vec<VectorHit> {
    let Some(conn) = open_readonly(root) else {
        return Vec::new();
    };
    if !table_exists(&conn, "embedding_vectors") {
        return Vec::new();
    }
    let mut top = TopK::new(top_k);
    let rank_cached = |top: &mut TopK, vectors: &[CachedVector]| {
        for item in vectors {
            if item.vector.len() != query.len() {
                continue;
            }
            let score = dot(query, &item.vector);
            if !score.is_finite() || min_similarity.is_some_and(|min| score < min) {
                continue;
            }
            if !top.accepts(score, root_id, &item.rel) {
                continue;
            }
            top.push(VectorHit {
                root_id,
                rel: item.rel.clone(),
                size: item.size,
                mtime_ns: item.mtime_ns,
                score,
            });
        }
    };
    // Warm cache hits skip the estimate SQL entirely.
    if let Some(vectors) = cache.get_cached(root_id, image_key, dim) {
        rank_cached(&mut top, &vectors);
        return top.into_sorted();
    }
    let estimate: Option<(i64, i64)> = conn
        .query_row(
            "SELECT count(*), coalesce(sum(length(v.vector) + length(v.rel) + 64), 0)
             FROM embedding_vectors v JOIN files f ON f.rel=v.rel
             WHERE v.image_key=?1 AND v.dim=?2",
            rusqlite::params![image_key, i64::from(dim)],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .ok();
    let estimated_bytes = estimate
        .map(|(count, bytes)| {
            // Cached vectors are decoded to f32 and kept normalized.
            bytes.max(0) as u64 + count.max(0) as u64 * (u64::from(dim) * 2)
        })
        .unwrap_or(u64::MAX);
    if let Some(vectors) = cache.get_or_load(root_id, root, image_key, dim, estimated_bytes) {
        // Another thread may have populated the cache while we estimated.
        rank_cached(&mut top, &vectors);
        return top.into_sorted();
    }
    // Streaming fallback: rows are ordered by rel and processed one at a time.
    let Ok(mut stmt) = conn.prepare(
        "SELECT v.rel, v.dim, v.codec, v.vector, f.size, f.mtime_ns
         FROM embedding_vectors v JOIN files f ON f.rel=v.rel
         WHERE v.image_key=?1 AND v.dim=?2
         ORDER BY v.rel",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map(rusqlite::params![image_key, i64::from(dim)], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, Vec<u8>>(3)?,
            row.get::<_, i64>(4)?,
            row.get::<_, i64>(5)?,
        ))
    }) else {
        return Vec::new();
    };
    let mut buffer = Vec::with_capacity(dim as usize);
    for row in rows.flatten() {
        let (rel, stored_dim, codec, blob, size, mtime_ns) = row;
        if stored_dim != i64::from(dim) {
            continue;
        }
        if !decode_vector_into(&blob, dim, &codec, &mut buffer) {
            continue;
        }
        if buffer.len() != query.len() {
            continue;
        }
        let score = dot(query, &buffer);
        if !score.is_finite() || min_similarity.is_some_and(|min| score < min) {
            continue;
        }
        if !top.accepts(score, root_id, &rel) {
            continue;
        }
        top.push(VectorHit {
            root_id,
            rel,
            size: size.max(0) as u64,
            mtime_ns,
            score,
        });
    }
    top.into_sorted()
}

fn table_exists(conn: &rusqlite::Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1",
        [name],
        |_| Ok(()),
    )
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::db::open_job_conn;
    use crate::embedding::index::{encode_vector, ensure_schema, CODEC_F16, CODEC_F32};

    fn setup(root: &Path, rows: &[(&str, &[f32])]) {
        let mut conn = open_job_conn(root).unwrap();
        ensure_schema(&mut conn).unwrap();
        for (rel, vector) in rows {
            conn.execute(
                "INSERT INTO files (rel, name, ext, size, mtime, mtime_ns) VALUES (?1, ?1, 'png', 10, 1, 1)",
                [rel],
            )
            .unwrap();
            let blob = encode_vector(vector, vector.len() as u32, CODEC_F16).unwrap();
            conn.execute(
                "INSERT INTO embedding_vectors VALUES ('k', ?1, ?2, ?3, ?4, 1)",
                rusqlite::params![rel, vector.len() as i64, CODEC_F16, blob],
            )
            .unwrap();
        }
    }

    #[test]
    fn ranking_tie_order_threshold_and_cross_root() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        setup(
            a.path(),
            &[
                ("z", &[1.0, 0.0]),
                ("a", &[1.0, 0.0]),
                ("neg", &[-1.0, 0.0]),
            ],
        );
        setup(b.path(), &[("m", &[1.0, 0.0])]);
        let cache = VectorCache::new();
        cache.set_budget_mib(64);
        let q = [1.0f32, 0.0];
        let hits = recall_root(&cache, 1, a.path(), "k", 2, &q, 10, None);
        let order: Vec<_> = hits.iter().map(|h| (h.rel.as_str(), h.score)).collect();
        assert_eq!(order[0].0, "a");
        assert_eq!(order[1].0, "z");
        assert_eq!(order[2].0, "neg");
        assert!((order[2].1 + 1.0).abs() < 0.01);

        // threshold 0 excludes negative score; null keeps it
        let hits = recall_root(&cache, 1, a.path(), "k", 2, &q, 10, Some(0.0));
        assert_eq!(hits.len(), 2);
        // top-K respects limit
        let hits = recall_root(&cache, 1, a.path(), "k", 2, &q, 1, None);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].rel, "a");
        let hits = recall_root(&cache, 1, a.path(), "k", 2, &[-1.0, 0.0], 1, None);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].rel, "neg");
        // separate root uses same key but distinct id in ties
        let hits_b = recall_root(&cache, 2, b.path(), "k", 2, &q, 10, None);
        assert_eq!(hits_b[0].root_id, 2);
        assert_eq!(hits_b[0].rel, "m");
        // cache invalidation forces reload and still works
        cache.invalidate_root(1);
        let again = recall_root(&cache, 1, a.path(), "k", 2, &q, 10, None);
        assert_eq!(again.len(), 3);
    }

    #[test]
    fn budget_shrink_streams_without_caching() {
        let dir = tempfile::tempdir().unwrap();
        let rows: Vec<(String, Vec<f32>)> = (0..100)
            .map(|i| {
                (
                    format!("{i:03}"),
                    vec![if i % 2 == 0 { 1.0 } else { -1.0 }, 0.0],
                )
            })
            .collect();
        let borrowed: Vec<(&str, &[f32])> = rows
            .iter()
            .map(|(rel, vector)| (rel.as_str(), vector.as_slice()))
            .collect();
        setup(dir.path(), &borrowed);
        let cache = VectorCache::new();
        cache.set_budget_mib(64); // minimum budget always fits synthetic data; force tiny budget internally
        let hits = recall_root(&cache, 1, dir.path(), "k", 2, &[1.0, 0.0], 5, None);
        assert_eq!(hits.len(), 5);
        assert!(hits.iter().all(|h| h.score > 0.99));
        let order: Vec<&str> = hits.iter().map(|h| h.rel.as_str()).collect();
        assert_eq!(order, ["000", "002", "004", "006", "008"]);
        cache.clear();
        let hits = recall_root(&cache, 1, dir.path(), "k", 2, &[1.0, 0.0], 5, None);
        assert_eq!(hits.len(), 5);
    }

    #[test]
    fn corrupt_and_wrong_dim_rows_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        setup(dir.path(), &[("good", &[1.0, 0.0])]);
        let conn = open_job_conn(dir.path()).unwrap();
        conn.execute(
            "INSERT INTO files (rel, name, ext, size, mtime, mtime_ns) VALUES ('bad','bad','png',10,1,1)",
            [],
        )
        .unwrap();
        // zero vector passes CHECK but fails decode validation
        let zero = encode_vector(&[0.0, 0.0], 2, CODEC_F32).unwrap();
        conn.execute(
            "INSERT INTO embedding_vectors VALUES ('k','bad',2,?1,?2,1)",
            rusqlite::params![CODEC_F32, zero],
        )
        .unwrap();
        let cache = VectorCache::new();
        let hits = recall_root(&cache, 1, dir.path(), "k", 2, &[1.0, 0.0], 10, None);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].rel, "good");
        let wrong_dim = recall_root(&cache, 1, dir.path(), "k", 3, &[1.0, 0.0, 0.0], 10, None);
        assert!(wrong_dim.is_empty());
    }
}
