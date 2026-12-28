use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{ensure, Result};
use image::{DynamicImage, RgbaImage};
use pure_onnx_ocr::OcrEngineBuilder;
use rusqlite::Connection;

use super::index::{self, Recognition, Source, TEXT_LIMIT};
use super::model::{self, PACK};
use crate::cache::{budget::DecodeBudget, db::rel_to_os_path, fingerprint::FileFingerprint, thumb};

pub struct Config {
    pub threshold: u32,
    pub threads: usize,
    pub memory_mb: u32,
}

impl Config {
    pub fn profile(&self) -> String {
        format!("{PACK}/tract-1/{}", self.threshold)
    }
}

pub trait Engine {
    fn lines(&self, image: &DynamicImage) -> Result<Vec<(String, f32)>>;
}

impl Engine for pure_onnx_ocr::OcrEngine {
    fn lines(&self, image: &DynamicImage) -> Result<Vec<(String, f32)>> {
        Ok(self
            .run_from_image(image)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .into_iter()
            .map(|r| (r.text, r.confidence))
            .collect())
    }
}

pub fn engine(dir: &Path, config: &Config) -> Result<impl Engine> {
    model::verify(dir)?;
    OcrEngineBuilder::new()
        .det_model_dir(dir.join("det"))
        .rec_model_dir(dir.join("rec"))
        .inference_threads(config.threads)
        .det_max_side_limit(1536)
        .plan_cache_capacity(2, 4)
        .build()
        .map_err(|e| anyhow::anyhow!("{e}"))
}

fn source_path(root: &Path, source: &Source) -> Result<PathBuf> {
    let path = root.join(rel_to_os_path(&source.rel)).canonicalize()?;
    ensure!(path.starts_with(root), "outside root");
    let meta = path.metadata()?;
    ensure!(
        meta.is_file() && FileFingerprint::from_metadata(&meta) == source.fingerprint,
        "source changed"
    );
    Ok(path)
}

fn prepare(path: &Path, budget: &DecodeBudget) -> Result<DynamicImage> {
    let (w, h, mut bytes) = thumb::decode_full_image_rgba(path, budget)?;
    // OCR models expect an opaque document. Blend transparent pixels onto white.
    for pixel in bytes.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]);
        if alpha < 255 {
            for c in &mut pixel[..3] {
                *c = 255 - (((255 - u32::from(*c)) * alpha + 127) / 255) as u8;
            }
            pixel[3] = 255;
        }
    }
    let mut image = DynamicImage::ImageRgba8(RgbaImage::from_raw(w, h, bytes).unwrap());
    if w.max(h) > 2500 {
        image = image.thumbnail(2500, 2500);
    }
    Ok(image)
}

fn filter(lines: Vec<(String, f32)>, threshold: u32) -> Recognition {
    let mut score = 0.0;
    let mut count = 0;
    let mut text = String::new();
    let mut remaining = TEXT_LIMIT;
    for (line, p) in lines {
        let line = line.trim();
        if !p.is_finite() || p * 100.0 < threshold as f32 || line.is_empty() {
            continue;
        }
        if !text.is_empty() {
            text.push('\n');
            remaining -= 1;
        }
        for ch in line.chars().take(remaining) {
            text.push(ch);
            remaining -= 1;
        }
        score += p.clamp(0., 1.);
        count += 1;
        if remaining < 2 {
            break;
        }
    }
    Recognition {
        text,
        confidence: (1000.0 * score / count.max(1) as f32).round() as u32,
    }
}

#[derive(Default, Clone, Copy)]
pub struct Counts {
    pub total: u64,
    pub processed: u64,
    pub found: u64,
    pub failed: u64,
}

pub struct Task<'a> {
    pub root: &'a Path,
    pub config: &'a Config,
    pub cancel: &'a AtomicBool,
    pub rebuild: bool,
}

impl Task<'_> {
    pub fn run(
        &self,
        conn: &mut Connection,
        engine: &impl Engine,
        mut progress: impl FnMut(Counts),
    ) -> Result<Counts> {
        let root = self.root.canonicalize()?;
        let budget = DecodeBudget::new(u64::from(self.config.memory_mb) * 1024 * 1024);
        let profile = self.config.profile();
        index::ensure_schema(conn)?;
        let sources = index::pending(conn, &profile, self.rebuild)?;
        let mut counts = Counts {
            total: sources.len() as u64,
            ..Counts::default()
        };
        progress(counts);
        // Inference may take seconds. Never hold the DB writer or decoded images across calls.
        let mut batch = Vec::with_capacity(16);
        let mut last = Instant::now();
        let flush = |conn: &mut Connection,
                     batch: &mut Vec<(&Source, Result<Recognition, String>)>,
                     counts: &mut Counts|
         -> Result<()> {
            if batch.is_empty() {
                return Ok(());
            }
            let tx = conn.transaction()?;
            let now = crate::db::now_ms();
            for (source, result) in batch.drain(..) {
                let written = index::store(&tx, source, &profile, now, &result)?;
                counts.processed += 1;
                match result {
                    Ok(rec) if written => counts.found += u64::from(!rec.text.is_empty()),
                    _ => counts.failed += 1,
                }
            }
            tx.commit()?;
            Ok(())
        };
        for source in &sources {
            if self.cancel.load(Ordering::Acquire) {
                break;
            }
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || -> Result<Recognition> {
                    let path = source_path(&root, source)?;
                    let image = prepare(&path, &budget)?;
                    ensure!(!self.cancel.load(Ordering::Acquire), "cancelled");
                    let lines = engine.lines(&image)?;
                    source_path(&root, source)?;
                    Ok(filter(lines, self.config.threshold))
                },
            ))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("OCR worker failed")))
            .map_err(|e| e.to_string().chars().take(300).collect::<String>());
            if self.cancel.load(Ordering::Acquire) && result.is_err() {
                break;
            }
            batch.push((source, result));
            if batch.len() == 16 || last.elapsed() >= Duration::from_millis(200) {
                flush(conn, &mut batch, &mut counts)?;
                progress(counts);
                last = Instant::now();
            }
        }
        flush(conn, &mut batch, &mut counts)?;
        progress(counts);
        Ok(counts)
    }
}
