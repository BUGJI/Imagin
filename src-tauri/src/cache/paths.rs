use std::path::{Component, Path};

/// 相对目录路径转为 '/' 分隔字符串（与索引中的 rel 保持一致）。
/// 不能无损表示的路径必须跳过，避免与文件名中真正的替换字符（�）共用索引键。
pub(super) fn rel_slash(base: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(base).ok()?;
    let mut parts = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(s) => parts.push(s.to_str()?),
            _ => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}
