use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use image::ImageReader;
use walkdir::{DirEntry, WalkDir};

use crate::cache::db::CACHE_DIR_NAME;
use crate::cache::fingerprint::FileFingerprint;
use crate::cache::paths::rel_slash;
use crate::cache::thumb::image_format_of;

/// Windows 下判断目录是否带系统「隐藏」属性（FILE_ATTRIBUTE_HIDDEN）；其它平台无此概念，恒为 false。
#[cfg(windows)]
fn is_hidden_dir(entry: &DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    entry
        .metadata()
        .map(|meta| meta.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0)
        .unwrap_or(false)
}

#[cfg(not(windows))]
fn is_hidden_dir(_entry: &DirEntry) -> bool {
    false
}

const MAX_ERROR_SAMPLE_CHARS: usize = 300;

#[derive(Debug, Clone)]
pub struct ScannedFile {
    pub rel: String,
    pub name: String,
    pub ext: String,
    pub fingerprint: FileFingerprint,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl ScannedFile {
    pub fn size(&self) -> u64 {
        self.fingerprint.size
    }

    pub fn mtime_ms(&self) -> i64 {
        self.fingerprint.mtime_ms()
    }
}

/// 扫描时遇到的单个非致命错误（无权限/IO 错误的目录或文件）。
#[derive(Debug, Clone)]
pub struct ScanError {
    pub path: Option<PathBuf>,
    pub message: String,
}

impl ScanError {
    /// 带路径上下文的单行描述，长度受限，适合放进任务结果/提示。
    pub fn describe(&self) -> String {
        let text = match &self.path {
            Some(path) => format!("{}: {}", path.display(), self.message),
            None => self.message.clone(),
        };
        text.chars().take(MAX_ERROR_SAMPLE_CHARS).collect()
    }
}

/// 扫描过程中的进度快照。
#[derive(Debug, Clone, Copy, Default)]
pub struct ScanProgress {
    pub found: u64,
    pub errors: u64,
    pub cancelled: bool,
}

/// 结构化扫描结果：调用方据此区分「完整扫描」与「部分/被取消扫描」，
/// 只有完整扫描才能推断未出现的索引记录对应的源文件已删除。
#[derive(Debug, Clone, Default)]
pub struct ScanReport {
    pub files: Vec<ScannedFile>,
    pub errors: Vec<ScanError>,
    pub cancelled: bool,
}

impl ScanReport {
    pub fn is_complete(&self) -> bool {
        !self.cancelled && self.errors.is_empty()
    }

