//! One immutable, versioned pack. Installation is the atomic publication of a
//! verified directory. No second database flag can get out of sync with it.
use std::fmt::Write as _;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{ensure, Result};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::error::AppError;

const DET: &str = "https://huggingface.co/PaddlePaddle/PP-OCRv5_mobile_det_onnx/resolve/e6f4fa85f00e168c862bc462aebca69eef9b3d3d";
const REC: &str = "https://huggingface.co/PaddlePaddle/PP-OCRv5_mobile_rec_onnx/resolve/ed152b8b495f84de93cda5709d768548a9127622";
pub const PACK: &str = "PP-OCRv5-mobile-v1";

struct FileSpec {
    dir: &'static str,
    base: &'static str,
    name: &'static str,
    size: u64,
    sha: &'static str,
}
const FILES: [FileSpec; 4] = [
    FileSpec {
        dir: "det",
        base: DET,
        name: "inference.onnx",
        size: 4826518,
        sha: "a431985659dc921974177a95adcfbb90fd9e51989a5e04d70d0b75f597b6e61d",
    },
    FileSpec {
        dir: "det",
        base: DET,
        name: "inference.yml",
        size: 903,
        sha: "98069072e1b6b37d727fd9d9f11725faa46d6ea0de012f2ed26caea011c37699",
    },
    FileSpec {
        dir: "rec",
        base: REC,
        name: "inference.onnx",
        size: 16534782,
        sha: "da72dc72ca4dc220df0dfde68c1dedc31c58d3e76a25871122e5056227d50092",
    },
    FileSpec {
        dir: "rec",
        base: REC,
        name: "inference.yml",
        size: 148345,
        sha: "5dfeb2777f6d0db8177d8128a8acfcf6e6276dc4ac73ea3bf0dc06d6a5e85d8e",
    },
];

pub fn verify(path: &Path) -> Result<()> {
    for spec in &FILES {
        let mut file = fs::File::open(path.join(spec.dir).join(spec.name))?;
        ensure!(file.metadata()?.len() == spec.size, "{}", spec.name);
        let mut hash = Sha256::new();
        let mut buf = [0; 65536];
        loop {
            let len = file.read(&mut buf)?;
            if len == 0 {
                break;
            }
            hash.update(&buf[..len]);
        }
        let mut actual = String::with_capacity(64);
        for byte in hash.finalize() {
            write!(actual, "{byte:02x}")?;
        }
        ensure!(actual == spec.sha, "{}/{}", spec.dir, spec.name);
    }
    Ok(())
}

#[derive(Serialize)]
pub struct Status {
    installed: bool,
    downloading: bool,
    downloaded: u64,
    total: u64,
}

pub struct Models {
    pub dir: PathBuf,
    staging: PathBuf,
    busy: Mutex<bool>,
    cancel: AtomicBool,
    downloaded: AtomicU64,
}

impl Models {
    pub fn new(base: &Path) -> Self {
        let root = base.join("models").join("ocr");
        let staging = root.join(".staging-v1");
        let _ = fs::remove_dir_all(&staging);
        Self {
            dir: root.join(PACK),
            staging,
            busy: Mutex::new(false),
            cancel: AtomicBool::new(false),
            downloaded: AtomicU64::new(0),
        }
    }

    pub fn status(&self) -> Status {
        let downloading = *self.busy.lock().unwrap_or_else(|e| e.into_inner());
        Status {
            installed: self.dir.is_dir(),
            downloading,
            downloaded: self.downloaded.load(Ordering::Relaxed),
            total: FILES.iter().map(|f| f.size).sum(),
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    /// Serialize job reservation and model removal. Release before any network I/O.
    pub fn with_installed<T>(
        &self,
        f: impl FnOnce() -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        if *busy {
            return Err(AppError::new("ocrModelBusy"));
        }
        if !self.dir.is_dir() {
            return Err(AppError::new("ocrMissing"));
        }
        f()
    }

    pub async fn install(&self) -> Result<(), AppError> {
        {
            let mut busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
            if *busy || self.dir.exists() {
                return Err(AppError::new("ocrModelBusy"));
            }
            self.cancel.store(false, Ordering::Release);
            self.downloaded.store(0, Ordering::Relaxed);
            *busy = true;
        }
        let result = self.fetch().await;
        if result.is_err() {
            let _ = fs::remove_dir_all(&self.staging);
        }
        let cancelled = self.cancel.load(Ordering::Acquire);
        *self.busy.lock().unwrap_or_else(|e| e.into_inner()) = false;
        result.map_err(|e| {
            if cancelled {
                AppError::new("ocrCancelled")
            } else {
                AppError::with_detail("ocrDownloadFailed", e)
            }
        })
    }

    fn check_cancel(&self) -> Result<()> {
        ensure!(!self.cancel.load(Ordering::Acquire), "cancelled");
        Ok(())
    }

    async fn fetch(&self) -> Result<()> {
        let client = reqwest::Client::builder()
            .https_only(true)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30))
            .build()?;
        if self.staging.exists() {
            fs::remove_dir_all(&self.staging)?;
        }
        fs::create_dir_all(&self.staging)?;
        for spec in &FILES {
            self.check_cancel()?;
            let parent = self.staging.join(spec.dir);
            fs::create_dir_all(&parent)?;
            let mut out = fs::File::create_new(parent.join(spec.name))?;
            let mut response = client
                .get(format!("{}/{}", spec.base, spec.name))
                .send()
                .await?
                .error_for_status()?;
            let mut size = 0;
            while let Some(chunk) = response.chunk().await? {
                self.check_cancel()?;
                size += chunk.len() as u64;
                ensure!(size <= spec.size, "{}", spec.name);
                out.write_all(&chunk)?;
                self.downloaded
                    .fetch_add(chunk.len() as u64, Ordering::Relaxed);
            }
            ensure!(size == spec.size, "{}", spec.name);
            out.sync_all()?;
        }
        verify(&self.staging)?;
        self.check_cancel()?;
        fs::rename(&self.staging, &self.dir)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stalled_install_is_not_published_and_corrupt_files_fail_validation() {
        let temp = tempfile::tempdir().unwrap();
        let model = Models::new(temp.path());
        assert!(!model.status().installed);
        assert_eq!(model.status().total, 21_510_548);
        assert_eq!(
            model.with_installed(|| Ok(())).unwrap_err().code,
            "ocrMissing"
        );
        for spec in &FILES {
            assert!(spec
                .base
                .starts_with("https://huggingface.co/PaddlePaddle/"));
            assert_eq!(spec.sha.len(), 64);
            assert!(spec.sha.bytes().all(|c| c.is_ascii_hexdigit()));
        }
        model.cancel();
        assert!(model.check_cancel().is_err());
        std::fs::create_dir_all(model.staging.join("det")).unwrap();
        let file = std::fs::File::create(model.staging.join("det/inference.onnx")).unwrap();
        file.set_len(FILES[0].size).unwrap();
        drop(file);
        assert!(verify(&model.staging)
            .unwrap_err()
            .to_string()
            .contains("det/inference.onnx"));
        let recovered = Models::new(temp.path());
        assert!(!recovered.staging.exists());
        assert!(!recovered.status().installed);
    }
}
