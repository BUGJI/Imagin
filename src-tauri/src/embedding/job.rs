use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rusqlite::Connection;
use tauri::{AppHandle, Emitter, Manager};

use crate::cache::budget::DecodeBudget;
use crate::cache::db::{open_job_conn, open_readonly, rel_to_os_path};
use crate::cache::fingerprint::FileFingerprint;
use crate::cache::job::{CacheJobMode, EVENT_JOB_PROGRESS};
use crate::db::now_ms;
use crate::embedding::diagnostics::FailureDetail;
use crate::embedding::index::{
    self, ensure_schema, select_sources, store_result_detailed, SelectMode, Source, StoreOutcome,
    CODEC_F16,
};
use crate::embedding::local::{self, LocalEngine, LocalModels, LocalPackManifest};
use crate::embedding::preprocess::prepare_image;
use crate::embedding::profile::{
    profile_secret_account, root_scope, EmbeddingProfile, UpdateManifest,
};
use crate::embedding::remote::{self, RemoteFailure};
use crate::embedding::secrets;
use crate::embedding::EmbeddingJobTarget;
use crate::error::AppError;
use crate::models::{CacheSettings, JobDone, JobOutcome, JobProgress};
use crate::state::AppState;

pub const EVENT_EMBEDDING_INDEX_CHANGED: &str = "embedding-index-changed";

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddingIndexChanged {
    pub root_id: i64,
    pub image_key: String,
    pub vector_generation: i64,
}

fn emit_changed(app: &AppHandle, root_id: i64, image_key: &str) {
    if let Some(state) = app.try_state::<AppState>() {
        state.embedding.invalidate_root(root_id);
    }
    let _ = app.emit(
        EVENT_EMBEDDING_INDEX_CHANGED,
        &EmbeddingIndexChanged {
            root_id,
            image_key: image_key.to_string(),
            vector_generation: now_ms(),
        },
    );
}

fn empty_done(root_id: i64, mode: &str, started: Instant) -> JobDone {
    JobDone {
        root_id,
        mode: mode.to_string(),
        target: None,
        update_id: None,
        cancelled: false,
        error: None,
        outcome: JobOutcome::Completed,
        total: 0,
        processed: 0,
        succeeded: 0,
        failed: 0,
        skipped: 0,
        thumb_skipped: 0,
        unchanged: 0,
        added: 0,
        updated: 0,
        removed: 0,
        cleaned_thumbs: 0,
        scan_errors: 0,
        scan_complete: true,
        scan_error_samples: Vec::new(),
        elapsed_ms: started.elapsed().as_millis() as u64,
    }
}

fn table_exists(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1",
        [name],
        |_| Ok(()),
    )
    .is_ok()
}