    pub fn error_samples(&self, limit: usize) -> Vec<String> {
        self.errors
            .iter()
            .take(limit)
            .map(ScanError::describe)
            .collect()
    }
}

/// 读取文件头获取尺寸（不完整解码）。失败返回 None，后续生成缩略图时再回填。
pub fn probe_dimensions(path: &Path) -> (Option<u32>, Option<u32>) {
    let reader = ImageReader::open(path).ok();
    let Some(reader) = reader else {
        return (None, None);
    };
    let Ok(reader) = reader.with_guessed_format() else {
        return (None, None);
    };
    match reader.into_dimensions() {
        Ok((w, h)) => (Some(w), Some(h)),
        Err(_) => (None, None),
    }
}

/// 递归扫描根目录下的所有受支持图片（只遍历目录与读取元数据，不解析图片内容）。
/// `exclude_hidden` 为 true 时跳过以 `.` 开头或带系统隐藏属性的子目录（根目录本身不参与判断）。
/// `cancel` 置位后在处理下一个目录项前停止遍历，并返回 `cancelled = true` 的部分结果。
/// `on_progress` 在发现新图片（每 100 张）或遇到错误时调用。
/// 尺寸探测由调用方在扫描结束后按需并行执行，避免未变化文件被重复打开，
/// 也避免串行随机读拖慢扫描阶段。
pub fn scan_root<F>(
    root: &Path,
    exclude_hidden: bool,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> ScanReport
where
    F: FnMut(&ScanProgress),
{
    let mut files: Vec<ScannedFile> = Vec::new();
    let mut errors: Vec<ScanError> = Vec::new();
    let mut cancelled = false;
    let report_progress = |found: u64, errors: u64, cancelled: bool, on_progress: &mut F| {
        on_progress(&ScanProgress {
            found,
            errors,
            cancelled,
        });
    };

    let walker = WalkDir::new(root)
        .min_depth(1)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|entry| {
            let name = entry.file_name();
            // 始终排除自身缓存目录与系统目录，避免递归扫描缓存产物。
            if name == CACHE_DIR_NAME {
                return false;
            }
            if entry.depth() == 1 {
                let lossy = name.to_string_lossy();
                if lossy == "$RECYCLE.BIN" || lossy == "System Volume Information" {
                    return false;
                }
            }
            // 隐藏过滤：跳过 . 开头的子目录与带隐藏属性的子目录（根目录本身即使隐藏也照常扫描）。
            let hidden_dir = exclude_hidden
                && entry.depth() > 0
                && entry.file_type().is_dir()
                && (name.to_string_lossy().starts_with('.') || is_hidden_dir(entry));
            !hidden_dir
        });

    for entry in walker {
        if cancel.load(Ordering::SeqCst) {
            cancelled = true;
            break;
        }
        let entry = match entry {
            Ok(e) => e,
            Err(err) => {
                let message = err
                    .io_error()
                    .map(|io| io.to_string())
                    .unwrap_or_else(|| err.to_string());
                errors.push(ScanError {
                    path: err.path().map(Path::to_path_buf),
                    message,
                });
                report_progress(
                    files.len() as u64,
                    errors.len() as u64,
                    false,
                    &mut on_progress,
                );
                continue;
            }
        };
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if image_format_of(&ext).is_none() {
            continue;
        }
        // 读取元数据可能触发网络盘/慢盘的阻塞操作，先检查取消。
        if cancel.load(Ordering::SeqCst) {
            cancelled = true;
            break;
        }
        let Some(rel) = rel_slash(root, path) else {
            errors.push(ScanError {
                path: Some(path.to_path_buf()),
                message: "path is not valid UTF-8".to_string(),
            });
            report_progress(
                files.len() as u64,
                errors.len() as u64,
                false,
                &mut on_progress,
            );
            continue;
        };
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(err) => {
                errors.push(ScanError {
                    path: Some(path.to_path_buf()),
                    message: format!("failed to read metadata: {err}"),
                });
                report_progress(
                    files.len() as u64,
                    errors.len() as u64,
                    false,
                    &mut on_progress,
                );
                continue;
            }
        };
        files.push(ScannedFile {
            name: rel.rsplit('/').next().unwrap_or(&rel).to_owned(),
            rel,
            ext,
            fingerprint: FileFingerprint::from_metadata(&meta),
            width: None,
            height: None,
        });

        if files.len().is_multiple_of(100) {
            report_progress(
                files.len() as u64,
                errors.len() as u64,
                false,
                &mut on_progress,
            );
        }
    }

    report_progress(
        files.len() as u64,
        errors.len() as u64,
        cancelled,
        &mut on_progress,
    );
    ScanReport {
        files,
        errors,
        cancelled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn rels(root: &Path, exclude_hidden: bool) -> Vec<String> {
        let cancel = AtomicBool::new(false);
        let report = scan_root(root, exclude_hidden, &cancel, |_| {});
        assert!(report.is_complete());
        let mut rels: Vec<String> = report.files.into_iter().map(|f| f.rel).collect();
        rels.sort();
        rels
    }

    // 需要文件系统允许创建非 UTF-8 文件名。
    #[cfg(target_os = "linux")]
    #[test]
    fn scan_skips_non_utf8_paths_without_aliasing_real_names() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for name in ["旅行.png", "bad-�.png"] {
            fs::write(root.join(name), b"x").unwrap();
        }
        for name in [b"bad-\x80.png", b"bad-\x81.png"] {
            fs::write(root.join(OsStr::from_bytes(name)), b"x").unwrap();
        }
        let subdir = root.join(OsStr::from_bytes(b"dir-\xff"));
        fs::create_dir(&subdir).unwrap();
        fs::write(subdir.join("ok.png"), b"x").unwrap();

        let report = scan_root(root, false, &AtomicBool::new(false), |_| {});
        assert!(!report.is_complete());
        assert_eq!(report.errors.len(), 3);
        let mut paths: Vec<_> = report.files.iter().map(|f| f.rel.as_str()).collect();
        paths.sort_unstable();
        assert_eq!(paths, ["bad-�.png", "旅行.png"]);
    }

