use crate::win_bridge::{
    dock_hwnd_val, get_cursor_pos_px, get_dock_window_rect, is_dock_held_for_menu,
    is_dock_visible, is_flyout_visible, is_palette_visible, keep_dock_topmost,
    set_dock_visible_hwnd,
};
use borda_core::config::{BarMode, BordaConfig, Edge};
use borda_core::events::{CoreEvent, EventSender};
use borda_core::win::{hotkeys, shell_hook, systray, taskbar, windows as win_mgr};
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::BOOL;
use windows::Win32::System::Console::SetConsoleCtrlHandler;

const DOCKED_THICKNESS_HORIZONTAL: f64 = 48.0;
const DOCKED_THICKNESS_VERTICAL: f64 = 56.0;
const DOCKED_WORKAREA_OVERLAP_LOGICAL: f64 = 2.0;

static SHELL_RESTORED: AtomicBool = AtomicBool::new(false);
static HIDE_NATIVE_TASKBAR: AtomicBool = AtomicBool::new(true);

fn docked_workarea_thickness_px(edge: Edge, scale_factor: f64) -> i32 {
    let base = match edge {
        Edge::Top | Edge::Bottom => DOCKED_THICKNESS_HORIZONTAL,
        Edge::Left | Edge::Right => DOCKED_THICKNESS_VERTICAL,
    };
    ((base - DOCKED_WORKAREA_OVERLAP_LOGICAL).max(24.0) * scale_factor).floor() as i32
}

unsafe extern "system" fn console_ctrl_handler(_ctrl_type: u32) -> BOOL {
    restore_native_shell();
    BOOL(0)
}

pub fn apply_native_shell(cfg: &BordaConfig, dock_hwnd: isize) {
    SHELL_RESTORED.store(false, Ordering::SeqCst);
    HIDE_NATIVE_TASKBAR.store(cfg.hide_native_taskbar, Ordering::SeqCst);

    unsafe {
        let _ = SetConsoleCtrlHandler(Some(console_ctrl_handler), true);
    }

    taskbar::save_original_work_area_once();
    let monitor = taskbar::get_primary_monitor_bounds(dock_hwnd);

    if cfg.hide_native_taskbar {
        taskbar::start_taskbar_suppressor_hook();
    }
    taskbar::set_native_taskbar_visible(!cfg.hide_native_taskbar);

    match cfg.mode {
        BarMode::Docked => {
            let thickness_px = docked_workarea_thickness_px(cfg.edge, monitor.scale_factor);
            taskbar::reserve_appbar(cfg.edge, thickness_px, &monitor, cfg.hide_native_taskbar);
        }
        BarMode::Pill => {
            taskbar::release_appbar();
            if cfg.hide_native_taskbar {
                taskbar::expand_work_area_full(&monitor);
            } else {
                taskbar::restore_original_work_area();
            }
        }
    }
}

pub fn restore_native_shell() {
    if SHELL_RESTORED.swap(true, Ordering::SeqCst) {
        return;
    }
    hotkeys::shutdown_hotkey_hook();
    systray::stop_tray_server();
    taskbar::release_appbar();
    taskbar::set_native_taskbar_visible(true);
    taskbar::restore_original_work_area();
}

