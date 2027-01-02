//! Shared immutable model-pack download, verification and atomic publication
//! helpers used by OCR and local embedding packs.

use std::fmt::Write as _;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{bail, ensure, Context, Result};
use reqwest::Client;
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackFile {
    /// Relative path inside the pack, always '/'-separated.
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

pub fn validate_file_name(name: &str) -> Result<()> {
    ensure!(!name.is_empty() && name.len() <= 240, "invalid file name");
    ensure!(
        !name.starts_with('/') && !name.contains('\\') && !name.contains('\0'),
        "invalid file name"
    );
    if cfg!(windows) {
        ensure!(!name.contains(':'), "invalid file name");
    }
    let mut segments = 0usize;
    for segment in name.split('/') {
        ensure!(
            !segment.is_empty() && segment != "." && segment != "..",
            "invalid file name"
        );
        segments += 1;
    }
    ensure!(segments <= 32, "invalid file name");
    Ok(())
}

fn validate_https_url(raw: &str) -> Result<()> {
    let url = url::Url::parse(raw).context("invalid url")?;
    ensure!(url.scheme() == "https", "model url must use https");
    ensure!(
        url.username().is_empty() && url.password().is_none(),
        "invalid url"
    );
    ensure!(url.fragment().is_none(), "invalid url");
    Ok(())
}

pub fn validate_file_specs(files: &[PackFile]) -> Result<()> {
    ensure!(!files.is_empty(), "empty file list");
    for file in files {
        validate_file_name(&file.name)?;
        validate_https_url(&file.url)?;
        ensure!(file.size > 0, "invalid file size: {}", file.name);
        ensure!(
            file.sha256.len() == 64 && file.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid sha256: {}",
            file.name
        );
    }
    Ok(())
}

pub fn build_client(https_only: bool) -> Result<Client> {
    Ok(Client::builder()
        .https_only(https_only)
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()?)
}

fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        bail!("cancelled");
    }
    Ok(())
}

pub fn verify_dir(base: &Path, files: &[PackFile]) -> Result<()> {
    validate_file_specs(files)?;
    for spec in files {
        let path = base.join(spec.name.split('/').collect::<PathBuf>());
        let mut file = fs::File::open(&path).with_context(|| spec.name.clone())?;
        ensure!(
            file.metadata()?.len() == spec.size,
            "size mismatch: {}",
            spec.name
        );
        let mut hash = Sha256::new();
        let mut buf = [0u8; 65536];
        loop {
            let len = file.read(&mut buf)?;
            if len == 0 {
                break;
            }
            hash.update(&buf[..len]);
        }
        let mut actual = String::with_capacity(64);
        for byte in hash.finalize() {
            let _ = write!(actual, "{byte:02x}");
        }
        ensure!(
            actual.eq_ignore_ascii_case(&spec.sha256),
            "sha256 mismatch: {}",
            spec.name
        );
    }
    Ok(())
}

/// Download files into `staging`, verify size + SHA-256, then atomically
/// publish the directory as `dest`. On error the caller removes staging.
pub async fn install_pack(
    client: &Client,
    staging: &Path,
    dest: &Path,
    files: &[PackFile],
    cancel: &AtomicBool,
    on_progress: &(dyn Fn(u64, usize) + Send + Sync),
) -> Result<()> {
    validate_file_specs(files)?;
    ensure!(!dest.exists(), "destination already exists");
    if staging.exists() {
        fs::remove_dir_all(staging)?;
    }
    fs::create_dir_all(staging)?;
    let mut downloaded = 0u64;
    for (index, spec) in files.iter().enumerate() {
        check_cancel(cancel)?;
        let target = staging.join(spec.name.split('/').collect::<PathBuf>());
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = fs::File::create_new(&target)?;
        let mut response = client.get(&spec.url).send().await?.error_for_status()?;
        let mut size = 0u64;
        while let Some(chunk) = response.chunk().await? {
            check_cancel(cancel)?;
            size = size
                .checked_add(chunk.len() as u64)
                .context("size overflow")?;
            ensure!(size <= spec.size, "{}", spec.name);
            out.write_all(&chunk)?;
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            on_progress(downloaded, index);
        }
        ensure!(size == spec.size, "{}", spec.name);
        out.sync_all()?;
    }
    check_cancel(cancel)?;
    verify_dir(staging, files)?;
    check_cancel(cancel)?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(staging, dest)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, bytes: &[u8]) -> PackFile {
        let mut hash = Sha256::new();
        hash.update(bytes);
        let mut sha = String::new();
        for byte in hash.finalize() {
            let _ = write!(sha, "{byte:02x}");
        }
        PackFile {
            name: name.into(),
            url: format!("https://example.com/{name}"),
            size: bytes.len() as u64,
            sha256: sha,
        }
    }

    #[test]
    fn validates_relative_names_and_https_urls() {
        assert!(validate_file_name("vision.onnx").is_ok());
        assert!(validate_file_name("sub/vocab.txt").is_ok());
        for bad in ["", "/abs", "../x", "a/../b", "a\\b", "a//b", "a:b"] {
            assert!(validate_file_name(bad).is_err(), "{bad}");
        }
        let mut spec = file("a.bin", b"abc");
        assert!(validate_file_specs(std::slice::from_ref(&spec)).is_ok());
        spec.url = "http://example.com/a.bin".into();
        assert!(validate_file_specs(&[spec]).is_err());
    }

    #[test]
    fn verifies_size_and_hash_and_reports_file_name() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = b"hello model";
        let spec = file("nested/model.bin", bytes);
        fs::create_dir_all(dir.path().join("nested")).unwrap();
        fs::write(dir.path().join("nested/model.bin"), bytes).unwrap();
        verify_dir(dir.path(), std::slice::from_ref(&spec)).unwrap();

        fs::write(dir.path().join("nested/model.bin"), b"hello model!").unwrap();
        let err = verify_dir(dir.path(), std::slice::from_ref(&spec)).unwrap_err();
        assert!(err.to_string().contains("nested/model.bin"));
    }
}
