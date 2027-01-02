use anyhow::Result;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[cfg(test)]
use crate::db::RootRow;
use crate::db::{now_ms, AppDb};
use crate::embedding::local::LocalPackManifest;
use crate::embedding::secrets;
use crate::embedding::template::{
    normalize_origin, validate_embedding_template, EmbeddingDefaults, EmbeddingTemplate,
    RerankDefaults, RerankTemplate,
};
use crate::error::AppError;

fn default_kind() -> String {
    "remote".into()
}

pub const DEFAULT_MIN_SIMILARITY: f32 = 0.36;

fn default_min_similarity() -> Option<f32> {
    Some(DEFAULT_MIN_SIMILARITY)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddingProfileConfig {
    /// "remote" | "local"
    #[serde(default = "default_kind")]
    pub kind: String,
    /// "preset" | "custom" | "local"
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub preset_id: Option<String>,
    pub template: EmbeddingTemplate,
    pub model: String,
    pub deployment_revision: String,
    pub dim: u32,
    #[serde(default)]
    pub query_instruction: String,
    #[serde(default)]
    pub doc_instruction: String,
    pub max_side: u32,
    pub format: String,
    pub quality: u8,
    #[serde(default = "default_min_similarity")]
    pub min_similarity: Option<f32>,
    /// Snapshot of the built-in local ONNX pack (only for `kind = "local"`).
    #[serde(default)]
    pub local_pack: Option<LocalPackManifest>,
}

impl EmbeddingProfileConfig {
    #[cfg(test)]
    pub fn from_preset(template: EmbeddingTemplate) -> Self {
        let defaults = &template.defaults;
        Self {
            kind: "remote".into(),
            source: "preset".into(),
            preset_id: Some(template.id.clone()),
            model: template.model.clone(),
            deployment_revision: template.deployment_revision.clone(),
            dim: defaults.dim,
            query_instruction: defaults.query_instruction.clone(),
            doc_instruction: defaults.doc_instruction.clone(),
            max_side: defaults.max_side,
            format: defaults.format.clone(),
            quality: defaults.quality,
            min_similarity: Some(DEFAULT_MIN_SIMILARITY),
            local_pack: None,
            template,
        }
    }

    pub fn is_local(&self) -> bool {
        self.kind == "local"
    }

    /// Effective template after applying profile overrides.
    pub fn effective_template(&self) -> EmbeddingTemplate {
        let mut template = self.template.clone();
        template.model = self.model.clone();
        template.deployment_revision = self.deployment_revision.clone();
        template.defaults = EmbeddingDefaults {
            dim: self.dim,
            query_instruction: self.query_instruction.clone(),
            doc_instruction: self.doc_instruction.clone(),
            max_side: self.max_side,
            format: self.format.clone(),
            quality: self.quality,
        };
        template
    }

    fn local_pack_ref(&self) -> Result<&LocalPackManifest, AppError> {
        self.local_pack
            .as_ref()
            .ok_or_else(|| AppError::with_detail("invalidEmbeddingTemplate", "localPackRequired"))
    }

    pub fn validate(&self) -> Result<(), AppError> {
        if !matches!(self.kind.as_str(), "remote" | "local") {
            return Err(AppError::with_detail(
                "invalidEmbeddingTemplate",
                "invalidKind",
            ));
        }
        if self.is_local() {
            let pack = self.local_pack_ref()?;
            pack.validate()
                .map_err(|reason| AppError::with_detail("invalidEmbeddingTemplate", reason))?;
            if self.dim != pack.dim {
                return Err(AppError::with_detail(
                    "invalidEmbeddingTemplate",
                    "invalidDimension",
                ));
            }
            if self.model != pack.id || self.deployment_revision != pack.version {
                return Err(AppError::with_detail(
                    "invalidEmbeddingTemplate",
                    "localPackMismatch",
                ));
            }
        } else {
            let template = self.effective_template();
            validate_embedding_template(&template)
                .map_err(|reason| AppError::with_detail("invalidEmbeddingTemplate", reason))?;
        }
        if let Some(value) = self.min_similarity {
            if !value.is_finite() || !(-1.0..=1.0).contains(&value) {
                return Err(AppError::with_detail(
                    "invalidEmbeddingTemplate",
                    "invalidMinSimilarity",
                ));
            }
        }
        Ok(())
    }

    pub fn origin(&self) -> Result<String, AppError> {
        if self.is_local() {
            let pack = self.local_pack_ref()?;
            return Ok(format!("local://{}/{}", pack.id, pack.version));
        }
        normalize_origin(&self.template.request.url)
            .map_err(|e| AppError::with_detail("embeddingEndpointForbidden", e))
    }

    fn local_pair_id(&self, pack: &LocalPackManifest) -> Result<String> {
        let files: Vec<serde_json::Value> = pack
            .files
            .iter()
            .map(|file| {
                serde_json::json!({
                    "name": file.name,
                    "size": file.size,
                    "sha256": file.sha256,
                })
            })
            .collect();
        Ok(hash_json(&serde_json::json!({
            "v": 1,
            "backend": "local",
            "packId": pack.id,
            "version": pack.version,
            "pairing": "text-image-v1",
            "dim": self.dim,
            "files": files,
            "output": {"normalize": "l2", "dtype": "f16"}
        })))
    }

    pub fn image_key(&self) -> Result<String> {
        if self.is_local() {
            let pack = self.local_pack_ref()?;
            let pair = self.local_pair_id(pack)?;
            return Ok(hash_json(&serde_json::json!({
                "v": 1,
                "pairId": pair,
                "preprocess": &pack.preprocess,
            })));
        }
        let origin = self.origin()?;
        let pair = pair_id(self, &origin)?;
        let template = self.effective_template();
        let request = &template.request;
        // Only instruction placeholders actually present in the body affect the result.
        let doc_instruction = crate::embedding::template::placeholders(&request.image_body)
            .unwrap_or_default()
            .contains(crate::embedding::template::INSTRUCTION)
            .then_some(self.doc_instruction.as_str());
        Ok(hash_json(&serde_json::json!({
            "v": 1,
            "pairId": pair,
            "request": request_side(&request.url, &request.headers, &request.image_body),
            "instruction": doc_instruction,
            "image": {"version": 1, "maxSide": self.max_side, "format": self.format, "quality": self.quality}
        })))
    }

    pub fn text_key(&self) -> Result<String> {
        if self.is_local() {
            let pack = self.local_pack_ref()?;
            let pair = self.local_pair_id(pack)?;
            let uses_instruction = pack.instruction_aware
                && (pack.query_template.contains("{instruction}")
                    || pack.query_template.is_empty());
            return Ok(hash_json(&serde_json::json!({
                "v": 1,
                "pairId": pair,
                "tokenizer": &pack.tokenizer,
                "instructionAware": pack.instruction_aware,
                "queryTemplate": if pack.instruction_aware { Some(pack.query_template.as_str()) } else { None },
                "instruction": if uses_instruction { Some(self.query_instruction.as_str()) } else { None },
            })));
        }
        let origin = self.origin()?;
        let pair = pair_id(self, &origin)?;
        let template = self.effective_template();
        let request = &template.request;
        let query_instruction = crate::embedding::template::placeholders(&request.text_body)
            .unwrap_or_default()
            .contains(crate::embedding::template::INSTRUCTION)
            .then_some(self.query_instruction.as_str());
        Ok(hash_json(&serde_json::json!({
            "v": 1,
            "pairId": pair,
            "request": request_side(&request.url, &request.headers, &request.text_body),
            "instruction": query_instruction
        })))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RerankProfileConfig {
    /// Snapshot of the rerank request template.
    pub template: RerankTemplate,
    pub model: String,
    pub deployment_revision: String,
    pub instruction: String,
    pub max_side: u32,
    pub format: String,
    pub quality: u8,
}

impl RerankProfileConfig {
    #[cfg(test)]
    pub fn from_template(template: RerankTemplate) -> Self {
        let defaults = &template.defaults;
        Self {
            model: template.model.clone(),
            deployment_revision: template.deployment_revision.clone(),
            instruction: defaults.instruction.clone(),
            max_side: defaults.max_side,
            format: defaults.format.clone(),
            quality: defaults.quality,
            template,
        }
    }

    pub fn effective_template(&self) -> RerankTemplate {
        let mut template = self.template.clone();
        template.model = self.model.clone();
        template.deployment_revision = self.deployment_revision.clone();
        template.defaults = RerankDefaults {
            instruction: self.instruction.clone(),
            max_side: self.max_side,
            format: self.format.clone(),
            quality: self.quality,
        };
        template
    }

    pub fn validate(&self) -> Result<(), AppError> {
        if self.model.trim().is_empty() {
            return Err(AppError::with_detail(
                "invalidEmbeddingTemplate",
                "modelRequired",
            ));
        }
        if self.deployment_revision.trim().is_empty() {
            return Err(AppError::with_detail(
                "invalidEmbeddingTemplate",
                "deploymentRevisionRequired",
            ));
        }
        if !(224..=2048).contains(&self.max_side) {
            return Err(AppError::with_detail(
                "invalidEmbeddingTemplate",
                "invalidMaxSide",
            ));
        }
        if !matches!(self.format.as_str(), "jpeg" | "png" | "webp") {
            return Err(AppError::with_detail(
                "invalidEmbeddingTemplate",
                "invalidImageFormat",
            ));
        }
        if !(60..=95).contains(&self.quality) {
            return Err(AppError::with_detail(
                "invalidEmbeddingTemplate",
                "invalidQuality",
            ));
        }
        self.effective_template()
            .validate()
            .map_err(|reason| AppError::with_detail("invalidEmbeddingTemplate", reason))
    }

    pub fn origin(&self) -> Result<String, AppError> {
        normalize_origin(&self.template.request.url)
            .map_err(|e| AppError::with_detail("embeddingEndpointForbidden", e))
    }

    fn upload_changed(&self, other: &Self) -> bool {
        self.origin().ok() != other.origin().ok()
            || self.model != other.model
            || self.deployment_revision != other.deployment_revision
            || self.template.request != other.template.request
            || self.instruction != other.instruction
            || self.max_side != other.max_side
            || self.format != other.format
            || self.quality != other.quality
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RerankProfile {
    pub id: String,
    pub name: String,
    pub revision: i64,
    pub config: RerankProfileConfig,
    pub has_api_key: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RerankProfileInput {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    pub config: RerankProfileConfig,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveRerankProfileResult {
    pub profile: RerankProfile,
    pub revision_changed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateManifestEntry {
    pub rel: String,
    pub size: u64,
    pub mtime_ns: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateManifest {
    pub id: String,
    pub root_id: i64,
    pub root_scope: String,
    pub entries: Vec<UpdateManifestEntry>,
    pub created_at: i64,
}

fn instruction_used(config: &EmbeddingProfileConfig, text_side: bool) -> bool {
    if config.is_local() {
        if !text_side {
            return false;
        }
        return config.local_pack.as_ref().is_some_and(|pack| {
            pack.instruction_aware
                && (pack.query_template.contains("{instruction}") || pack.query_template.is_empty())
        });
    }
    let template = config.effective_template();
    let body = if text_side {
        &template.request.text_body
    } else {
        &template.request.image_body
    };
    crate::embedding::template::placeholders(body)
        .unwrap_or_default()
        .contains(crate::embedding::template::INSTRUCTION)
}

fn request_side(
    url: &str,
    headers: &[crate::embedding::template::HeaderTemplate],
    body: &str,
) -> serde_json::Value {
    let headers: Vec<serde_json::Value> = headers
        .iter()
        .map(|header| {
            if header.value.contains("{api_key}") {
                serde_json::json!({"name": header.name, "auth": true})
            } else {
                serde_json::json!({"name": header.name, "value": header.value})
            }
        })
        .collect();
    serde_json::json!({"url": url, "headers": headers, "body": body})
}

fn pair_id(config: &EmbeddingProfileConfig, origin: &str) -> Result<String> {
    // Deployment-specific parameters: origin, model name, deployment revision,
    // pairing version, dimension and output convention.
    Ok(hash_json(&serde_json::json!({
        "v": 1,
        "backend": "remote",
        "origin": origin,
        "model": config.model,
        "deploymentRevision": config.deployment_revision,
        "pairing": "text-image-v1",
        "dim": config.dim,
        "output": {"normalize": "l2", "dtype": "f16", "responsePath": config.template.response.embedding_path}
    })))
}

/// Canonical JSON: recursively sort object keys, keep array order and string contents.
pub fn canonical_json(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = String::from("{");
            for (i, key) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).unwrap_or_default());
                out.push(':');
                out.push_str(&canonical_json(&map[key]));
            }
            out.push('}');
            out
        }
        serde_json::Value::Array(items) => {
            let mut out = String::from("[");
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&canonical_json(item));
            }
            out.push(']');
            out
        }
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

pub fn hash_json(value: &serde_json::Value) -> String {
    sha256_hex(canonical_json(value).as_bytes())
}

/// Stable identifier for a registered library instance: root id + path binding.
pub fn root_scope(root_id: i64, path: &str) -> String {
    let normalized = if cfg!(windows) {
        path.to_lowercase()
    } else {
        path.to_string()
    };
    let digest = sha256_hex(normalized.as_bytes());
    format!("{root_id}:{}", &digest[..16])
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedTemplate {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub template_json: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddingProfile {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub revision: i64,
    pub image_key: String,
    pub text_key: String,
    pub config: EmbeddingProfileConfig,
    pub has_api_key: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddingProfileInput {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    pub config: EmbeddingProfileConfig,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveProfileResult {
    pub profile: EmbeddingProfile,
    pub image_key_changed: bool,
    pub text_key_changed: bool,
    pub needs_rebuild: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantInfo {
    pub profile_id: String,
    pub revision: i64,
    pub purpose: String,
    pub origin: String,
    pub root_scope: String,
    pub max_items: Option<i64>,
}

const PROFILE_COLUMNS: &str =
    "id, kind, name, revision, image_key, text_key, config_json, created_at, updated_at";

type ProfileRow = (
    String,
    String,
    String,
    i64,
    String,
    String,
    String,
    i64,
    i64,
);

fn parse_profile_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProfileRow> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
        row.get(8)?,
    ))
}

impl AppDb {
    pub fn list_embedding_profiles(&self) -> Result<Vec<EmbeddingProfile>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {PROFILE_COLUMNS} FROM embedding_profiles ORDER BY created_at ASC, id ASC"
        ))?;
        let rows = stmt
            .query_map([], parse_profile_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        drop(conn);
        let mut profiles = Vec::with_capacity(rows.len());
        for row in rows {
            profiles.push(build_profile(row)?);
        }
        Ok(profiles)
    }

    pub fn get_embedding_profile(&self, id: &str) -> Result<Option<EmbeddingProfile>> {
        let row = {
            let conn = self.lock();
            conn.query_row(
                &format!("SELECT {PROFILE_COLUMNS} FROM embedding_profiles WHERE id=?1"),
                [id],
                parse_profile_row,
            )
            .ok()
        };
        Ok(match row {
            Some(row) => Some(build_profile(row)?),
            None => None,
        })
    }

    pub fn save_embedding_profile(
        &self,
        input: EmbeddingProfileInput,
    ) -> Result<SaveProfileResult, AppError> {
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::with_detail(
                "invalidEmbeddingTemplate",
                "nameRequired",
            ));
        }
        if name.chars().count() > 80 {
            return Err(AppError::with_detail(
                "invalidEmbeddingTemplate",
                "nameTooLong",
            ));
        }
        if input.config.is_local() {
            let pack = input.config.local_pack_ref()?;
            let builtin = crate::embedding::catalog::find_local_pack(&pack.id, &pack.version);
            if builtin.as_ref() != Some(pack) {
                return Err(AppError::with_detail(
                    "invalidEmbeddingTemplate",
                    "localPackUnknown",
                ));
            }
        }
        input.config.validate()?;
        let origin = input.config.origin()?;
        let new_image_key = input
            .config
            .image_key()
            .map_err(|e| AppError::with_detail("invalidEmbeddingTemplate", e))?;
        let new_text_key = input
            .config
            .text_key()
            .map_err(|e| AppError::with_detail("invalidEmbeddingTemplate", e))?;

        let existing = match input.id.as_deref() {
            Some(id) => self.get_embedding_profile(id).map_err(AppError::internal)?,
            None => None,
        };
        let id = existing
            .as_ref()
            .map(|p| p.id.clone())
            .or(input.id)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let now = now_ms();
        let config_json = serde_json::to_string(&input.config).map_err(AppError::internal)?;

        let (revision, image_key_changed, text_key_changed, origin_changed) = match &existing {
            Some(old) => {
                let old_origin = old.config.origin()?;
                let old_effective = &old.config;
                let query_used_old = instruction_used(old_effective, true);
                let query_used_new = instruction_used(&input.config, true);
                let doc_used_old = instruction_used(old_effective, false);
                let doc_used_new = instruction_used(&input.config, false);
                let local = old_effective.is_local() && input.config.is_local();
                let upload_changed = old_origin != origin
                    || old_effective.kind != input.config.kind
                    || old_effective.model != input.config.model
                    || old_effective.deployment_revision != input.config.deployment_revision
                    || old_effective.template.request != input.config.template.request
                    || old_effective.local_pack != input.config.local_pack
                    || old_effective.dim != input.config.dim
                    || ((query_used_old || query_used_new)
                        && old_effective.query_instruction != input.config.query_instruction)
                    || ((doc_used_old || doc_used_new)
                        && old_effective.doc_instruction != input.config.doc_instruction)
                    || (!local && old_effective.max_side != input.config.max_side)
                    || (!local && old_effective.format != input.config.format)
                    || (!local && old_effective.quality != input.config.quality);
                let rev = if upload_changed {
                    old.revision + 1
                } else {
                    old.revision
                };
                (
                    rev,
                    old.image_key != new_image_key,
                    old.text_key != new_text_key,
                    old_origin != origin,
                )
            }
            None => (1, true, true, false),
        };

        let kind = input.config.kind.clone();
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(AppError::internal)?;
        if let Some(old) = &existing {
            if revision != old.revision {
                // Upload-related changes revoke all previous grants.
                tx.execute("DELETE FROM embedding_grants WHERE profile_id=?1", [&id])
                    .map_err(AppError::internal)?;
            }
            tx.execute(
                "UPDATE embedding_profiles SET kind=?2, name=?3, revision=?4, image_key=?5,
                 text_key=?6, config_json=?7, updated_at=?8 WHERE id=?1",
                rusqlite::params![
                    id,
                    kind,
                    name,
                    revision,
                    new_image_key,
                    new_text_key,
                    config_json,
                    now
                ],
            )
            .map_err(AppError::internal)?;
        } else {
            tx.execute(
                "INSERT INTO embedding_profiles
                 (id, kind, name, revision, image_key, text_key, config_json, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
                rusqlite::params![
                    id,
                    kind,
                    name,
                    revision,
                    new_image_key,
                    new_text_key,
                    config_json,
                    now
                ],
            )
            .map_err(AppError::internal)?;
        }
        tx.commit().map_err(AppError::internal)?;
        drop(conn);

        if origin_changed {
            // Never carry an existing key to a new service address.
            let _ = secrets::delete(&profile_secret_account(&id));
        }

        let profile = self
            .get_embedding_profile(&id)
            .map_err(AppError::internal)?
            .ok_or_else(|| AppError::internal("embedding profile missing after save"))?;
        Ok(SaveProfileResult {
            profile,
            image_key_changed,
            text_key_changed,
            needs_rebuild: image_key_changed,
        })
    }

    pub fn delete_embedding_profile(&self, id: &str) -> Result<(), AppError> {
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(AppError::internal)?;
        tx.execute("DELETE FROM embedding_grants WHERE profile_id=?1", [id])
            .map_err(AppError::internal)?;
        tx.execute("DELETE FROM embedding_profiles WHERE id=?1", [id])
            .map_err(AppError::internal)?;
        tx.commit().map_err(AppError::internal)?;
        drop(conn);
        let _ = secrets::delete(&profile_secret_account(id));
        Ok(())
    }

    pub fn set_embedding_grant(
        &self,
        profile_id: &str,
        revision: i64,
        purpose: &str,
        origin: &str,
        root_scope: &str,
        allow: bool,
        max_items: Option<i64>,
    ) -> Result<(), AppError> {
        if !matches!(purpose, "query" | "build" | "auto-add" | "rerank") {
            return Err(AppError::with_detail(
                "invalidEmbeddingTemplate",
                "invalidGrantPurpose",
            ));
        }
        if (purpose == "query") != root_scope.is_empty() {
            return Err(AppError::with_detail(
                "invalidEmbeddingTemplate",
                "invalidGrantScope",
            ));
        }
        if purpose == "rerank" {
            if !(1..=50).contains(&max_items.unwrap_or(0)) {
                return Err(AppError::with_detail(
                    "invalidEmbeddingTemplate",
                    "invalidGrantMaxItems",
                ));
            }
        } else if max_items.is_some() {
            return Err(AppError::with_detail(
                "invalidEmbeddingTemplate",
                "invalidGrantMaxItems",
            ));
        }
        let conn = self.lock();
        if allow {
            conn.execute(
                "INSERT INTO embedding_grants
                 (profile_id, revision, origin, purpose, root_scope, max_items)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(profile_id, revision, origin, purpose, root_scope)
                 DO UPDATE SET max_items=excluded.max_items",
                rusqlite::params![profile_id, revision, origin, purpose, root_scope, max_items],
            )
            .map_err(AppError::internal)?;
        } else {
            conn.execute(
                "DELETE FROM embedding_grants
                 WHERE profile_id=?1 AND revision=?2 AND origin=?3 AND purpose=?4 AND root_scope=?5",
                rusqlite::params![profile_id, revision, origin, purpose, root_scope],
            )
            .map_err(AppError::internal)?;
        }
        Ok(())
    }

    pub fn has_embedding_grant(
        &self,
        profile_id: &str,
        revision: i64,
        purpose: &str,
        origin: &str,
        root_scope: &str,
    ) -> Result<bool, AppError> {
        let conn = self.lock();
        let found = conn
            .query_row(
                "SELECT max_items FROM embedding_grants
                 WHERE profile_id=?1 AND revision=?2 AND origin=?3 AND purpose=?4 AND root_scope=?5",
                rusqlite::params![profile_id, revision, origin, purpose, root_scope],
                |row| row.get::<_, Option<i64>>(0),
            )
            .optional()
            .map_err(AppError::internal)?;
        Ok(found.is_some())
    }

    pub fn list_embedding_grants(&self, profile_id: &str) -> Result<Vec<GrantInfo>, AppError> {
        let conn = self.lock();
        let mut stmt = conn
            .prepare(
                "SELECT profile_id, revision, purpose, origin, root_scope, max_items
                 FROM embedding_grants WHERE profile_id=?1
                 ORDER BY purpose, root_scope, origin",
            )
            .map_err(AppError::internal)?;
        let rows = stmt
            .query_map([profile_id], |row| {
                Ok(GrantInfo {
                    profile_id: row.get(0)?,
                    revision: row.get(1)?,
                    purpose: row.get(2)?,
                    origin: row.get(3)?,
                    root_scope: row.get(4)?,
                    max_items: row.get(5)?,
                })
            })
            .map_err(AppError::internal)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(AppError::internal)?;
        Ok(rows)
    }

    pub fn list_saved_templates(&self, kind: Option<&str>) -> Result<Vec<SavedTemplate>> {
        let conn = self.lock();
        let mut out = Vec::new();
        let sql =
            "SELECT id, kind, name, template_json, created_at, updated_at FROM saved_templates";
        let mut stmt = conn.prepare(sql)?;
        let map = |row: &rusqlite::Row<'_>| {
            Ok(SavedTemplate {
                id: row.get(0)?,
                kind: row.get(1)?,
                name: row.get(2)?,
                template_json: row.get(3)?,
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
            })
        };
        if let Some(kind) = kind {
            let rows = stmt
                .query_map([kind], map)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for row in rows {
                if row.kind == kind {
                    out.push(row);
                }
            }
        } else {
            let rows = stmt
                .query_map([], map)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            out.extend(rows);
        }
        Ok(out)
    }

    pub fn save_template(
        &self,
        id: Option<&str>,
        kind: &str,
        name: &str,
        template_json: &str,
    ) -> Result<SavedTemplate, AppError> {
        if !matches!(kind, "embedding" | "rerank") {
            return Err(AppError::with_detail(
                "invalidEmbeddingTemplate",
                "invalidTemplateKind",
            ));
        }
        let name = name.trim();
        if name.is_empty() {
            return Err(AppError::with_detail(
                "invalidEmbeddingTemplate",
                "nameRequired",
            ));
        }
        let now = now_ms();
        let id = id
            .map(String::from)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let conn = self.lock();
        conn.execute(
            "INSERT INTO saved_templates (id, kind, name, template_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             ON CONFLICT(id) DO UPDATE SET kind=excluded.kind, name=excluded.name,
             template_json=excluded.template_json, updated_at=excluded.updated_at",
            rusqlite::params![id, kind, name, template_json, now],
        )
        .map_err(AppError::internal)?;
        let row = conn
            .query_row(
                "SELECT id, kind, name, template_json, created_at, updated_at
                 FROM saved_templates WHERE id=?1",
                [&id],
                |row| {
                    Ok(SavedTemplate {
                        id: row.get(0)?,
                        kind: row.get(1)?,
                        name: row.get(2)?,
                        template_json: row.get(3)?,
                        created_at: row.get(4)?,
                        updated_at: row.get(5)?,
                    })
                },
            )
            .map_err(AppError::internal)?;
        Ok(row)
    }

    pub fn delete_saved_template(&self, id: &str) -> Result<(), AppError> {
        let conn = self.lock();
        conn.execute("DELETE FROM saved_templates WHERE id=?1", [id])
            .map_err(AppError::internal)?;
        Ok(())
    }

    pub fn list_rerank_profiles(&self) -> Result<Vec<RerankProfile>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, name, config_json, revision, created_at, updated_at
             FROM rerank_profiles ORDER BY created_at ASC, id ASC",
        )?;
        let rows = stmt
            .query_map([], parse_rerank_profile_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        drop(conn);
        let mut profiles = Vec::with_capacity(rows.len());
        for row in rows {
            profiles.push(build_rerank_profile(row)?);
        }
        Ok(profiles)
    }

    pub fn get_rerank_profile(&self, id: &str) -> Result<Option<RerankProfile>> {
        let row = {
            let conn = self.lock();
            conn.query_row(
                "SELECT id, name, config_json, revision, created_at, updated_at
                 FROM rerank_profiles WHERE id=?1",
                [id],
                parse_rerank_profile_row,
            )
            .ok()
        };
        Ok(match row {
            Some(row) => Some(build_rerank_profile(row)?),
            None => None,
        })
    }

    pub fn save_rerank_profile(
        &self,
        input: RerankProfileInput,
    ) -> Result<SaveRerankProfileResult, AppError> {
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(AppError::with_detail(
                "invalidEmbeddingTemplate",
                "nameRequired",
            ));
        }
        if name.chars().count() > 80 {
            return Err(AppError::with_detail(
                "invalidEmbeddingTemplate",
                "nameTooLong",
            ));
        }
        input.config.validate()?;
        let origin = input.config.origin()?;
        let existing = match input.id.as_deref() {
            Some(id) => self.get_rerank_profile(id).map_err(AppError::internal)?,
            None => None,
        };
        let id = existing
            .as_ref()
            .map(|p| p.id.clone())
            .or(input.id)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let now = now_ms();
        let config_json = serde_json::to_string(&input.config).map_err(AppError::internal)?;
        let (revision, revision_changed, origin_changed) = match &existing {
            Some(old) => {
                let changed = old.config.upload_changed(&input.config);
                let origin_changed = old.config.origin().ok() != Some(origin.clone());
                (
                    if changed {
                        old.revision + 1
                    } else {
                        old.revision
                    },
                    changed,
                    origin_changed,
                )
            }
            None => (1, true, false),
        };
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(AppError::internal)?;
        if let Some(_) = &existing {
            if revision_changed {
                tx.execute("DELETE FROM embedding_grants WHERE profile_id=?1", [&id])
                    .map_err(AppError::internal)?;
            }
            tx.execute(
                "UPDATE rerank_profiles SET name=?2, config_json=?3, revision=?4, updated_at=?5
                 WHERE id=?1",
                rusqlite::params![id, name, config_json, revision, now],
            )
            .map_err(AppError::internal)?;
        } else {
            tx.execute(
                "INSERT INTO rerank_profiles (id, name, config_json, revision, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                rusqlite::params![id, name, config_json, revision, now],
            )
            .map_err(AppError::internal)?;
        }
        tx.commit().map_err(AppError::internal)?;
        drop(conn);
        if origin_changed {
            let _ = secrets::delete(&rerank_profile_secret_account(&id));
        }
        let profile = self
            .get_rerank_profile(&id)
            .map_err(AppError::internal)?
            .ok_or_else(|| AppError::internal("rerank profile missing after save"))?;
        Ok(SaveRerankProfileResult {
            profile,
            revision_changed,
        })
    }

    pub fn delete_rerank_profile(&self, id: &str) -> Result<(), AppError> {
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(AppError::internal)?;
        tx.execute("DELETE FROM embedding_grants WHERE profile_id=?1", [id])
            .map_err(AppError::internal)?;
        tx.execute("DELETE FROM rerank_profiles WHERE id=?1", [id])
            .map_err(AppError::internal)?;
        tx.commit().map_err(AppError::internal)?;
        drop(conn);
        let _ = secrets::delete(&rerank_profile_secret_account(id));
        Ok(())
    }

    pub fn embedding_grant_max_items(
        &self,
        profile_id: &str,
        revision: i64,
        purpose: &str,
        origin: &str,
        root_scope: &str,
    ) -> Result<Option<i64>, AppError> {
        let conn = self.lock();
        let found = conn
            .query_row(
                "SELECT max_items FROM embedding_grants
                 WHERE profile_id=?1 AND revision=?2 AND purpose=?3 AND origin=?4 AND root_scope=?5",
                rusqlite::params![profile_id, revision, purpose, origin, root_scope],
                |row| row.get::<_, Option<i64>>(0),
            )
            .optional()
            .map_err(AppError::internal)?;
        Ok(found.flatten())
    }

    pub fn save_update_manifest(
        &self,
        root_id: i64,
        root_scope: &str,
        entries: Vec<UpdateManifestEntry>,
    ) -> Result<Option<String>, AppError> {
        if entries.is_empty() {
            return Ok(None);
        }
        let id = uuid::Uuid::new_v4().to_string();
        let now = now_ms();
        let json = serde_json::to_string(&entries).map_err(AppError::internal)?;
        let conn = self.lock();
        conn.execute(
            "INSERT INTO update_manifests (id, root_id, root_scope, entries_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![id, root_id, root_scope, json, now],
        )
        .map_err(AppError::internal)?;
        conn.execute(
            "DELETE FROM update_manifests WHERE root_id=?1 AND id NOT IN (
                SELECT id FROM update_manifests WHERE root_id=?1
                ORDER BY created_at DESC, id DESC LIMIT 16
             )",
            [root_id],
        )
        .map_err(AppError::internal)?;
        Ok(Some(id))
    }

    pub fn get_update_manifest(&self, id: &str) -> Result<Option<UpdateManifest>, AppError> {
        let row = {
            let conn = self.lock();
            conn.query_row(
                "SELECT id, root_id, root_scope, entries_json, created_at
                 FROM update_manifests WHERE id=?1",
                [id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, i64>(4)?,
                    ))
                },
            )
            .optional()
            .map_err(AppError::internal)?
        };
        let Some((id, root_id, root_scope, entries_json, created_at)) = row else {
            return Ok(None);
        };
        let entries: Vec<UpdateManifestEntry> =
            serde_json::from_str(&entries_json).map_err(AppError::internal)?;
        Ok(Some(UpdateManifest {
            id,
            root_id,
            root_scope,
            entries,
            created_at,
        }))
    }
}

