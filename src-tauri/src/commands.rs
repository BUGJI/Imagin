use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tauri::{AppHandle, State};

use crate::cache::db as cache_db;
use crate::cache::db::rel_to_os_path;
use crate::db::now_ms;
use crate::models::{
    AppInfo, FolderInfo, ImageItem, RootInfo, RunningJob, TagInfo, UpdateCheckResult,
};
use crate::state::AppState;
use crate::update;

fn err_str(err: impl std::fmt::Display) -> String {
    err.to_string()
}

fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}

#[tauri::command]
pub fn get_app_info() -> AppInfo {
    #[cfg(any(target_os = "windows", target_os = "android"))]
    let protocol_base = "http://imagin.localhost".to_string();
    #[cfg(not(any(target_os = "windows", target_os = "android")))]
    let protocol_base = "imagin://localhost".to_string();

    AppInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        protocol_base,
    }
}

#[tauri::command]
pub fn list_roots(state: State<'_, AppState>) -> Result<Vec<RootInfo>, String> {
    let rows = state.db.list_root_rows().map_err(err_str)?;
    let mut roots = Vec::with_capacity(rows.len());
    for row in rows {
        let root_path = Path::new(&row.path);
        let available = root_path.is_dir();
        let (image_count, thumb_count) = cache_db::root_stats(root_path);
        roots.push(RootInfo {
            id: row.id,
            path: row.path,
            name: row.name,
            image_count,
            thumb_count,
            added_at: row.added_at,
            available,
        });
    }
    Ok(roots)
}

#[tauri::command]
pub fn add_root(state: State<'_, AppState>, path: String) -> Result<RootInfo, String> {
    let chosen = PathBuf::from(&path);
    if !chosen.is_dir() {
        return Err("所选路径不是有效文件夹".into());
    }
    let canonical = dunce::canonicalize(&chosen).map_err(|e| format!("无法访问文件夹: {e}"))?;
    if !canonical.is_dir() {
        return Err("所选路径不是文件夹".into());
    }

    let existing = state.db.list_root_rows().map_err(err_str)?;
    if existing
        .iter()
        .any(|r| same_path(Path::new(&r.path), &canonical))
    {
        return Err("该文件夹已经添加过了".into());
    }

    let path_text = canonical.to_string_lossy().into_owned();
    let name = canonical
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path_text.clone());
    let added_at = now_ms();
    let id = state
        .db
        .insert_root(&path_text, &name, added_at)
        .map_err(|e| format!("保存文件夹失败: {e}"))?;
    state.register_root(id, canonical.clone());

    let (image_count, thumb_count) = cache_db::root_stats(&canonical);
    Ok(RootInfo {
        id,
        path: path_text,
        name,
        image_count,
        thumb_count,
        added_at,
        available: true,
    })
}

/// 在系统资源管理器 / 访达中打开根目录。
#[tauri::command]
pub fn open_root(state: State<'_, AppState>, root_id: i64) -> Result<(), String> {
    let root = state
        .root_path(root_id)
        .ok_or_else(|| "文件夹不存在或已被移除".to_string())?;
    if !root.is_dir() {
        return Err("文件夹路径不存在或不可用".into());
    }
    open_directory(&root)
}

#[cfg(target_os = "windows")]
fn explorer_quoted_arg(path: &Path) -> std::ffi::OsString {
    let mut arg = std::ffi::OsString::from("\"");
    arg.push(path.as_os_str());
    arg.push("\"");
    arg
}

#[cfg(target_os = "windows")]
fn explorer_open_command(path: &Path) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    let mut command = Command::new("explorer");
    // explorer 使用自己的命令行解析规则，必须原样传入带引号的参数，
    // 不能交给 std 再转义引号。
    command.raw_arg(explorer_quoted_arg(path));
    command.creation_flags(0x0800_0000);
    command
}

#[cfg(target_os = "windows")]
fn explorer_reveal_arg(path: &Path) -> std::ffi::OsString {
    let mut arg = std::ffi::OsString::from("/select,\"");
    arg.push(path.as_os_str());
    arg.push("\"");
    arg
}

#[cfg(target_os = "windows")]
fn explorer_reveal_command(path: &Path) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    let mut command = Command::new("explorer");
    command.raw_arg(explorer_reveal_arg(path));
    command.creation_flags(0x0800_0000);
    command
}

#[tauri::command]
pub async fn check_for_update() -> Result<UpdateCheckResult, String> {
    update::check_for_update(env!("CARGO_PKG_VERSION")).await
}

/// 在系统默认浏览器中打开 Imagin 仓库的 Release 页面
#[tauri::command]
pub fn open_release_url(url: String) -> Result<(), String> {
    if !update::is_release_url(&url) {
        return Err("不支持打开该链接".into());
    }
    open_external_url(&url)
}

