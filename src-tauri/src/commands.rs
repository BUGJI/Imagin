use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tauri::{AppHandle, State};

use crate::cache::db as cache_db;
use crate::cache::db::rel_to_os_path;
use crate::db::now_ms;
use crate::error::AppError;
use crate::models::{
    AppInfo, FolderInfo, ImageItem, RootInfo, RunningJob, TagInfo, UpdateCheckResult,
};
use crate::state::{same_path, AppState};
use crate::update;

/// 把数据库层错误映射为前端错误码；未识别的数据库错误保留原始细节。
fn db_error(err: impl std::fmt::Display) -> AppError {
    let message = err.to_string();
    match message.as_str() {
        "tagNotFound" => AppError::new("tagNotFound"),
        "tagAlreadyExists" => AppError::new("tagAlreadyExists"),
        "tagNameEmpty" => AppError::new("tagNameEmpty"),
        "tagMergeTargetMissing" => AppError::new("tagMergeTargetMissing"),
        "tagMergeNoSource" => AppError::new("tagMergeNoSource"),
        "folderNotFound" => AppError::new("folderNotFound"),
        _ => AppError::with_detail("operationFailed", message),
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
pub fn list_roots(state: State<'_, AppState>) -> Result<Vec<RootInfo>, AppError> {
    let rows = state.db.list_root_rows().map_err(db_error)?;
    let mut roots = Vec::with_capacity(rows.len());
    for row in rows {
        let root_path = Path::new(&row.path);
        let available = state.refresh_root(row.id, root_path);
        let (image_count, thumb_count) = if available {
            cache_db::root_stats(root_path)
        } else {
            (0, 0)
        };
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
pub fn add_root(state: State<'_, AppState>, path: String) -> Result<RootInfo, AppError> {
    add_root_path(&state, Path::new(&path))
}

fn add_root_path(state: &AppState, chosen: &Path) -> Result<RootInfo, AppError> {
    if !chosen.is_dir() {
        return Err(AppError::new("notValidFolder"));
    }
    let canonical =
        dunce::canonicalize(chosen).map_err(|e| AppError::with_detail("cannotAccessFolder", e))?;
    if !canonical.is_dir() {
        return Err(AppError::new("notFolder"));
    }

    // 链接目标可能不是 UTF-8。不能把有损路径写入数据库，否则刷新时可能切换到另一目录。
    let path_text = canonical
        .to_str()
        .ok_or_else(|| AppError::new("notValidFolder"))?;
    let existing = state.db.list_root_rows().map_err(db_error)?;
    if existing
        .iter()
        .any(|r| same_path(Path::new(&r.path), &canonical))
    {
        return Err(AppError::new("folderAlreadyAdded"));
    }

    let name = canonical
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(path_text);
    let added_at = now_ms();
    let id = state
        .db
        .insert_root(path_text, name, added_at)
        .map_err(|e| AppError::with_detail("saveFolderFailed", e))?;
    state.register_root(id, canonical.clone());

    let (image_count, thumb_count) = cache_db::root_stats(&canonical);
    Ok(RootInfo {
        id,
        path: path_text.to_owned(),
        name: name.to_owned(),
        image_count,
        thumb_count,
        added_at,
        available: true,
    })
}

/// 在系统资源管理器 / 访达中打开根目录。
#[tauri::command]
pub fn open_root(state: State<'_, AppState>, root_id: i64) -> Result<(), AppError> {
    let root = state
        .root_path(root_id)
        .ok_or_else(|| AppError::new("folderNotFound"))?;
    if !root.is_dir() {
        return Err(AppError::new("folderPathUnavailable"));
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
pub async fn check_for_update() -> Result<UpdateCheckResult, AppError> {
    update::check_for_update(env!("CARGO_PKG_VERSION")).await
}

/// 在系统默认浏览器中打开 Imagin 仓库的 Release 页面
#[tauri::command]
pub fn open_release_url(url: String) -> Result<(), AppError> {
    if !update::is_release_url(&url) {
        return Err(AppError::new("unsupportedLink"));
    }
    open_external_url(&url)
}

/// 用系统默认浏览器打开模型文档等 https 外部链接。
#[tauri::command]
pub fn open_web_url(url: String) -> Result<(), AppError> {
    if !update::is_web_url(&url) {
        return Err(AppError::new("unsupportedLink"));
    }
    open_external_url(&url)
}

#[cfg(target_os = "windows")]
fn open_external_url(url: &str) -> Result<(), AppError> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    // 不使用 cmd /C start，避免 shell 解析 URL 中的特殊字符
    Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", url])
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|e| AppError::with_detail("openBrowserFailed", e))?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn open_external_url(url: &str) -> Result<(), AppError> {
    use std::process::Command;
    Command::new("open")
        .arg(url)
        .spawn()
        .map_err(|e| AppError::with_detail("openBrowserFailed", e))?;
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_external_url(url: &str) -> Result<(), AppError> {
    use std::process::Command;
    Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map_err(|e| AppError::with_detail("openBrowserFailed", e))?;
    Ok(())
}

fn open_directory(path: &Path) -> Result<(), AppError> {
    #[cfg(target_os = "windows")]
    {
        explorer_open_command(path)
            .spawn()
            .map_err(|e| AppError::with_detail("openExplorerFailed", e))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        Command::new("open")
            .arg(path)
            .spawn()
            .map_err(|e| AppError::with_detail("openFinderFailed", e))?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::process::Command;
        Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|e| AppError::with_detail("openFileManagerFailed", e))?;
        Ok(())
    }
}

#[tauri::command]
pub fn remove_root(
    state: State<'_, AppState>,
    root_id: i64,
    delete_cache: bool,
) -> Result<(), AppError> {
    state.remove_root(root_id, delete_cache)
}

/// 一次返回目录（含子目录）全部图片，不分页。
#[tauri::command]
pub fn get_images(
    state: State<'_, AppState>,
    root_id: i64,
    folder: String,
) -> Result<Vec<ImageItem>, AppError> {
    let root = state
        .root_path(root_id)
        .ok_or_else(|| AppError::new("folderNotFound"))?;
    cache_db::list_images(&root, root_id, &folder).map_err(db_error)
}

/// 跨目录搜索，启用 OCR 后合并文本命中。通配符始终只匹配文件名。
#[tauri::command]
pub async fn search_images(
    state: State<'_, AppState>,
    query: String,
) -> Result<Vec<crate::ocr::Hit>, AppError> {
    let rows = state.db.list_root_rows().map_err(db_error)?;
    let mut roots: Vec<(i64, PathBuf)> = Vec::with_capacity(rows.len());
    for row in rows {
        if let Some(path) = state.root_path(row.id) {
            roots.push((row.id, path));
        }
    }
    let enabled = crate::ocr::enabled(&state);
    tauri::async_runtime::spawn_blocking(move || crate::ocr::search(&roots, &query, enabled))
        .await
        .map_err(db_error)?
        .map_err(db_error)
}

#[tauri::command]
pub fn list_folders(state: State<'_, AppState>, root_id: i64) -> Result<Vec<FolderInfo>, AppError> {
    let root = state
        .root_path(root_id)
        .ok_or_else(|| AppError::new("folderNotFound"))?;
    cache_db::list_folders(&root).map_err(db_error)
}

/// 校验相对路径（'/' 分隔，拒绝空段、`.`/`..`、反斜杠、空字节与 Windows 冒号）。
fn validate_rel(rel: &str) -> Result<(), AppError> {
    if rel.is_empty() {
        return Err(AppError::new("invalidImagePath"));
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
            return Err(AppError::new("invalidImagePath"));
        }
        segments += 1;
        if segments > 64 {
            return Err(AppError::new("invalidImagePath"));
        }
    }
    Ok(())
}

fn normalize_tag_name(raw: &str) -> Result<String, AppError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(AppError::new("tagNameEmpty"));
    }
    if name.chars().count() > 48 {
        return Err(AppError::new("tagNameTooLong"));
    }
    if name.contains('\n') || name.contains('\r') {
        return Err(AppError::new("tagNameNewline"));
    }
    Ok(name.to_string())
}

/// 校验相对路径并解析为根目录内的真实文件路径（拒绝路径穿越与符号链接逃逸）。
fn resolve_image_path(state: &AppState, root_id: i64, rel: &str) -> Result<PathBuf, AppError> {
    let root = state
        .root_path(root_id)
        .ok_or_else(|| AppError::new("folderNotFound"))?;
    validate_rel(rel)?;
    let target = root.join(rel_to_os_path(rel));
    let canonical =
        dunce::canonicalize(&target).map_err(|e| AppError::with_detail("cannotAccessImage", e))?;
    if !canonical.starts_with(&root) {
        return Err(AppError::new("invalidImagePath"));
    }
    Ok(canonical)
}

fn reveal_path(path: &Path) -> Result<(), AppError> {
    #[cfg(target_os = "windows")]
    {
        explorer_reveal_command(path)
            .spawn()
            .map_err(|e| AppError::with_detail("openExplorerFailed", e))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()
            .map_err(|e| AppError::with_detail("openFinderFailed", e))?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::process::Command;
        let dir = path.parent().unwrap_or(path);
        Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map_err(|e| AppError::with_detail("openFileManagerFailed", e))?;
        Ok(())
    }
}

fn copy_file_to_clipboard(path: &Path) -> Result<(), AppError> {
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
            .map_err(|e| AppError::with_detail("powershellFailed", e))?;
        if status.success() {
            Ok(())
        } else {
            Err(AppError::new("copyFileFailed"))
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
            .map_err(|e| AppError::with_detail("osascriptFailed", e))?;
        if status.success() {
            Ok(())
        } else {
            Err(AppError::new("copyFileFailed"))
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = path;
        Err(AppError::new("copyFileUnsupported"))
    }
}

#[tauri::command]
pub fn reveal_image(state: State<'_, AppState>, root_id: i64, rel: String) -> Result<(), AppError> {
    let path = resolve_image_path(&state, root_id, &rel)?;
    reveal_path(&path)
}

/// 把图片像素内容（RGBA）写入系统剪贴板，可直接粘贴到聊天、文档等应用。
#[tauri::command(async)]
pub fn copy_image_content(
    state: State<'_, AppState>,
    root_id: i64,
    rel: String,
) -> Result<(), AppError> {
    let path = resolve_image_path(&state, root_id, &rel)?;
    let (width, height, bytes) =
        crate::cache::thumb::decode_full_image_rgba(&path, &state.copy_budget)?;
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| AppError::with_detail("clipboardAccessFailed", e))?;
    clipboard
        .set_image(arboard::ImageData {
            width: width as usize,
            height: height as usize,
            bytes: std::borrow::Cow::Owned(bytes),
        })
        .map_err(|e| AppError::with_detail("copyImageFailed", e))
}

#[tauri::command]
pub fn copy_image_file(
    state: State<'_, AppState>,
    root_id: i64,
    rel: String,
) -> Result<(), AppError> {
    let path = resolve_image_path(&state, root_id, &rel)?;
    copy_file_to_clipboard(&path)
}

// ---------------------------- 收藏 ----------------------------

#[tauri::command]
pub fn list_favorite_rels(
    state: State<'_, AppState>,
    root_id: i64,
) -> Result<Vec<String>, AppError> {
    state.db.list_favorite_rels(root_id).map_err(db_error)
}

#[tauri::command]
pub fn list_favorites(
    state: State<'_, AppState>,
    root_id: i64,
) -> Result<Vec<ImageItem>, AppError> {
    let root = state
        .root_path(root_id)
        .ok_or_else(|| AppError::new("folderNotFound"))?;
    let rels = state.db.list_favorite_rels(root_id).map_err(db_error)?;
    cache_db::list_images_by_rels(&root, root_id, &rels).map_err(db_error)
}

#[tauri::command]
pub fn set_favorite(
    state: State<'_, AppState>,
    root_id: i64,
    rel: String,
    favorite: bool,
) -> Result<(), AppError> {
    validate_rel(&rel)?;
    state
        .db
        .set_favorite(root_id, &rel, favorite)
        .map_err(db_error)
}

#[tauri::command]
pub fn clear_favorites(state: State<'_, AppState>, root_id: i64) -> Result<u64, AppError> {
    state.db.clear_favorites(root_id).map_err(db_error)
}

// ---------------------------- 标签 ----------------------------

#[tauri::command]
pub fn list_tags(state: State<'_, AppState>, root_id: i64) -> Result<Vec<TagInfo>, AppError> {
    state.db.list_tags(root_id).map_err(db_error)
}

#[tauri::command]
pub fn create_tag(
    state: State<'_, AppState>,
    root_id: i64,
    name: String,
) -> Result<TagInfo, AppError> {
    let name = normalize_tag_name(&name)?;
    state.db.create_tag(root_id, &name).map_err(db_error)
}

#[tauri::command]
pub fn rename_tag(
    state: State<'_, AppState>,
    tag_id: i64,
    name: String,
) -> Result<TagInfo, AppError> {
    let name = normalize_tag_name(&name)?;
    state.db.rename_tag(tag_id, &name).map_err(db_error)
}

fn normalize_merge_target_name(
    target_id: Option<i64>,
    target_name: Option<String>,
) -> Result<Option<String>, AppError> {
    match (target_id, target_name) {
        (None, Some(raw)) => Ok(Some(normalize_tag_name(&raw)?)),
        _ => Ok(None),
    }
}

#[tauri::command]
pub fn merge_tags(
    state: State<'_, AppState>,
    root_id: i64,
    source_ids: Vec<i64>,
    target_id: Option<i64>,
    target_name: Option<String>,
) -> Result<TagInfo, AppError> {
    let target_name = normalize_merge_target_name(target_id, target_name)?;
    state
        .db
        .merge_tags(root_id, &source_ids, target_id, target_name.as_deref())
        .map_err(db_error)
}

#[tauri::command]
pub fn delete_tag(state: State<'_, AppState>, tag_id: i64) -> Result<(), AppError> {
    state.db.delete_tag(tag_id).map_err(db_error)
}

#[tauri::command]
pub fn get_image_tag_names(
    state: State<'_, AppState>,
    root_id: i64,
    rel: String,
) -> Result<Vec<String>, AppError> {
    validate_rel(&rel)?;
    state
        .db
        .get_image_tag_names(root_id, &rel)
        .map_err(db_error)
}

#[tauri::command]
pub fn set_image_tag_names(
    state: State<'_, AppState>,
    root_id: i64,
    rel: String,
    names: Vec<String>,
) -> Result<Vec<TagInfo>, AppError> {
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
        .map_err(db_error)?;
    state.db.list_tags(root_id).map_err(db_error)
}

#[tauri::command]
pub fn list_tag_images(
    state: State<'_, AppState>,
    root_id: i64,
    tag_id: i64,
) -> Result<Vec<ImageItem>, AppError> {
    let root = state
        .root_path(root_id)
        .ok_or_else(|| AppError::new("folderNotFound"))?;
    if !state
        .db
        .tag_belongs_to_root(tag_id, root_id)
        .map_err(db_error)?
    {
        return Err(AppError::new("tagNotFoundOrDeleted"));
    }
    let rels = state.db.list_tag_rels(tag_id).map_err(db_error)?;
    cache_db::list_images_by_rels(&root, root_id, &rels).map_err(db_error)
}

// ---------------------------- 设置 ----------------------------

fn validate_setting_key(key: &str) -> Result<(), AppError> {
    if key.is_empty() || key.len() > 128 || key.chars().any(|c| c.is_control()) {
        return Err(AppError::new("invalidSettingKey"));
    }
    Ok(())
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<HashMap<String, String>, AppError> {
    state.db.list_settings().map_err(db_error)
}

#[tauri::command]
pub fn set_setting(state: State<'_, AppState>, key: String, value: String) -> Result<(), AppError> {
    validate_setting_key(&key)?;
    let clears_window_state =
        key == crate::window_state::REMEMBER_WINDOW_STATE_KEY && value == "false";
    state.db.set_setting(&key, &value).map_err(db_error)?;
    crate::embedding::on_setting_changed(&state, &key, &value);
    if clears_window_state {
        crate::window_state::clear_saved_state(&state.db);
    }
    Ok(())
}

#[tauri::command]
pub fn set_settings(
    state: State<'_, AppState>,
    settings: HashMap<String, String>,
) -> Result<(), AppError> {
    for key in settings.keys() {
        validate_setting_key(key)?;
    }
    let clears_window_state = settings
        .get(crate::window_state::REMEMBER_WINDOW_STATE_KEY)
        .is_some_and(|value| value == "false");
    state.db.set_settings(&settings).map_err(db_error)?;
    for (key, value) in &settings {
        crate::embedding::on_setting_changed(&state, key, value);
    }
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
    target: Option<crate::embedding::EmbeddingJobTarget>,
) -> Result<(), AppError> {
    let mode = crate::cache::job::CacheJobMode::parse(&mode)?;
    let settings = state.cache_settings().map_err(db_error)?;
    use crate::cache::job::CacheJobMode;
    let is_embed = matches!(
        mode,
        CacheJobMode::Embed
            | CacheJobMode::EmbedRetry
            | CacheJobMode::EmbedRebuild
            | CacheJobMode::EmbedClear
    );
    if is_embed && target.is_none() {
        return Err(AppError::new("embeddingTargetChanged"));
    }
    if !is_embed && target.is_some() {
        return Err(AppError::new("embeddingTargetChanged"));
    }
    let start = || {
        state.jobs.start(
            &app,
            root_id,
            || state.root_path(root_id),
            settings,
            mode,
            target,
        )
    };
    if matches!(mode, CacheJobMode::Ocr | CacheJobMode::OcrRebuild) {
        use tauri::Manager;
        if !crate::ocr::enabled(&state) {
            return Err(AppError::new("ocrDisabled"));
        }
        return app.state::<crate::ocr::Models>().with_installed(start);
    }
    start()
}

#[tauri::command]
pub fn cancel_cache_job(state: State<'_, AppState>) -> bool {
    state.jobs.cancel()
}

#[tauri::command]
pub fn pause_cache_job(state: State<'_, AppState>) -> bool {
    state.jobs.pause()
}

#[tauri::command]
pub fn resume_cache_job(state: State<'_, AppState>) -> bool {
    state.jobs.resume()
}

#[tauri::command]
pub fn get_job_status(state: State<'_, AppState>) -> Option<RunningJob> {
    state.jobs.status()
}

// 需要文件系统允许创建非 UTF-8 目录名。
#[cfg(all(test, target_os = "linux"))]
#[test]
fn add_root_rejects_alias_to_unrepresentable_directory() {
    use std::ffi::OsStr;
    use std::os::unix::{ffi::OsStrExt, fs::symlink};

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let target = root.join(OsStr::from_bytes(b"bad-\x80"));
    let other = root.join("bad-�");
    std::fs::create_dir(&target).unwrap();
    std::fs::create_dir(&other).unwrap();
    let alias = root.join("album");
    symlink(target, &alias).unwrap();
    let db = crate::db::AppDb::open(&root.join("app.db")).unwrap();
    let state = AppState::new(db).unwrap();

    let err = add_root_path(&state, &alias).unwrap_err();
    assert_eq!(err.code, "notValidFolder");
    assert!(state.db.list_root_rows().unwrap().is_empty());
    assert_eq!(add_root_path(&state, &other).unwrap().name, "bad-�");
}

#[cfg(test)]
mod tag_tests {
    use super::*;

    #[test]
    fn normalize_tag_name_trims_and_validates() {
        assert_eq!(normalize_tag_name("  风景  ").unwrap(), "风景");
        assert_eq!(
            normalize_tag_name(&"字".repeat(48))
                .unwrap()
                .chars()
                .count(),
            48
        );
        assert_eq!(normalize_tag_name("   ").unwrap_err().code, "tagNameEmpty");
        assert_eq!(
            normalize_tag_name(&"字".repeat(49)).unwrap_err().code,
            "tagNameTooLong"
        );
        assert_eq!(
            normalize_tag_name("a\nb").unwrap_err().code,
            "tagNameNewline"
        );
        assert_eq!(
            normalize_tag_name("a\rb").unwrap_err().code,
            "tagNameNewline"
        );
    }

    #[test]
    fn merge_target_name_is_only_normalized_when_creating_by_name() {
        assert_eq!(
            normalize_merge_target_name(None, Some("  新标签  ".to_string())).unwrap(),
            Some("新标签".to_string())
        );
        assert_eq!(
            normalize_merge_target_name(Some(7), Some("ignored".to_string())).unwrap(),
            None
        );
        assert_eq!(normalize_merge_target_name(None, None).unwrap(), None);
        assert_eq!(normalize_merge_target_name(Some(7), None).unwrap(), None);
        assert_eq!(
            normalize_merge_target_name(None, Some("   ".to_string()))
                .unwrap_err()
                .code,
            "tagNameEmpty"
        );
        assert_eq!(
            normalize_merge_target_name(None, Some("x".repeat(49)))
                .unwrap_err()
                .code,
            "tagNameTooLong"
        );
        assert_eq!(
            normalize_merge_target_name(None, Some("a\nb".to_string()))
                .unwrap_err()
                .code,
            "tagNameNewline"
        );
    }

    #[test]
    fn db_error_maps_tag_merge_errors() {
        for code in ["tagNameEmpty", "tagMergeTargetMissing", "tagMergeNoSource"] {
            let err = db_error(code);
            assert_eq!(err.code, code);
            assert_eq!(err.detail, None);
        }
        let err = db_error("unknown failure");
        assert_eq!(err.code, "operationFailed");
        assert_eq!(err.detail.as_deref(), Some("unknown failure"));
    }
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
