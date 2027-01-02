pub mod catalog;
pub mod diagnostics;
pub mod eval;
pub mod index;
pub mod job;
pub mod local;
pub mod preprocess;
pub mod profile;
pub mod remote;
pub mod runtime;
pub mod search;
pub mod secrets;
pub mod template;
pub mod vector_cache;

use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::embedding::catalog::{catalog, EmbeddingPresetInfo, RerankPresetInfo};
use crate::embedding::diagnostics::{export_failures, list_failures, FailureExport, FailureList};
use crate::embedding::eval::QualityVerificationArtifact;
use crate::embedding::index::{coverage_readonly, space_list, SpaceInfo};
use crate::embedding::local::{LocalModels, LocalPackView};
use crate::embedding::profile::{
    root_scope, EmbeddingProfile, EmbeddingProfileInput, GrantInfo, ProfileVerification,
    RerankProfile, RerankProfileInput, SaveProfileResult, SaveRerankProfileResult, SavedTemplate,
};
use crate::embedding::remote::{RerankTestResult, TestResult};
use crate::embedding::search::{SemanticRerankResult, SemanticResult};
use crate::error::AppError;
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddingJobTarget {
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub revision: Option<i64>,
    pub image_key: String,
    #[serde(default)]
    pub trigger: Option<String>,
    #[serde(default)]
    pub update_id: Option<String>,
    /// Optional single-image retry filter (relative path within the root).
    #[serde(default)]
    pub rel: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeySaveResult {
    pub persisted: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddingCatalogResponse {
    pub embedding_presets: Vec<EmbeddingPresetInfo>,
    pub rerank_presets: Vec<RerankPresetInfo>,
    pub local_packs: Vec<LocalPackView>,
    pub profiles: Vec<EmbeddingProfile>,
    pub rerank_profiles: Vec<RerankProfile>,
    pub saved_templates: Vec<SavedTemplate>,
    pub grants: Vec<GrantInfo>,
    pub verifications: Vec<ProfileVerification>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RootEmbeddingStats {
    pub root_id: i64,
    pub scope: String,
    pub available: bool,
    pub total: u64,
    pub usable: u64,
    pub pending: u64,
    pub failed: u64,
    pub refresh_failed: u64,
    pub old_spaces: Vec<SpaceInfo>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddingStats {
    pub profile_id: Option<String>,
    pub profile_name: Option<String>,
    pub image_key: Option<String>,
    pub dim: Option<u32>,
    pub roots: Vec<RootEmbeddingStats>,
}

#[tauri::command]
pub fn list_embedding_catalog(
    state: State<'_, AppState>,
    models: State<'_, LocalModels>,
) -> Result<EmbeddingCatalogResponse, AppError> {
    let profiles = state
        .db
        .list_embedding_profiles()
        .map_err(AppError::internal)?;
    let rerank_profiles = state
        .db
        .list_rerank_profiles()
        .map_err(AppError::internal)?;
    let saved_templates = state
        .db
        .list_saved_templates(None)
        .map_err(AppError::internal)?;
    let mut grants = Vec::new();
    let mut verifications = Vec::with_capacity(profiles.len());
    for profile in &profiles {
        grants.extend(
            state
                .db
                .list_embedding_grants(&profile.id)
                .map_err(AppError::internal)?,
        );
        verifications.push(state.db.profile_verification(profile)?);
    }
    for profile in &rerank_profiles {
        grants.extend(
            state
                .db
                .list_embedding_grants(&profile.id)
                .map_err(AppError::internal)?,
        );
    }
    let raw = catalog();
    let local_packs = raw
        .local_packs
        .iter()
        .map(|pack| models.view(pack))
        .collect();
    Ok(EmbeddingCatalogResponse {
        embedding_presets: raw.embedding_presets,
        rerank_presets: raw.rerank_presets,
        local_packs,
        profiles,
        rerank_profiles,
        saved_templates,
        grants,
        verifications,
    })
}

fn persist_endpoint_verification(
    state: &AppState,
    input: &EmbeddingProfileInput,
    summary: serde_json::Value,
) -> Result<(), AppError> {
    let Some(id) = input.id.as_deref() else {
        return Ok(());
    };
    let Some(saved) = state
        .db
        .get_embedding_profile(id)
        .map_err(AppError::internal)?
    else {
        return Ok(());
    };
    // Only persist when the tested configuration still matches the saved
    // profile; a successful probe of unsaved edits must not mark the saved
    // profile as endpoint-verified.
    if saved.config.endpoint_hash()? != input.config.endpoint_hash()? {
        return Ok(());
    }
    state
        .db
        .record_endpoint_verification(id, &input.config, &summary)?;
    Ok(())
}

/// Return the three-state verification status for one embedding profile.
#[tauri::command]
pub fn get_embedding_verification(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<Option<ProfileVerification>, AppError> {
    state
        .db
        .get_profile_verification(&profile_id)
        .map_err(AppError::internal)
}

/// Import a quality verification artifact produced by `semantic-eval` after
/// checking that its configuration fingerprint still matches the profile.
/// Endpoint success never calls this; only an offline dataset evaluation can
/// mark a profile as quality-verified.
#[tauri::command]
pub fn import_embedding_verification(
    state: State<'_, AppState>,
    profile_id: String,
    artifact: QualityVerificationArtifact,
) -> Result<ProfileVerification, AppError> {
    state
        .db
        .record_quality_verification(&profile_id, &artifact)?;
    state
        .db
        .get_profile_verification(&profile_id)
        .map_err(AppError::internal)?
        .ok_or_else(|| AppError::new("profileNotFound"))
}

fn builtin_local_pack(pack_id: &str) -> Result<local::LocalPackManifest, AppError> {
    catalog()
        .local_packs
        .into_iter()
        .find(|pack| pack.id == pack_id)
        .ok_or_else(|| AppError::new("embeddingModelNotFound"))
}

#[tauri::command]
pub async fn download_embedding_model(
    app: AppHandle,
    models: State<'_, LocalModels>,
    pack_id: String,
) -> Result<(), AppError> {
    let pack = builtin_local_pack(&pack_id)?;
    models.install(app, pack).await
}

#[tauri::command]
pub fn cancel_embedding_model_download(models: State<'_, LocalModels>) {
    models.cancel();
}

#[tauri::command]
pub fn remove_embedding_model(
    app: AppHandle,
    state: State<'_, AppState>,
    models: State<'_, LocalModels>,
    pack_id: String,
) -> Result<(), AppError> {
    let pack = builtin_local_pack(&pack_id)?;
    if let Some(running) = state.jobs.status() {
        if running.mode.starts_with("embed") {
            let busy = running
                .target
                .as_ref()
                .and_then(|target| target.profile_id.as_deref())
                .and_then(|id| state.db.get_embedding_profile(id).ok().flatten())
                .and_then(|profile| profile.config.local_pack)
                .is_some_and(|local_pack| local_pack.id == pack_id);
            if busy {
                return Err(AppError::new("embeddingModelBusy"));
            }
        }
    }
    state.embedding.clear_local_engine();
    state.embedding.clear_search();
    models.remove(&pack)?;
    let _ = app.emit(local::EVENT_MODELS_CHANGED, ());
    Ok(())
}

#[tauri::command]
pub fn save_embedding_profile(
    state: State<'_, AppState>,
    input: EmbeddingProfileInput,
) -> Result<SaveProfileResult, AppError> {
    let result = state.db.save_embedding_profile(input)?;
    if result.image_key_changed || result.text_key_changed {
        state.embedding.clear_query_cache();
        state.embedding.clear_search();
    }
    if result.image_key_changed {
        state.embedding.vectors.clear();
    }
    Ok(result)
}

#[tauri::command]
pub fn delete_embedding_profile(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    state.db.delete_embedding_profile(&id)?;
    let active = state
        .db
        .get_setting("embeddingProfileId")
        .map_err(AppError::internal)?
        .unwrap_or_default();
    if active == id {
        state
            .db
            .set_setting("embeddingProfileId", "")
            .map_err(AppError::internal)?;
        state
            .db
            .set_setting("embeddingEnabled", "false")
            .map_err(AppError::internal)?;
    }
    if let Some(running) = state.jobs.status() {
        if running.mode.starts_with("embed")
            && running
                .target
                .as_ref()
                .and_then(|target| target.profile_id.as_deref())
                == Some(id.as_str())
        {
            state.jobs.cancel();
        }
    }
    state.embedding.release_all();
    Ok(())
}

#[tauri::command]
pub fn set_embedding_api_key(
    state: State<'_, AppState>,
    profile_id: String,
    key: String,
) -> Result<ApiKeySaveResult, AppError> {
    if state
        .db
        .get_embedding_profile(&profile_id)
        .map_err(AppError::internal)?
        .is_none()
    {
        return Err(AppError::new("profileNotFound"));
    }
    if key.trim().is_empty() {
        return Err(AppError::new("embeddingApiKeyMissing"));
    }
    let persisted = secrets::set(&profile::profile_secret_account(&profile_id), &key)?;
    state.embedding.clear_query_cache();
    Ok(ApiKeySaveResult { persisted })
}

#[tauri::command]
pub fn clear_embedding_api_key(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<(), AppError> {
    secrets::delete(&profile::profile_secret_account(&profile_id))?;
    state.embedding.clear_query_cache();
    Ok(())
}

#[tauri::command]
pub async fn test_embedding_profile(
    state: State<'_, AppState>,
    models: State<'_, LocalModels>,
    input: EmbeddingProfileInput,
    api_key: Option<String>,
) -> Result<TestResult, AppError> {
    input.config.validate()?;
    if input.config.is_local() {
        let pack = input.config.local_pack.as_ref().ok_or_else(|| {
            AppError::with_detail("invalidEmbeddingTemplate", "localPackRequired")
        })?;
        let dir = models
            .installed_dir(pack)
            .ok_or_else(|| AppError::new("embeddingModelNotInstalled"))?;
        let engine = state.embedding.local_engine(pack, &dir)?;
        let tensor = local::probe_local_tensor(&pack.preprocess)?;
        let started = Instant::now();
        engine.embed_image_tensor(&tensor)?;
        let image_ms = started.elapsed().as_millis() as u64;
        let started = Instant::now();
        let query = local::local_query_text(pack, &input.config.query_instruction, "sample query");
        engine.embed_text(&query)?;
        let text_ms = started.elapsed().as_millis() as u64;
        let result = TestResult {
            dim: pack.dim,
            origin: format!("local:{}", pack.id),
            image_ms,
            text_ms,
        };
        let summary = serde_json::json!({
            "kind": "local",
            "dim": result.dim,
            "origin": result.origin,
            "imageMs": result.image_ms,
            "textMs": result.text_ms,
            "scope": "endpoint",
        });
        persist_endpoint_verification(&state, &input, summary)?;
        return Ok(result);
    }
    let key = match api_key.filter(|value| !value.is_empty()) {
        Some(key) => key,
        None => {
            let id = input
                .id
                .as_deref()
                .ok_or_else(|| AppError::new("embeddingApiKeyMissing"))?;
            secrets::get(&profile::profile_secret_account(id))?
                .ok_or_else(|| AppError::new("embeddingApiKeyMissing"))?
        }
    };
    let result = remote::test_profile(&input.config, &key)
        .await
        .map_err(|failure| failure.error)?;
    let summary = serde_json::json!({
        "kind": "remote",
        "dim": result.dim,
        "origin": result.origin,
        "imageMs": result.image_ms,
        "textMs": result.text_ms,
        "scope": "endpoint",
    });
    persist_endpoint_verification(&state, &input, summary)?;
    Ok(result)
}

#[tauri::command]
pub fn save_rerank_profile(
    state: State<'_, AppState>,
    input: RerankProfileInput,
) -> Result<SaveRerankProfileResult, AppError> {
    let result = state.db.save_rerank_profile(input)?;
    if result.revision_changed {
        state.embedding.clear_search();
    }
    Ok(result)
}

#[tauri::command]
pub fn delete_rerank_profile(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    state.db.delete_rerank_profile(&id)?;
    let active = state
        .db
        .get_setting("rerankProfileId")
        .map_err(AppError::internal)?
        .unwrap_or_default();
    if active == id {
        state
            .db
            .set_setting("rerankProfileId", "")
            .map_err(AppError::internal)?;
        state
            .db
            .set_setting("rerankMode", "off")
            .map_err(AppError::internal)?;
    }
    state.embedding.clear_search();
    Ok(())
}

#[tauri::command]
pub fn set_rerank_api_key(
    state: State<'_, AppState>,
    profile_id: String,
    key: String,
) -> Result<ApiKeySaveResult, AppError> {
    if state
        .db
        .get_rerank_profile(&profile_id)
        .map_err(AppError::internal)?
        .is_none()
    {
        return Err(AppError::new("profileNotFound"));
    }
    if key.trim().is_empty() {
        return Err(AppError::new("embeddingApiKeyMissing"));
    }
    let persisted = secrets::set(&profile::rerank_profile_secret_account(&profile_id), &key)?;
    state.embedding.clear_search();
    Ok(ApiKeySaveResult { persisted })
}

#[tauri::command]
pub fn clear_rerank_api_key(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<(), AppError> {
    secrets::delete(&profile::rerank_profile_secret_account(&profile_id))?;
    state.embedding.clear_search();
    Ok(())
}

#[tauri::command]
pub async fn test_rerank_profile(
    input: RerankProfileInput,
    api_key: Option<String>,
) -> Result<RerankTestResult, AppError> {
    input.config.validate()?;
    let key = match api_key.filter(|value| !value.is_empty()) {
        Some(key) => key,
        None => {
            let id = input
                .id
                .as_deref()
                .ok_or_else(|| AppError::new("embeddingApiKeyMissing"))?;
            secrets::get(&profile::rerank_profile_secret_account(id))?
                .filter(|value| !value.is_empty())
                .ok_or_else(|| AppError::new("embeddingApiKeyMissing"))?
        }
    };
    remote::test_rerank_profile(&input.config, &key)
        .await
        .map_err(|failure| failure.error)
}

#[tauri::command]
pub fn set_embedding_grant(
    state: State<'_, AppState>,
    profile_id: String,
    revision: i64,
    purpose: String,
    root_scope: String,
    allow: bool,
    max_items: Option<i64>,
) -> Result<(), AppError> {
    profile::set_grant_for_root(
        &state.db,
        &profile_id,
        revision,
        &purpose,
        &root_scope,
        allow,
        max_items,
    )?;
    if purpose == "query" && !allow {
        state.embedding.clear_query_cache();
    }
    if !allow {
        state.embedding.clear_search();
    }
    Ok(())
}

#[tauri::command]
pub async fn embedding_stats(
    state: State<'_, AppState>,
    profile_id: Option<String>,
) -> Result<EmbeddingStats, AppError> {
    let active_id = profile_id
        .or_else(|| state.db.get_setting("embeddingProfileId").ok().flatten())
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty());
    let profile = match &active_id {
        Some(id) => state
            .db
            .get_embedding_profile(id)
            .map_err(AppError::internal)?,
        None => None,
    };
    let rows = state.db.list_root_rows().map_err(AppError::internal)?;
    // Resolve paths on the command thread, then scan per-root indexes on the
    // blocking pool: large libraries must not stall the async runtime.
    let mut targets = Vec::with_capacity(rows.len());
    for row in &rows {
        let stored = Path::new(&row.path);
        let available = state.refresh_root(row.id, stored);
        let root_path = if available {
            state.root_path(row.id)
        } else {
            None
        };
        targets.push((row.id, root_scope(row.id, &row.path), root_path));
    }
    let profile_id = profile.as_ref().map(|p| p.id.clone());
    let profile_name = profile.as_ref().map(|p| p.name.clone());
    let image_key = profile.as_ref().map(|p| p.image_key.clone());
    let dim = profile.as_ref().map(|p| p.config.dim);
    tauri::async_runtime::spawn_blocking(move || {
        let mut roots = Vec::with_capacity(targets.len());
        for (root_id, scope, root_path) in targets {
            let mut stat = RootEmbeddingStats {
                root_id,
                scope,
                available: root_path.is_some(),
                total: 0,
                usable: 0,
                pending: 0,
                failed: 0,
                refresh_failed: 0,
                old_spaces: Vec::new(),
            };
            if let Some(path) = &root_path {
                let spaces = space_list(path);
                if let (Some(image_key), Some(dim)) = (&image_key, dim) {
                    let coverage = coverage_readonly(path, image_key, dim);
                    stat.total = coverage.total;
                    stat.usable = coverage.usable;
                    stat.pending = coverage.pending;
                    stat.failed = coverage.failed;
                    stat.refresh_failed = coverage.refresh_failed;
                    stat.old_spaces = spaces
                        .into_iter()
                        .filter(|space| space.image_key != *image_key)
                        .collect();
                } else {
                    stat.old_spaces = spaces;
                }
            }
            roots.push(stat);
        }
        Ok::<_, AppError>(EmbeddingStats {
            profile_id,
            profile_name,
            image_key,
            dim,
            roots,
        })
    })
    .await
    .map_err(AppError::internal)?
}

#[tauri::command]
pub async fn search_semantic(
    state: State<'_, AppState>,
    models: State<'_, LocalModels>,
    query: String,
) -> Result<SemanticResult, AppError> {
    search::search_semantic(&state, &models, query).await
}

#[tauri::command]
pub async fn rerank_semantic(
    state: State<'_, AppState>,
    search_id: String,
) -> Result<SemanticRerankResult, AppError> {
    search::rerank_semantic(&state, search_id).await
}

#[tauri::command]
pub async fn list_embedding_failures(
    state: State<'_, AppState>,
    root_id: i64,
    profile_id: Option<String>,
    limit: Option<u32>,
    offset: Option<u32>,
) -> Result<FailureList, AppError> {
    let (path, _profile_id, image_key) = failure_scope(&state, root_id, profile_id)?;
    let limit = limit.unwrap_or(500) as usize;
    let offset = offset.unwrap_or(0) as usize;
    tauri::async_runtime::spawn_blocking(move || list_failures(&path, &image_key, limit, offset))
        .await
        .map_err(AppError::internal)
}

#[tauri::command]
pub async fn export_embedding_failures(
    state: State<'_, AppState>,
    root_id: i64,
    profile_id: Option<String>,
) -> Result<FailureExport, AppError> {
    let (path, profile_id, image_key) = failure_scope(&state, root_id, profile_id)?;
    tauri::async_runtime::spawn_blocking(move || {
        export_failures(&path, root_id, &profile_id, &image_key)
    })
    .await
    .map_err(AppError::internal)
}

/// Resolve the root path and vector-space key used by failure diagnostics.
fn failure_scope(
    state: &AppState,
    root_id: i64,
    profile_id: Option<String>,
) -> Result<(std::path::PathBuf, String, String), AppError> {
    let active_id = profile_id
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty())
        .or_else(|| {
            state
                .db
                .get_setting("embeddingProfileId")
                .ok()
                .flatten()
                .map(|id| id.trim().to_string())
                .filter(|id| !id.is_empty())
        })
        .ok_or_else(|| AppError::new("profileNotFound"))?;
    let profile = state
        .db
        .get_embedding_profile(&active_id)
        .map_err(AppError::internal)?
        .ok_or_else(|| AppError::new("profileNotFound"))?;
    let root = state
        .root_path(root_id)
        .ok_or_else(|| AppError::new("folderNotFound"))?;
    Ok((root, profile.id, profile.image_key))
}

#[tauri::command]
pub fn clear_semantic_search(state: State<'_, AppState>, search_id: Option<String>) {
    match search_id.filter(|id| !id.is_empty()) {
        Some(id) => state.embedding.clear_search_if(&id),
        None => state.embedding.clear_search(),
    }
}

#[tauri::command]
pub fn save_embedding_template(
    state: State<'_, AppState>,
    id: Option<String>,
    kind: String,
    name: String,
    template_json: String,
) -> Result<SavedTemplate, AppError> {
    if kind == "embedding" {
        let template: template::EmbeddingTemplate = serde_json::from_str(&template_json)
            .map_err(|e| AppError::with_detail("invalidEmbeddingTemplate", format!("json:{e}")))?;
        template::validate_embedding_template(&template)
            .map_err(|e| AppError::with_detail("invalidEmbeddingTemplate", e))?;
    } else if kind == "rerank" {
        let template: template::RerankTemplate = serde_json::from_str(&template_json)
            .map_err(|e| AppError::with_detail("invalidEmbeddingTemplate", format!("json:{e}")))?;
        template
            .validate()
            .map_err(|e| AppError::with_detail("invalidEmbeddingTemplate", e))?;
    }
    state
        .db
        .save_template(id.as_deref(), &kind, &name, &template_json)
        .map_err(AppError::internal)
}

#[tauri::command]
pub fn delete_embedding_template(state: State<'_, AppState>, id: String) -> Result<(), AppError> {
    state
        .db
        .delete_saved_template(&id)
        .map_err(AppError::internal)
}

/// Apply one setting change that affects embedding caches. Called from the
/// generic settings commands without exposing secrets.
pub fn on_setting_changed(state: &AppState, key: &str, value: &str) {
    match key {
        "embeddingEnabled" => {
            if value != "true" {
                state.embedding.release_all();
            }
        }
        "embeddingProfileId" => {
            state.embedding.clear_query_cache();
            state.embedding.clear_search();
        }
        "rerankProfileId" | "rerankMode" => {
            state.embedding.clear_search();
        }
        "rerankTopK" => {}
        "embeddingQueryCacheSize" => {
            let capacity = value.parse::<usize>().unwrap_or(128).min(512);
            state.embedding.configure_query_cache(capacity);
        }
        "embeddingMemoryMiB" => {
            if let Ok(mib) = value.parse::<u32>() {
                state.embedding.vectors.set_budget_mib(mib.clamp(64, 4096));
            }
        }
        _ => {}
    }
}
