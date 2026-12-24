use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, Runtime, WebviewWindow};

use crate::db::AppDb;
use crate::state::AppState;

/// 与前端 `SETTINGS.rememberWindowState` 保持一致的设置键。
pub const REMEMBER_WINDOW_STATE_KEY: &str = "rememberWindowState";
/// 窗口几何与最大化状态保存在 settings 表中的内部键（JSON）。
pub const WINDOW_STATE_KEY: &str = "windowState";

const MIN_WIDTH: u32 = 320;
const MIN_HEIGHT: u32 = 240;
const MAX_DIMENSION: u32 = 16384;
/// 判定保存位置仍落在某个显示器内时，至少需要可见的宽高（保证窗口可被找回）。
const MIN_VISIBLE_WIDTH: u32 = 120;
const MIN_VISIBLE_HEIGHT: u32 = 48;

/// 持久化的窗口状态：还原状态下的外框位置 / 尺寸，以及是否最大化。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedWindowState {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub maximized: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NormalBounds {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WorkArea {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

#[derive(Debug, Default)]
struct TrackedWindowState {
    normal: Option<NormalBounds>,
    maximized: bool,
}

/// 运行时跟踪最近一次“还原状态”的窗口位置与尺寸。
/// 最大化时窗口系统报告的 bounds 是最大化区域，不能覆盖还原区域。
#[derive(Debug, Default)]
pub struct WindowStateTracker {
    state: Mutex<TrackedWindowState>,
}

impl WindowStateTracker {
    fn set_normal(&self, bounds: NormalBounds, maximized: bool) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.normal = Some(bounds);
        guard.maximized = maximized;
    }

    fn set_maximized(&self, maximized: bool) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.maximized = maximized;
    }

    fn snapshot(&self) -> Option<SavedWindowState> {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.normal.map(|bounds| SavedWindowState {
            x: bounds.x,
            y: bounds.y,
            width: bounds.width,
            height: bounds.height,
            maximized: guard.maximized,
        })
    }
}

/// 关闭“记住窗口状态”时用于立即清除已保存的窗口几何。
pub fn clear_saved_state(db: &AppDb) {
    if let Err(err) = db.delete_setting(WINDOW_STATE_KEY) {
        eprintln!("清除窗口状态失败: {err}");
    }
}

fn remember_enabled(db: &AppDb) -> bool {
    !matches!(
        db.get_setting(REMEMBER_WINDOW_STATE_KEY)
            .ok()
            .flatten()
            .as_deref(),
        Some("false")
    )
}

fn parse_saved(raw: &str) -> Option<SavedWindowState> {
    let saved: SavedWindowState = serde_json::from_str(raw).ok()?;
    if saved.width < MIN_WIDTH
        || saved.height < MIN_HEIGHT
        || saved.width > MAX_DIMENSION
        || saved.height > MAX_DIMENSION
    {
        return None;
    }
    Some(saved)
}

/// 把保存的窗口几何适配到仍存在的显示器工作区：
/// 选择与保存区域重叠面积最大的显示器；若完全不可见则放弃恢复（沿用默认居中窗口），
/// 否则收敛尺寸并把窗口挪回该工作区内，避免标题栏落在屏幕外。
fn fit_to_work_areas(saved: SavedWindowState, areas: &[WorkArea]) -> Option<SavedWindowState> {
    if saved.width < MIN_WIDTH
        || saved.height < MIN_HEIGHT
        || saved.width > MAX_DIMENSION
        || saved.height > MAX_DIMENSION
    {
        return None;
    }

    let mut best: Option<(WorkArea, i64)> = None;
    for area in areas {
        if area.width == 0 || area.height == 0 {
            continue;
        }
        let left = i64::from(saved.x).max(i64::from(area.x));
        let top = i64::from(saved.y).max(i64::from(area.y));
        let right = (i64::from(saved.x) + i64::from(saved.width))
            .min(i64::from(area.x) + i64::from(area.width));
        let bottom = (i64::from(saved.y) + i64::from(saved.height))
            .min(i64::from(area.y) + i64::from(area.height));
        let overlap_width = (right - left).max(0);
        let overlap_height = (bottom - top).max(0);
        if overlap_width < i64::from(MIN_VISIBLE_WIDTH)
            || overlap_height < i64::from(MIN_VISIBLE_HEIGHT)
        {
            continue;
        }
        let score = overlap_width * overlap_height;
        if best.is_none_or(|(_, best_score)| score > best_score) {
            best = Some((*area, score));
        }
    }

    let (area, _) = best?;
    let width = saved.width.min(area.width);
    let height = saved.height.min(area.height);
    let min_x = i64::from(area.x);
    let max_x = (i64::from(area.x) + i64::from(area.width) - i64::from(width)).max(min_x);
    let min_y = i64::from(area.y);
    let max_y = (i64::from(area.y) + i64::from(area.height) - i64::from(height)).max(min_y);
    let x = i64::from(saved.x).clamp(min_x, max_x) as i32;
    let y = i64::from(saved.y).clamp(min_y, max_y) as i32;
    Some(SavedWindowState {
        x,
        y,
        width,
        height,
        maximized: saved.maximized,
    })
}