/// Read-only pending count used before consent/key checks and before creating
/// or migrating cache tables. Empty work finishes directly.
fn count_pending(root: &Path, profile: &EmbeddingProfile, mode: CacheJobMode) -> u64 {
    let Some(conn) = open_readonly(root) else {
        return 0;
    };
    match mode {
        CacheJobMode::EmbedRebuild => conn
            .query_row("SELECT count(*) FROM files", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            .max(0) as u64,
        CacheJobMode::EmbedRetry => {
            if !table_exists(&conn, "embedding_attempts") {
                return 0;
            }
            conn.query_row(
                "SELECT count(*) FROM files f
                 JOIN embedding_attempts a ON a.image_key=?1 AND a.rel=f.rel
                 WHERE a.state='failed'",
                [&profile.image_key],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as u64
        }
        _ => index::coverage_conn(&conn, &profile.image_key, profile.config.dim)
            .map(|c| c.pending)
            .unwrap_or(0),
    }
}

fn emit_progress(
    app: &AppHandle,
    root_id: i64,
    mode: &str,
    counts: &Counts,
    paused: bool,
    started: Instant,
) {
    let _ = app.emit(
        EVENT_JOB_PROGRESS,
        JobProgress {
            root_id,
            phase: "embed".into(),
            mode: mode.to_string(),
            total: counts.total,
            processed: counts.processed,
            succeeded: counts.succeeded,
            failed: counts.failed,
            skipped: counts.skipped,
            thumb_skipped: 0,
            unchanged: 0,
            added: 0,
            updated: 0,
            removed: 0,
            cleaned_thumbs: 0,
            scan_errors: 0,
            paused,
            elapsed_ms: started.elapsed().as_millis() as u64,
        },
    );
}

/// Wait while the job is paused, emitting paused progress. Returns `true`
/// when the job was cancelled while waiting (or was already cancelled).
fn wait_while_paused(
    app: &AppHandle,
    root_id: i64,
    mode: &str,
    counts: &Counts,
    pause: &AtomicBool,
    cancel: &AtomicBool,
    started: Instant,
) -> bool {
    let mut emitted = false;
    while pause.load(Ordering::Acquire) {
        if cancel.load(Ordering::Acquire) {
            return true;
        }
        if !emitted {
            emit_progress(app, root_id, mode, counts, true, started);
            emitted = true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    cancel.load(Ordering::Acquire)
}

#[derive(Default)]
struct Counts {
    total: u64,
    processed: u64,
    succeeded: u64,
    failed: u64,
    skipped: u64,
}

impl Counts {
    fn record_skipped(&mut self) {
        self.processed += 1;
        self.skipped += 1;
    }
}

type BatchItem = (Source, Result<Vec<f32>, FailureDetail>);

fn flush_batch(
    conn: &mut Connection,
    image_key: &str,
    dim: u32,
    batch: &mut Vec<BatchItem>,
    counts: &mut Counts,
) -> Result<(), AppError> {
    if batch.is_empty() {
        return Ok(());
    }
    let tx = conn.transaction().map_err(AppError::internal)?;
    let now = now_ms();
    for (source, result) in batch.drain(..) {
        let outcome = store_result_detailed(&tx, image_key, &source, now, dim, CODEC_F16, &result)
            .map_err(AppError::internal)?;
        match outcome {
            StoreOutcome::Written => {
                counts.processed += 1;
                if result.is_ok() {
                    counts.succeeded += 1;
                } else {
                    counts.failed += 1;
                }
            }
            StoreOutcome::SkippedStale => counts.record_skipped(),
        }
    }
    tx.commit().map_err(AppError::internal)?;
    Ok(())
}

fn verify_source(root: &Path, source: &Source) -> Option<PathBuf> {
    let path = root.join(rel_to_os_path(&source.rel)).canonicalize().ok()?;
    if !path.starts_with(root) {
        return None;
    }
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || FileFingerprint::from_metadata(&meta) != source.fingerprint {
        return None;
    }
    Some(path)
}

fn prepare_error_code(err: AppError) -> String {
    if err.code == "embeddingImageTooLarge" {
        "embeddingImageTooLarge".to_string()
    } else {
        "embeddingUnsupportedImage".to_string()
    }
}

fn single_image_http_failure(failure: &RemoteFailure) -> Option<&'static str> {
    if failure.error.code == "embeddingHttpError"
        && matches!(failure.error.detail.as_deref(), Some("413") | Some("415"))
    {
        Some("embeddingUnsupportedImage")
    } else {
        None
    }
}

struct WorkItem {
    source: Source,
    attempts: u32,
}

/// Re-validate the frozen job target, active switch, folder grant and update
/// manifest before every dispatch/retry so revoked or changed targets stop
/// sending immediately.
#[allow(clippy::too_many_arguments)]
fn recheck_target(
    state: &AppState,
    root_id: i64,
    profile_id: &str,
    revision: i64,
    image_key: &str,
    scope: &str,
    grant: Option<(&str, &str)>,
    manifest_id: Option<&str>,
) -> Result<(), AppError> {
    if !crate::embedding::search::embedding_enabled(&state.db) {
        return Err(AppError::new("embeddingDisabled"));
    }
    if !state
        .db
        .embedding_profile_matches_target(profile_id, revision, image_key)?
    {
        return Err(AppError::new("embeddingTargetChanged"));
    }
    if let Some((purpose, origin)) = grant {
        if !state
            .db
            .has_embedding_grant(profile_id, revision, purpose, origin, scope)?
        {
            return Err(AppError::new("embeddingConsentRequired"));
        }
    }
    if let Some(update_id) = manifest_id {
        let found = state.db.update_manifest_scope(update_id)?;
        match found {
            None => return Err(AppError::new("embeddingUpdateManifestMissing")),
            Some((manifest_root_id, manifest_scope))
                if manifest_root_id != root_id || manifest_scope != scope =>
            {
                return Err(AppError::new("embeddingTargetChanged"));
            }
            Some(_) => {}
        }
    }
    Ok(())
}

/// Select pending sources from an update manifest for automatic incremental
/// embedding. Requires the vector space to already have usable vectors, so an
/// automatic job can never replace the initial build or a full rebuild.
fn load_auto_sources(
    root: &Path,
    profile: &EmbeddingProfile,
    manifest: &UpdateManifest,
) -> Result<Vec<Source>, AppError> {
    let Some(conn) = open_readonly(root) else {
        return Err(AppError::new("embeddingAutoAddUnavailable"));
    };
    if !table_exists(&conn, "embedding_vectors") {
        return Err(AppError::new("embeddingAutoAddUnavailable"));
    }
    let has_vectors: i64 = conn
        .query_row(
            "SELECT count(*) FROM embedding_vectors WHERE image_key=?1 AND dim=?2",
            rusqlite::params![profile.image_key, i64::from(profile.config.dim)],
            |row| row.get(0),
        )
        .unwrap_or(0);
    if has_vectors == 0 {
        return Err(AppError::new("embeddingAutoAddUnavailable"));
    }
    let all = index::select_sources(
        &conn,
        &profile.image_key,
        profile.config.dim,
        SelectMode::Embed,
    )
    .map_err(AppError::internal)?;
    let manifest_map: HashMap<&str, FileFingerprint> = manifest
        .entries
        .iter()
        .map(|entry| {
            (
                entry.rel.as_str(),
                FileFingerprint::from_parts(entry.size, entry.mtime_ns),
            )
        })
        .collect();
    Ok(all
        .into_iter()
        .filter(|source| manifest_map.get(source.rel.as_str()) == Some(&source.fingerprint))
        .collect())
}

enum LocalOutcome {
    Done(Source, Vec<f32>),
    Failed(Source, FailureDetail),
    Skipped,
    Fatal(AppError),
}

#[allow(clippy::too_many_arguments)]
fn run_local_sources(
    app: &AppHandle,
    state: &AppState,
    root_id: i64,
    mode_str: &str,
    canonical_root: &Path,
    profile_id: &str,
    revision: i64,
    image_key: &str,
    dim: u32,
    conn: &mut Connection,
    sources: Vec<Source>,
    pack: &LocalPackManifest,
    engine: &Arc<LocalEngine>,
    budget: &DecodeBudget,
    concurrency: usize,
    cancel: &AtomicBool,
    pause: &AtomicBool,
    started: Instant,
    target: &EmbeddingJobTarget,
    scope: &str,
    update_id: Option<&str>,
) -> Result<JobDone, AppError> {
    let mut counts = Counts {
        total: sources.len() as u64,
        ..Counts::default()
    };
    emit_progress(app, root_id, mode_str, &counts, false, started);
    let mut batch: Vec<BatchItem> = Vec::new();
    let mut last_flush = Instant::now();
    let mut fatal: Option<AppError> = None;
    let mut iter = sources.into_iter();
    while fatal.is_none() {
        if wait_while_paused(app, root_id, mode_str, &counts, pause, cancel, started) {
            break;
        }
        if let Err(err) = recheck_target(
            state, root_id, profile_id, revision, image_key, scope, None, update_id,
        ) {
            fatal = Some(err);
            break;
        }
        let mut chunk: Vec<Source> = Vec::new();
        while chunk.len() < concurrency {
            match iter.next() {
                Some(source) => chunk.push(source),
                None => break,
            }
        }
        if chunk.is_empty() {
            break;
        }
        let joined: Vec<std::thread::Result<LocalOutcome>> = std::thread::scope(|scope| {
            let handles: Vec<_> = chunk
                .into_iter()
                .map(|source| {
                    scope.spawn(move || -> LocalOutcome {
                        if cancel.load(Ordering::Acquire) {
                            return LocalOutcome::Skipped;
                        }
                        let Some(path) = verify_source(canonical_root, &source) else {
                            return LocalOutcome::Skipped;
                        };
                        let tensor =
                            match local::prepare_local_image(&path, budget, &pack.preprocess) {
                                Ok(tensor) => tensor,
                                Err(err) => {
                                    let code = prepare_error_code(err.clone());
                                    let message =
                                        err.detail.clone().unwrap_or_else(|| err.code.clone());
                                    return LocalOutcome::Failed(
                                        source,
                                        FailureDetail::new(code, Some(&message), "prepare"),
                                    );
                                }
                            };
                        if verify_source(canonical_root, &source).is_none() {
                            return LocalOutcome::Skipped;
                        }
                        match engine.embed_image_tensor(&tensor) {
                            Ok(vector) => LocalOutcome::Done(source, vector),
                            Err(err) => LocalOutcome::Fatal(err),
                        }
                    })
                })
                .collect();
            handles.into_iter().map(|handle| handle.join()).collect()
        });
        for result in joined {
            match result {
                Ok(LocalOutcome::Done(source, vector)) => batch.push((source, Ok(vector))),
                Ok(LocalOutcome::Failed(source, detail)) => batch.push((source, Err(detail))),
                Ok(LocalOutcome::Skipped) => counts.record_skipped(),
                Ok(LocalOutcome::Fatal(err)) => fatal = Some(err),
                Err(_) => fatal = Some(AppError::new("embeddingLocalInferenceFailed")),
            }
        }
        if cancel.load(Ordering::Acquire) {
            break;
        }
        if fatal.is_some() {
            break;
        }
        if !batch.is_empty()
            && (batch.len() >= 16 || last_flush.elapsed() >= Duration::from_millis(200))
        {
            flush_batch(conn, image_key, dim, &mut batch, &mut counts)?;
            emit_progress(app, root_id, mode_str, &counts, false, started);
            last_flush = Instant::now();
        }
    }
    if !cancel.load(Ordering::Acquire) && !batch.is_empty() {
        flush_batch(conn, image_key, dim, &mut batch, &mut counts)?;
        emit_progress(app, root_id, mode_str, &counts, false, started);
    }
    if counts.processed > 0 {
        emit_changed(app, root_id, image_key);
    }
    let cancelled = cancel.load(Ordering::Acquire) && counts.processed < counts.total;
    if let Some(err) = fatal {
        return Err(err);
    }
    Ok(JobDone {
        root_id,
        mode: mode_str.to_string(),
        target: Some(target.clone()),
        update_id: None,
        cancelled,
        error: None,
        outcome: JobOutcome::for_counts(cancelled, counts.succeeded, counts.failed),
        total: counts.total,
        processed: counts.processed,
        succeeded: counts.succeeded,
        failed: counts.failed,
        skipped: counts.skipped,
        thumb_skipped: 0,
        unchanged: 0,
        added: 0,
        updated: 0,
        removed: 0,
        cleaned_thumbs: 0,
        scan_errors: 0,
        scan_complete: true,
        scan_error_samples: Vec::new(),
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

fn run_clear(
    app: &AppHandle,
    root_id: i64,
    root: &Path,
    target: Option<&EmbeddingJobTarget>,
    started: Instant,
) -> Result<JobDone, AppError> {
    let image_key = target
        .map(|t| t.image_key.trim().to_string())
        .filter(|key| !key.is_empty())
        .ok_or_else(|| AppError::new("embeddingTargetChanged"))?;
    index::clear_space(root, &image_key).map_err(AppError::internal)?;
    emit_changed(app, root_id, &image_key);
    Ok(empty_done(root_id, "embed-clear", started))
}

#[allow(clippy::too_many_arguments)]
fn run_embed(
    app: &AppHandle,
    root_id: i64,
    root: &Path,
    mode: CacheJobMode,
    settings: &CacheSettings,
    cancel: &AtomicBool,
    pause: &AtomicBool,
    started: Instant,
    target: Option<&EmbeddingJobTarget>,
) -> Result<JobDone, AppError> {
    let mode_str = mode.as_str();
    let state = app.state::<AppState>();
    if !crate::embedding::search::embedding_enabled(&state.db) {
        return Err(AppError::new("embeddingDisabled"));
    }
    let target = target.ok_or_else(|| AppError::new("embeddingTargetChanged"))?;
    let profile_id = target
        .profile_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| AppError::new("embeddingTargetChanged"))?;
    let profile = state
        .db
        .get_embedding_profile(profile_id)
        .map_err(AppError::internal)?
        .ok_or_else(|| AppError::new("embeddingTargetChanged"))?;
    if !matches!(profile.kind.as_str(), "remote" | "local")
        || target.revision != Some(profile.revision)
        || target.image_key != profile.image_key
    {
        return Err(AppError::new("embeddingTargetChanged"));
    }
    profile.config.validate()?;
    let is_local = profile.config.is_local();
    let trigger = target.trigger.as_deref().unwrap_or("manual");
    let root_row = state
        .db
        .get_root_row(root_id)
        .map_err(AppError::internal)?
        .ok_or_else(|| AppError::new("folderNotFound"))?;
    let scope = root_scope(root_row.id, &root_row.path);
    let auto_manifest_id: Option<String>;
    let mut auto_sources: Option<Vec<Source>> = None;
    let pending_count;
    match trigger {
        "manual" => {
            auto_manifest_id = None;
            pending_count = count_pending(root, &profile, mode);
        }
        "auto" => {
            if mode != CacheJobMode::Embed {
                return Err(AppError::new("embeddingTargetChanged"));
            }
            let update_id = target
                .update_id
                .as_deref()
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .ok_or_else(|| AppError::new("embeddingTargetChanged"))?
                .to_string();
            let manifest = state
                .db
                .get_update_manifest(&update_id)
                .map_err(AppError::internal)?
                .ok_or_else(|| AppError::new("embeddingUpdateManifestMissing"))?;
            if manifest.root_id != root_id || manifest.root_scope != scope {
                return Err(AppError::new("embeddingTargetChanged"));
            }
            let sources = load_auto_sources(root, &profile, &manifest)?;
            pending_count = sources.len() as u64;
            auto_sources = Some(sources);
            auto_manifest_id = Some(update_id);
        }
        _ => return Err(AppError::new("embeddingTargetChanged")),
    }

    // Step 1: read-only pending set. Empty work needs no consent, key or tables.
    let rel_filter = target
        .rel
        .as_deref()
        .map(str::trim)
        .filter(|rel| !rel.is_empty())
        .map(str::to_string);
    if pending_count == 0 && rel_filter.is_none() {
        return Ok(empty_done(root_id, mode_str, started));
    }

    // Step 2: verify target authorization/key (remote) or load the local pack.
    let grant_purpose = if trigger == "auto" {
        "auto-add"
    } else {
        "build"
    };
    let grant_origin = if is_local {
        None
    } else {
        Some(profile.config.origin()?)
    };
    let api_key = if is_local {
        String::new()
    } else {
        let origin = grant_origin.as_deref().unwrap_or_default();
        if !state.db.has_embedding_grant(
            &profile.id,
            profile.revision,
            grant_purpose,
            origin,
            &scope,
        )? {
            return Err(AppError::new("embeddingConsentRequired"));
        }
        secrets::get(&profile_secret_account(&profile.id))?
            .ok_or_else(|| AppError::new("embeddingApiKeyMissing"))?
    };
    let concurrency = state
        .db
        .get_setting("embeddingConcurrency")
        .ok()
        .flatten()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(2)
        .clamp(1, if is_local { 4 } else { 8 });
    let local_setup = if is_local {
        let pack = profile.config.local_pack.clone().ok_or_else(|| {
            AppError::with_detail("invalidEmbeddingTemplate", "localPackRequired")
        })?;
        let models = app.state::<LocalModels>();
        let dir = models
            .installed_dir(&pack)
            .ok_or_else(|| AppError::new("embeddingModelNotInstalled"))?;
        let engine = state.embedding.local_engine(&pack, &dir)?;
        Some((pack, engine))
    } else {
        None
    };

    let canonical_root = root.canonicalize().map_err(AppError::internal)?;
    let mut conn = open_job_conn(&canonical_root).map_err(AppError::internal)?;
    ensure_schema(&mut conn).map_err(AppError::internal)?;
    let select_mode = match mode {
        CacheJobMode::EmbedRetry => SelectMode::Retry,
        CacheJobMode::EmbedRebuild => SelectMode::Rebuild,
        _ => SelectMode::Embed,
    };
    let mut sources = match auto_sources {
        Some(sources) => sources,
        None => select_sources(&conn, &profile.image_key, profile.config.dim, select_mode)
            .map_err(AppError::internal)?,
    };
    if let Some(rel) = rel_filter {
        sources.retain(|source| source.rel == rel);
        // A single-image retry should also work for a file that is no longer in
        // the failed attempt set (e.g. changed after the failure was recorded).
        if sources.is_empty() && select_mode == SelectMode::Retry {
            sources = select_sources(
                &conn,
                &profile.image_key,
                profile.config.dim,
                SelectMode::Embed,
            )
            .map_err(AppError::internal)?
            .into_iter()
            .filter(|source| source.rel == rel)
            .collect();
        }
    }
    if sources.is_empty() {
        return Ok(empty_done(root_id, mode_str, started));
    }
    let budget =
        DecodeBudget::new(u64::from(settings.decode_memory_budget_mb.max(64)) * 1024 * 1024);
    if let Some((pack, engine)) = local_setup {
        return run_local_sources(
            app,
            &state,
            root_id,
            mode_str,
            &canonical_root,
            &profile.id,
            profile.revision,
            &profile.image_key,
            profile.config.dim,
            &mut conn,
            sources,
            &pack,
            &engine,
            &budget,
            concurrency,
            cancel,
            pause,
            started,
            target,
            &scope,
            auto_manifest_id.as_deref(),
        );
    }
    let mut counts = Counts {
        total: sources.len() as u64,
        ..Counts::default()
    };
    emit_progress(app, root_id, mode_str, &counts, false, started);

    let mut queue: VecDeque<WorkItem> = sources
        .into_iter()
        .map(|source| WorkItem {
            source,
            attempts: 0,
        })
        .collect();
    let remote_config = Arc::new(profile.config.clone());
    let remote_key = Arc::new(api_key);
    let mut delayed: Vec<(Instant, WorkItem)> = Vec::new();
    let mut batch: Vec<BatchItem> = Vec::new();
    let mut last_flush = Instant::now();
    let mut fatal: Option<AppError> = None;
    let mut cooldown_until: Option<Instant> = None;
    let mut cancelled_mid_flight = false;

    while fatal.is_none() {
        if wait_while_paused(app, root_id, mode_str, &counts, pause, cancel, started) {
            break;
        }
        let now = Instant::now();
        let mut still = Vec::new();
        for (ready_at, item) in delayed.drain(..) {
            if ready_at <= now {
                queue.push_back(item);
            } else {
                still.push((ready_at, item));
            }
        }
        delayed = still;
        if let Some(until) = cooldown_until {
            if now < until {
                std::thread::sleep((until - now).min(Duration::from_millis(100)));
                continue;
            }
            cooldown_until = None;
        }
        if queue.is_empty() && delayed.is_empty() {
            break;
        }
        if queue.is_empty() {
            let wait = delayed
                .iter()
                .map(|(ready, _)| ready.saturating_duration_since(now))
                .min()
                .unwrap_or(Duration::from_millis(100));
            std::thread::sleep(wait.min(Duration::from_millis(100)));
            continue;
        }

        if let Err(err) = recheck_target(
            &state,
            root_id,
            &profile.id,
            profile.revision,
            &profile.image_key,
            &scope,
            grant_origin
                .as_deref()
                .map(|origin| (grant_purpose, origin)),
            auto_manifest_id.as_deref(),
        ) {
            fatal = Some(err);
            break;
        }

        let mut chunk: Vec<WorkItem> = Vec::new();
        while chunk.len() < concurrency {
            match queue.pop_front() {
                Some(item) => chunk.push(item),
                None => break,
            }
        }

        let (tx, rx) = mpsc::channel::<(usize, Result<Vec<f32>, RemoteFailure>)>();
        let mut prepared: HashMap<usize, (Source, u32)> = HashMap::new();
        let mut spawned = 0usize;
        for item in chunk {
            if cancel.load(Ordering::Acquire) {
                break;
            }
            let Some(path) = verify_source(&canonical_root, &item.source) else {
                // changed/deleted: skip without network or failed record
                counts.record_skipped();
                continue;
            };
            let image = match prepare_image(
                &path,
                &budget,
                profile.config.max_side,
                &profile.config.format,
                profile.config.quality,
            ) {
                Ok(image) => image,
                Err(err) => {
                    let code = prepare_error_code(err.clone());
                    let message = err.detail.clone().unwrap_or_else(|| err.code.clone());
                    batch.push((
                        item.source,
                        Err(FailureDetail::new(code, Some(&message), "prepare")),
                    ));
                    continue;
                }
            };
            if verify_source(&canonical_root, &item.source).is_none() {
                counts.record_skipped();
                continue;
            }
            let slot = spawned;
            spawned += 1;
            prepared.insert(slot, (item.source, item.attempts));
            let tx = tx.clone();
            let config = remote_config.clone();
            let key = remote_key.clone();
            tauri::async_runtime::spawn(async move {
                let result = remote::embed_image(&config, &key, &image).await;
                let _ = tx.send((slot, result));
            });
        }
        drop(tx);

        let mut received = 0usize;
        while received < spawned {
            if cancel.load(Ordering::Acquire) {
                cancelled_mid_flight = true;
                break;
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok((slot, result)) => {
                    received += 1;
                    let Some((source, attempts)) = prepared.remove(&slot) else {
                        continue;
                    };
                    match result {
                        Ok(vector) => {
                            if verify_source(&canonical_root, &source).is_some() {
                                batch.push((source, Ok(vector)));
                            } else {
                                counts.record_skipped();
                            }
                        }
                        Err(failure) => {
                            if failure.transient {
                                if failure.error.code == "embeddingRateLimited" {
                                    let wait =
                                        failure.retry_after.unwrap_or(Duration::from_secs(1));
                                    if wait > Duration::from_secs(30) {
                                        fatal = Some(AppError::new("embeddingRateLimited"));
                                        continue;
                                    }
                                    cooldown_until = Some(Instant::now() + wait);
                                }
                                if attempts >= 2 {
                                    fatal = Some(failure.error);
                                    continue;
                                }
                                let delay = failure
                                    .retry_after
                                    .unwrap_or_else(|| Duration::from_secs(1u64 << attempts));
                                if delay > Duration::from_secs(30) {
                                    fatal = Some(AppError::new("embeddingRateLimited"));
                                    continue;
                                }
                                delayed.push((
                                    Instant::now() + delay,
                                    WorkItem {
                                        source,
                                        attempts: attempts + 1,
                                    },
                                ));
                            } else if let Some(code) = single_image_http_failure(&failure) {
                                let message = failure
                                    .error
                                    .detail
                                    .clone()
                                    .unwrap_or_else(|| failure.error.code.clone());
                                batch.push((
                                    source,
                                    Err(FailureDetail::new(code, Some(&message), "request")),
                                ));
                            } else {
                                fatal = Some(failure.error);
                            }
                        }
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        if cancelled_mid_flight {
            break;
        }
        if fatal.is_none()
            && !batch.is_empty()
            && (batch.len() >= 16 || last_flush.elapsed() >= Duration::from_millis(200))
        {
            flush_batch(
                &mut conn,
                &profile.image_key,
                profile.config.dim,
                &mut batch,
                &mut counts,
            )?;
            emit_progress(app, root_id, mode_str, &counts, false, started);
            last_flush = Instant::now();
        }
    }

    // Cancellation discards uncommitted batch results and stops further dispatch.
    if !cancel.load(Ordering::Acquire) && !batch.is_empty() {
        flush_batch(
            &mut conn,
            &profile.image_key,
            profile.config.dim,
            &mut batch,
            &mut counts,
        )?;
        emit_progress(app, root_id, mode_str, &counts, false, started);
    }

    if counts.processed > 0 {
        emit_changed(app, root_id, &profile.image_key);
    }
    let cancelled = cancel.load(Ordering::Acquire) && counts.processed < counts.total;
    if let Some(err) = fatal {
        return Err(err);
    }
    Ok(JobDone {
        root_id,
        mode: mode_str.to_string(),
        target: Some(target.clone()),
        update_id: None,
        cancelled,
        error: None,
        outcome: JobOutcome::for_counts(cancelled, counts.succeeded, counts.failed),
        total: counts.total,
        processed: counts.processed,
        succeeded: counts.succeeded,
        failed: counts.failed,
        skipped: counts.skipped,
        thumb_skipped: 0,
        unchanged: 0,
        added: 0,
        updated: 0,
        removed: 0,
        cleaned_thumbs: 0,
        scan_errors: 0,
        scan_complete: true,
        scan_error_samples: Vec::new(),
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    app: &AppHandle,
    root_id: i64,
    root: &Path,
    mode: CacheJobMode,
    settings: &CacheSettings,
    cancel: &AtomicBool,
    pause: &AtomicBool,
    started: Instant,
    target: Option<&EmbeddingJobTarget>,
) -> Result<JobDone, AppError> {
    if mode == CacheJobMode::EmbedClear {
        run_clear(app, root_id, root, target, started)
    } else {
        run_embed(
            app, root_id, root, mode, settings, cancel, pause, started, target,
        )
    }
}

// Re-exported for tests that want to validate decode semantics without network.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_errors_map_to_single_image_failure_codes() {
        assert_eq!(
            prepare_error_code(AppError::new("embeddingImageTooLarge")),
            "embeddingImageTooLarge"
        );
        assert_eq!(
            prepare_error_code(AppError::new("imageDecodeFailed")),
            "embeddingUnsupportedImage"
        );
        let failure = RemoteFailure {
            error: AppError::with_detail("embeddingHttpError", 415),
            transient: false,
            retry_after: None,
        };
        assert_eq!(
            single_image_http_failure(&failure),
            Some("embeddingUnsupportedImage")
        );
        let auth = RemoteFailure {
            error: AppError::with_detail("embeddingHttpError", 400),
            transient: false,
            retry_after: None,
        };
        assert_eq!(single_image_http_failure(&auth), None);
    }

    #[test]
    fn embedded_vector_codec_roundtrip_is_available_for_jobs() {
        let blob = index::encode_vector(&[0.6, 0.8], 2, CODEC_F16).unwrap();
        assert!(index::decode_vector(&blob, 2, CODEC_F16).is_some());
    }
}