#[cfg(target_os = "windows")]
fn open_external_url(url: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    // 不使用 cmd /C start，避免 shell 解析 URL 中的特殊字符
    Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", url])
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|e| format!("无法打开浏览器: {e}"))?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn open_external_url(url: &str) -> Result<(), String> {
    use std::process::Command;
    Command::new("open")
        .arg(url)
        .spawn()
        .map_err(|e| format!("无法打开浏览器: {e}"))?;
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_external_url(url: &str) -> Result<(), String> {
    use std::process::Command;
    Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map_err(|e| format!("无法打开浏览器: {e}"))?;
    Ok(())
}

fn open_directory(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        explorer_open_command(path)
            .spawn()
            .map_err(|e| format!("无法打开资源管理器: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        Command::new("open")
            .arg(path)
            .spawn()
            .map_err(|e| format!("无法打开访达: {e}"))?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::process::Command;
        Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|e| format!("无法打开文件管理器: {e}"))?;
        Ok(())
    }
}

#[tauri::command]
pub fn remove_root(
    state: State<'_, AppState>,
    root_id: i64,
    delete_cache: bool,
) -> Result<(), String> {
    state.remove_root(root_id, delete_cache)
}

/// 一次返回目录（含子目录）全部图片，不分页。
#[tauri::command]
pub fn get_images(
    state: State<'_, AppState>,
    root_id: i64,
    folder: String,
) -> Result<Vec<ImageItem>, String> {
    let root = state
        .root_path(root_id)
        .ok_or_else(|| "文件夹不存在或已被移除".to_string())?;
    cache_db::list_images(&root, root_id, &folder).map_err(err_str)
}

/// 跨根目录按文件名搜索（回车触发，支持 `*` / `?` 通配符）。
#[tauri::command]
pub fn search_images(state: State<'_, AppState>, query: String) -> Result<Vec<ImageItem>, String> {
    let rows = state.db.list_root_rows().map_err(err_str)?;
    let mut roots: Vec<(i64, PathBuf)> = Vec::with_capacity(rows.len());
    for row in rows {
        if let Some(path) = state.root_path(row.id) {
            roots.push((row.id, path));
        }
    }
    cache_db::search_images(&roots, &query).map_err(err_str)
}

#[tauri::command]
pub fn list_folders(state: State<'_, AppState>, root_id: i64) -> Result<Vec<FolderInfo>, String> {
    let root = state
        .root_path(root_id)
        .ok_or_else(|| "文件夹不存在或已被移除".to_string())?;
    cache_db::list_folders(&root).map_err(err_str)
}

/// 校验相对路径（'/' 分隔，拒绝空段、`.`/`..`、反斜杠、空字节与 Windows 冒号）。
fn validate_rel(rel: &str) -> Result<(), String> {
    if rel.is_empty() {
        return Err("无效的图片路径".into());
    }
    let mut segments = 0usize;
    for seg in rel.split('/') {
        if seg.is_empty()
            || seg == "."
            || seg == ".."
            || seg.contains('\\')
            || seg.contains('\0')
            || (cfg!(windows) && seg.contains(':'))
        {
            return Err("无效的图片路径".into());
        }
        segments += 1;
        if segments > 64 {
            return Err("无效的图片路径".into());
        }
    }
    Ok(())
}

fn normalize_tag_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("标签名称不能为空".into());
    }
    if name.chars().count() > 48 {
        return Err("标签名称不能超过 48 个字符".into());
    }
    if name.contains('\n') || name.contains('\r') {
        return Err("标签名称不能包含换行".into());
    }
    Ok(name.to_string())
}

/// 校验相对路径并解析为根目录内的真实文件路径（拒绝路径穿越与符号链接逃逸）。
fn resolve_image_path(state: &AppState, root_id: i64, rel: &str) -> Result<PathBuf, String> {
    let root = state
        .root_path(root_id)
        .ok_or_else(|| "文件夹不存在或已被移除".to_string())?;
    validate_rel(rel)?;
    let target = root.join(rel_to_os_path(rel));
    let canonical = dunce::canonicalize(&target).map_err(|e| format!("无法访问图片文件: {e}"))?;
    if !canonical.starts_with(&root) {
        return Err("无效的图片路径".into());
    }
    Ok(canonical)
}

