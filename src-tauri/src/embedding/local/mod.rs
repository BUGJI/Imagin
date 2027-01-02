//! Local ONNX model packs: manifest validation, pack manager, image
//! preprocessing and probe helpers. Model inference lives in `engine.rs`.

pub mod engine;
pub mod tokenizer;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, RgbaImage};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::cache::budget::DecodeBudget;
use crate::cache::thumb;
use crate::embedding::preprocess::{composite_white, probe_image_bytes};
use crate::error::AppError;
use crate::model_pack::{self, PackFile};

pub use engine::LocalEngine;

pub const EVENT_MODEL_PROGRESS: &str = "embedding-model-progress";
pub const EVENT_MODELS_CHANGED: &str = "embedding-models-changed";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocalPackFile {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocalLicense {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LocalPreprocess {
    pub version: u32,
    pub shortest_side: u32,
    pub crop_size: u32,
    pub resize: String,
    pub mean: [f32; 3],
    pub std: [f32; 3],
    pub interpolation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocalTokenizerSpec {
    pub kind: String,
    pub vocab: String,
    pub max_tokens: usize,
    #[serde(default = "default_true")]
    pub lowercase: bool,
    #[serde(default = "default_dtype")]
    pub dtype: String,
}

fn default_true() -> bool {
    true
}

fn default_dtype() -> String {
    "int64".into()
}

fn default_pooling() -> String {
    "none".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LocalProjection {
    pub file: String,
    pub in_dim: u32,
    pub out_dim: u32,
    #[serde(default)]
    pub bias_file: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LocalVisionSpec {
    pub file: String,
    pub input: String,
    pub output: String,
    #[serde(default = "default_pooling")]
    pub pooling: String,
    #[serde(default)]
    pub projection: Option<LocalProjection>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LocalTextSpec {
    pub file: String,
    pub input_ids: String,
    pub attention_mask: String,
    #[serde(default)]
    pub token_type_ids: Option<String>,
    pub output: String,
    #[serde(default = "default_pooling")]
    pub pooling: String,
    #[serde(default)]
    pub projection: Option<LocalProjection>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LocalPackManifest {
    #[serde(default = "default_schema")]
    pub schema_version: u32,
    pub id: String,
    pub version: String,
    pub display_name: String,
    pub dim: u32,
    #[serde(default)]
    pub modalities: Vec<String>,
    #[serde(default)]
    pub instruction_aware: bool,
    #[serde(default)]
    pub query_template: String,
    pub preprocess: LocalPreprocess,
    pub tokenizer: LocalTokenizerSpec,
    pub vision: LocalVisionSpec,
    pub text: LocalTextSpec,
    pub files: Vec<LocalPackFile>,
    #[serde(default)]
    pub license: Option<LocalLicense>,
    #[serde(default)]
    pub docs_url: Option<String>,
    #[serde(default)]
    pub verified_at: Option<String>,
    #[serde(default)]
    pub endpoint_verified_at: Option<String>,
    #[serde(default)]
    pub quality_verified_at: Option<String>,
    #[serde(default)]
    pub verification_summary: Option<String>,
    #[serde(default)]
    pub threshold_calibration: Option<crate::embedding::template::ThresholdCalibration>,
}

impl LocalPackManifest {
    /// Compares the fields that define model execution and cache identity.
    /// Descriptive/verification metadata (display name, docs, timestamps,
    /// threshold calibration) can evolve with catalog updates without
    /// invalidating an older profile snapshot.
    pub fn same_runtime_config(&self, other: &Self) -> bool {
        self.schema_version == other.schema_version
            && self.id == other.id
            && self.version == other.version
            && self.dim == other.dim
            && self.modalities == other.modalities
            && self.instruction_aware == other.instruction_aware
            && self.query_template == other.query_template
            && self.preprocess == other.preprocess
            && self.tokenizer == other.tokenizer
            && self.vision == other.vision
            && self.text == other.text
            && self.files == other.files
    }

    pub fn verification_state(&self) -> crate::embedding::template::VerificationState {
        crate::embedding::template::resolve_verification_state(
            self.verified_at.as_deref(),
            self.endpoint_verified_at.as_deref(),
            self.quality_verified_at.as_deref(),
        )
    }

    pub fn recommended_min_similarity(&self) -> f32 {
        self.threshold_calibration
            .as_ref()
            .map(|c| c.recommended)
            .filter(|v| v.is_finite() && (-1.0..=1.0).contains(v))
            .unwrap_or(crate::embedding::profile::DEFAULT_MIN_SIMILARITY)
    }
}

fn default_schema() -> u32 {
    1
}

fn valid_segment(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && value.len() <= 96
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn valid_model_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 128 && name.bytes().all(|b| !b.is_ascii_control())
}

fn validate_projection(
    projection: &Option<LocalProjection>,
    dim: u32,
    file_names: &[&str],
) -> Result<(), String> {
    let Some(projection) = projection else {
        return Ok(());
    };
    model_pack::validate_file_name(&projection.file)
        .map_err(|_| "invalidProjectionFile".to_string())?;
    if !file_names.contains(&projection.file.as_str()) {
        return Err("projectionFileNotListed".into());
    }
    if let Some(bias) = &projection.bias_file {
        model_pack::validate_file_name(bias).map_err(|_| "invalidProjectionFile".to_string())?;
        if !file_names.contains(&bias.as_str()) {
            return Err("projectionFileNotListed".into());
        }
    }
    if projection.in_dim == 0 || projection.in_dim > 8192 || projection.out_dim != dim {
        return Err("invalidProjectionDims".into());
    }
    Ok(())
}

impl LocalPackManifest {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != 1 {
            return Err("unsupportedSchema".into());
        }
        if !valid_segment(&self.id) || !valid_segment(&self.version) {
            return Err("invalidPackId".into());
        }
        if self.display_name.trim().is_empty() || !valid_model_name(&self.display_name) {
            return Err("invalidDisplayName".into());
        }
        if !(1..=8192).contains(&self.dim) {
            return Err("invalidDimension".into());
        }
        let has_image = self.modalities.iter().any(|m| m == "image");
        let has_text = self.modalities.iter().any(|m| m == "text");
        if !has_image || !has_text {
            return Err("modalitiesRequired".into());
        }
        let pre = &self.preprocess;
        if pre.version == 0
            || !(1..=2048).contains(&pre.shortest_side)
            || !(1..=2048).contains(&pre.crop_size)
            || !matches!(
                pre.resize.as_str(),
                "shortest_side_then_center_crop" | "direct"
            )
            || !matches!(
                pre.interpolation.as_str(),
                "bicubic" | "bilinear" | "nearest"
            )
            || pre.mean.iter().any(|v| !v.is_finite())
            || pre.std.iter().any(|v| !v.is_finite() || *v <= 0.0)
        {
            return Err("invalidPreprocess".into());
        }
        if self.tokenizer.kind != "bert-vocab"
            || !(2..=512).contains(&self.tokenizer.max_tokens)
            || !matches!(self.tokenizer.dtype.as_str(), "int64" | "int32")
        {
            return Err("invalidTokenizer".into());
        }
        if !valid_model_name(&self.vision.input)
            || !valid_model_name(&self.vision.output)
            || !valid_model_name(&self.text.input_ids)
            || !valid_model_name(&self.text.attention_mask)
            || !valid_model_name(&self.text.output)
            || self
                .text
                .token_type_ids
                .as_deref()
                .is_some_and(|name| !valid_model_name(name))
        {
            return Err("invalidModelNames".into());
        }
        if !matches!(self.vision.pooling.as_str(), "none" | "mean" | "cls")
            || !matches!(self.text.pooling.as_str(), "none" | "mean" | "cls")
        {
            return Err("invalidPooling".into());
        }
        let pack_files: Vec<PackFile> = self
            .files
            .iter()
            .map(|file| PackFile {
                name: file.name.clone(),
                url: file.url.clone(),
                size: file.size,
                sha256: file.sha256.clone(),
            })
            .collect();
        model_pack::validate_file_specs(&pack_files).map_err(|e| e.to_string())?;
        let mut names = Vec::new();
        for file in &self.files {
            if names.contains(&file.name.as_str()) {
                return Err("duplicateFile".into());
            }
            names.push(file.name.as_str());
        }
        for name in [
            self.tokenizer.vocab.as_str(),
            self.vision.file.as_str(),
            self.text.file.as_str(),
        ] {
            if !names.contains(&name) {
                return Err("fileNotListed".into());
            }
        }
        validate_projection(&self.vision.projection, self.dim, &names)?;
        validate_projection(&self.text.projection, self.dim, &names)?;
        Ok(())
    }

    pub fn pack_files(&self) -> Vec<PackFile> {
        self.files
            .iter()
            .map(|file| PackFile {
                name: file.name.clone(),
                url: file.url.clone(),
                size: file.size,
                sha256: file.sha256.clone(),
            })
            .collect()
    }

    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalPackView {
    #[serde(flatten)]
    pub manifest: LocalPackManifest,
    pub installed: bool,
    pub downloading: bool,
    pub downloaded: u64,
    pub total: u64,
    pub verification_state: crate::embedding::template::VerificationState,
    pub recommended_min_similarity: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModelProgress {
    pub pack_id: String,
    pub phase: String,
    pub file_index: usize,
    pub file_count: usize,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub error: Option<String>,
}

/// Global single-download manager for built-in local embedding packs.
#[derive(Clone)]
pub struct LocalModels {
    root: PathBuf,
    staging: PathBuf,
    busy: Arc<Mutex<Option<String>>>,
    cancel: Arc<AtomicBool>,
    downloaded: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
}

impl LocalModels {
    pub fn new(base: &Path) -> Self {
        let root = base.join("models").join("embedding");
        let staging = root.join(".staging");
        let _ = fs::remove_dir_all(&staging);
        Self {
            root,
            staging,
            busy: Arc::new(Mutex::new(None)),
            cancel: Arc::new(AtomicBool::new(false)),
            downloaded: Arc::new(AtomicU64::new(0)),
            total: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn pack_dir(&self, pack: &LocalPackManifest) -> PathBuf {
        self.root.join(&pack.id).join(&pack.version)
    }

    pub fn installed_dir(&self, pack: &LocalPackManifest) -> Option<PathBuf> {
        let dir = self.pack_dir(pack);
        dir.is_dir().then_some(dir)
    }

    pub fn view(&self, pack: &LocalPackManifest) -> LocalPackView {
        let installed = self.installed_dir(pack).is_some();
        let active = self.busy.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let downloading = active.as_deref() == Some(pack.id.as_str());
        LocalPackView {
            manifest: pack.clone(),
            installed,
            downloading,
            downloaded: if downloading {
                self.downloaded.load(Ordering::Relaxed)
            } else {
                0
            },
            total: pack.total_bytes(),
            verification_state: pack.verification_state(),
            recommended_min_similarity: pack.recommended_min_similarity(),
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    fn emit_progress(app: &AppHandle, payload: &LocalModelProgress) {
        let _ = app.emit(EVENT_MODEL_PROGRESS, payload);
    }

    pub async fn install(&self, app: AppHandle, pack: LocalPackManifest) -> Result<(), AppError> {
        pack.validate()
            .map_err(|reason| AppError::with_detail("embeddingModelDownloadFailed", reason))?;
        let dest = self.pack_dir(&pack);
        {
            let mut busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
            if busy.is_some() || dest.exists() {
                return Err(AppError::new("embeddingModelBusy"));
            }
            *busy = Some(pack.id.clone());
        }
        let total = pack.total_bytes();
        self.cancel.store(false, Ordering::Release);
        self.downloaded.store(0, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
        let file_count = pack.files.len();
        Self::emit_progress(
            &app,
            &LocalModelProgress {
                pack_id: pack.id.clone(),
                phase: "download".into(),
                file_index: 0,
                file_count,
                downloaded_bytes: 0,
                total_bytes: total,
                error: None,
            },
        );
        let result = self.fetch(&app, &pack, total, file_count).await;
        if result.is_err() {
            let _ = fs::remove_dir_all(&self.staging);
        }
        let cancelled = self.cancel.load(Ordering::Acquire);
        *self.busy.lock().unwrap_or_else(|e| e.into_inner()) = None;
        match result {
            Ok(()) => {
                Self::emit_progress(
                    &app,
                    &LocalModelProgress {
                        pack_id: pack.id.clone(),
                        phase: "done".into(),
                        file_index: file_count,
                        file_count,
                        downloaded_bytes: total,
                        total_bytes: total,
                        error: None,
                    },
                );
                let _ = app.emit(EVENT_MODELS_CHANGED, ());
                Ok(())
            }
            Err(_err) => {
                let code = if cancelled {
                    "embeddingModelCancelled"
                } else {
                    "embeddingModelDownloadFailed"
                };
                Self::emit_progress(
                    &app,
                    &LocalModelProgress {
                        pack_id: pack.id.clone(),
                        phase: "error".into(),
                        file_index: 0,
                        file_count,
                        downloaded_bytes: self.downloaded.load(Ordering::Relaxed),
                        total_bytes: total,
                        error: Some(code.to_string()),
                    },
                );
                let _ = app.emit(EVENT_MODELS_CHANGED, ());
                Err(AppError::new(code))
            }
        }
    }

    async fn fetch(
        &self,
        app: &AppHandle,
        pack: &LocalPackManifest,
        total: u64,
        file_count: usize,
    ) -> anyhow::Result<()> {
        let client = model_pack::build_client(true)?;
        let files = pack.pack_files();
        let dest = self.pack_dir(pack);
        let last_emit = Mutex::new(Instant::now() - Duration::from_millis(200));
        let app_handle = app.clone();
        let pack_id = pack.id.clone();
        let progress = move |downloaded: u64, file_index: usize| {
            let mut last = last_emit.lock().unwrap_or_else(|e| e.into_inner());
            if last.elapsed() >= Duration::from_millis(100) || downloaded == total {
                *last = Instant::now();
                Self::emit_progress(
                    &app_handle,
                    &LocalModelProgress {
                        pack_id: pack_id.clone(),
                        phase: "download".into(),
                        file_index,
                        file_count,
                        downloaded_bytes: downloaded,
                        total_bytes: total,
                        error: None,
                    },
                );
            }
        };
        model_pack::install_pack(
            &client,
            &self.staging,
            &dest,
            &files,
            &self.cancel,
            &progress,
        )
        .await
    }

    pub fn remove(&self, pack: &LocalPackManifest) -> Result<(), AppError> {
        let busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        if busy.is_some() {
            return Err(AppError::new("embeddingModelBusy"));
        }
        let dir = self.root.join(&pack.id);
        if dir.exists() {
            fs::remove_dir_all(&dir)
                .map_err(|e| AppError::with_detail("embeddingModelRemoveFailed", e))?;
        }
        Ok(())
    }
}

/// Apply the optional local query template once. Values are inserted in a
/// single pass and never re-scanned.
pub fn local_query_text(pack: &LocalPackManifest, instruction: &str, query: &str) -> String {
    if !pack.instruction_aware {
        return query.to_string();
    }
    let template = if pack.query_template.is_empty() {
        "{instruction} {query}"
    } else if pack.query_template.contains("{query}")
        || pack.query_template.contains("{instruction}")
    {
        pack.query_template.as_str()
    } else {
        return format!("{} {query}", pack.query_template);
    };
    let mut out = String::with_capacity(template.len() + query.len() + instruction.len());
    let mut rest = template;
    while !rest.is_empty() {
        if let Some(stripped) = rest.strip_prefix("{query}") {
            out.push_str(query);
            rest = stripped;
        } else if let Some(stripped) = rest.strip_prefix("{instruction}") {
            out.push_str(instruction);
            rest = stripped;
        } else {
            let ch = rest.chars().next().unwrap();
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    out
}

fn filter_of(name: &str) -> FilterType {
    match name {
        "bilinear" => FilterType::Triangle,
        "nearest" => FilterType::Nearest,
        _ => FilterType::CatmullRom,
    }
}

pub fn prepare_dynamic_image_tensor(
    image: &DynamicImage,
    pre: &LocalPreprocess,
) -> Result<Vec<f32>, AppError> {
    let crop = pre.crop_size;
    if crop == 0 || crop > 2048 {
        return Err(AppError::new("embeddingLocalInferenceFailed"));
    }
    let filter = filter_of(&pre.interpolation);
    let cropped = if pre.resize == "direct" {
        image.resize_exact(crop, crop, filter)
    } else {
        let (w, h) = image.dimensions();
        if w == 0 || h == 0 {
            return Err(AppError::new("embeddingUnsupportedImage"));
        }
        let shortest = pre.shortest_side.max(crop) as f64;
        let scale = shortest / f64::from(w.min(h));
        let new_w = ((f64::from(w) * scale).round() as u32).max(crop);
        let new_h = ((f64::from(h) * scale).round() as u32).max(crop);
        let resized = image.resize_exact(new_w, new_h, filter);
        let x = (new_w - crop) / 2;
        let y = (new_h - crop) / 2;
        resized.crop_imm(x, y, crop, crop)
    };
    let rgb = cropped.to_rgb8();
    let (w, h) = (crop as usize, crop as usize);
    let mut data = vec![0f32; 3 * w * h];
    for (x, y, pixel) in rgb.enumerate_pixels() {
        for c in 0..3usize {
            let value = (f32::from(pixel[c]) / 255.0 - pre.mean[c]) / pre.std[c];
            data[c * w * h + y as usize * w + x as usize] = value;
        }
    }
    Ok(data)
}

pub fn prepare_local_image(
    path: &Path,
    budget: &DecodeBudget,
    pre: &LocalPreprocess,
) -> Result<Vec<f32>, AppError> {
    let (w, h, rgba) = thumb::decode_full_image_rgba(path, budget)?;
    let image = DynamicImage::ImageRgba8(
        RgbaImage::from_raw(w, h, rgba)
            .ok_or_else(|| AppError::new("embeddingUnsupportedImage"))?,
    );
    let image = composite_white(&image);
    prepare_dynamic_image_tensor(&image, pre)
}

pub fn probe_local_tensor(pre: &LocalPreprocess) -> Result<Vec<f32>, AppError> {
    let bytes = probe_image_bytes()?;
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
        .map_err(|e| AppError::with_detail("embeddingUnsupportedImage", e))?;
    prepare_dynamic_image_tensor(&image, pre)
}

/// Build a profile config snapshot for a built-in local pack.
#[cfg(test)]
pub fn local_profile_config(
    pack: &LocalPackManifest,
) -> crate::embedding::profile::EmbeddingProfileConfig {
    use crate::embedding::template::{
        EmbeddingDefaults, EmbeddingRequestTemplate, EmbeddingResponseTemplate, EmbeddingTemplate,
    };
    let template = EmbeddingTemplate {
        schema_version: 1,
        id: pack.id.clone(),
        name: pack.display_name.clone(),
        modalities: pack.modalities.clone(),
        model: pack.id.clone(),
        deployment_revision: pack.version.clone(),
        defaults: EmbeddingDefaults {
            dim: pack.dim,
            query_instruction: String::new(),
            doc_instruction: String::new(),
            max_side: pack.preprocess.crop_size.clamp(224, 2048),
            format: "jpeg".into(),
            quality: 85,
        },
        request: EmbeddingRequestTemplate {
            url: String::new(),
            headers: Vec::new(),
            image_body: String::new(),
            text_body: String::new(),
        },
        response: EmbeddingResponseTemplate {
            embedding_path: String::new(),
        },
        docs_url: pack.docs_url.clone(),
        verified_at: pack.verified_at.clone(),
        endpoint_verified_at: pack.endpoint_verified_at.clone(),
        quality_verified_at: pack.quality_verified_at.clone(),
        verification_summary: pack.verification_summary.clone(),
        threshold_calibration: pack.threshold_calibration.clone(),
    };
    crate::embedding::profile::EmbeddingProfileConfig {
        kind: "local".into(),
        source: "local".into(),
        preset_id: None,
        template,
        model: pack.id.clone(),
        deployment_revision: pack.version.clone(),
        dim: pack.dim,
        query_instruction: String::new(),
        doc_instruction: String::new(),
        max_side: pack.preprocess.crop_size.clamp(224, 2048),
        format: "jpeg".into(),
        quality: 85,
        min_similarity: Some(pack.recommended_min_similarity()),
        local_pack: Some(pack.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_pack() -> LocalPackManifest {
        LocalPackManifest {
            schema_version: 1,
            id: "test-pack".into(),
            version: "1.0.0".into(),
            display_name: "Test Pack".into(),
            dim: 4,
            modalities: vec!["text".into(), "image".into()],
            instruction_aware: false,
            query_template: String::new(),
            preprocess: LocalPreprocess {
                version: 1,
                shortest_side: 8,
                crop_size: 8,
                resize: "shortest_side_then_center_crop".into(),
                mean: [0.5, 0.5, 0.5],
                std: [0.5, 0.5, 0.5],
                interpolation: "bilinear".into(),
            },
            tokenizer: LocalTokenizerSpec {
                kind: "bert-vocab".into(),
                vocab: "vocab.txt".into(),
                max_tokens: 8,
                lowercase: true,
                dtype: "int64".into(),
            },
            vision: LocalVisionSpec {
                file: "vision.onnx".into(),
                input: "pixel_values".into(),
                output: "embedding".into(),
                pooling: "none".into(),
                projection: None,
            },
            text: LocalTextSpec {
                file: "text.onnx".into(),
                input_ids: "input_ids".into(),
                attention_mask: "attention_mask".into(),
                token_type_ids: None,
                output: "embedding".into(),
                pooling: "none".into(),
                projection: None,
            },
            files: vec![
                LocalPackFile {
                    name: "vision.onnx".into(),
                    url: "https://example.com/vision.onnx".into(),
                    size: 10,
                    sha256: "a".repeat(64),
                },
                LocalPackFile {
                    name: "text.onnx".into(),
                    url: "https://example.com/text.onnx".into(),
                    size: 10,
                    sha256: "b".repeat(64),
                },
                LocalPackFile {
                    name: "vocab.txt".into(),
                    url: "https://example.com/vocab.txt".into(),
                    size: 10,
                    sha256: "c".repeat(64),
                },
            ],
            license: None,
            docs_url: None,
            verified_at: None,
            endpoint_verified_at: None,
            quality_verified_at: None,
            verification_summary: None,
            threshold_calibration: None,
        }
    }

    #[test]
    fn validates_manifest_and_rejects_unsafe_files() {
        let pack = sample_pack();
        pack.validate().unwrap();
        let mut bad = pack.clone();
        bad.id = "../escape".into();
        assert_eq!(bad.validate().unwrap_err(), "invalidPackId");
        let mut bad = pack.clone();
        bad.files[0].url = "http://example.com/x".into();
        assert!(bad.validate().is_err());
        let mut bad = pack.clone();
        bad.files[0].name = "not-listed.onnx".into();
        assert_eq!(bad.validate().unwrap_err(), "fileNotListed");
        let mut bad = pack.clone();
        bad.vision.projection = Some(LocalProjection {
            file: "proj.bin".into(),
            in_dim: 8,
            out_dim: 4,
            bias_file: None,
        });
        assert_eq!(bad.validate().unwrap_err(), "projectionFileNotListed");
    }

    #[test]
    fn preprocess_produces_chw_normalized_tensor() {
        let pre = sample_pack().preprocess;
        let img =
            DynamicImage::ImageRgba8(RgbaImage::from_pixel(16, 8, image::Rgba([255, 0, 0, 255])));
        let data = prepare_dynamic_image_tensor(&img, &pre).unwrap();
        assert_eq!(data.len(), 3 * 8 * 8);
        // R=255 -> (1 - 0.5)/0.5 = 1.0; G/B=0 -> -1.0.
        assert!((data[0] - 1.0).abs() < 1e-5);
        assert!((data[64] + 1.0).abs() < 1e-5);
        assert!((data[128] + 1.0).abs() < 1e-5);
    }

    #[test]
    fn local_query_template_is_single_pass() {
        let mut pack = sample_pack();
        pack.instruction_aware = true;
        pack.query_template = "{instruction}: {query}".into();
        assert_eq!(
            local_query_text(&pack, "find", "a {instruction} cat"),
            "find: a {instruction} cat"
        );
        pack.instruction_aware = false;
        assert_eq!(local_query_text(&pack, "find", "cat"), "cat");
    }

    #[test]
    #[ignore = "requires IMAGIN_EMBED_LOCAL_PACK_DIR pointing to an installed chinese-clip-vit-b-16-onnx pack"]
    fn real_local_pack_smoke() {
        let dir =
            std::env::var("IMAGIN_EMBED_LOCAL_PACK_DIR").expect("set IMAGIN_EMBED_LOCAL_PACK_DIR");
        let pack =
            crate::embedding::catalog::find_local_pack("chinese-clip-vit-b-16-onnx", "1.0.0")
                .unwrap();
        let engine = LocalEngine::load(&pack, Path::new(&dir)).unwrap();
        let tensor = probe_local_tensor(&pack.preprocess).unwrap();
        let started = Instant::now();
        let image = engine.embed_image_tensor(&tensor).unwrap();
        let image_ms = started.elapsed().as_millis();
        let started = Instant::now();
        let text = engine.embed_text("一只猫").unwrap();
        let text_ms = started.elapsed().as_millis();
        assert_eq!(image.len(), pack.dim as usize);
        assert_eq!(text.len(), pack.dim as usize);
        let similarity: f32 = image.iter().zip(&text).map(|(a, b)| a * b).sum();
        assert!(similarity.is_finite());
        println!("local pack smoke: dim={} image={image_ms}ms text={text_ms}ms similarity={similarity:.4}", pack.dim);
    }

    #[test]
    #[ignore = "requires IMAGIN_EMBED_LOCAL_PACK_DIR pointing to an installed chinese-clip-vit-b-16-onnx pack"]
    fn real_local_pack_benchmark() {
        let dir =
            std::env::var("IMAGIN_EMBED_LOCAL_PACK_DIR").expect("set IMAGIN_EMBED_LOCAL_PACK_DIR");
        let pack =
            crate::embedding::catalog::find_local_pack("chinese-clip-vit-b-16-onnx", "1.0.0")
                .unwrap();
        let started = Instant::now();
        let engine = LocalEngine::load(&pack, Path::new(&dir)).unwrap();
        let cold_ms = started.elapsed().as_millis();
        let tensor = probe_local_tensor(&pack.preprocess).unwrap();
        let _ = engine.embed_image_tensor(&tensor).unwrap();
        let _ = engine.embed_text("warmup").unwrap();
        let mut image_times = Vec::new();
        for _ in 0..5 {
            let started = Instant::now();
            let _ = engine.embed_image_tensor(&tensor).unwrap();
            image_times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        let mut text_times = Vec::new();
        for query in [
            "一只猫",
            "夜晚下雨的街道",
            "红色的花",
            "海边的日落",
            "城市夜景",
            "雪山",
            "森林",
            "一群人",
            "食物",
            "汽车",
        ] {
            let started = Instant::now();
            let _ = engine.embed_text(query).unwrap();
            text_times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        image_times.sort_by(|a, b| a.partial_cmp(b).unwrap());
        text_times.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!(
            "local pack benchmark: dim={} cold_load={cold_ms}ms image_p50={:.1}ms image_p95={:.1}ms text_p50={:.1}ms text_p95={:.1}ms",
            pack.dim,
            image_times[image_times.len() / 2],
            image_times[(image_times.len() * 95 / 100).min(image_times.len() - 1)],
            text_times[text_times.len() / 2],
            text_times[(text_times.len() * 95 / 100).min(text_times.len() - 1)]
        );
    }

    #[test]
    fn local_profile_config_has_stable_keys_and_validates() {
        let pack = sample_pack();
        let config = local_profile_config(&pack);
        config.validate().unwrap();
        assert_eq!(config.kind, "local");
        let image = config.image_key().unwrap();
        let text = config.text_key().unwrap();
        let mut other = config.clone();
        other.query_instruction = "unused".into();
        assert_eq!(other.image_key().unwrap(), image);
        assert_eq!(other.text_key().unwrap(), text);
        let mut changed = config.clone();
        changed.local_pack.as_mut().unwrap().preprocess.crop_size = 16;
        assert_ne!(changed.image_key().unwrap(), image);
        assert_eq!(changed.text_key().unwrap(), text);
    }
}
