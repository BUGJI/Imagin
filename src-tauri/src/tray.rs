use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    App, AppHandle, Emitter, Manager, Runtime,
};

use crate::state::AppState;

/// 与前端 `SETTINGS.closeBehavior` 保持一致的设置键。
pub const CLOSE_BEHAVIOR_KEY: &str = "closeBehavior";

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

/// 创建系统托盘图标与菜单。左键点击托盘图标显示主窗口，右键菜单可显示或退出。
pub fn setup_tray(app: &App) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, TRAY_MENU_SHOW, "显示主窗口", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, TRAY_MENU_QUIT, "退出 Imagin", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &separator, &quit_item])?;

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
pub fn resolve_close_request(app: AppHandle, action: String) -> Result<(), String> {
    match action.as_str() {
        "minimizeToTray" => {
            let window = app
                .get_webview_window("main")
                .ok_or_else(|| "主窗口不存在".to_string())?;
            window
                .hide()
                .map_err(|err| format!("最小化到托盘失败: {err}"))
        }
        "close" => {
            app.exit(0);
            Ok(())
        }
        _ => Err("未知的关闭操作".into()),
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
}