fn reveal_path(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        explorer_reveal_command(path)
            .spawn()
            .map_err(|e| format!("无法打开资源管理器: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()
            .map_err(|e| format!("无法打开访达: {e}"))?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::process::Command;
        let dir = path.parent().unwrap_or(path);
        Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map_err(|e| format!("无法打开文件管理器: {e}"))?;
        Ok(())
    }
}

fn copy_file_to_clipboard(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        let status = Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                "Set-Clipboard -Path $env:IMAGIN_CLIP_PATH",
            ])
            .env("IMAGIN_CLIP_PATH", path)
            .creation_flags(0x0800_0000)
            .status()
            .map_err(|e| format!("调用 PowerShell 失败: {e}"))?;
        if status.success() {
            Ok(())
        } else {
            Err("复制文件到剪贴板失败".into())
        }
    }
    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        let path_text = path.to_string_lossy().into_owned();
        let status = Command::new("osascript")
            .args([
                "-e",
                "on run argv",
                "-e",
                "set the clipboard to POSIX file (item 1 of argv)",
                "-e",
                "end run",
                &path_text,
            ])
            .status()
            .map_err(|e| format!("调用 osascript 失败: {e}"))?;
        if status.success() {
            Ok(())
        } else {
            Err("复制文件到剪贴板失败".into())
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = path;
        Err("当前平台暂不支持复制文件到剪贴板".into())
    }
}

#[tauri::command]
pub fn reveal_image(state: State<'_, AppState>, root_id: i64, rel: String) -> Result<(), String> {
    let path = resolve_image_path(&state, root_id, &rel)?;
    reveal_path(&path)
}

/// 把图片像素内容（RGBA）写入系统剪贴板，可直接粘贴到聊天、文档等应用。
#[tauri::command(async)]
pub fn copy_image_content(
    state: State<'_, AppState>,
    root_id: i64,
    rel: String,
) -> Result<(), String> {
    let path = resolve_image_path(&state, root_id, &rel)?;
    let (width, height, bytes) =
        crate::cache::thumb::decode_full_image_rgba(&path, &state.copy_budget)?;
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("无法访问系统剪贴板: {e}"))?;
    clipboard
        .set_image(arboard::ImageData {
            width: width as usize,
            height: height as usize,
            bytes: std::borrow::Cow::Owned(bytes),
        })
        .map_err(|e| format!("复制图片内容到剪贴板失败: {e}"))
}

#[tauri::command]
pub fn copy_image_file(
    state: State<'_, AppState>,
    root_id: i64,
    rel: String,
) -> Result<(), String> {
    let path = resolve_image_path(&state, root_id, &rel)?;
    copy_file_to_clipboard(&path)
}

// ---------------------------- 收藏 ----------------------------

#[tauri::command]
pub fn list_favorite_rels(state: State<'_, AppState>, root_id: i64) -> Result<Vec<String>, String> {
    state.db.list_favorite_rels(root_id).map_err(err_str)
}

#[tauri::command]
pub fn list_favorites(state: State<'_, AppState>, root_id: i64) -> Result<Vec<ImageItem>, String> {
    let root = state
        .root_path(root_id)
        .ok_or_else(|| "文件夹不存在或已被移除".to_string())?;
    let rels = state.db.list_favorite_rels(root_id).map_err(err_str)?;
    cache_db::list_images_by_rels(&root, root_id, &rels).map_err(err_str)
}

#[tauri::command]
pub fn set_favorite(
    state: State<'_, AppState>,
    root_id: i64,
    rel: String,
    favorite: bool,
) -> Result<(), String> {
    validate_rel(&rel)?;
    state
        .db
        .set_favorite(root_id, &rel, favorite)
        .map_err(err_str)
}

#[tauri::command]
pub fn clear_favorites(state: State<'_, AppState>, root_id: i64) -> Result<u64, String> {
    state.db.clear_favorites(root_id).map_err(err_str)
}

// ---------------------------- 标签 ----------------------------

#[tauri::command]
pub fn list_tags(state: State<'_, AppState>, root_id: i64) -> Result<Vec<TagInfo>, String> {
    state.db.list_tags(root_id).map_err(err_str)
}

#[tauri::command]
pub fn create_tag(
    state: State<'_, AppState>,
    root_id: i64,
    name: String,
) -> Result<TagInfo, String> {
    let name = normalize_tag_name(&name)?;
    state.db.create_tag(root_id, &name).map_err(err_str)
}

#[tauri::command]
pub fn rename_tag(
    state: State<'_, AppState>,
    tag_id: i64,
    name: String,
) -> Result<TagInfo, String> {
    let name = normalize_tag_name(&name)?;
    state.db.rename_tag(tag_id, &name).map_err(err_str)
}

#[tauri::command]
pub fn delete_tag(state: State<'_, AppState>, tag_id: i64) -> Result<(), String> {
    state.db.delete_tag(tag_id).map_err(err_str)
}

#[tauri::command]
pub fn get_image_tag_names(
    state: State<'_, AppState>,
    root_id: i64,
    rel: String,
) -> Result<Vec<String>, String> {
    validate_rel(&rel)?;
    state.db.get_image_tag_names(root_id, &rel).map_err(err_str)
}