type RerankProfileRow = (String, String, String, i64, i64, i64);

fn parse_rerank_profile_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RerankProfileRow> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
    ))
}

fn build_rerank_profile(row: RerankProfileRow) -> Result<RerankProfile> {
    let (id, name, config_json, revision, created_at, updated_at) = row;
    let config: RerankProfileConfig = serde_json::from_str(&config_json)?;
    let has_api_key = secrets::get(&rerank_profile_secret_account(&id))
        .ok()
        .flatten()
        .is_some();
    Ok(RerankProfile {
        id,
        name,
        revision,
        config,
        has_api_key,
        created_at,
        updated_at,
    })
}

fn build_profile(row: ProfileRow) -> Result<EmbeddingProfile> {
    let (id, kind, name, revision, image_key, text_key, config_json, created_at, updated_at) = row;
    let config: EmbeddingProfileConfig = serde_json::from_str(&config_json)?;
    let has_api_key = kind == "remote"
        && secrets::get(&profile_secret_account(&id))
            .ok()
            .flatten()
            .is_some();
    Ok(EmbeddingProfile {
        id,
        kind,
        name,
        revision,
        image_key,
        text_key,
        config,
        has_api_key,
        created_at,
        updated_at,
    })
}

pub fn profile_secret_account(profile_id: &str) -> String {
    format!("embedding-profile.{profile_id}")
}

