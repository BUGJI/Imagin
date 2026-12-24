use std::path::{Component, Path};
use std::time::UNIX_EPOCH;

use image::ImageReader;
use walkdir::{DirEntry, WalkDir};

use crate::cache::db::CACHE_DIR_NAME;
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

#[derive(Debug, Clone)]
pub struct ScannedFile {
    pub rel: String,
    pub name: String,
    pub ext: String,
    pub size: u64,
    pub mtime: i64,
    pub width: Option<u32>,
    pub height: Option<u32>,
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

fn rel_string(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(s) => parts.push(s.to_string_lossy().into_owned()),
            _ => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

/// 递归扫描根目录下的所有受支持图片（只遍历目录与读取元数据，不解析图片内容）。
/// `exclude_hidden` 为 true 时跳过以 `.` 开头或带系统隐藏属性的子目录（根目录本身不参与判断）。
/// `on_progress` 会在发现新图片时按每 100 张调用（参数为已发现的图片数）。
/// 尺寸探测由调用方在扫描结束后按需并行执行，避免未变化文件被重复打开，
/// 也避免串行随机读拖慢扫描阶段。
pub fn scan_root<F>(
    root: &Path,
    exclude_hidden: bool,
    mut on_progress: F,
) -> (Vec<ScannedFile>, u64)
where
    F: FnMut(u64),
{
    let mut files: Vec<ScannedFile> = Vec::new();
    let mut walk_errors: u64 = 0;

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
            if exclude_hidden && entry.depth() > 0 && entry.file_type().is_dir() {
                if name.to_string_lossy().starts_with('.') || is_hidden_dir(entry) {
                    return false;
                }
            }
            true
        });

    for entry in walker {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => {
                walk_errors += 1;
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
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => {
                walk_errors += 1;
                continue;
            }
        };
        let Some(rel) = rel_string(root, path) else {
            continue;
        };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let name = entry.file_name().to_string_lossy().into_owned();
        let size = meta.len();

        files.push(ScannedFile {
            rel,
            name,
            ext,
            size,
            mtime,
            width: None,
            height: None,
        });

        if files.len().is_multiple_of(100) {
            on_progress(files.len() as u64);
        }
    }

    on_progress(files.len() as u64);
    (files, walk_errors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn rels(root: &Path, exclude_hidden: bool) -> Vec<String> {
        let (files, _) = scan_root(root, exclude_hidden, |_| {});
        let mut rels: Vec<String> = files.into_iter().map(|f| f.rel).collect();
        rels.sort();
        rels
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
