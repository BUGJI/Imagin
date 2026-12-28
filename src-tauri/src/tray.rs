use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    App, AppHandle, Emitter, Manager, Runtime,
};

use crate::error::AppError;
use crate::state::AppState;

/// 与前端 `SETTINGS.closeBehavior` 保持一致的设置键。
pub const CLOSE_BEHAVIOR_KEY: &str = "closeBehavior";
/// 与前端 `SETTINGS.language` 保持一致的设置键。
pub const LANGUAGE_KEY: &str = "language";

const TRAY_ID: &str = "main-tray";
const TRAY_MENU_SHOW: &str = "tray-show-main";
const TRAY_MENU_QUIT: &str = "tray-quit";
const CLOSE_REQUESTED_EVENT: &str = "close-requested";

/// 关闭主窗口时的行为。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseBehavior {
    /// 每次关闭都询问用户。
    Ask,
    /// 直接关闭并退出应用。
    Close,
    /// 隐藏主窗口，保留托盘与后台进程。
    MinimizeToTray,
}

impl CloseBehavior {
    /// 解析持久化设置；缺失或未知值一律回退为“询问”。
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("close") => Self::Close,
            Some("minimizeToTray") => Self::MinimizeToTray,
            _ => Self::Ask,
        }
    }
}

fn normalize_locale(raw: &str) -> &'static str {
    if raw.to_lowercase().starts_with("zh") {
        "zh-CN"
    } else {
        "en-US"
    }
}

fn system_locale() -> &'static str {
    normalize_locale(&sys_locale::get_locale().unwrap_or_default())
}

/// 托盘菜单文案（目前支持简体中文与英文）。
fn tray_labels(locale: &str) -> (&'static str, &'static str) {
    if locale == "zh-CN" {
        ("显示主窗口", "退出 Imagin")
    } else {
        ("Show Main Window", "Quit Imagin")
    }
}

fn build_tray_menu<R: Runtime>(app: &AppHandle<R>, locale: &str) -> tauri::Result<Menu<R>> {
    let (show_label, quit_label) = tray_labels(locale);
    let show_item = MenuItem::with_id(app, TRAY_MENU_SHOW, show_label, true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, TRAY_MENU_QUIT, quit_label, true, None::<&str>)?;
    Menu::with_items(app, &[&show_item, &separator, &quit_item])
}

fn stored_or_system_locale<R: Runtime, M: Manager<R>>(manager: &M) -> &'static str {
    let stored = manager
        .try_state::<AppState>()
        .and_then(|state| state.db.get_setting(LANGUAGE_KEY).ok().flatten());
    match stored.as_deref() {
        Some("zh-CN") => "zh-CN",
        Some("en-US") => "en-US",
        _ => system_locale(),
    }
}

/// 创建系统托盘图标与菜单。左键点击托盘图标显示主窗口，右键菜单可显示或退出。
pub fn setup_tray(app: &App) -> tauri::Result<()> {
    let locale = stored_or_system_locale(app);
    let menu = build_tray_menu(app.handle(), locale)?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Imagin")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            TRAY_MENU_SHOW => show_main_window(app),
            TRAY_MENU_QUIT => {
                crate::window_state::persist(app);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(())
}

fn apply_tray_language<R: Runtime>(app: &AppHandle<R>, locale: &str) -> Result<(), AppError> {
    let menu = build_tray_menu(app, locale).map_err(AppError::internal)?;
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        tray.set_menu(Some(menu)).map_err(AppError::internal)?;
    }
    Ok(())
}

/// 前端切换语言后调用：重建托盘菜单的本地化文案。
#[tauri::command]
pub fn set_tray_language(app: AppHandle, locale: String) -> Result<(), AppError> {
    let target = if locale == "system" {
        system_locale()
    } else {
        normalize_locale(&locale)
    };
    apply_tray_language(&app, target)
}

/// 显示、还原并聚焦主窗口；窗口已隐藏或最小化时同样适用。
pub fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// 拦截主窗口关闭请求，并按设置决定放行、隐藏到托盘或通知前端询问。
pub fn handle_close_requested<R: Runtime>(window: &tauri::Window<R>, api: &tauri::CloseRequestApi) {
    if window.label() != "main" {
        return;
    }

    let stored = window
        .app_handle()
        .try_state::<AppState>()
        .and_then(|state| state.db.get_setting(CLOSE_BEHAVIOR_KEY).ok().flatten());
    let behavior = CloseBehavior::from_setting(stored.as_deref());

    match behavior {
        CloseBehavior::Close => {
            // 统一由应用主动退出，避免 macOS 关闭窗口后进程仍驻留且无法从托盘恢复窗口。
            api.prevent_close();
            window.app_handle().exit(0);
        }
        CloseBehavior::MinimizeToTray => {
            api.prevent_close();
            if let Err(err) = window.hide() {
                eprintln!("隐藏主窗口到托盘失败: {err}");
            }
        }
        CloseBehavior::Ask => {
            api.prevent_close();
            if let Err(err) = window
                .app_handle()
                .emit_to("main", CLOSE_REQUESTED_EVENT, ())
            {
                eprintln!("发送关闭询问事件失败: {err}");
            }
        }
    }
}

/// 响应前端“询问”关闭框中的选择。
#[tauri::command]
pub fn resolve_close_request(app: AppHandle, action: String) -> Result<(), AppError> {
    match action.as_str() {
        "minimizeToTray" => {
            let window = app
                .get_webview_window("main")
                .ok_or_else(|| AppError::new("mainWindowMissing"))?;
            window
                .hide()
                .map_err(|err| AppError::with_detail("minimizeToTrayFailed", err))
        }
        "close" => {
            app.exit(0);
            Ok(())
        }
        _ => Err(AppError::new("unknownCloseAction")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_behavior_parses_known_values() {
        assert_eq!(CloseBehavior::from_setting(Some("ask")), CloseBehavior::Ask);
        assert_eq!(
            CloseBehavior::from_setting(Some("close")),
            CloseBehavior::Close
        );
        assert_eq!(
            CloseBehavior::from_setting(Some("minimizeToTray")),
            CloseBehavior::MinimizeToTray
        );
    }

    #[test]
    fn close_behavior_defaults_to_ask_for_missing_or_unknown_values() {
        assert_eq!(CloseBehavior::from_setting(None), CloseBehavior::Ask);
        assert_eq!(
            CloseBehavior::from_setting(Some("unknown")),
            CloseBehavior::Ask
        );
    }

    #[test]
    fn normalizes_supported_locales_and_system_tags() {
        assert_eq!(normalize_locale("zh"), "zh-CN");
        assert_eq!(normalize_locale("zh-Hans-CN"), "zh-CN");
        assert_eq!(normalize_locale("zh-TW"), "zh-CN");
        assert_eq!(normalize_locale("en-US"), "en-US");
        assert_eq!(normalize_locale("fr-FR"), "en-US");
        assert_eq!(normalize_locale(""), "en-US");
    }

    #[test]
    fn tray_labels_cover_supported_locales() {
        assert_eq!(tray_labels("zh-CN"), ("显示主窗口", "退出 Imagin"));
        assert_eq!(tray_labels("en-US"), ("Show Main Window", "Quit Imagin"));
    }
}
