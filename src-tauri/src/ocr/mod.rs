mod index;
mod model;
mod recognize;
mod search;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use crate::cache::db::open_job_conn;
use crate::cache::job::{CacheJobMode, EVENT_JOB_PROGRESS};
use crate::error::AppError;
use crate::models::{CacheSettings, JobDone, JobProgress};
use crate::state::AppState;
use tauri::{AppHandle, Emitter, Manager, State};

pub use model::Models;
pub use search::{search, Hit};

pub fn enabled(state: &AppState) -> bool {
    matches!(state.db.get_setting("ocrEnabled"),Ok(Some(v)) if v=="true")
}

fn config(state: &AppState, settings: &CacheSettings) -> Result<recognize::Config, AppError> {
    let options = state.db.list_settings().map_err(AppError::internal)?;
    let number = |key: &str, default: u32| {
        options
            .get(key)
            .and_then(|n| n.parse::<u32>().ok())
            .unwrap_or(default)
    };
    Ok(recognize::Config {
        threshold: number("ocrMinConfidence", 50).min(100),
        threads: number("ocrThreads", 2).clamp(1, 4) as usize,
        memory_mb: settings.decode_memory_budget_mb,
    })
}

#[tauri::command]
pub fn ocr_model_status(models: State<'_, Models>) -> model::Status {
    models.status()
}

#[tauri::command]
pub async fn download_ocr_model(models: State<'_, Models>) -> Result<(), AppError> {
    models.install().await
}

#[tauri::command]
pub fn cancel_ocr_download(models: State<'_, Models>) {
    models.cancel()
}

#[tauri::command]
pub fn remove_ocr_model(
    models: State<'_, Models>,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    models.with_installed(|| {
        if state
            .jobs
            .status()
            .is_some_and(|job| job.mode.starts_with("ocr"))
        {
            return Err(AppError::new("ocrModelBusy"));
        }
        std::fs::remove_dir_all(&models.dir).map_err(AppError::internal)
    })
}

#[tauri::command]
pub async fn ocr_stats(state: State<'_, AppState>, root_id: i64) -> Result<index::Stats, AppError> {
    let path = state
        .root_path(root_id)
        .ok_or_else(|| AppError::new("folderNotFound"))?;
    let settings = state.cache_settings().map_err(AppError::internal)?;
    let profile = config(&state, &settings)?.profile();
    tauri::async_runtime::spawn_blocking(move || index::stats(&path, &profile))
        .await
        .map_err(AppError::internal)?
        .map_err(AppError::internal)
}

#[tauri::command]
pub async fn ocr_document(
    state: State<'_, AppState>,
    root_id: i64,
    rel: String,
) -> Result<Option<index::Document>, AppError> {
    if !enabled(&state) {
        return Ok(None);
    }
    let path = state
        .root_path(root_id)
        .ok_or_else(|| AppError::new("folderNotFound"))?;
    tauri::async_runtime::spawn_blocking(move || index::document(&path, &rel))
        .await
        .map_err(AppError::internal)?
        .map_err(AppError::internal)
}

pub fn run(
    app: &AppHandle,
    root_id: i64,
    root: &Path,
    mode: CacheJobMode,
    settings: &CacheSettings,
    cancel: &AtomicBool,
    started: Instant,
) -> Result<JobDone, AppError> {
    let mut conn = open_job_conn(root).map_err(AppError::internal)?;
    let mut done = JobDone {
        root_id,
        mode: mode.as_str().into(),
        target: None,
        update_id: None,
        cancelled: false,
        error: None,
        outcome: crate::models::JobOutcome::Completed,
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
        scan_error_samples: vec![],
        elapsed_ms: 0,
    };
    if mode == CacheJobMode::OcrClear {
        index::clear(&mut conn).map_err(AppError::internal)?;
    } else {
        let config = config(&app.state::<AppState>(), settings)?;
        if mode == CacheJobMode::Ocr
            && !index::needs_work(&conn, &config.profile()).map_err(AppError::internal)?
        {
            done.elapsed_ms = started.elapsed().as_millis() as u64;
            return Ok(done);
        }
        let engine = recognize::engine(&app.state::<Models>().dir, &config)
            .map_err(|e| AppError::with_detail("ocrLoadFailed", e))?;
        let task = recognize::Task {
            root,
            config: &config,
            cancel,
            rebuild: mode == CacheJobMode::OcrRebuild,
        };
        let counts = task
            .run(&mut conn, &engine, |c| {
                let progress = JobProgress {
                    root_id,
                    phase: "ocr".into(),
                    mode: mode.as_str().into(),
                    total: c.total,
                    processed: c.processed,
                    succeeded: c.found,
                    failed: c.failed,
                    skipped: 0,
                    thumb_skipped: 0,
                    unchanged: 0,
                    added: 0,
                    updated: 0,
                    removed: 0,
                    cleaned_thumbs: 0,
                    scan_errors: 0,
                    paused: false,
                    elapsed_ms: started.elapsed().as_millis() as u64,
                };
                let _ = app.emit(EVENT_JOB_PROGRESS, &progress);
            })
            .map_err(AppError::internal)?;
        done.total = counts.total;
        done.processed = counts.processed;
        done.succeeded = counts.found;
        done.failed = counts.failed;
        done.cancelled = counts.processed < counts.total;
        done.outcome =
            crate::models::JobOutcome::for_counts(done.cancelled, done.succeeded, done.failed);
    }
    done.elapsed_ms = started.elapsed().as_millis() as u64;
    Ok(done)
}