    #[test]
    fn excludes_dot_folders_and_cache_dir_when_enabled() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("visible/sub")).unwrap();
        fs::create_dir_all(root.join(".git")).unwrap();
        fs::create_dir_all(root.join("visible/.nested")).unwrap();
        fs::create_dir_all(root.join(CACHE_DIR_NAME).join("thumbs")).unwrap();
        for p in [
            "visible/a.png",
            "visible/sub/b.jpg",
            ".git/c.png",
            "visible/.nested/d.png",
            ".imagin_cache/thumbs/e.webp",
            ".imagin_cache/f.png",
        ] {
            fs::write(root.join(p), b"").unwrap();
        }

        assert_eq!(rels(root, true), vec!["visible/a.png", "visible/sub/b.jpg"]);

        let all = rels(root, false);
        assert!(all.contains(&".git/c.png".to_string()));
        assert!(all.contains(&"visible/.nested/d.png".to_string()));
        // 缓存目录无论开关如何都始终排除
        assert!(!all.iter().any(|r| r.starts_with(".imagin_cache/")));
    }

    #[test]
    fn dot_named_root_is_still_scanned() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join(".library");
        fs::create_dir_all(root.join(".hidden")).unwrap();
        fs::write(root.join("a.png"), b"").unwrap();
        fs::write(root.join(".hidden/b.png"), b"").unwrap();

        assert_eq!(rels(&root, true), vec!["a.png"]);
        assert_eq!(rels(&root, false), vec![".hidden/b.png", "a.png"]);
    }

    #[test]
    fn cancelled_scan_stops_promptly_and_reports_partial_result() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for i in 0..150 {
            fs::write(root.join(format!("img-{i:03}.png")), b"").unwrap();
        }

        let cancel = AtomicBool::new(false);
        let report = scan_root(root, true, &cancel, |progress| {
            if progress.found >= 100 {
                cancel.store(true, Ordering::SeqCst);
            }
        });
        assert!(report.cancelled);
        assert!(!report.is_complete());
        assert_eq!(report.files.len(), 100);
        assert!(report.errors.is_empty());
    }

    #[test]
    fn cancelled_before_start_returns_empty_incomplete_report() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("a.png"), b"").unwrap();

        let cancel = AtomicBool::new(true);
        let report = scan_root(root, true, &cancel, |_| {});
        assert!(report.cancelled);
        assert!(!report.is_complete());
        assert!(report.files.is_empty());
    }

    #[test]
    fn error_description_includes_path_and_is_bounded() {
        let err = ScanError {
            path: Some(PathBuf::from("/root/secret")),
            message: "Permission denied".to_string(),
        };
        let text = err.describe();
        assert!(text.contains("/root/secret"));
        assert!(text.contains("Permission denied"));

        let long = ScanError {
            path: None,
            message: "x".repeat(MAX_ERROR_SAMPLE_CHARS + 50),
        };
        assert_eq!(long.describe().chars().count(), MAX_ERROR_SAMPLE_CHARS);
    }

    #[cfg(windows)]
    #[test]
    fn excludes_windows_hidden_attribute_folder() {
        use std::process::Command;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("normal")).unwrap();
        fs::write(root.join("normal/a.png"), b"").unwrap();
        let hidden = root.join("secret");
        fs::create_dir_all(&hidden).unwrap();
        fs::write(hidden.join("b.png"), b"").unwrap();
        let status = Command::new("attrib")
            .arg("+H")
            .arg(&hidden)
            .status()
            .unwrap();
        assert!(status.success());

        assert_eq!(rels(root, true), vec!["normal/a.png"]);
        assert_eq!(rels(root, false), vec!["normal/a.png", "secret/b.png"]);
    }
}
