//! Built-in presets loaded from an embedded JSON file. The catalog is data
//! only; updating a preset never mutates existing profiles.

use serde::Serialize;

use crate::embedding::local::LocalPackManifest;
use crate::embedding::template::{EmbeddingTemplate, RerankTemplate, VerificationState};

const PRESETS_JSON: &str = include_str!("../../embedding_presets.json");
const DEFAULT_RECOMMENDED_MIN_SIMILARITY: f32 = 0.36;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddingPresetInfo {
    #[serde(flatten)]
    pub template: EmbeddingTemplate,
    pub supports_image: bool,
    /// Legacy boolean kept for older clients: true only for quality-verified presets.
    pub verified: bool,
    pub verification_state: VerificationState,
    pub recommended_min_similarity: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RerankPresetInfo {
    #[serde(flatten)]
    pub template: RerankTemplate,
    pub verified: bool,
    pub verification_state: VerificationState,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub embedding_presets: Vec<EmbeddingPresetInfo>,
    pub rerank_presets: Vec<RerankPresetInfo>,
    pub local_packs: Vec<LocalPackManifest>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCatalog {
    #[serde(default)]
    embedding_presets: Vec<EmbeddingTemplate>,
    #[serde(default)]
    rerank_presets: Vec<RerankTemplate>,
    #[serde(default)]
    local_packs: Vec<LocalPackManifest>,
}

pub fn catalog() -> Catalog {
    let raw: RawCatalog = serde_json::from_str(PRESETS_JSON).unwrap_or(RawCatalog {
        embedding_presets: Vec::new(),
        rerank_presets: Vec::new(),
        local_packs: Vec::new(),
    });
    Catalog {
        embedding_presets: raw
            .embedding_presets
            .into_iter()
            .map(|template| {
                let verification_state = template.verification_state();
                let recommended_min_similarity = template
                    .recommended_min_similarity()
                    .filter(|v| v.is_finite() && (-1.0..=1.0).contains(v))
                    .unwrap_or(DEFAULT_RECOMMENDED_MIN_SIMILARITY);
                EmbeddingPresetInfo {
                    supports_image: template
                        .modalities
                        .iter()
                        .any(|m| m.eq_ignore_ascii_case("image")),
                    verified: verification_state == VerificationState::QualityVerified,
                    verification_state,
                    recommended_min_similarity,
                    template,
                }
            })
            .collect(),
        rerank_presets: raw
            .rerank_presets
            .into_iter()
            .map(|template| {
                let verification_state = template.verification_state();
                RerankPresetInfo {
                    verified: verification_state == VerificationState::QualityVerified,
                    verification_state,
                    template,
                }
            })
            .collect(),
        local_packs: raw.local_packs,
    }
}

pub fn find_local_pack(id: &str, version: &str) -> Option<LocalPackManifest> {
    catalog()
        .local_packs
        .into_iter()
        .find(|pack| pack.id == id && pack.version == version)
}

#[cfg(test)]
pub fn find_embedding_preset(id: &str) -> Option<EmbeddingTemplate> {
    catalog()
        .embedding_presets
        .into_iter()
        .find(|preset| preset.template.id == id)
        .map(|preset| preset.template)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::embedding::template::{validate_embedding_template, validate_path};

    #[test]
    fn builtin_rerank_presets_are_valid() {
        let catalog = catalog();
        assert!(!catalog.rerank_presets.is_empty());
        for preset in &catalog.rerank_presets {
            preset
                .template
                .validate()
                .unwrap_or_else(|e| panic!("{}: {e}", preset.template.id));
            assert!(preset.template.request.url.starts_with("https://"));
        }
    }

    #[test]
    fn builtin_embedding_presets_are_valid_and_render_samples() {
        let catalog = catalog();
        assert!(!catalog.embedding_presets.is_empty());
        for preset in &catalog.embedding_presets {
            // Presets must declare image support and pass local template validation.
            assert!(preset.supports_image);
            validate_embedding_template(&preset.template)
                .unwrap_or_else(|e| panic!("{}: {e}", preset.template.id));
            validate_path(&preset.template.response.embedding_path).unwrap();
            assert!(preset.template.request.url.starts_with("https://"));
        }
    }

    #[test]
    fn builtin_local_packs_are_valid_manifests() {
        let catalog = catalog();
        for pack in &catalog.local_packs {
            pack.validate()
                .unwrap_or_else(|e| panic!("{}: {e}", pack.id));
            assert!(pack.files.iter().all(|f| f.url.starts_with("https://")));
            assert!(pack.total_bytes() > 0);
        }
    }
}