pub fn start_shell_watcher(shared_cfg: Arc<Mutex<BordaConfig>>, events: EventSender) {
    shell_hook::start_shell_event_hooks();

    std::thread::spawn(move || {
        let mut last_enum = Instant::now() - Duration::from_secs(5);
        let mut last_taskbar_guard = Instant::now();
        let mut is_fullscreen = false;
        let mut should_dodge = false;
        let mut edge_bump_since: Option<Instant> = None;
        let mut leave_since: Option<Instant> = None;

        loop {
            std::thread::sleep(Duration::from_millis(55));
            let dock_hwnd = dock_hwnd_val();
            if dock_hwnd == 0 {
                continue;
            }
            let cfg = shared_cfg.lock().clone();
            let monitor = taskbar::get_primary_monitor_bounds(dock_hwnd);

            // 1. Event-driven window enumeration (instant on WinEventHook dirty, 1.2s heartbeat)
            let dirty = shell_hook::take_windows_dirty();
            if dirty || last_enum.elapsed() >= Duration::from_millis(1200) {
                last_enum = Instant::now();
                let snapshot = win_mgr::enumerate_windows(dock_hwnd, &monitor);
                is_fullscreen = snapshot.is_fullscreen;

                // Dodge in Pill mode when a maximized window or overlapping window enters dock zone
                should_dodge = if cfg.mode == BarMode::Docked || !cfg.intellihide {
                    false
                } else if snapshot.has_maximized {
                    true
                } else if let Some(dr) = get_dock_window_rect() {
                    snapshot.windows.iter().any(|w| {
                        !w.is_minimized
                            && w.on_primary_monitor
                            && w.rect[0] < dr[2]
                            && w.rect[2] > dr[0]
                            && w.rect[1] < dr[3]
                            && w.rect[3] > dr[1]
                    })
                } else {
                    false
                };

                let _ = events.try_send(CoreEvent::WindowsUpdated(snapshot));
            }

            // 2. Native Intellihide & Fullscreen Dodge (zero click-through hacks: pure SW_HIDE / SW_SHOWNOACTIVATE!)
            // Menus are ALWAYS welded to the Dock, so whenever Palette or Flyout is open the Dock stays visible!
            let dock_visible = is_dock_visible();
            let desired_visible =
                if is_palette_visible() || is_flyout_visible() || is_dock_held_for_menu() {
                edge_bump_since = None;
                leave_since = None;
                true
            } else if is_fullscreen && cfg.hide_in_fullscreen {
                edge_bump_since = None;
                leave_since = None;
                false
            } else if cfg.mode == BarMode::Docked || !cfg.intellihide || !should_dodge {
                edge_bump_since = None;
                leave_since = None;
                true
            } else if let Some((cx, cy)) = get_cursor_pos_px() {
                let within_x = cx >= monitor.x && cx < monitor.x + monitor.width;
                let within_y = cy >= monitor.y && cy < monitor.y + monitor.height;
                let on_edge = match cfg.edge {
                    Edge::Top => within_x && cy <= monitor.y + 3,
                    Edge::Bottom => within_x && cy >= monitor.y + monitor.height - 4,
                    Edge::Left => within_y && cx <= monitor.x + 3,
                    Edge::Right => within_y && cx >= monitor.x + monitor.width - 4,
                };
                let inside_dock = get_dock_window_rect()
                    .map(|dr| {
                        let pad = 16;
                        cx >= dr[0] - pad
                            && cx <= dr[2] + pad
                            && cy >= dr[1] - pad
                            && cy <= dr[3] + pad
                    })
                    .unwrap_or(false);

                if dock_visible {
                    if inside_dock || on_edge {
                        leave_since = None;
                        true
                    } else {
                        let since = leave_since.get_or_insert_with(Instant::now);
                        since.elapsed() < Duration::from_millis(420)
                    }
                } else if on_edge {
                    let since = edge_bump_since.get_or_insert_with(Instant::now);
                    if since.elapsed() >= Duration::from_millis(75) {
                        leave_since = None;
                        true
                    } else {
                        false
                    }
                } else {
                    edge_bump_since = None;
                    false
                }
            } else {
                dock_visible
            };

            if desired_visible != dock_visible {
                set_dock_visible_hwnd(desired_visible);
            }

            // 3. Periodic taskbar suppressor & topmost guard (~850ms)
            if last_taskbar_guard.elapsed() >= Duration::from_millis(850) {
                last_taskbar_guard = Instant::now();
                if HIDE_NATIVE_TASKBAR.load(Ordering::Relaxed) {
                    taskbar::ensure_native_taskbar_hidden();
                }
                if is_dock_visible() && !is_fullscreen && !win_mgr::is_foreground_shell_overlay() {
                    keep_dock_topmost();
                }
            }
        }
    });
}
