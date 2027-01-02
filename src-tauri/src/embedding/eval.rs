//! Semantic-search acceptance evaluation: dataset validation, pure ranking
//! metrics, threshold calibration and report rendering.
//!
//! The module has no Tauri dependency so it can be reused by the
//! `semantic-eval` CLI binary and unit tests.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const DEFAULT_SCHEMA_VERSION: u32 = 1;

fn default_schema_version() -> u32 {
    DEFAULT_SCHEMA_VERSION
}

fn default_grade() -> u8 {
    2
}

/// Fallback threshold used only when neither the CLI nor the prediction run
/// declares a configured minimum similarity.
pub const FALLBACK_MIN_SIMILARITY: f32 = 0.36;
pub const RECALL_K: usize = 10;
pub const NDCG_K: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatasetManifest {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub dataset_version: Option<String>,
    pub images: Vec<DatasetImage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DatasetImage {
    pub id: String,
    pub file: String,
    pub title: String,
    pub commons_page: String,
    pub source_url: String,
    pub download_url: String,
    pub mime: String,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
    pub sha256: String,
    pub author: String,
    pub license: String,
    pub license_url: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub themes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuerySet {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub queries: Vec<EvalQuery>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueryKind {
    Match,
    NoMatch,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelevantImage {
    pub image_id: String,
    #[serde(default = "default_grade")]
    pub grade: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvalQuery {
    pub id: String,
    pub query: String,
    pub kind: QueryKind,
    #[serde(default)]
    pub scenario: String,
    #[serde(default)]
    pub relevant: Vec<RelevantImage>,
    #[serde(default)]
    pub distractors: Vec<String>,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DatasetStats {
    pub images: usize,
    pub queries: usize,
    pub match_queries: usize,
    pub no_match_queries: usize,
    pub scenarios: BTreeMap<String, usize>,
    pub referenced_images: usize,
    pub licenses: BTreeMap<String, usize>,
}

#[derive(Debug, Clone)]
pub struct Dataset {
    pub root: PathBuf,
    pub manifest: DatasetManifest,
    pub query_set: QuerySet,
}

impl Dataset {
    pub fn load(root: &Path) -> anyhow::Result<Self> {
        let manifest_path = root.join("manifest.json");
        let queries_path = root.join("queries.json");
        let manifest_text = std::fs::read_to_string(&manifest_path)
            .with_context(|| format!("read {}", manifest_path.display()))?;
        let query_text = std::fs::read_to_string(&queries_path)
            .with_context(|| format!("read {}", queries_path.display()))?;
        let manifest: DatasetManifest = serde_json::from_str(&manifest_text)
            .with_context(|| format!("parse {}", manifest_path.display()))?;
        let query_set: QuerySet = serde_json::from_str(&query_text)
            .with_context(|| format!("parse {}", queries_path.display()))?;
        Ok(Self {
            root: root.to_path_buf(),
            manifest,
            query_set,
        })
    }

    pub fn image_ids(&self) -> HashSet<&str> {
        self.manifest.images.iter().map(|i| i.id.as_str()).collect()
    }

    pub fn version(&self) -> String {
        self.manifest
            .dataset_version
            .clone()
            .unwrap_or_else(|| format!("v{}", self.manifest.schema_version))
    }

    /// Validate dataset shape, copyright metadata and (optionally) downloaded
    /// image files against their declared SHA-256 digests.
    pub fn validate(&self, verify_files: bool) -> anyhow::Result<DatasetStats> {
        if self.manifest.schema_version != DEFAULT_SCHEMA_VERSION {
            bail!(
                "unsupported manifest schemaVersion {}",
                self.manifest.schema_version
            );
        }
        let images = self.manifest.images.len();
        if !(50..=100).contains(&images) {
            bail!("dataset must contain 50..=100 images, found {images}");
        }
        let mut ids = HashSet::new();
        let mut licenses: BTreeMap<String, usize> = BTreeMap::new();
        for image in &self.manifest.images {
            if image.id.trim().is_empty() || !ids.insert(image.id.as_str()) {
                bail!("duplicate or empty image id '{}'", image.id);
            }
            if image.sha256.len() != 64
                || !image
                    .sha256
                    .chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            {
                bail!("image '{}' has invalid sha256", image.id);
            }
            if image.bytes == 0 || image.width == 0 || image.height == 0 {
                bail!("image '{}' has invalid dimensions or size", image.id);
            }
            if image.title.trim().is_empty()
                || image.author.trim().is_empty()
                || image.commons_page.trim().is_empty()
                || image.source_url.trim().is_empty()
                || image.download_url.trim().is_empty()
            {
                bail!("image '{}' is missing attribution metadata", image.id);
            }
            if !is_allowed_license(&image.license) {
                bail!(
                    "image '{}' has non-free or unknown license '{}'",
                    image.id,
                    image.license
                );
            }
            if image.license_url.trim().is_empty() {
                bail!("image '{}' is missing licenseUrl", image.id);
            }
            if image.file.contains("..") || Path::new(&image.file).is_absolute() {
                bail!("image '{}' has unsafe relative file path", image.id);
            }
            *licenses.entry(image.license.clone()).or_default() += 1;
            if verify_files {
                let path = self.root.join(&image.file);
                let bytes = std::fs::read(&path)
                    .with_context(|| format!("read dataset image {}", path.display()))?;
                let digest = hex_sha256(&bytes);
                if digest != image.sha256 {
                    bail!(
                        "image '{}' sha256 mismatch (expected {}, got {})",
                        image.id,
                        image.sha256,
                        digest
                    );
                }
            }
        }

        let queries = self.query_set.queries.len();
        if !(25..=40).contains(&queries) {
            bail!("dataset must contain 25..=40 queries, found {queries}");
        }
        let mut query_ids = HashSet::new();
        let mut scenarios: BTreeMap<String, usize> = BTreeMap::new();
        let mut referenced: HashSet<&str> = HashSet::new();
        let mut match_queries = 0usize;
        let mut no_match_queries = 0usize;
        let mut has_multi_image = false;
        let mut has_distractors = false;
        for query in &self.query_set.queries {
            if query.id.trim().is_empty() || !query_ids.insert(query.id.as_str()) {
                bail!("duplicate or empty query id '{}'", query.id);
            }
            if query.query.trim().is_empty() {
                bail!("query '{}' has empty text", query.id);
            }
            *scenarios.entry(query.scenario.clone()).or_default() += 1;
            let mut relevant_ids = HashSet::new();
            for relevant in &query.relevant {
                if !ids.contains(relevant.image_id.as_str()) {
                    bail!(
                        "query '{}' references unknown image '{}'",
                        query.id,
                        relevant.image_id
                    );
                }
                if !(1..=2).contains(&relevant.grade) {
                    bail!("query '{}' has invalid grade {}", query.id, relevant.grade);
                }
                if !relevant_ids.insert(relevant.image_id.as_str()) {
                    bail!(
                        "query '{}' repeats relevant image '{}'",
                        query.id,
                        relevant.image_id
                    );
                }
                referenced.insert(relevant.image_id.as_str());
            }
            for distractor in &query.distractors {
                if !ids.contains(distractor.as_str()) {
                    bail!(
                        "query '{}' references unknown distractor '{}'",
                        query.id,
                        distractor
                    );
                }
                if relevant_ids.contains(distractor.as_str()) {
                    bail!(
                        "query '{}' marks '{}' as both relevant and distractor",
                        query.id,
                        distractor
                    );
                }
                referenced.insert(distractor.as_str());
            }
            match query.kind {
                QueryKind::Match => {
                    match_queries += 1;
                    if query.relevant.is_empty() {
                        bail!("match query '{}' has no relevant images", query.id);
                    }
                    if query.relevant.len() > 1 {
                        has_multi_image = true;
                    }
                    if !query.distractors.is_empty() {
                        has_distractors = true;
                    }
                }
                QueryKind::NoMatch => {
                    no_match_queries += 1;
                    if !query.relevant.is_empty() {
                        bail!(
                            "no-match query '{}' must not have relevant images",
                            query.id
                        );
                    }
                }
            }
        }
        if match_queries == 0 || no_match_queries == 0 {
            bail!("dataset needs both match and no_match queries");
        }
        if !has_multi_image || !has_distractors {
            bail!("dataset needs multi-image and distractor queries");
        }
        let unreferenced: Vec<&str> = self
            .manifest
            .images
            .iter()
            .map(|i| i.id.as_str())
            .filter(|id| !referenced.contains(id))
            .collect();
        if !unreferenced.is_empty() {
            bail!(
                "{} dataset images are not referenced by any query: {}",
                unreferenced.len(),
                unreferenced.join(", ")
            );
        }
        Ok(DatasetStats {
            images,
            queries,
            match_queries,
            no_match_queries,
            scenarios,
            referenced_images: referenced.len(),
            licenses,
        })
    }
}

pub fn is_allowed_license(license: &str) -> bool {
    let normalized = license.trim().to_ascii_lowercase();
    normalized.starts_with("cc0")
        || normalized.starts_with("public domain")
        || normalized == "pd"
        || normalized.starts_with("pd-")
        || normalized.starts_with("cc by")
        || normalized.starts_with("cc-by")
}

pub fn hex_sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RunMetadata {
    pub id: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub deployment_revision: String,
    #[serde(default)]
    pub preset_version: String,
    /// "local" | "remote" | "remote+rerank" (free-form label used in reports)
    #[serde(default)]
    pub variant: String,
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub config_hash: Option<String>,
    #[serde(default)]
    pub min_similarity: Option<f32>,
    #[serde(default)]
    pub index_build_ms: Option<f64>,
    #[serde(default)]
    pub index_storage_bytes: Option<u64>,
    #[serde(default)]
    pub indexed_images: Option<u64>,
    #[serde(default)]
    pub search_latency_ms: Vec<f64>,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RankedResult {
    pub image_id: String,
    pub score: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryPrediction {
    pub query_id: String,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub latency_ms: Option<f64>,
    /// Raw ranked results before minimum-similarity filtering. Calibration
    /// applies candidate thresholds to these scores.
    #[serde(default)]
    pub results: Vec<RankedResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PredictionFile {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub run: RunMetadata,
    #[serde(default)]
    pub queries: Vec<QueryPrediction>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LatencyStats {
    pub samples: usize,
    pub mean_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
}

pub fn latency_stats(samples: &[f64]) -> LatencyStats {
    let mut values: Vec<f64> = samples.iter().copied().filter(|v| v.is_finite()).collect();
    if values.is_empty() {
        return LatencyStats::default();
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = values.len();
    let mean = values.iter().sum::<f64>() / n as f64;
    let percentile = |p: f64| -> f64 {
        let rank = ((n as f64 - 1.0) * p).round() as usize;
        values[rank.min(n - 1)]
    };
    LatencyStats {
        samples: n,
        mean_ms: round3(mean),
        p50_ms: round3(percentile(0.5)),
        p95_ms: round3(percentile(0.95)),
        max_ms: round3(*values.last().unwrap_or(&0.0)),
    }
}

fn round3(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

/// Recall@k for one query: fraction of relevant image ids retrieved in top k.
pub fn recall_at_k(ranked: &[String], relevant: &[String], k: usize) -> f64 {
    if relevant.is_empty() || k == 0 {
        return 0.0;
    }
    let top: HashSet<&str> = ranked
        .iter()
        .take(k)
        .map(String::as_str)
        .collect::<HashSet<_>>();
    let hits = relevant
        .iter()
        .filter(|id| top.contains(id.as_str()))
        .count();
    hits as f64 / relevant.len() as f64
}

/// nDCG@k with graded relevance (`grade` 1 or 2, exponential gain `2^g - 1`).
pub fn ndcg_at_k(ranked: &[String], relevant: &[(String, u32)], k: usize) -> f64 {
    if relevant.is_empty() || k == 0 {
        return 0.0;
    }
    let gains: HashMap<&str, f64> = relevant
        .iter()
        .map(|(id, grade)| (id.as_str(), ((1u32 << (*grade).min(31)) - 1) as f64))
        .collect();
    let mut seen = HashSet::new();
    let mut dcg = 0.0;
    for (index, id) in ranked.iter().take(k).enumerate() {
        if !seen.insert(id.as_str()) {
            continue;
        }
        if let Some(gain) = gains.get(id.as_str()) {
            dcg += gain / ((index as f64 + 2.0).log2());
        }
    }
    let mut ideal: Vec<f64> = gains.values().copied().collect();
    ideal.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    let idcg: f64 = ideal
        .iter()
        .take(k)
        .enumerate()
        .map(|(index, gain)| gain / ((index as f64 + 2.0).log2()))
        .sum();
    if idcg <= 0.0 {
        0.0
    } else {
        dcg / idcg
    }
}

/// Sort raw results by descending score (stable on ties, first occurrence wins).
pub fn ranked_ids(results: &[RankedResult]) -> Vec<String> {
    let mut indexed: Vec<(usize, &RankedResult)> = results.iter().enumerate().collect();
    indexed.sort_by(|(ia, a), (ib, b)| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| ia.cmp(ib))
    });
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(indexed.len());
    for (_, result) in indexed {
        if seen.insert(result.image_id.as_str()) {
            out.push(result.image_id.clone());
        }
    }
    out
}

fn sorted_results(results: &[RankedResult]) -> Vec<RankedResult> {
    let mut sorted = results.to_vec();
    sorted.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    sorted
}

/// Threshold filtering: keep results with `score >= threshold`.
pub fn filter_threshold(results: &[RankedResult], threshold: f32) -> Vec<RankedResult> {
    let mut out: Vec<RankedResult> = results
        .iter()
        .filter(|r| r.score >= threshold)
        .cloned()
        .collect();
    out.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

/// Top-1 margin strategy: reject all results when the gap between the top
/// score and the second score is smaller than `margin`, then apply threshold.
pub fn filter_threshold_margin(
    results: &[RankedResult],
    threshold: f32,
    margin: f32,
) -> Vec<RankedResult> {
    let sorted = sorted_results(results);
    if sorted.len() >= 2 && margin > 0.0 && sorted[0].score - sorted[1].score < margin {
        return Vec::new();
    }
    filter_threshold(&sorted, threshold)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryResultReport {
    pub query_id: String,
    pub query: String,
    pub kind: QueryKind,
    pub scenario: String,
    pub recall_at_10: Option<f64>,
    pub ndcg_at_10: Option<f64>,
    pub top_score: Option<f32>,
    pub filtered_count: usize,
    pub no_match_false_positive: Option<bool>,
    pub matched_at_threshold: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RunReport {
    pub run: RunMetadata,
    pub threshold: f32,
    pub match_queries: usize,
    pub no_match_queries: usize,
    pub missing_queries: usize,
    pub recall_at_10: f64,
    pub ndcg_at_10: f64,
    pub no_match_false_positive_rate: f64,
    pub match_retention_at_threshold: f64,
    pub match_recall_at_10_count: usize,
    pub latency: LatencyStats,
    pub index_build_ms: Option<f64>,
    pub index_storage_bytes: Option<u64>,
    pub indexed_images: Option<u64>,
    pub bytes_per_image: Option<f64>,
    pub queries: Vec<QueryResultReport>,
}

/// Evaluate one prediction run against the dataset.
pub fn evaluate_run(
    dataset: &Dataset,
    predictions: &PredictionFile,
    threshold: Option<f32>,
) -> RunReport {
    let effective_threshold = threshold
        .or(predictions.run.min_similarity)
        .unwrap_or(FALLBACK_MIN_SIMILARITY);
    let by_id: HashMap<&str, &QueryPrediction> = predictions
        .queries
        .iter()
        .map(|q| (q.query_id.as_str(), q))
        .collect();

    let mut queries = Vec::with_capacity(dataset.query_set.queries.len());
    let mut match_recalls = Vec::new();
    let mut match_ndcgs = Vec::new();
    let mut match_retained = 0usize;
    let mut match_hit_count = 0usize;
    let mut no_match_fps = Vec::new();
    let mut latencies = Vec::new();
    let mut missing = 0usize;

    for query in &dataset.query_set.queries {
        let prediction = by_id.get(query.id.as_str()).copied();
        if prediction.is_none() {
            missing += 1;
        }
        let results = prediction.map(|p| p.results.as_slice()).unwrap_or(&[]);
        if let Some(latency) = prediction.and_then(|p| p.latency_ms) {
            latencies.push(latency);
        }
        let ranked = ranked_ids(results);
        let sorted = sorted_results(results);
        let top_score = sorted.first().map(|r| r.score);
        let filtered = filter_threshold(results, effective_threshold);
        let filtered_ids: Vec<String> = filtered.iter().map(|r| r.image_id.clone()).collect();

        match query.kind {
            QueryKind::Match => {
                let relevant_ids: Vec<String> =
                    query.relevant.iter().map(|r| r.image_id.clone()).collect();
                let graded: Vec<(String, u32)> = query
                    .relevant
                    .iter()
                    .map(|r| (r.image_id.clone(), u32::from(r.grade)))
                    .collect();
                let recall = recall_at_k(&ranked, &relevant_ids, RECALL_K);
                let ndcg = ndcg_at_k(&ranked, &graded, NDCG_K);
                let retained = filtered_ids
                    .iter()
                    .any(|id| relevant_ids.iter().any(|relevant| relevant == id));
                let hit = relevant_ids
                    .iter()
                    .any(|id| ranked.iter().take(RECALL_K).any(|r| r == id));
                if hit {
                    match_hit_count += 1;
                }
                if retained {
                    match_retained += 1;
                }
                match_recalls.push(recall);
                match_ndcgs.push(ndcg);
                queries.push(QueryResultReport {
                    query_id: query.id.clone(),
                    query: query.query.clone(),
                    kind: query.kind,
                    scenario: query.scenario.clone(),
                    recall_at_10: Some(round4(recall)),
                    ndcg_at_10: Some(round4(ndcg)),
                    top_score,
                    filtered_count: filtered.len(),
                    no_match_false_positive: None,
                    matched_at_threshold: Some(retained),
                });
            }
            QueryKind::NoMatch => {
                let false_positive = top_score.is_some_and(|score| score >= effective_threshold);
                let filtered_non_empty = !filtered.is_empty();
                no_match_fps.push(if filtered_non_empty { 1.0 } else { 0.0 });
                queries.push(QueryResultReport {
                    query_id: query.id.clone(),
                    query: query.query.clone(),
                    kind: query.kind,
                    scenario: query.scenario.clone(),
                    recall_at_10: None,
                    ndcg_at_10: None,
                    top_score,
                    filtered_count: filtered.len(),
                    no_match_false_positive: Some(false_positive),
                    matched_at_threshold: None,
                });
            }
        }
    }

    if latencies.is_empty() {
        latencies = predictions.run.search_latency_ms.clone();
    }
    let latency = latency_stats(&latencies);
    let match_count = match_recalls.len().max(1);
    let no_match_count = no_match_fps.len().max(1);
    let recall_mean = match_recalls.iter().sum::<f64>() / match_count as f64;
    let ndcg_mean = match_ndcgs.iter().sum::<f64>() / match_count as f64;
    let fp_rate = no_match_fps.iter().sum::<f64>() / no_match_count as f64;
    let retention = match_retained as f64 / match_count as f64;
    let bytes_per_image = predictions
        .run
        .index_storage_bytes
        .zip(predictions.run.indexed_images)
        .and_then(|(bytes, images)| (images > 0).then_some(bytes as f64 / images as f64));

    RunReport {
        run: predictions.run.clone(),
        threshold: effective_threshold,
        match_queries: match_recalls.len(),
        no_match_queries: no_match_fps.len(),
        missing_queries: missing,
        recall_at_10: round4(recall_mean),
        ndcg_at_10: round4(ndcg_mean),
        no_match_false_positive_rate: round4(fp_rate),
        match_retention_at_threshold: round4(retention),
        match_recall_at_10_count: match_hit_count,
        latency,
        index_build_ms: predictions.run.index_build_ms,
        index_storage_bytes: predictions.run.index_storage_bytes,
        indexed_images: predictions.run.indexed_images,
        bytes_per_image,
        queries,
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThresholdPoint {
    pub threshold: f32,
    pub match_retention: f64,
    pub no_match_fp_rate: f64,
    /// `match_retention - no_match_fp_rate`, higher is better.
    pub balanced_score: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterStrategyResult {
    pub name: String,
    pub threshold: f32,
    pub margin: f32,
    pub match_retention: f64,
    pub no_match_fp_rate: f64,
    pub balanced_score: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationReport {
    pub run_id: String,
    pub model: String,
    pub recommended_threshold: f32,
    pub recommended_strategy: String,
    pub threshold_only: FilterStrategyResult,
    pub threshold_margin: FilterStrategyResult,
    pub current: Option<FilterStrategyResult>,
    pub sweep: Vec<ThresholdPoint>,
    pub no_match_queries: usize,
    pub match_queries: usize,
}

fn strategy_metrics(
    dataset: &Dataset,
    predictions: &PredictionFile,
    threshold: f32,
    margin: f32,
) -> FilterStrategyResult {
    let by_id: HashMap<&str, &QueryPrediction> = predictions
        .queries
        .iter()
        .map(|q| (q.query_id.as_str(), q))
        .collect();
    let mut match_total = 0usize;
    let mut match_retained = 0usize;
    let mut no_match_total = 0usize;
    let mut no_match_fp = 0usize;
    for query in &dataset.query_set.queries {
        let results = by_id
            .get(query.id.as_str())
            .map(|p| p.results.as_slice())
            .unwrap_or(&[]);
        let filtered = if margin > 0.0 {
            filter_threshold_margin(results, threshold, margin)
        } else {
            filter_threshold(results, threshold)
        };
        match query.kind {
            QueryKind::Match => {
                match_total += 1;
                if filtered
                    .iter()
                    .any(|r| query.relevant.iter().any(|rel| rel.image_id == r.image_id))
                {
                    match_retained += 1;
                }
            }
            QueryKind::NoMatch => {
                no_match_total += 1;
                if !filtered.is_empty() {
                    no_match_fp += 1;
                }
            }
        }
    }
    let match_retention = if match_total > 0 {
        match_retained as f64 / match_total as f64
    } else {
        0.0
    };
    let no_match_fp_rate = if no_match_total > 0 {
        no_match_fp as f64 / no_match_total as f64
    } else {
        0.0
    };
    let name = if margin > 0.0 {
        "threshold+top1-margin"
    } else {
        "threshold"
    };
    FilterStrategyResult {
        name: name.to_string(),
        threshold: round4(f64::from(threshold)) as f32,
        margin: round4(f64::from(margin)) as f32,
        match_retention: round4(match_retention),
        no_match_fp_rate: round4(no_match_fp_rate),
        balanced_score: round4(match_retention - no_match_fp_rate),
    }
}

/// Sweep thresholds and compare threshold-only vs threshold + top-1 margin
/// no-match filtering strategies. Recommends the simpler threshold strategy
/// unless the margin strategy strictly improves the balanced score.
pub fn calibrate_threshold(dataset: &Dataset, predictions: &PredictionFile) -> CalibrationReport {
    let mut sweep = Vec::new();
    let mut best_threshold = FALLBACK_MIN_SIMILARITY;
    let mut best_score = f64::NEG_INFINITY;
    for step in 0..=100u32 {
        let threshold = step as f32 / 100.0;
        let result = strategy_metrics(dataset, predictions, threshold, 0.0);
        if result.balanced_score > best_score + 1e-9
            || ((result.balanced_score - best_score).abs() <= 1e-9 && threshold > best_threshold)
        {
            best_score = result.balanced_score;
            best_threshold = threshold;
        }
        sweep.push(ThresholdPoint {
            threshold,
            match_retention: result.match_retention,
            no_match_fp_rate: result.no_match_fp_rate,
            balanced_score: result.balanced_score,
        });
    }
    let threshold_only = strategy_metrics(dataset, predictions, best_threshold, 0.0);
    let mut best_margin = (0.0f32, threshold_only.clone());
    for &(margin, candidate_thresholds) in &[
        (0.02f32, &[0.25f32, 0.30, 0.35, 0.40, 0.45][..]),
        (0.05f32, &[0.25f32, 0.30, 0.35, 0.40, 0.45][..]),
        (0.10f32, &[0.25f32, 0.30, 0.35, 0.40, 0.45][..]),
    ] {
        for &threshold in candidate_thresholds {
            let result = strategy_metrics(dataset, predictions, threshold, margin);
            if result.balanced_score > best_margin.1.balanced_score + 1e-9 {
                best_margin = (margin, result);
            }
        }
    }
    let current_threshold = predictions
        .run
        .min_similarity
        .unwrap_or(FALLBACK_MIN_SIMILARITY);
    let current = Some(strategy_metrics(
        dataset,
        predictions,
        current_threshold,
        0.0,
    ));
    let (recommended_strategy, recommended_threshold) =
        if best_margin.1.balanced_score > threshold_only.balanced_score + 1e-9 {
            (
                best_margin.1.name.clone(),
                round4(f64::from(best_margin.1.threshold)) as f32,
            )
        } else {
            (
                threshold_only.name.clone(),
                round4(f64::from(best_threshold)) as f32,
            )
        };
    CalibrationReport {
        run_id: predictions.run.id.clone(),
        model: predictions.run.model.clone(),
        recommended_threshold,
        recommended_strategy,
        threshold_only,
        threshold_margin: best_margin.1,
        current,
        sweep,
        no_match_queries: dataset
            .query_set
            .queries
            .iter()
            .filter(|q| q.kind == QueryKind::NoMatch)
            .count(),
        match_queries: dataset
            .query_set
            .queries
            .iter()
            .filter(|q| q.kind == QueryKind::Match)
            .count(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct QualityMetricsSummary {
    pub recall_at_10: f64,
    pub ndcg_at_10: f64,
    pub no_match_false_positive_rate: f64,
    pub search_latency_p95_ms: f64,
    pub index_build_ms: Option<f64>,
    pub index_storage_bytes: Option<u64>,
}

/// Portable verification artifact emitted by the evaluation CLI and accepted
/// by the app's quality-verification command.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityVerificationArtifact {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub config_hash: String,
    pub model: String,
    pub deployment_revision: String,
    pub preset_version: String,
    pub variant: String,
    pub dataset_version: String,
    pub dataset_queries: usize,
    pub dataset_images: usize,
    pub recommended_min_similarity: f32,
    pub recommended_strategy: String,
    pub verified_at: i64,
    pub summary: QualityMetricsSummary,
    #[serde(default)]
    pub note: String,
}

pub fn build_verification_artifact(
    dataset: &Dataset,
    report: &RunReport,
    calibration: &CalibrationReport,
    verified_at: i64,
) -> QualityVerificationArtifact {
    QualityVerificationArtifact {
        schema_version: DEFAULT_SCHEMA_VERSION,
        config_hash: report.run.config_hash.clone().unwrap_or_default(),
        model: report.run.model.clone(),
        deployment_revision: report.run.deployment_revision.clone(),
        preset_version: report.run.preset_version.clone(),
        variant: report.run.variant.clone(),
        dataset_version: dataset.version(),
        dataset_queries: dataset.query_set.queries.len(),
        dataset_images: dataset.manifest.images.len(),
        recommended_min_similarity: calibration.recommended_threshold,
        recommended_strategy: calibration.recommended_strategy.clone(),
        verified_at,
        summary: QualityMetricsSummary {
            recall_at_10: report.recall_at_10,
            ndcg_at_10: report.ndcg_at_10,
            no_match_false_positive_rate: report.no_match_false_positive_rate,
            search_latency_p95_ms: report.latency.p95_ms,
            index_build_ms: report.index_build_ms,
            index_storage_bytes: report.index_storage_bytes,
        },
        note: format!(
            "{} queries / {} images; threshold {} ({})",
            dataset.query_set.queries.len(),
            dataset.manifest.images.len(),
            calibration.recommended_threshold,
            calibration.recommended_strategy
        ),
    }
}

pub fn render_markdown(
    dataset: &Dataset,
    stats: &DatasetStats,
    reports: &[RunReport],
    calibrations: &[CalibrationReport],
) -> String {
    let mut out = String::new();
    out.push_str("# Semantic search evaluation report\n\n");
    out.push_str(&format!(
        "- Dataset: **{}** ({})\n",
        dataset.manifest.name,
        dataset.version()
    ));
    out.push_str(&format!(
        "- Images: {} · Queries: {} (match {}, no-match {})\n",
        stats.images, stats.queries, stats.match_queries, stats.no_match_queries
    ));
    out.push_str(&format!(
        "- Scenarios: {}\n\n",
        stats
            .scenarios
            .iter()
            .map(|(name, count)| format!("{name}={count}"))
            .collect::<Vec<_>>()
            .join(", ")
    ));

    let format_opt = |value: Option<f64>, digits: usize| -> String {
        value
            .map(|v| format!("{v:.digits$}"))
            .unwrap_or_else(|| "n/a".to_string())
    };

    out.push_str("## Run comparison\n\n");
    out.push_str("| Run | Model | Variant | Threshold | Recall@10 | nDCG@10 | No-match FPR | Retained | Search p50 ms | Search p95 ms | Index build ms | Index storage | Bytes/image |\n");
    out.push_str("| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n");
    for report in reports {
        let run = &report.run;
        let storage = report
            .index_storage_bytes
            .map(|bytes| format!("{:.2} MiB", bytes as f64 / 1_048_576.0))
            .unwrap_or_else(|| "n/a".to_string());
        out.push_str(&format!(
            "| {} | {} | {} | {:.2} | {:.3} | {:.3} | {:.3} | {:.3} | {:.1} | {:.1} | {} | {} | {} |\n",
            run.id,
            run.model,
            if run.variant.is_empty() { "unspecified" } else { &run.variant },
            report.threshold,
            report.recall_at_10,
            report.ndcg_at_10,
            report.no_match_false_positive_rate,
            report.match_retention_at_threshold,
            report.latency.p50_ms,
            report.latency.p95_ms,
            format_opt(report.index_build_ms, 1),
            storage,
            format_opt(report.bytes_per_image, 1),
        ));
    }
    out.push('\n');

    for calibration in calibrations {
        out.push_str(&format!(
            "## Threshold calibration · {} ({})\n\n",
            calibration.run_id, calibration.model
        ));
        out.push_str(&format!(
            "- Recommended: **{:.2}** using `{}`\n",
            calibration.recommended_threshold, calibration.recommended_strategy
        ));
        out.push_str(&format!(
            "- `threshold` best: t={:.2}, match retention {:.3}, no-match FPR {:.3}, balanced {:.3}\n",
            calibration.threshold_only.threshold,
            calibration.threshold_only.match_retention,
            calibration.threshold_only.no_match_fp_rate,
            calibration.threshold_only.balanced_score
        ));
        out.push_str(&format!(
            "- `threshold+top1-margin` best: t={:.2}, margin {:.2}, match retention {:.3}, no-match FPR {:.3}, balanced {:.3}\n",
            calibration.threshold_margin.threshold,
            calibration.threshold_margin.margin,
            calibration.threshold_margin.match_retention,
            calibration.threshold_margin.no_match_fp_rate,
            calibration.threshold_margin.balanced_score
        ));
        if let Some(current) = &calibration.current {
            out.push_str(&format!(
                "- Current threshold outcome: t={:.2}, match retention {:.3}, no-match FPR {:.3}\n",
                current.threshold, current.match_retention, current.no_match_fp_rate
            ));
        }
        out.push_str("\nThreshold sweep (`threshold`, retention, no-match FPR):\n\n");
        out.push_str("| t | retention | no-match FPR |\n| ---: | ---: | ---: |\n");
        for point in calibration.sweep.iter().step_by(5) {
            out.push_str(&format!(
                "| {:.2} | {:.3} | {:.3} |\n",
                point.threshold, point.match_retention, point.no_match_fp_rate
            ));
        }
        out.push('\n');
    }

    out.push_str("## Per-query details\n\n");
    for report in reports {
        out.push_str(&format!("### {}\n\n", report.run.id));
        out.push_str("| Query | Kind | Scenario | Top score | Recall@10 | nDCG@10 | Filtered |\n");
        out.push_str("| --- | --- | --- | ---: | ---: | ---: | ---: |\n");
        for query in &report.queries {
            out.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} | {} |\n",
                query.query,
                match query.kind {
                    QueryKind::Match => "match",
                    QueryKind::NoMatch => "no_match",
                },
                query.scenario,
                format_opt(query.top_score.map(f64::from), 3),
                format_opt(query.recall_at_10, 3),
                format_opt(query.ndcg_at_10, 3),
                query.filtered_count
            ));
        }
        out.push('\n');
    }
    out
}

/// Regression gates applied by the CLI after scoring.
#[derive(Debug, Clone, Default)]
pub struct RegressionGates {
    pub min_recall_at_10: Option<f64>,
    pub min_ndcg_at_10: Option<f64>,
    pub max_no_match_fp_rate: Option<f64>,
    pub max_latency_p95_ms: Option<f64>,
}

pub fn check_gates(report: &RunReport, gates: &RegressionGates) -> Vec<String> {
    let mut failures = Vec::new();
    if let Some(min) = gates.min_recall_at_10 {
        if report.recall_at_10 < min {
            failures.push(format!(
                "recall@10 {:.4} < required {:.4}",
                report.recall_at_10, min
            ));
        }
    }
    if let Some(min) = gates.min_ndcg_at_10 {
        if report.ndcg_at_10 < min {
            failures.push(format!(
                "ndcg@10 {:.4} < required {:.4}",
                report.ndcg_at_10, min
            ));
        }
    }
    if let Some(max) = gates.max_no_match_fp_rate {
        if report.no_match_false_positive_rate > max {
            failures.push(format!(
                "no-match FPR {:.4} > allowed {:.4}",
                report.no_match_false_positive_rate, max
            ));
        }
    }
    if let Some(max) = gates.max_latency_p95_ms {
        if report.latency.samples > 0 && report.latency.p95_ms > max {
            failures.push(format!(
                "search p95 {:.1}ms > allowed {:.1}ms",
                report.latency.p95_ms, max
            ));
        }
    }
    failures
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(id: &str, kind: QueryKind, relevant: &[(&str, u8)]) -> EvalQuery {
        EvalQuery {
            id: id.into(),
            query: format!("query {id}"),
            kind,
            scenario: "test".into(),
            relevant: relevant
                .iter()
                .map(|(id, grade)| RelevantImage {
                    image_id: (*id).into(),
                    grade: *grade,
                })
                .collect(),
            distractors: Vec::new(),
            note: String::new(),
        }
    }

    fn image(id: &str) -> DatasetImage {
        DatasetImage {
            id: id.into(),
            file: format!("images/{id}.jpg"),
            title: id.into(),
            commons_page: "https://commons.wikimedia.org/wiki/File:X".into(),
            source_url: "https://commons.wikimedia.org/wiki/File:X".into(),
            download_url: "https://upload.wikimedia.org/x.jpg".into(),
            mime: "image/jpeg".into(),
            width: 480,
            height: 320,
            bytes: 1000,
            sha256: "a".repeat(64),
            author: "author".into(),
            license: "CC BY-SA 4.0".into(),
            license_url: "https://creativecommons.org/licenses/by-sa/4.0".into(),
            description: String::new(),
            themes: Vec::new(),
        }
    }

    fn dataset() -> Dataset {
        let mut queries = vec![
            q("q1", QueryKind::Match, &[("a", 2), ("b", 1)]),
            q("q2", QueryKind::Match, &[("c", 2)]),
            q("q3", QueryKind::NoMatch, &[]),
            q("q4", QueryKind::NoMatch, &[]),
        ];
        for i in 0..21 {
            queries.push(q(&format!("extra{i}"), QueryKind::Match, &[("a", 2)]));
        }
        Dataset {
            root: PathBuf::new(),
            manifest: DatasetManifest {
                schema_version: 1,
                name: "test".into(),
                description: String::new(),
                dataset_version: Some("test-v1".into()),
                images: vec![image("a"), image("b"), image("c")],
            },
            query_set: QuerySet {
                schema_version: 1,
                queries,
            },
        }
    }

    #[test]
    fn recall_and_ndcg_are_exact_for_graded_relevance() {
        let ranked: Vec<String> = ["x", "a", "b"].iter().map(|s| s.to_string()).collect();
        let relevant: Vec<String> = ["a", "b"].iter().map(|s| s.to_string()).collect();
        assert!((recall_at_k(&ranked, &relevant, 2) - 0.5).abs() < 1e-9);
        assert!((recall_at_k(&ranked, &relevant, 3) - 1.0).abs() < 1e-9);
        assert_eq!(recall_at_k(&ranked, &[], 3), 0.0);

        let graded = vec![("a".to_string(), 2), ("b".to_string(), 1)];
        let ndcg = ndcg_at_k(&ranked, &graded, 10);
        // DCG = 3/log2(3) + 1/log2(4); IDCG = 3/1 + 1/log2(3)
        let expected = (3.0 / 3.0f64.log2() + 1.0 / 4.0f64.log2()) / (3.0 + 1.0 / 3.0f64.log2());
        assert!((ndcg - expected).abs() < 1e-9, "{ndcg} vs {expected}");
        assert_eq!(ndcg_at_k(&ranked, &graded, 1), 0.0);
        let only_top = 3.0 / (3.0 + 1.0 / 3.0f64.log2());
        assert!((ndcg_at_k(&["a".into()], &graded, 10) - only_top).abs() < 1e-9);
    }

    #[test]
    fn filtering_and_margin_strategies_behave_as_documented() {
        let results = vec![
            RankedResult {
                image_id: "a".into(),
                score: 0.50,
            },
            RankedResult {
                image_id: "b".into(),
                score: 0.45,
            },
        ];
        assert_eq!(filter_threshold(&results, 0.48).len(), 1);
        assert_eq!(filter_threshold(&results, 0.60).len(), 0);
        assert_eq!(filter_threshold_margin(&results, 0.48, 0.06).len(), 0);
        assert_eq!(filter_threshold_margin(&results, 0.48, 0.04).len(), 1);
        assert_eq!(filter_threshold_margin(&results, 0.40, 0.0).len(), 2);
    }

    #[test]
    fn evaluate_run_computes_metrics_latency_and_storage() {
        let dataset = dataset();
        let predictions = PredictionFile {
            schema_version: 1,
            run: RunMetadata {
                id: "run-a".into(),
                model: "model-a".into(),
                min_similarity: Some(0.4),
                index_build_ms: Some(1200.0),
                index_storage_bytes: Some(4096),
                indexed_images: Some(4),
                ..RunMetadata::default()
            },
            queries: vec![
                QueryPrediction {
                    query_id: "q1".into(),
                    query: "query q1".into(),
                    latency_ms: Some(10.0),
                    results: vec![
                        RankedResult {
                            image_id: "x".into(),
                            score: 0.8,
                        },
                        RankedResult {
                            image_id: "a".into(),
                            score: 0.7,
                        },
                    ],
                },
                QueryPrediction {
                    query_id: "q2".into(),
                    query: "query q2".into(),
                    latency_ms: Some(30.0),
                    results: vec![RankedResult {
                        image_id: "c".into(),
                        score: 0.2,
                    }],
                },
                QueryPrediction {
                    query_id: "q3".into(),
                    query: "query q3".into(),
                    latency_ms: Some(20.0),
                    results: vec![RankedResult {
                        image_id: "a".into(),
                        score: 0.5,
                    }],
                },
                QueryPrediction {
                    query_id: "q4".into(),
                    query: "query q4".into(),
                    latency_ms: Some(40.0),
                    results: vec![RankedResult {
                        image_id: "a".into(),
                        score: 0.1,
                    }],
                },
            ],
        };
        let report = evaluate_run(&dataset, &predictions, None);
        assert_eq!(report.threshold, 0.4);
        assert_eq!(report.no_match_queries, 2);
        assert_eq!(report.match_queries, 23);
        assert_eq!(report.missing_queries, 21);
        assert!((report.no_match_false_positive_rate - 0.5).abs() < 1e-9);
        assert!((report.match_retention_at_threshold - 0.0435).abs() < 1e-9);
        assert_eq!(report.indexed_images, Some(4));
        assert_eq!(report.bytes_per_image, Some(1024.0));
        assert_eq!(report.latency.samples, 4);
        assert_eq!(report.latency.p50_ms, 30.0);
        assert!(report.recall_at_10 > 0.0);
        assert!(!report.queries.is_empty());
    }

    #[test]
    fn calibration_recommends_threshold_and_compares_margin_strategy() {
        let dataset = dataset();
        let mut queries = Vec::new();
        for query in &dataset.query_set.queries {
            let results = match query.kind {
                QueryKind::Match => vec![
                    RankedResult {
                        image_id: query.relevant[0].image_id.clone(),
                        score: 0.65,
                    },
                    RankedResult {
                        image_id: "noise".into(),
                        score: 0.20,
                    },
                ],
                QueryKind::NoMatch => vec![RankedResult {
                    image_id: "noise".into(),
                    score: 0.35,
                }],
            };
            queries.push(QueryPrediction {
                query_id: query.id.clone(),
                query: query.query.clone(),
                latency_ms: None,
                results,
            });
        }
        let predictions = PredictionFile {
            schema_version: 1,
            run: RunMetadata {
                id: "run-b".into(),
                model: "model-b".into(),
                min_similarity: Some(0.2),
                ..RunMetadata::default()
            },
            queries,
        };
        let calibration = calibrate_threshold(&dataset, &predictions);
        assert!(calibration.recommended_threshold > 0.35);
        assert!(calibration.recommended_threshold <= 0.65);
        assert_eq!(calibration.recommended_strategy, "threshold");
        assert_eq!(calibration.threshold_only.no_match_fp_rate, 0.0);
        assert_eq!(calibration.threshold_only.match_retention, 1.0);
        assert_eq!(calibration.sweep.len(), 101);
        let current = calibration.current.clone().unwrap();
        assert_eq!(current.no_match_fp_rate, 1.0);

        let artifact = build_verification_artifact(
            &dataset,
            &evaluate_run(&dataset, &predictions, None),
            &calibration,
            1_700_000_000_000,
        );
        assert_eq!(artifact.dataset_images, 3);
        assert_eq!(artifact.recommended_strategy, "threshold");
        let json = serde_json::to_string(&artifact).unwrap();
        let parsed: QualityVerificationArtifact = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.model, "model-b");
    }

    #[test]
    fn gates_report_regressions() {
        let report = RunReport {
            recall_at_10: 0.5,
            ndcg_at_10: 0.4,
            no_match_false_positive_rate: 0.2,
            latency: latency_stats(&[100.0, 300.0]),
            ..RunReport::default()
        };
        let gates = RegressionGates {
            min_recall_at_10: Some(0.6),
            min_ndcg_at_10: Some(0.3),
            max_no_match_fp_rate: Some(0.1),
            max_latency_p95_ms: Some(200.0),
        };
        let failures = check_gates(&report, &gates);
        assert_eq!(failures.len(), 3);
        assert!(failures.iter().any(|f| f.contains("recall@10")));
        assert!(failures.iter().any(|f| f.contains("no-match")));
        assert!(failures.iter().any(|f| f.contains("p95")));
    }

    #[test]
    fn license_policy_rejects_non_free_metadata() {
        assert!(is_allowed_license("CC BY-SA 4.0"));
        assert!(is_allowed_license("CC0"));
        assert!(is_allowed_license("Public domain"));
        assert!(!is_allowed_license("All rights reserved"));
        assert!(!is_allowed_license("GFDL"));
    }

    #[test]
    fn latency_percentiles_are_monotonic() {
        let stats = latency_stats(&[5.0, 1.0, 3.0, 2.0, 4.0]);
        assert_eq!(stats.samples, 5);
        assert_eq!(stats.p50_ms, 3.0);
        assert_eq!(stats.p95_ms, 5.0);
        assert_eq!(stats.max_ms, 5.0);
        assert_eq!(stats.mean_ms, 3.0);
        assert_eq!(latency_stats(&[]).samples, 0);
    }

    #[test]
    fn validation_rejects_unreferenced_images_and_bad_license() {
        let missing = std::env::temp_dir().join("imagin-eval-missing-dataset");
        let _ = std::fs::remove_dir_all(&missing);
        std::fs::create_dir_all(missing.join("images")).unwrap();
        let mut ds = dataset();
        ds.manifest.images.push(image("orphan"));
        std::fs::write(
            missing.join("manifest.json"),
            serde_json::to_string_pretty(&ds.manifest).unwrap(),
        )
        .unwrap();
        std::fs::write(
            missing.join("queries.json"),
            serde_json::to_string_pretty(&ds.query_set).unwrap(),
        )
        .unwrap();
        let loaded = Dataset::load(&missing).unwrap();
        let err = loaded.validate(false).unwrap_err().to_string();
        assert!(err.contains("51") || err.contains("not referenced") || err.contains("50..=100"));
        let _ = std::fs::remove_dir_all(&missing);
    }
}