pub fn rerank_profile_secret_account(profile_id: &str) -> String {
    format!("rerank-profile.{profile_id}")
}

/// Insert required profile tables into the app database during startup.
pub fn ensure_schema(conn: &rusqlite::Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS embedding_profiles (
            id TEXT PRIMARY KEY,
            kind TEXT NOT NULL,
            name TEXT NOT NULL,
            revision INTEGER NOT NULL,
            image_key TEXT NOT NULL,
            text_key TEXT NOT NULL,
            config_json TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS rerank_profiles (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            config_json TEXT NOT NULL,
            revision INTEGER NOT NULL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS saved_templates (
            id TEXT PRIMARY KEY,
            kind TEXT NOT NULL,
            name TEXT NOT NULL,
            template_json TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS embedding_grants (
            purpose TEXT NOT NULL CHECK (purpose IN ('query','build','auto-add','rerank')),
            profile_id TEXT NOT NULL,
            revision INTEGER NOT NULL,
            origin TEXT NOT NULL,
            root_scope TEXT NOT NULL,
            max_items INTEGER,
            CHECK ((purpose='query') = (root_scope='')),
            CHECK (CASE WHEN purpose='rerank'
                  THEN typeof(max_items)='integer' AND max_items BETWEEN 1 AND 50
                  ELSE max_items IS NULL END),
            PRIMARY KEY (profile_id, revision, origin, purpose, root_scope)
        );
        CREATE TABLE IF NOT EXISTS update_manifests (
            id TEXT PRIMARY KEY,
            root_id INTEGER NOT NULL,
            root_scope TEXT NOT NULL,
            entries_json TEXT NOT NULL,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_update_manifests_root ON update_manifests(root_id, created_at);",
    )?;
    Ok(())
}

/// Resolve a grant scope from registered roots. Returns the root scope for the
/// given root id, or `None` when the root is not registered.
#[cfg(test)]
pub fn resolve_root_scope(roots: &[RootRow], root_id: i64) -> Option<String> {
    roots
        .iter()
        .find(|root| root.id == root_id)
        .map(|root| root_scope(root.id, &root.path))
}

pub fn grant_exists(
    db: &AppDb,
    profile: &EmbeddingProfile,
    purpose: &str,
    root_scope: &str,
) -> Result<bool, AppError> {
    let origin = profile.config.origin()?;
    db.has_embedding_grant(&profile.id, profile.revision, purpose, &origin, root_scope)
}

/// Returns the per-request candidate cap when a rerank grant exists for the
/// library and the rerank profile's current revision/origin, otherwise None.
pub fn rerank_grant_max_items(
    db: &AppDb,
    profile: &RerankProfile,
    root_scope: &str,
) -> Result<Option<i64>, AppError> {
    let origin = profile.config.origin()?;
    db.embedding_grant_max_items(&profile.id, profile.revision, "rerank", &origin, root_scope)
}

/// Convenience wrapper used by commands to set a grant after validating the
/// current registered library scope. Rerank grants resolve a rerank profile;
/// all other purposes resolve an embedding profile.
pub fn set_grant_for_root(
    db: &AppDb,
    profile_id: &str,
    revision: i64,
    purpose: &str,
    scope: &str,
    allow: bool,
    max_items: Option<i64>,
) -> Result<(), AppError> {
    let (origin, current_revision) = if purpose == "rerank" {
        let profile = db
            .get_rerank_profile(profile_id)
            .map_err(AppError::internal)?
            .ok_or_else(|| AppError::new("profileNotFound"))?;
        (profile.config.origin()?, profile.revision)
    } else {
        let profile = db
            .get_embedding_profile(profile_id)
            .map_err(AppError::internal)?
            .ok_or_else(|| AppError::new("profileNotFound"))?;
        (profile.config.origin()?, profile.revision)
    };
    if current_revision != revision {
        return Err(AppError::new("embeddingTargetChanged"));
    }
    let roots = db.list_root_rows().map_err(AppError::internal)?;
    if purpose != "query"
        && !roots
            .iter()
            .any(|r| self::root_scope(r.id, &r.path) == scope)
    {
        return Err(AppError::new("embeddingConsentRequired"));
    }
    db.set_embedding_grant(
        profile_id, revision, purpose, &origin, scope, allow, max_items,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::embedding::catalog::find_embedding_preset;

    fn preset_config() -> EmbeddingProfileConfig {
        EmbeddingProfileConfig::from_preset(
            find_embedding_preset("siliconflow-qwen3-vl-embedding-8b").unwrap(),
        )
    }

    #[test]
    fn min_similarity_defaults_to_036_and_validates_bounds() {
        let mut config = preset_config();
        assert_eq!(config.min_similarity, Some(DEFAULT_MIN_SIMILARITY));
        assert_eq!(DEFAULT_MIN_SIMILARITY, 0.36);

        // Explicit null disables filtering; missing field falls back to 0.36.
        config.min_similarity = None;
        config.validate().unwrap();
        let mut json = serde_json::to_value(&config).unwrap();
        assert!(json.get("minSimilarity").is_some_and(|v| v.is_null()));
        json.as_object_mut().unwrap().remove("minSimilarity");
        let restored: EmbeddingProfileConfig = serde_json::from_value(json).unwrap();
        assert_eq!(restored.min_similarity, Some(DEFAULT_MIN_SIMILARITY));

        config.min_similarity = Some(-1.0);
        config.validate().unwrap();
        config.min_similarity = Some(1.0);
        config.validate().unwrap();
        config.min_similarity = Some(1.01);
        assert_eq!(
            config.validate().unwrap_err().detail.as_deref(),
            Some("invalidMinSimilarity")
        );
        config.min_similarity = Some(f32::NAN);
        assert!(config.validate().is_err());
    }

    #[test]
    fn cache_keys_follow_change_matrix() {
        let mut config = preset_config();
        let image_key = config.image_key().unwrap();
        let text_key = config.text_key().unwrap();

        // Unused instruction does not change either key.
        config.query_instruction = "unused".into();
        config.doc_instruction = "unused".into();
        assert_eq!(config.image_key().unwrap(), image_key);
        assert_eq!(config.text_key().unwrap(), text_key);

        // Query instruction does not change because text body has no {instruction} placeholder.
        // Changing only image preprocessing invalidates image key only.
        config.max_side = 512;
        assert_ne!(config.image_key().unwrap(), image_key);
        assert_eq!(config.text_key().unwrap(), text_key);

        // Query instruction used in text body changes text key only.
        let mut config = preset_config();
        let image_key = config.image_key().unwrap();
        config.template.request.text_body =
            "{\"model\":\"{model}\",\"input\":\"{instruction} {text}\",\"dimensions\":{dimensions}}"
                .into();
        let image_a = config.image_key().unwrap();
        let text_a = config.text_key().unwrap();
        config.query_instruction = "find images".into();
        assert_eq!(config.image_key().unwrap(), image_a);
        assert_ne!(config.text_key().unwrap(), text_a);
        assert_eq!(config.image_key().unwrap(), image_a);

        // Different origin with same model/dim is a distinct pair.
        let mut other = preset_config();
        other.template.request.url = "https://other.example/v1/embeddings".into();
        assert_ne!(other.image_key().unwrap(), image_key);
    }

    #[test]
    fn object_key_order_and_auth_value_do_not_affect_hashes() {
        let a = serde_json::json!({"b":1,"a":{"d":2,"c":3}});
        let b = serde_json::json!({"a":{"c":3,"d":2},"b":1});
        assert_eq!(canonical_json(&a), canonical_json(&b));
        assert_eq!(hash_json(&a), hash_json(&b));
        let mut config = preset_config();
        let before = config.image_key().unwrap();
        // Changing a non-placeholder header value is part of the request shape.
        config
            .template
            .request
            .headers
            .push(crate::embedding::template::HeaderTemplate {
                name: "X-Route".into(),
                value: "v1".into(),
            });
        assert_ne!(config.image_key().unwrap(), before);
        // Auth value never contains rendered secret, so keys stay stable across keys.
        // Auth header value is never part of the key, only its non-secret shape (name).
        let mut config2 = preset_config();
        config2.template.request.headers[0].value = "Token {api_key}".into();
        assert_eq!(
            config2.image_key().unwrap(),
            preset_config().image_key().unwrap()
        );
        // Changing the auth header name does change the request shape.
        config2.template.request.headers[0].name = "X-Api-Key".into();
        assert_ne!(
            config2.image_key().unwrap(),
            preset_config().image_key().unwrap()
        );
    }

    #[test]
    fn profiles_revoke_grants_on_upload_change_and_keep_on_rename() {
        let dir = tempfile::tempdir().unwrap();
        let db = AppDb::open(&dir.path().join("app.db")).unwrap();
        let root_id = db.insert_root("/tmp/library", "library", 1).unwrap();
        let root_scope = resolve_root_scope(&db.list_root_rows().unwrap(), root_id).unwrap();

        let config = preset_config();
        let saved = db
            .save_embedding_profile(EmbeddingProfileInput {
                id: None,
                name: "Default".into(),
                config: config.clone(),
            })
            .unwrap();
        let profile = saved.profile;
        let origin = profile.config.origin().unwrap();
        db.set_embedding_grant(
            &profile.id,
            profile.revision,
            "build",
            &origin,
            &root_scope,
            true,
            None,
        )
        .unwrap();
        assert!(db
            .has_embedding_grant(&profile.id, profile.revision, "build", &origin, &root_scope)
            .unwrap());

        // Rename keeps revision and grants.
        let renamed = db
            .save_embedding_profile(EmbeddingProfileInput {
                id: Some(profile.id.clone()),
                name: "Renamed".into(),
                config: config.clone(),
            })
            .unwrap();
        assert_eq!(renamed.profile.revision, profile.revision);
        assert!(db
            .has_embedding_grant(&profile.id, profile.revision, "build", &origin, &root_scope)
            .unwrap());

        // Threshold-only change neither bumps revision nor revokes grants.
        let mut threshold_only = config.clone();
        threshold_only.min_similarity = Some(0.45);
        let tuned = db
            .save_embedding_profile(EmbeddingProfileInput {
                id: Some(profile.id.clone()),
                name: "Renamed".into(),
                config: threshold_only,
            })
            .unwrap();
        assert_eq!(tuned.profile.revision, profile.revision);
        assert!(!tuned.image_key_changed);
        assert!(!tuned.text_key_changed);
        assert!(db
            .has_embedding_grant(&profile.id, profile.revision, "build", &origin, &root_scope)
            .unwrap());

        // Upload-related change bumps revision and revokes old grants.
        let mut changed = config;
        changed.max_side = 512;
        let updated = db
            .save_embedding_profile(EmbeddingProfileInput {
                id: Some(profile.id.clone()),
                name: "Renamed".into(),
                config: changed,
            })
            .unwrap();
        assert_eq!(updated.profile.revision, profile.revision + 1);
        assert!(updated.image_key_changed);
        assert!(!updated.text_key_changed);
        assert!(db.list_embedding_grants(&profile.id).unwrap().is_empty());
    }

    #[test]
    fn grant_validation_rejects_bad_shapes() {
        let dir = tempfile::tempdir().unwrap();
        let db = AppDb::open(&dir.path().join("app.db")).unwrap();
        let root_id = db.insert_root("/tmp/library", "library", 1).unwrap();
        let scope = resolve_root_scope(&db.list_root_rows().unwrap(), root_id).unwrap();
        let saved = db
            .save_embedding_profile(EmbeddingProfileInput {
                id: None,
                name: "Default".into(),
                config: preset_config(),
            })
            .unwrap();
        let profile = saved.profile;
        let origin = profile.config.origin().unwrap();
        assert!(db
            .set_embedding_grant(
                &profile.id,
                profile.revision,
                "query",
                &origin,
                &scope,
                true,
                None
            )
            .is_err());
        assert!(db
            .set_embedding_grant(
                &profile.id,
                profile.revision,
                "build",
                &origin,
                "",
                true,
                None
            )
            .is_err());
        assert!(db
            .set_embedding_grant(
                &profile.id,
                profile.revision,
                "rerank",
                &origin,
                &scope,
                true,
                None
            )
            .is_err());
        assert!(db
            .set_embedding_grant(
                &profile.id,
                profile.revision,
                "rerank",
                &origin,
                &scope,
                true,
                Some(51)
            )
            .is_err());
        // Unknown root scope cannot receive a build grant.
        assert_eq!(
            set_grant_for_root(
                &db,
                &profile.id,
                profile.revision,
                "build",
                "999:nope",
                true,
                None
            )
            .unwrap_err()
            .code,
            "embeddingConsentRequired"
        );
    }

    #[test]
    fn local_profile_saves_builtin_snapshot_and_ignores_unused_instruction() {
        let dir = tempfile::tempdir().unwrap();
        let db = AppDb::open(&dir.path().join("app.db")).unwrap();
        let pack =
            crate::embedding::catalog::find_local_pack("chinese-clip-vit-b-16-onnx", "1.0.0")
                .unwrap();
        let config = crate::embedding::local::local_profile_config(&pack);
        let saved = db
            .save_embedding_profile(EmbeddingProfileInput {
                id: None,
                name: "Local".into(),
                config: config.clone(),
            })
            .unwrap();
        assert_eq!(saved.profile.kind, "local");
        assert!(!saved.profile.has_api_key);
        assert!(saved
            .profile
            .config
            .origin()
            .unwrap()
            .starts_with("local://"));
        let image_key = saved.profile.image_key.clone();
        let text_key = saved.profile.text_key.clone();

        let mut renamed = config.clone();
        renamed.query_instruction = "unused".into();
        let updated = db
            .save_embedding_profile(EmbeddingProfileInput {
                id: Some(saved.profile.id.clone()),
                name: "Local renamed".into(),
                config: renamed,
            })
            .unwrap();
        assert_eq!(updated.profile.revision, saved.profile.revision);
        assert!(!updated.image_key_changed);
        assert!(!updated.text_key_changed);
        assert_eq!(updated.profile.image_key, image_key);
        assert_eq!(updated.profile.text_key, text_key);

        let mut tampered = config;
        tampered.local_pack.as_mut().unwrap().preprocess.crop_size = 16;
        assert_eq!(
            db.save_embedding_profile(EmbeddingProfileInput {
                id: None,
                name: "Tampered".into(),
                config: tampered,
            })
            .unwrap_err()
            .detail
            .as_deref(),
            Some("localPackUnknown")
        );
    }

    fn rerank_config() -> RerankProfileConfig {
        let preset = crate::embedding::catalog::catalog()
            .rerank_presets
            .into_iter()
            .next()
            .unwrap();
        RerankProfileConfig::from_template(preset.template)
    }

    #[test]
    fn rerank_profile_revisions_revoke_grants_and_grant_caps_apply() {
        let dir = tempfile::tempdir().unwrap();
        let db = AppDb::open(&dir.path().join("app.db")).unwrap();
        let root_id = db.insert_root("/tmp/library", "library", 1).unwrap();
        let scope = resolve_root_scope(&db.list_root_rows().unwrap(), root_id).unwrap();
        let config = rerank_config();
        let saved = db
            .save_rerank_profile(RerankProfileInput {
                id: None,
                name: "Rerank".into(),
                config: config.clone(),
            })
            .unwrap();
        assert!(saved.revision_changed);
        let profile = saved.profile;
        assert_eq!(profile.revision, 1);
        assert!(!profile.has_api_key);

        set_grant_for_root(
            &db,
            &profile.id,
            profile.revision,
            "rerank",
            &scope,
            true,
            Some(12),
        )
        .unwrap();
        assert_eq!(
            rerank_grant_max_items(&db, &profile, &scope).unwrap(),
            Some(12)
        );
        // Missing or excess caps are rejected for rerank grants.
        assert!(set_grant_for_root(
            &db,
            &profile.id,
            profile.revision,
            "rerank",
            &scope,
            true,
            Some(0)
        )
        .is_err());
        // Rerank grants cannot be attached to an embedding profile.
        let embedding = db
            .save_embedding_profile(EmbeddingProfileInput {
                id: None,
                name: "Default".into(),
                config: preset_config(),
            })
            .unwrap()
            .profile;
        assert_eq!(
            set_grant_for_root(
                &db,
                &embedding.id,
                embedding.revision,
                "rerank",
                &scope,
                true,
                Some(10)
            )
            .unwrap_err()
            .code,
            "profileNotFound"
        );

        // Renaming keeps the revision and grant.
        let renamed = db
            .save_rerank_profile(RerankProfileInput {
                id: Some(profile.id.clone()),
                name: "Renamed".into(),
                config: config.clone(),
            })
            .unwrap();
        assert!(!renamed.revision_changed);
        assert_eq!(renamed.profile.revision, profile.revision);
        assert_eq!(
            rerank_grant_max_items(&db, &renamed.profile, &scope).unwrap(),
            Some(12)
        );

        // Request-affecting changes bump the revision and revoke old grants.
        let mut changed = config;
        changed.max_side = 768;
        let updated = db
            .save_rerank_profile(RerankProfileInput {
                id: Some(profile.id.clone()),
                name: "Renamed".into(),
                config: changed,
            })
            .unwrap();
        assert!(updated.revision_changed);
        assert_eq!(updated.profile.revision, 2);
        assert!(db.list_embedding_grants(&profile.id).unwrap().is_empty());
        assert_eq!(
            rerank_grant_max_items(&db, &updated.profile, &scope).unwrap(),
            None
        );
        db.delete_rerank_profile(&profile.id).unwrap();
        assert!(db.get_rerank_profile(&profile.id).unwrap().is_none());
    }

    #[test]
    fn update_manifest_roundtrips_and_caps_history() {
        let dir = tempfile::tempdir().unwrap();
        let db = AppDb::open(&dir.path().join("app.db")).unwrap();
        let entries = vec![UpdateManifestEntry {
            rel: "a.png".into(),
            size: 10,
            mtime_ns: 123,
        }];
        let id = db
            .save_update_manifest(1, "scope", entries.clone())
            .unwrap()
            .unwrap();
        let manifest = db.get_update_manifest(&id).unwrap().unwrap();
        assert_eq!(manifest.root_id, 1);
        assert_eq!(manifest.root_scope, "scope");
        assert_eq!(manifest.entries, entries);
        for _ in 0..20 {
            db.save_update_manifest(1, "scope", entries.clone())
                .unwrap();
        }
        let conn = db.lock();
        let count: i64 = conn
            .query_row(
                "SELECT count(*) FROM update_manifests WHERE root_id=1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(count <= 16);
    }

    #[test]
    fn delete_profile_removes_grants() {
        let dir = tempfile::tempdir().unwrap();
        let db = AppDb::open(&dir.path().join("app.db")).unwrap();
        let root_id = db.insert_root("/tmp/library", "library", 1).unwrap();
        let scope = resolve_root_scope(&db.list_root_rows().unwrap(), root_id).unwrap();
        let profile = db
            .save_embedding_profile(EmbeddingProfileInput {
                id: None,
                name: "Default".into(),
                config: preset_config(),
            })
            .unwrap()
            .profile;
        let origin = profile.config.origin().unwrap();
        db.set_embedding_grant(
            &profile.id,
            profile.revision,
            "build",
            &origin,
            &scope,
            true,
            None,
        )
        .unwrap();
        db.delete_embedding_profile(&profile.id).unwrap();
        assert!(db.list_embedding_grants(&profile.id).unwrap().is_empty());
        assert!(db.get_embedding_profile(&profile.id).unwrap().is_none());
    }
}