fn capture_normal<R: Runtime>(window: &WebviewWindow<R>) -> Option<NormalBounds> {
    let position = window.outer_position().ok()?;
    let size = window.outer_size().ok()?;
    if size.width < MIN_WIDTH
        || size.height < MIN_HEIGHT
        || size.width > MAX_DIMENSION
        || size.height > MAX_DIMENSION
    {
        return None;
    }
    Some(NormalBounds {
        x: position.x,
        y: position.y,
        width: size.width,
        height: size.height,
    })
}

fn monitor_work_areas<R: Runtime>(window: &WebviewWindow<R>) -> Vec<WorkArea> {
    let monitors = window.available_monitors().unwrap_or_default();
    monitors
        .iter()
        .map(|monitor| {
            let area = monitor.work_area();
            WorkArea {
                x: area.position.x,
                y: area.position.y,
                width: area.size.width,
                height: area.size.height,
            }
        })
        .collect()
}

fn apply_saved<R: Runtime>(window: &WebviewWindow<R>, saved: SavedWindowState) {
    if let Err(err) = window.set_size(PhysicalSize::new(saved.width, saved.height)) {
        eprintln!("恢复窗口尺寸失败: {err}");
    }
    if let Err(err) = window.set_position(PhysicalPosition::new(saved.x, saved.y)) {
        eprintln!("恢复窗口位置失败: {err}");
    }
    if saved.maximized {
        if let Err(err) = window.maximize() {
            eprintln!("恢复窗口最大化失败: {err}");
        }
    }
}

/// 启动时恢复上次保存的窗口状态，并记录初始几何供后续跟踪。
pub fn init<R: Runtime>(app: &AppHandle<R>) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let Some(tracker) = app.try_state::<WindowStateTracker>() else {
        return;
    };

    if remember_enabled(&state.db) {
        let saved = state
            .db
            .get_setting(WINDOW_STATE_KEY)
            .ok()
            .flatten()
            .and_then(|raw| parse_saved(&raw));
        if let Some(saved) = saved {
            let areas = monitor_work_areas(&window);
            if let Some(fitted) = fit_to_work_areas(saved, &areas) {
                apply_saved(&window, fitted);
                tracker.set_normal(
                    NormalBounds {
                        x: fitted.x,
                        y: fitted.y,
                        width: fitted.width,
                        height: fitted.height,
                    },
                    fitted.maximized,
                );
                return;
            }
        }
    }

    if let Some(bounds) = capture_normal(&window) {
        tracker.set_normal(bounds, false);
    }
}

/// 响应窗口移动 / 缩放事件：仅记录还原状态下的几何，最大化（或全屏）时只更新标记。
pub fn track<R: Runtime>(app: &AppHandle<R>) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let Some(tracker) = app.try_state::<WindowStateTracker>() else {
        return;
    };
    if window.is_minimized().unwrap_or(false) {
        return;
    }
    if window.is_maximized().unwrap_or(false) || window.is_fullscreen().unwrap_or(false) {
        tracker.set_maximized(true);
        return;
    }
    if let Some(bounds) = capture_normal(&window) {
        tracker.set_normal(bounds, false);
    }
}