#[tauri::command]
pub fn set_image_tag_names(
    state: State<'_, AppState>,
    root_id: i64,
    rel: String,
    names: Vec<String>,
) -> Result<Vec<TagInfo>, String> {
    validate_rel(&rel)?;
    // 确认目标图片确实属于该根目录且仍然可访问，再修改标签关联。
    resolve_image_path(&state, root_id, &rel)?;
    let mut cleaned: Vec<String> = Vec::with_capacity(names.len());
    for raw in names {
        let name = normalize_tag_name(&raw)?;
        if !cleaned.contains(&name) {
            cleaned.push(name);
        }
    }
    state
        .db
        .set_image_tag_names(root_id, &rel, &cleaned)
        .map_err(err_str)?;
    state.db.list_tags(root_id).map_err(err_str)
}

#[tauri::command]
pub fn list_tag_images(
    state: State<'_, AppState>,
    root_id: i64,
    tag_id: i64,
) -> Result<Vec<ImageItem>, String> {
    let root = state
        .root_path(root_id)
        .ok_or_else(|| "文件夹不存在或已被移除".to_string())?;
    if !state
        .db
        .tag_belongs_to_root(tag_id, root_id)
        .map_err(err_str)?
    {
        return Err("标签不存在或已被删除".into());
    }
    let rels = state.db.list_tag_rels(tag_id).map_err(err_str)?;
    cache_db::list_images_by_rels(&root, root_id, &rels).map_err(err_str)
}

// ---------------------------- 设置 ----------------------------

fn validate_setting_key(key: &str) -> Result<(), String> {
    if key.is_empty() || key.len() > 128 || key.chars().any(|c| c.is_control()) {
        return Err("无效的设置项名称".into());
    }
    Ok(())
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<HashMap<String, String>, String> {
    state.db.list_settings().map_err(err_str)
}

#[tauri::command]
pub fn set_setting(state: State<'_, AppState>, key: String, value: String) -> Result<(), String> {
    validate_setting_key(&key)?;
    let clears_window_state =
        key == crate::window_state::REMEMBER_WINDOW_STATE_KEY && value == "false";
    state.db.set_setting(&key, &value).map_err(err_str)?;
    if clears_window_state {
        crate::window_state::clear_saved_state(&state.db);
    }
    Ok(())
}

#[tauri::command]
pub fn set_settings(
    state: State<'_, AppState>,
    settings: HashMap<String, String>,
) -> Result<(), String> {
    for key in settings.keys() {
        validate_setting_key(key)?;
    }
    let clears_window_state = settings
        .get(crate::window_state::REMEMBER_WINDOW_STATE_KEY)
        .is_some_and(|value| value == "false");
    state.db.set_settings(&settings).map_err(err_str)?;
    if clears_window_state {
        crate::window_state::clear_saved_state(&state.db);
    }
    Ok(())
}

#[tauri::command]
pub fn start_cache_job(
    app: AppHandle,
    state: State<'_, AppState>,
    root_id: i64,
    mode: String,
) -> Result<(), String> {
    let mode = crate::cache::job::CacheJobMode::parse(&mode)?;
    let settings = state.cache_settings().map_err(err_str)?;
    state
        .jobs
        .start(&app, root_id, || state.root_path(root_id), settings, mode)
}

#[tauri::command]
pub fn cancel_cache_job(state: State<'_, AppState>) -> bool {
    state.jobs.cancel()
}

#[tauri::command]
pub fn get_job_status(state: State<'_, AppState>) -> Option<RunningJob> {
    state.jobs.status()
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn reveal_arg_keeps_select_switch_and_raw_quotes() {
        let path = Path::new(r"C:\Users\测试 用户\Pictures\图 1.png");
        assert_eq!(
            explorer_reveal_arg(path),
            OsString::from(r#"/select,"C:\Users\测试 用户\Pictures\图 1.png""#)
        );
    }

    #[test]
    fn reveal_command_passes_select_arg_without_escaping() {
        let path = Path::new(r"C:\Users\测试 用户\Pictures\图 1.png");
        let command = explorer_reveal_command(path);
        // Debug 在 Windows 上展示实际传给 CreateProcess 的命令行：
        // 引号必须原样保留，不能被 std 转义成 \"。
        assert_eq!(
            format!("{command:?}"),
            r#""explorer" /select,"C:\Users\测试 用户\Pictures\图 1.png""#
        );
    }

    #[test]
    fn open_command_quotes_directory_without_escaping() {
        let path = Path::new(r"C:\Users\测试 用户\Pictures");
        let command = explorer_open_command(path);
        assert_eq!(
            format!("{command:?}"),
            r#""explorer" "C:\Users\测试 用户\Pictures""#
        );
    }
}
