use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rayon::prelude::*;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use crate::cache::budget::DecodeBudget;
use crate::cache::db::{image_columns, map_image, open_readonly, rel_to_os_path};
use crate::cache::fingerprint::FileFingerprint;
use crate::db::AppDb;
use crate::embedding::index::{coverage_readonly, Coverage};
use crate::embedding::local::{self, LocalModels};
use crate::embedding::preprocess::{prepare_image, PreparedImage};
use crate::embedding::profile::{
    grant_exists, profile_secret_account, rerank_grant_max_items, rerank_profile_secret_account,
    root_scope, EmbeddingProfile, RerankProfile, RerankProfileConfig,
};
use crate::embedding::remote;
use crate::embedding::runtime::{SearchSnapshotView, SnapshotCandidate};
use crate::embedding::secrets;
use crate::embedding::vector_cache::{recall_root, VectorHit};
use crate::error::AppError;
use crate::models::ImageItem;
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SemanticCoverage {
    pub total: u64,
    pub usable: u64,
    pub pending: u64,
    pub failed: u64,
    pub refresh_failed: u64,
}

impl SemanticCoverage {
    fn add(&mut self, coverage: &Coverage) {
        self.total += coverage.total;
        self.usable += coverage.usable;
        self.pending += coverage.pending;
        self.failed += coverage.failed;
        self.refresh_failed += coverage.refresh_failed;
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticHit {
    #[serde(flatten)]
    pub item: ImageItem,
    pub score: f32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticResult {
    pub items: Vec<SemanticHit>,
    pub image_key: String,
    pub search_id: Option<String>,
    pub profile_name: String,
    pub coverage: SemanticCoverage,
    pub skipped_roots: Vec<i64>,
}

fn setting_usize(db: &AppDb, key: &str, default: usize, min: usize, max: usize) -> usize {
    db.get_setting(key)
        .ok()
        .flatten()
        .and_then(|v| v.parse::<usize>().ok())
        .map(|v| v.clamp(min, max))
        .unwrap_or(default)
}

fn setting_u32(db: &AppDb, key: &str, default: u32, min: u32, max: u32) -> u32 {
    db.get_setting(key)
        .ok()
        .flatten()
        .and_then(|v| v.parse::<u32>().ok())
        .map(|v| v.clamp(min, max))
        .unwrap_or(default)
}

pub fn embedding_enabled(db: &AppDb) -> bool {
    matches!(db.get_setting("embeddingEnabled"), Ok(Some(v)) if v == "true")
}

pub fn active_profile(db: &AppDb) -> Result<Option<EmbeddingProfile>, AppError> {
    let id = db
        .get_setting("embeddingProfileId")
        .map_err(AppError::internal)?
        .unwrap_or_default();
    if id.trim().is_empty() {
        return Ok(None);
    }
    db.get_embedding_profile(id.trim())
        .map_err(AppError::internal)
}

fn min_similarity(profile: &EmbeddingProfile) -> Option<f32> {
    profile
        .config
        .min_similarity
        .filter(|v| v.is_finite() && (-1.0..=1.0).contains(v))
}

fn rank_key(a: &VectorHit, b: &VectorHit) -> std::cmp::Ordering {
    if a.score != b.score {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    } else if a.root_id != b.root_id {
        a.root_id.cmp(&b.root_id)
    } else {
        a.rel.cmp(&b.rel)
    }
}

#[derive(Debug, Clone)]
struct AssembledHit {
    root_id: i64,
    rel: String,
    size: u64,
    mtime_ns: i64,
    score: f32,
    item: ImageItem,
}

fn assemble_hits(roots: &HashMap<i64, PathBuf>, hits: &[VectorHit]) -> Vec<AssembledHit> {
    let mut conns: HashMap<i64, Option<(rusqlite::Connection, String)>> = HashMap::new();
    let mut out = Vec::with_capacity(hits.len());
    for hit in hits {
        let Some(path) = roots.get(&hit.root_id) else {
            continue;
        };
        let entry = conns.entry(hit.root_id).or_insert_with(|| {
            open_readonly(path).map(|conn| {
                let cols = image_columns(&conn);
                let sql =
                    format!("SELECT {cols} FROM files WHERE rel=?1 AND size=?2 AND mtime_ns=?3");
                (conn, sql)
            })
        });
        let Some((conn, sql)) = entry else {
            continue;
        };
        let item = conn.prepare_cached(sql).ok().and_then(|mut stmt| {
            stmt.query_row(
                params![
                    hit.rel.as_str(),
                    i64::try_from(hit.size).unwrap_or(i64::MAX),
                    hit.mtime_ns
                ],
                |row| map_image(row, hit.root_id),
            )
            .optional()
            .ok()
            .flatten()
        });
        if let Some(item) = item {
            out.push(AssembledHit {
                root_id: hit.root_id,
                rel: hit.rel.clone(),
                size: hit.size,
                mtime_ns: hit.mtime_ns,
                score: hit.score,
                item,
            });
        }
    }
    out
}

fn hit_from(candidate: &SnapshotCandidate, score: f32) -> SemanticHit {
    SemanticHit {
        item: candidate.item.clone(),
        score,
    }
}

async fn blocking<T, F>(f: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, AppError> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(AppError::internal)?
}

struct SearchContext {
    query: String,
    profile: EmbeddingProfile,
    text_key: String,
    dim: u32,
    online: Vec<(i64, PathBuf)>,
    usable_by_root: HashMap<i64, u64>,
    skipped_roots: Vec<i64>,
    scope_by_root: HashMap<i64, String>,
    coverage: SemanticCoverage,
}

enum SearchPrep {
    Empty(SemanticResult),
    Ready(SearchContext, Arc<[f32]>),
    Remote(SearchContext, String),
}

fn prepare_search(
    state: &AppState,
    models: &LocalModels,
    query: &str,
) -> Result<SearchPrep, AppError> {
    if !embedding_enabled(&state.db) {
        return Err(AppError::new("embeddingDisabled"));
    }
    let Some(profile) = active_profile(&state.db)? else {
        return Err(AppError::new("embeddingDisabled"));
    };
    if !matches!(profile.kind.as_str(), "remote" | "local") {
        return Err(AppError::new("embeddingDisabled"));
    }
    profile.config.validate()?;
    let text_key = profile
        .config
        .text_key()
        .map_err(|e| AppError::with_detail("invalidEmbeddingTemplate", e))?;
    let dim = profile.config.dim;
    // A new query replaces any previous short-lived rerank snapshot.
    state.embedding.clear_search();

    // Step 1: inspect coverage first. No usable vectors => do not load models,
    // request keys or send query text.
    let rows = state.db.list_root_rows().map_err(AppError::internal)?;
    let mut online: Vec<(i64, std::path::PathBuf)> = Vec::new();
    let mut skipped_roots: Vec<i64> = Vec::new();
    for row in &rows {
        let stored = Path::new(&row.path);
        if state.refresh_root(row.id, stored) {
            if let Some(path) = state.root_path(row.id) {
                online.push((row.id, path));
            }
        } else {
            skipped_roots.push(row.id);
        }
    }
    let scope_by_root: HashMap<i64, String> = rows
        .iter()
        .map(|row| (row.id, root_scope(row.id, &row.path)))
        .collect();
    let mut coverage = SemanticCoverage::default();
    let mut usable_by_root: HashMap<i64, u64> = HashMap::new();
    for (root_id, path) in &online {
        let root_coverage = coverage_readonly(path, &profile.image_key, dim);
        coverage.add(&root_coverage);
        usable_by_root.insert(*root_id, root_coverage.usable);
    }
    if coverage.usable == 0 {
        state.embedding.vectors.set_budget_mib(setting_u32(
            &state.db,
            "embeddingMemoryMiB",
            512,
            64,
            4096,
        ));
        return Ok(SearchPrep::Empty(SemanticResult {
            items: Vec::new(),
            image_key: profile.image_key,
            search_id: None,
            profile_name: profile.name,
            coverage,
            skipped_roots,
        }));
    }

    let ctx = SearchContext {
        query: query.to_string(),
        profile,
        text_key,
        dim,
        online,
        usable_by_root,
        skipped_roots,
        scope_by_root,
        coverage,
    };

    // Step 2: query vector cache or prepare one remote/local request.
    let cache_capacity = setting_usize(&state.db, "embeddingQueryCacheSize", 128, 0, 512);
    state.embedding.configure_query_cache(cache_capacity);
    if let Some(cached) = state.embedding.query_get(&ctx.text_key, query) {
        return Ok(SearchPrep::Ready(ctx, cached));
    }
    if ctx.profile.config.is_local() {
        let pack = ctx.profile.config.local_pack.as_ref().ok_or_else(|| {
            AppError::with_detail("invalidEmbeddingTemplate", "localPackRequired")
        })?;
        let dir = models
            .installed_dir(pack)
            .ok_or_else(|| AppError::new("embeddingModelNotInstalled"))?;
        let engine = state.embedding.local_engine(pack, &dir)?;
        let query_text =
            local::local_query_text(pack, &ctx.profile.config.query_instruction, &ctx.query);
        let vector: Arc<[f32]> = engine.embed_text(&query_text)?.into();
        state
            .embedding
            .query_put(&ctx.text_key, query, vector.clone());
        Ok(SearchPrep::Ready(ctx, vector))
    } else {
        if !grant_exists(&state.db, &ctx.profile, "query", "")? {
            return Err(AppError::new("embeddingConsentRequired"));
        }
        let api_key = secrets::get(&profile_secret_account(&ctx.profile.id))?
            .ok_or_else(|| AppError::new("embeddingApiKeyMissing"))?;
        Ok(SearchPrep::Remote(ctx, api_key))
    }
}

fn finish_search(
    state: &AppState,
    ctx: SearchContext,
    vector: Arc<[f32]>,
) -> Result<SemanticResult, AppError> {
    // Step 3: read-only recall across roots with a bounded vector cache.
    let memory_mib = setting_u32(&state.db, "embeddingMemoryMiB", 512, 64, 4096);
    state.embedding.vectors.set_budget_mib(memory_mib);
    let top_k = setting_usize(&state.db, "semanticTopK", 60, 10, 200);
    let mut all_hits: Vec<VectorHit> = Vec::new();
    for (root_id, path) in &ctx.online {
        if ctx.usable_by_root.get(root_id).copied().unwrap_or(0) == 0 {
            continue;
        }
        let hits = recall_root(
            &state.embedding.vectors,
            *root_id,
            path,
            &ctx.profile.image_key,
            ctx.dim,
            &vector,
            top_k,
            min_similarity(&ctx.profile),
        );
        all_hits.extend(hits);
    }
    all_hits.sort_by(rank_key);
    all_hits.truncate(top_k);

    // Step 4: reassemble metadata with fingerprint verification.
    let root_paths: HashMap<i64, std::path::PathBuf> = ctx.online.iter().cloned().collect();
    let assembled = assemble_hits(&root_paths, &all_hits);
    let mut candidates = Vec::with_capacity(assembled.len());
    let mut items = Vec::with_capacity(assembled.len());
    for hit in assembled {
        let Some(scope) = ctx.scope_by_root.get(&hit.root_id).cloned() else {
            continue;
        };
        items.push(SemanticHit {
            item: hit.item.clone(),
            score: hit.score,
        });
        candidates.push(SnapshotCandidate {
            root_id: hit.root_id,
            root_scope: scope,
            rel: hit.rel,
            size: hit.size,
            mtime_ns: hit.mtime_ns,
            item: hit.item,
            score: hit.score,
        });
    }
    let search_id = if candidates.is_empty() {
        None
    } else {
        Some(state.embedding.set_search_snapshot(
            ctx.query.clone(),
            ctx.profile.id.clone(),
            ctx.profile.revision,
            ctx.profile.image_key.clone(),
            candidates,
        ))
    };
    Ok(SemanticResult {
        items,
        image_key: ctx.profile.image_key.clone(),
        search_id,
        profile_name: ctx.profile.name.clone(),
        coverage: ctx.coverage,
        skipped_roots: ctx.skipped_roots,
    })
}

/// Semantic search command implementation: validate config, check coverage
/// before any network request, obtain query vector (cache or remote), recall
/// read-only vectors and reassemble verified image metadata.
pub async fn search_semantic(
    state: &AppState,
    models: &LocalModels,
    query: String,
) -> Result<SemanticResult, AppError> {
    let query = query.trim().to_string();
    if query.is_empty() {
        return Err(AppError::new("embeddingQueryEmpty"));
    }
    let state = state.clone();
    let models = models.clone();
    let prep_query = query.clone();
    let prep_state = state.clone();
    let prep = blocking(move || prepare_search(&prep_state, &models, &prep_query)).await?;
    match prep {
        SearchPrep::Empty(result) => Ok(result),
        SearchPrep::Ready(ctx, vector) => {
            let state_finish = state.clone();
            blocking(move || finish_search(&state_finish, ctx, vector)).await
        }
        SearchPrep::Remote(ctx, api_key) => {
            let vector: Arc<[f32]> = remote::embed_text(&ctx.profile.config, &api_key, &ctx.query)
                .await
                .map_err(|failure| failure.error)?
                .into();
            let state_finish = state.clone();
            blocking(move || {
                state_finish
                    .embedding
                    .query_put(&ctx.text_key, &ctx.query, vector.clone());
                finish_search(&state_finish, ctx, vector)
            })
            .await
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticRerankResult {
    pub search_id: String,
    pub items: Vec<SemanticHit>,
    pub reranked_count: usize,
    pub rerank_profile_name: String,
    pub image_key: String,
}

fn candidate_path(root_canonical: &Path, rel: &str) -> Option<PathBuf> {
    if rel.is_empty() || rel.starts_with('/') || rel.contains('\\') {
        return None;
    }
    let rel_path = rel_to_os_path(rel);
    if rel_path.is_absolute()
        || rel_path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return None;
    }
    let path = root_canonical.join(rel_path).canonicalize().ok()?;
    path.starts_with(root_canonical).then_some(path)
}

fn verify_candidate(root_canonical: &Path, candidate: &SnapshotCandidate) -> Option<PathBuf> {
    let path = candidate_path(root_canonical, &candidate.rel)?;
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file()
        || FileFingerprint::from_metadata(&meta)
            != FileFingerprint::from_parts(candidate.size, candidate.mtime_ns)
    {
        return None;
    }
    Some(path)
}

fn rerank_root_rows(state: &AppState) -> Result<HashMap<i64, (String, PathBuf)>, AppError> {
    let rows = state.db.list_root_rows().map_err(AppError::internal)?;
    let mut out = HashMap::new();
    for row in rows {
        let stored = Path::new(&row.path);
        if !state.refresh_root(row.id, stored) {
            continue;
        }
        let Some(path) = state.root_path(row.id) else {
            continue;
        };
        let Ok(canonical) = path.canonicalize() else {
            continue;
        };
        out.insert(row.id, (root_scope(row.id, &row.path), canonical));
    }
    Ok(out)
}

fn validate_rerank_profile_and_grants(
    state: &AppState,
    profile: &RerankProfile,
    candidates: &[SnapshotCandidate],
    roots: &HashMap<i64, (String, PathBuf)>,
) -> Result<usize, AppError> {
    let mut cap: Option<usize> = None;
    let mut seen = HashSet::new();
    for candidate in candidates {
        let Some((scope, _)) = roots.get(&candidate.root_id) else {
            return Err(AppError::new("embeddingSearchExpired"));
        };
        if scope != &candidate.root_scope {
            return Err(AppError::new("embeddingSearchExpired"));
        }
        if !seen.insert(candidate.root_id) {
            continue;
        }
        let max = rerank_grant_max_items(&state.db, profile, scope)?
            .ok_or_else(|| AppError::new("embeddingConsentRequired"))?;
        let max = usize::try_from(max).unwrap_or(0).clamp(1, 50);
        cap = Some(cap.map_or(max, |current| current.min(max)));
    }
    Ok(cap.unwrap_or(0))
}

fn active_embedding_matches(
    state: &AppState,
    snapshot: &crate::embedding::runtime::SearchSnapshotView,
) -> Result<bool, AppError> {
    if !embedding_enabled(&state.db) {
        return Ok(false);
    }
    let Some(profile) = active_profile(&state.db)? else {
        return Ok(false);
    };
    Ok(profile.id == snapshot.profile_id
        && profile.revision == snapshot.profile_revision
        && profile.image_key == snapshot.image_key)
}

struct RerankPrep {
    snapshot: SearchSnapshotView,
    count: usize,
    rerank_id: String,
    rerank_config: RerankProfileConfig,
    rerank_name: String,
    revision: i64,
    origin: String,
    api_key: String,
    images: Vec<PreparedImage>,
    roots: HashMap<i64, (String, PathBuf)>,
}

fn prepare_rerank(state: &AppState, search_id: &str) -> Result<RerankPrep, AppError> {
    let snapshot = state
        .embedding
        .search_snapshot(search_id)
        .ok_or_else(|| AppError::new("embeddingSearchExpired"))?;
    if !active_embedding_matches(state, &snapshot)? {
        return Err(AppError::new("embeddingSearchExpired"));
    }
    let mode = state
        .db
        .get_setting("rerankMode")
        .ok()
        .flatten()
        .unwrap_or_else(|| "off".into());
    if mode != "manual" && mode != "auto" {
        return Err(AppError::new("rerankNotConfigured"));
    }
    let rerank_id = state
        .db
        .get_setting("rerankProfileId")
        .ok()
        .flatten()
        .unwrap_or_default();
    let rerank_id = rerank_id.trim();
    if rerank_id.is_empty() {
        return Err(AppError::new("rerankNotConfigured"));
    }
    let rerank_profile = state
        .db
        .get_rerank_profile(rerank_id)
        .map_err(AppError::internal)?
        .ok_or_else(|| AppError::new("rerankNotConfigured"))?;
    rerank_profile.config.validate()?;
    let origin = rerank_profile.config.origin()?;
    let revision = rerank_profile.revision;

    let top_k = setting_usize(&state.db, "rerankTopK", 30, 5, 50);
    if snapshot.candidates.is_empty() {
        return Err(AppError::new("embeddingSearchExpired"));
    }
    let roots = rerank_root_rows(state)?;
    let initial_len = snapshot.candidates.len().min(top_k);
    let grant_cap = validate_rerank_profile_and_grants(
        state,
        &rerank_profile,
        &snapshot.candidates[..initial_len],
        &roots,
    )?;
    let count = initial_len.min(grant_cap);
    if count == 0 {
        return Err(AppError::new("embeddingConsentRequired"));
    }

    // Verify every selected candidate's path and fingerprint before decoding.
    let mut paths = Vec::with_capacity(count);
    for candidate in &snapshot.candidates[..count] {
        let Some((scope, root_canonical)) = roots.get(&candidate.root_id) else {
            return Err(AppError::new("embeddingSearchExpired"));
        };
        if scope != &candidate.root_scope {
            return Err(AppError::new("embeddingSearchExpired"));
        }
        let Some(path) = verify_candidate(root_canonical, candidate) else {
            return Err(AppError::new("embeddingSearchExpired"));
        };
        paths.push(path);
    }

    let effective = rerank_profile.config.effective_template();
    let budget_mb = state
        .db
        .get_cache_settings()
        .map(|s| s.decode_memory_budget_mb)
        .unwrap_or(1024)
        .max(64);
    let budget = DecodeBudget::new(u64::from(budget_mb) * 1024 * 1024);
    let max_side = effective.defaults.max_side;
    let format = effective.defaults.format.clone();
    let quality = effective.defaults.quality;
    let images: Vec<PreparedImage> = snapshot.candidates[..count]
        .par_iter()
        .enumerate()
        .map(|(index, candidate)| -> Result<PreparedImage, AppError> {
            let image = prepare_image(&paths[index], &budget, max_side, &format, quality)?;
            // Re-verify after reading: the file must not have changed while preparing.
            let Some((_, root_canonical)) = roots.get(&candidate.root_id) else {
                return Err(AppError::new("embeddingSearchExpired"));
            };
            if verify_candidate(root_canonical, candidate).is_none() {
                return Err(AppError::new("embeddingSearchExpired"));
            }
            Ok(image)
        })
        .collect::<Result<Vec<_>, AppError>>()?;

    // Re-check snapshot, active embedding profile, rerank profile and grants
    // immediately before sending. Unauthorized or stale requests send nothing.
    if !state.embedding.search_snapshot_exists(search_id)
        || !active_embedding_matches(state, &snapshot)?
    {
        return Err(AppError::new("embeddingSearchExpired"));
    }
    let current_rerank = state
        .db
        .get_rerank_profile(rerank_id)
        .map_err(AppError::internal)?
        .ok_or_else(|| AppError::new("embeddingTargetChanged"))?;
    if current_rerank.revision != revision || current_rerank.config.origin()? != origin {
        return Err(AppError::new("embeddingTargetChanged"));
    }
    let grant_cap = validate_rerank_profile_and_grants(
        state,
        &current_rerank,
        &snapshot.candidates[..count],
        &roots,
    )?;
    if grant_cap < count {
        return Err(AppError::new("embeddingConsentRequired"));
    }
    let api_key = secrets::get(&rerank_profile_secret_account(rerank_id))?
        .filter(|key| !key.is_empty())
        .ok_or_else(|| AppError::new("embeddingApiKeyMissing"))?;

    if mode == "auto" && !state.embedding.mark_auto_rerank(search_id) {
        return if state.embedding.search_snapshot_exists(search_id) {
            Err(AppError::new("rerankAlreadyAttempted"))
        } else {
            Err(AppError::new("embeddingSearchExpired"))
        };
    }

    Ok(RerankPrep {
        snapshot,
        count,
        rerank_id: rerank_id.to_string(),
        rerank_config: current_rerank.config,
        rerank_name: rerank_profile.name,
        revision,
        origin,
        api_key,
        images,
        roots,
    })
}

fn rerank_finish(
    state: &AppState,
    search_id: &str,
    prep: RerankPrep,
    scores: Vec<f32>,
) -> Result<SemanticRerankResult, AppError> {
    // Discard late responses after a new query, revoke or target change.
    if !state.embedding.search_snapshot_exists(search_id)
        || !active_embedding_matches(state, &prep.snapshot)?
    {
        return Err(AppError::new("embeddingSearchExpired"));
    }
    let latest_rerank = state
        .db
        .get_rerank_profile(&prep.rerank_id)
        .map_err(AppError::internal)?
        .ok_or_else(|| AppError::new("embeddingTargetChanged"))?;
    if latest_rerank.revision != prep.revision || latest_rerank.config.origin()? != prep.origin {
        return Err(AppError::new("embeddingTargetChanged"));
    }
    validate_rerank_profile_and_grants(
        state,
        &latest_rerank,
        &prep.snapshot.candidates[..prep.count],
        &prep.roots,
    )?;

    let RerankPrep {
        snapshot,
        count,
        rerank_name,
        ..
    } = prep;
    let mut ranked: Vec<(usize, f32)> = scores.iter().copied().enumerate().collect();
    ranked.sort_by(|(ia, sa), (ib, sb)| {
        sb.partial_cmp(sa)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| ia.cmp(ib))
    });
    let mut items = Vec::with_capacity(snapshot.candidates.len());
    for (index, score) in ranked {
        items.push(hit_from(&snapshot.candidates[index], score));
    }
    for candidate in &snapshot.candidates[count..] {
        items.push(hit_from(candidate, candidate.score));
    }
    Ok(SemanticRerankResult {
        search_id: search_id.to_string(),
        items,
        reranked_count: count,
        rerank_profile_name: rerank_name,
        image_key: snapshot.image_key,
    })
}

/// Rerank the current short-lived search snapshot. Only backend-issued search
/// ids are accepted; candidates are re-authorized, re-verified and re-read
/// after grants pass. On any failure the caller keeps the recall order.
pub async fn rerank_semantic(
    state: &AppState,
    search_id: String,
) -> Result<SemanticRerankResult, AppError> {
    let state = state.clone();
    let prepare_state = state.clone();
    let prepare_id = search_id.clone();
    let prep = blocking(move || prepare_rerank(&prepare_state, &prepare_id)).await?;
    let scores = remote::rerank_images(
        &prep.rerank_config,
        &prep.api_key,
        &prep.snapshot.query,
        &prep.images,
    )
    .await
    .map_err(|failure| failure.error)?;
    let finish_state = state;
    blocking(move || rerank_finish(&finish_state, &search_id, prep, scores)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::embedding::catalog::find_embedding_preset;
    use crate::embedding::profile::{
        set_grant_for_root, EmbeddingProfileConfig, EmbeddingProfileInput, RerankProfileConfig,
        RerankProfileInput,
    };

    fn candidate(root_id: i64, scope: &str, rel: &str) -> SnapshotCandidate {
        SnapshotCandidate {
            root_id,
            root_scope: scope.to_string(),
            rel: rel.to_string(),
            size: 10,
            mtime_ns: 20,
            item: ImageItem {
                root_id,
                rel: rel.to_string(),
                name: rel.to_string(),
                ext: "jpg".into(),
                size: 10,
                mtime: 0,
                mtime_rem_ns: 20,
                width: Some(10),
                height: Some(10),
                has_thumb: false,
                thumb_version: 0,
            },
            score: 0.8,
        }
    }

    #[test]
    fn rerank_checks_snapshot_profile_and_grants_before_reading_files() {
        let dir = tempfile::tempdir().unwrap();
        let root_dir = dir.path().join("library");
        std::fs::create_dir_all(&root_dir).unwrap();
        let db = AppDb::open(&dir.path().join("app.db")).unwrap();
        let root_id = db
            .insert_root(&root_dir.to_string_lossy(), "library", 1)
            .unwrap();
        let scope = root_scope(root_id, &root_dir.to_string_lossy());
        let embedding_config = EmbeddingProfileConfig::from_preset(
            find_embedding_preset("siliconflow-qwen3-vl-embedding-8b").unwrap(),
        );
        let embedding = db
            .save_embedding_profile(EmbeddingProfileInput {
                id: None,
                name: "Embed".into(),
                config: embedding_config,
            })
            .unwrap()
            .profile;
        db.set_setting("embeddingEnabled", "true").unwrap();
        db.set_setting("embeddingProfileId", &embedding.id).unwrap();
        db.set_setting("rerankMode", "off").unwrap();
        let state = AppState::new(db).unwrap();
        let search_id = state.embedding.set_search_snapshot(
            "cat".into(),
            embedding.id.clone(),
            embedding.revision,
            embedding.image_key.clone(),
            vec![candidate(root_id, &scope, "missing.jpg")],
        );

        assert_eq!(
            tauri::async_runtime::block_on(rerank_semantic(&state, search_id.clone()))
                .unwrap_err()
                .code,
            "rerankNotConfigured"
        );

        let rerank_preset = crate::embedding::catalog::catalog()
            .rerank_presets
            .into_iter()
            .next()
            .unwrap();
        let rerank = state
            .db
            .save_rerank_profile(RerankProfileInput {
                id: None,
                name: "Rerank".into(),
                config: RerankProfileConfig::from_template(rerank_preset.template),
            })
            .unwrap()
            .profile;
        state.db.set_setting("rerankProfileId", &rerank.id).unwrap();
        state.db.set_setting("rerankMode", "manual").unwrap();

        // Missing rerank grant stops before touching the (missing) candidate file.
        assert_eq!(
            tauri::async_runtime::block_on(rerank_semantic(&state, search_id.clone()))
                .unwrap_err()
                .code,
            "embeddingConsentRequired"
        );
        set_grant_for_root(
            &state.db,
            &rerank.id,
            rerank.revision,
            "rerank",
            &scope,
            true,
            Some(5),
        )
        .unwrap();
        // With consent, the replaced/missing candidate is detected without sending.
        assert_eq!(
            tauri::async_runtime::block_on(rerank_semantic(&state, search_id))
                .unwrap_err()
                .code,
            "embeddingSearchExpired"
        );
        // Unknown/expired search ids are rejected outright.
        assert_eq!(
            tauri::async_runtime::block_on(rerank_semantic(&state, "nope".into()))
                .unwrap_err()
                .code,
            "embeddingSearchExpired"
        );
    }
}