/// 窗口关闭或应用退出时持久化当前窗口状态；关闭“记住窗口状态”时清除旧记录。
pub fn persist<R: Runtime>(app: &AppHandle<R>) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    // 先同步一次当前几何，避免刚调整位置 / 尺寸后立即退出时丢失尚未处理的事件。
    track(app);

    if !remember_enabled(&state.db) {
        clear_saved_state(&state.db);
        return;
    }
    let Some(tracker) = app.try_state::<WindowStateTracker>() else {
        return;
    };
    let Some(snapshot) = tracker.snapshot() else {
        return;
    };
    match serde_json::to_string(&snapshot) {
        Ok(json) => {
            if let Err(err) = state.db.set_setting(WINDOW_STATE_KEY, &json) {
                eprintln!("保存窗口状态失败: {err}");
            }
        }
        Err(err) => eprintln!("序列化窗口状态失败: {err}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: i32, y: i32, width: u32, height: u32) -> WorkArea {
        WorkArea {
            x,
            y,
            width,
            height,
        }
    }

    fn saved(x: i32, y: i32, width: u32, height: u32) -> SavedWindowState {
        SavedWindowState {
            x,
            y,
            width,
            height,
            maximized: false,
        }
    }

    #[test]
    fn remember_setting_defaults_to_true_and_only_false_disables() {
        let dir = tempfile::tempdir().unwrap();
        let db = AppDb::open(&dir.path().join("app.db")).unwrap();
        assert!(remember_enabled(&db));
        db.set_setting(REMEMBER_WINDOW_STATE_KEY, "false").unwrap();
        assert!(!remember_enabled(&db));
        db.set_setting(REMEMBER_WINDOW_STATE_KEY, "true").unwrap();
        assert!(remember_enabled(&db));
    }

    #[test]
    fn saved_state_roundtrip_and_validation() {
        let state = SavedWindowState {
            x: -1200,
            y: 80,
            width: 1360,
            height: 880,
            maximized: true,
        };
        let json = serde_json::to_string(&state).unwrap();
        assert_eq!(parse_saved(&json), Some(state));
        assert_eq!(parse_saved("not json"), None);
        assert_eq!(parse_saved(r#"{"x":0,"y":0,"width":10,"height":10}"#), None);
        assert_eq!(
            parse_saved(r#"{"x":0,"y":0,"width":20000,"height":1000}"#),
            None
        );
    }

    #[test]
    fn fit_keeps_visible_bounds_unchanged() {
        let state = saved(100, 80, 1360, 880);
        let areas = [area(0, 0, 1920, 1080)];
        assert_eq!(fit_to_work_areas(state, &areas), Some(state));
    }

    #[test]
    fn fit_clamps_to_smaller_work_area() {
        let state = saved(100, 100, 2000, 1500);
        let areas = [area(0, 0, 1920, 1040)];
        assert_eq!(
            fit_to_work_areas(state, &areas),
            Some(saved(0, 0, 1920, 1040))
        );
    }

    #[test]
    fn fit_pulls_partially_offscreen_window_back_inside() {
        let state = saved(1800, 900, 800, 600);
        let areas = [area(0, 0, 1920, 1040)];
        assert_eq!(
            fit_to_work_areas(state, &areas),
            Some(saved(1120, 440, 800, 600))
        );
    }

    #[test]
    fn fit_rejects_completely_offscreen_bounds() {
        let state = saved(5000, 5000, 1360, 880);
        let areas = [area(0, 0, 1920, 1080)];
        assert_eq!(fit_to_work_areas(state, &areas), None);
    }

    #[test]
    fn fit_uses_monitor_with_largest_overlap_and_supports_negative_origin() {
        let areas = [area(0, 0, 1920, 1080), area(-1920, 0, 1920, 1080)];
        let left = saved(-1500, 100, 1000, 800);
        assert_eq!(fit_to_work_areas(left, &areas), Some(left));

        // 横跨两块屏幕时优先保留重叠面积更大的右侧屏幕。
        let straddling = saved(1700, 100, 800, 600);
        assert_eq!(
            fit_to_work_areas(straddling, &areas),
            Some(saved(1120, 100, 800, 600))
        );
    }

    #[test]
    fn tracker_keeps_normal_bounds_when_marking_maximized() {
        let tracker = WindowStateTracker::default();
        assert_eq!(tracker.snapshot(), None);
        tracker.set_normal(
            NormalBounds {
                x: 10,
                y: 20,
                width: 1360,
                height: 880,
            },
            false,
        );
        tracker.set_maximized(true);
        assert_eq!(
            tracker.snapshot(),
            Some(SavedWindowState {
                x: 10,
                y: 20,
                width: 1360,
                height: 880,
                maximized: true,
            })
        );
    }
}
