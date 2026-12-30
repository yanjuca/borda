mod config;
mod win;

use config::{BarMode, BordaConfig, Edge, PinnedApp};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder};
use win::audio::AudioState;
use win::clipboard::ClipboardItem;
use win::hit_test::{HitTestState, RectF};
use win::launcher::LauncherApp;
use win::media::MediaState;
use win::network::{NetworkState, WifiNetwork};
use win::notifications::NotificationsState;
use win::system::SystemOverview;
use win::systray::TrayItem;
use win::taskbar::MonitorBounds;
use win::windows::WindowSnapshot;
use windows::Win32::Foundation::BOOL;
use windows::Win32::System::Console::SetConsoleCtrlHandler;

const DOCKED_THICKNESS_HORIZONTAL: f64 = 46.0;
const DOCKED_THICKNESS_VERTICAL: f64 = 52.0;
// Overlap the 2.5 logical px DWM maximized-window edge seam so zero wallpaper sliver peeks through
const DOCKED_WORKAREA_OVERLAP_LOGICAL: f64 = 2.5;

struct AppState {
    config: Mutex<BordaConfig>,
    hit_test: Arc<Mutex<HitTestState>>,
    borda_hwnd: AtomicIsize,
    hide_native_taskbar: Arc<AtomicBool>,
    is_pill_mode: Arc<AtomicBool>,
}

fn docked_thickness_logical(edge: Edge) -> f64 {
    match edge {
        Edge::Top | Edge::Bottom => DOCKED_THICKNESS_HORIZONTAL,
        Edge::Left | Edge::Right => DOCKED_THICKNESS_VERTICAL,
    }
}

fn docked_workarea_thickness_px(edge: Edge, scale_factor: f64) -> i32 {
    let logical = (docked_thickness_logical(edge) - DOCKED_WORKAREA_OVERLAP_LOGICAL).max(24.0);
    (logical * scale_factor).floor() as i32
}

fn apply_shell_layout(app: &AppHandle, state: &AppState) {
    let cfg = state.config.lock().clone();
    let hwnd = state.borda_hwnd.load(Ordering::SeqCst);
    let monitor = win::taskbar::get_primary_monitor_bounds(hwnd);

    win::taskbar::save_original_work_area_once();

    state
        .hide_native_taskbar
        .store(cfg.hide_native_taskbar, Ordering::SeqCst);
    state
        .is_pill_mode
        .store(cfg.mode == BarMode::Pill, Ordering::SeqCst);

    win::taskbar::set_native_taskbar_visible(!cfg.hide_native_taskbar);
    win::hotkeys::set_override_hotkeys(cfg.override_hotkeys);
    win::hotkeys::set_launcher_enabled(cfg.launcher_enabled);
    win::hotkeys::set_clipboard_enabled(cfg.clipboard_history_enabled);
    win::clipboard::set_clipboard_history_enabled(cfg.clipboard_history_enabled);

    if cfg.hide_native_taskbar {
        win::systray::start_tray_server(app.clone());
    } else {
        win::systray::stop_tray_server();
    }

    // Commit target canvas bounds into HitTestState BEFORE mutating AppBar / work area,
    // so the 16ms hit-test self-healing loop never snaps the window back to the previous edge!
    let (cx, cy, cw, ch) = win::hit_test::compute_canvas_for_edge(cfg.edge, &monitor);
    {
        let mut ht = state.hit_test.lock();
        ht.monitor = monitor;
        ht.canvas_x = cx;
        ht.canvas_y = cy;
        ht.canvas_w = cw;
        ht.canvas_h = ch;
        ht.edge = cfg.edge;
        ht.mode = cfg.mode;
        ht.intellihide = cfg.intellihide;
        ht.hide_in_fullscreen = cfg.hide_in_fullscreen;
    }

    match cfg.mode {
        BarMode::Docked => {
            let thickness_px = docked_workarea_thickness_px(cfg.edge, monitor.scale_factor);
            win::taskbar::reserve_appbar(
                cfg.edge,
                thickness_px,
                &monitor,
                cfg.hide_native_taskbar,
            );
        }
        BarMode::Pill => {
            win::taskbar::release_appbar();
            if cfg.hide_native_taskbar {
                win::taskbar::expand_work_area_full(&monitor);
            } else {
                win::taskbar::restore_original_work_area();
            }
        }
    }

    let _ = win::hit_test::position_canvas_for_edge(app, hwnd, cfg.edge, &monitor);
}

/// Lock-safe cleanup: stops tray proxy, restores native taskbar state & visibility FIRST,
/// then releases AppBar and restores work area.
fn restore_windows_shell() {
    win::systray::stop_tray_server();
    win::taskbar::release_appbar();
    win::taskbar::set_native_taskbar_visible(true);
    win::taskbar::restore_original_work_area();
}

unsafe extern "system" fn console_ctrl_handler(_ctrl_type: u32) -> BOOL {
    restore_windows_shell();
    BOOL(0)
}

// ── Config Commands ──────────────────────────────────────────────────────────

#[tauri::command]
fn get_config(state: State<'_, AppState>) -> BordaConfig {
    state.config.lock().clone()
}

#[tauri::command]
fn get_config_path_str() -> String {
    config::config_path().to_string_lossy().to_string()
}

#[tauri::command]
fn reset_config(state: State<'_, AppState>, app: AppHandle) -> Result<BordaConfig, String> {
    let existing_pins = state.config.lock().pinned_apps.clone();
    let mut cfg = BordaConfig::default();
    cfg.pinned_apps = existing_pins;
    config::hydrate_pin_icons(&mut cfg);
    config::save_config(&cfg)?;
    let _ = config::apply_autostart(cfg.autostart);
    *state.config.lock() = cfg.clone();
    apply_shell_layout(&app, &state);
    let _ = app.emit("borda://config", &cfg);
    Ok(cfg)
}

#[tauri::command]
fn update_config(
    new_config: BordaConfig,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<BordaConfig, String> {
    let (prev_autostart, layout_changed) = {
        let prev = state.config.lock();
        (
            prev.autostart,
            prev.edge != new_config.edge
                || prev.mode != new_config.mode
                || prev.hide_native_taskbar != new_config.hide_native_taskbar,
        )
    };

    if new_config.autostart != prev_autostart {
        let _ = config::apply_autostart(new_config.autostart);
    }

    let mut cfg = new_config;
    config::hydrate_pin_icons(&mut cfg);
    config::save_config(&cfg)?;
    *state.config.lock() = cfg.clone();
    win::hotkeys::set_override_hotkeys(cfg.override_hotkeys);
    win::hotkeys::set_launcher_enabled(cfg.launcher_enabled);
    win::hotkeys::set_clipboard_enabled(cfg.clipboard_history_enabled);
    win::clipboard::set_clipboard_history_enabled(cfg.clipboard_history_enabled);

    if layout_changed {
        apply_shell_layout(&app, &state);
    } else {
        let mut ht = state.hit_test.lock();
        ht.intellihide = cfg.intellihide;
        ht.hide_in_fullscreen = cfg.hide_in_fullscreen;
    }

    let _ = app.emit("borda://config", &cfg);
    Ok(cfg)
}

#[tauri::command]
fn pin_app(
    name: String,
    exe_path: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<BordaConfig, String> {
    let id = exe_path.to_lowercase();
    let icon_data_url = win::icons::get_icon_for_path(&exe_path);
    let cfg = {
        let mut guard = state.config.lock();
        if !guard
            .pinned_apps
            .iter()
            .any(|p| p.id.eq_ignore_ascii_case(&id))
        {
            guard.pinned_apps.push(PinnedApp {
                id,
                name,
                exe_path,
                args: None,
                icon_data_url,
            });
        }
        guard.clone()
    };
    config::save_config(&cfg)?;
    let _ = app.emit("borda://config", &cfg);
    Ok(cfg)
}

#[tauri::command]
fn unpin_app(id: String, state: State<'_, AppState>, app: AppHandle) -> Result<BordaConfig, String> {
    let lower = id.to_lowercase();
    let cfg = {
        let mut guard = state.config.lock();
        guard.pinned_apps.retain(|p| p.id.to_lowercase() != lower);
        guard.clone()
    };
    config::save_config(&cfg)?;
    let _ = app.emit("borda://config", &cfg);
    Ok(cfg)
}

#[tauri::command]
fn reorder_pinned_apps(
    ordered_ids: Vec<String>,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<BordaConfig, String> {
    let cfg = {
        let mut guard = state.config.lock();
        let mut remaining = guard.pinned_apps.clone();
        let mut next = Vec::with_capacity(remaining.len());
        for id in ordered_ids {
            if let Some(pos) = remaining
                .iter()
                .position(|p| p.id.eq_ignore_ascii_case(&id))
            {
                next.push(remaining.remove(pos));
            }
        }
        next.extend(remaining);
        guard.pinned_apps = next;
        guard.clone()
    };
    config::save_config(&cfg)?;
    let _ = app.emit("borda://config", &cfg);
    Ok(cfg)
}

// ── Dedicated Settings GUI Window ────────────────────────────────────────────

fn force_foreground_window(win: &tauri::WebviewWindow) {
    let _ = win.unminimize();
    let _ = win.show();
    let _ = win.set_focus();
    if let Ok(hwnd) = win.hwnd() {
        let raw = hwnd.0 as u64;
        win::windows::focus_window(raw);
        // Second pass after WebView2 finishes presenting so Windows never leaves it behind another app
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(80));
            win::windows::focus_window(raw);
        });
    }
}

const WEBVIEW_BROWSER_ARGS: &str = "--process-per-site --disable-background-networking --disable-component-update --disable-sync --disable-extensions --disable-features=msEdgeSpellcheck,Translate,AutofillServerCommunication,OptimizationHints,MediaRouter --js-flags=--max-old-space-size=96";

#[tauri::command]
async fn open_settings_window(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("settings") {
        force_foreground_window(&win);
        return Ok(());
    }

    let win = WebviewWindowBuilder::new(
        &app,
        "settings",
        WebviewUrl::App("index.html?window=settings".into()),
    )
    .title("Borda — Personalização")
    .inner_size(900.0, 620.0)
    .min_inner_size(740.0, 500.0)
    .resizable(true)
    .decorations(false)
    .transparent(false)
    .background_color(tauri::window::Color(0, 0, 0, 255))
    .additional_browser_args(WEBVIEW_BROWSER_ARGS)
    .shadow(true)
    .center()
    .focused(true)
    .build()
    .map_err(|e| e.to_string())?;

    force_foreground_window(&win);

    Ok(())
}

// ── Layout & Hit-Test Commands ───────────────────────────────────────────────

#[tauri::command]
fn get_monitor_bounds(state: State<'_, AppState>) -> MonitorBounds {
    state.hit_test.lock().monitor
}

#[tauri::command]
fn report_interactive_rects(
    rects: Vec<RectF>,
    has_open_panel: bool,
    state: State<'_, AppState>,
) {
    let mut ht = state.hit_test.lock();
    if has_open_panel && !ht.has_open_panel {
        ht.panel_opened_at = Some(Instant::now());
    } else if !has_open_panel {
        ht.panel_opened_at = None;
    }
    ht.has_open_panel = has_open_panel;
    ht.interactive_rects = rects;
}

// ── Command Palette (Launcher) Commands ──────────────────────────────────────

#[tauri::command]
async fn get_launcher_items(force_refresh: bool) -> Vec<LauncherApp> {
    tauri::async_runtime::spawn_blocking(move || win::launcher::get_launcher_items(force_refresh))
        .await
        .unwrap_or_default()
}

#[tauri::command]
async fn get_launcher_icon(exe_path: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || win::launcher::get_launcher_icon(&exe_path))
        .await
        .ok()
        .flatten()
}

#[tauri::command]
fn record_app_usage(app_id: String) {
    win::launcher::record_app_usage(&app_id);
}

// ── Clipboard History Commands (Win + V) ─────────────────────────────────────

#[tauri::command]
fn get_clipboard_history() -> Vec<ClipboardItem> {
    win::clipboard::get_clipboard_history()
}

#[tauri::command]
fn paste_clipboard_item(id: String, auto_paste: bool) -> Result<(), String> {
    win::clipboard::paste_clipboard_item(&id, auto_paste)
}

#[tauri::command]
fn toggle_pin_clipboard_item(id: String) -> Vec<ClipboardItem> {
    win::clipboard::toggle_pin_clipboard_item(&id)
}

#[tauri::command]
fn delete_clipboard_item(id: String) -> Vec<ClipboardItem> {
    win::clipboard::delete_clipboard_item(&id)
}

#[tauri::command]
fn clear_clipboard_history() -> Vec<ClipboardItem> {
    win::clipboard::clear_clipboard_history()
}

#[tauri::command]
fn set_launcher_window_mode(
    focusable: bool,
    floating_overlay: bool,
    restore_prev_focus: bool,
    state: State<'_, AppState>,
    app: AppHandle,
) {
    let hwnd = state.borda_hwnd.load(Ordering::SeqCst);
    let (prev_floating, edge, monitor, should_restore_ct) = {
        let mut ht = state.hit_test.lock();
        let prev = ht.floating_overlay;
        ht.floating_overlay = floating_overlay;
        if focusable {
            ht.has_open_panel = true;
            ht.panel_opened_at = Some(Instant::now());
            ht.click_through = false;
        } else if !floating_overlay {
            // Clear panel open flag when floating overlay finishes closing so Intellihide
            // NEVER pulls a hidden taskbar back up into view after dismissing the launcher!
            ht.has_open_panel = false;
            ht.panel_opened_at = None;
        }
        if floating_overlay != prev {
            if floating_overlay {
                ht.canvas_x = ht.monitor.x;
                ht.canvas_y = ht.monitor.y;
                ht.canvas_w = ht.monitor.width;
                ht.canvas_h = ht.monitor.height;
            } else {
                let (cx, cy, cw, ch) =
                    win::hit_test::compute_canvas_for_edge(ht.edge, &ht.monitor);
                ht.canvas_x = cx;
                ht.canvas_y = cy;
                ht.canvas_w = cw;
                ht.canvas_h = ch;
            }
        }
        let restore_ct = !focusable && !floating_overlay && !ht.currently_visible;
        if restore_ct {
            ht.click_through = true;
        }
        (prev, ht.edge, ht.monitor, restore_ct)
    };

    if floating_overlay != prev_floating {
        if floating_overlay {
            win::hit_test::position_canvas_rect(
                &app,
                hwnd,
                monitor.x,
                monitor.y,
                monitor.width,
                monitor.height,
            );
        } else {
            let _ = win::hit_test::position_canvas_for_edge(&app, hwnd, edge, &monitor);
        }
    }

    if focusable {
        win::hit_test::set_click_through(&app, false);
        win::hit_test::keep_topmost(hwnd);
    } else if should_restore_ct {
        win::hit_test::set_click_through(&app, true);
    }
    win::hit_test::set_window_focusable(hwnd, focusable, restore_prev_focus);
}

// ── Window Management Commands ───────────────────────────────────────────────

#[tauri::command]
fn get_windows_snapshot(state: State<'_, AppState>) -> WindowSnapshot {
    let hwnd = state.borda_hwnd.load(Ordering::SeqCst);
    let monitor = state.hit_test.lock().monitor;
    win::windows::enumerate_windows(hwnd, &monitor)
}

#[tauri::command]
fn focus_or_toggle_window(hwnd: u64, allow_minimize: bool) {
    win::shell_hook::clear_hwnd_flashing(hwnd);
    win::windows::focus_or_toggle_window(hwnd, allow_minimize);
}

#[tauri::command]
fn focus_window(hwnd: u64) {
    win::shell_hook::clear_hwnd_flashing(hwnd);
    win::windows::focus_window(hwnd);
}

#[tauri::command]
fn close_window(hwnd: u64) {
    win::shell_hook::clear_hwnd_flashing(hwnd);
    win::windows::close_window(hwnd);
}

#[tauri::command]
fn launch_app(exe_path: String, args: Option<String>) -> Result<(), String> {
    win::windows::launch_app(&exe_path, args.as_deref())
}

#[tauri::command]
fn launch_app_elevated(exe_path: String, args: Option<String>) -> Result<(), String> {
    win::windows::launch_app_elevated(&exe_path, args.as_deref())
}

#[tauri::command]
async fn get_window_thumbnail(hwnd: u64) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || win::windows::capture_window_thumbnail(hwnd))
        .await
        .ok()
        .flatten()
}

// ── Audio Commands ───────────────────────────────────────────────────────────

#[tauri::command]
async fn get_audio_state() -> Result<AudioState, String> {
    tauri::async_runtime::spawn_blocking(win::audio::get_audio_state)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn set_master_volume(volume: f32) -> Result<(), String> {
    win::audio::set_master_volume(volume)
}

#[tauri::command]
fn set_master_mute(muted: bool) -> Result<(), String> {
    win::audio::set_master_mute(muted)
}

#[tauri::command]
fn set_app_volume(pid: u32, volume: f32) -> Result<(), String> {
    win::audio::set_app_volume(pid, volume)
}

#[tauri::command]
fn set_app_mute(pid: u32, muted: bool) -> Result<(), String> {
    win::audio::set_app_mute(pid, muted)
}

#[tauri::command]
fn set_default_audio_device(device_id: String) -> Result<(), String> {
    win::audio::set_default_audio_device(&device_id)
}

// ── Media Player (SMTC) Commands ─────────────────────────────────────────────

#[tauri::command]
async fn get_media_state() -> MediaState {
    tauri::async_runtime::spawn_blocking(win::media::get_media_state)
        .await
        .unwrap_or_default()
}

#[tauri::command]
async fn media_command(cmd: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || win::media::media_command(&cmd))
        .await
        .map_err(|e| e.to_string())?
}

// ── Notifications Commands ───────────────────────────────────────────────────

#[tauri::command]
async fn get_notifications() -> NotificationsState {
    tauri::async_runtime::spawn_blocking(win::notifications::get_notifications)
        .await
        .unwrap_or(NotificationsState {
            items: Vec::new(),
            toast_access_granted: false,
        })
}

#[tauri::command]
fn dismiss_notification(id: String, hwnd: Option<u64>, toast_id: Option<u32>) {
    win::notifications::dismiss_notification(&id, hwnd, toast_id);
}

#[tauri::command]
fn activate_notification(id: String, hwnd: Option<u64>, toast_id: Option<u32>) {
    win::notifications::activate_notification(&id, hwnd, toast_id);
}

#[tauri::command]
fn clear_all_notifications() {
    win::notifications::clear_all_notifications();
}

// ── Network Commands ─────────────────────────────────────────────────────────

#[tauri::command]
async fn get_network_state() -> NetworkState {
    tauri::async_runtime::spawn_blocking(win::network::get_network_state)
        .await
        .unwrap_or_else(|_| win::network::get_network_state())
}

#[tauri::command]
fn open_network_settings() {
    win::network::open_network_settings();
}

#[tauri::command]
async fn get_wifi_networks(trigger_scan: bool) -> Vec<WifiNetwork> {
    tauri::async_runtime::spawn_blocking(move || win::network::get_wifi_networks(trigger_scan))
        .await
        .unwrap_or_default()
}

#[tauri::command]
async fn connect_wifi(
    ssid: String,
    profile_name: Option<String>,
    password: Option<String>,
    secured: bool,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        win::network::connect_wifi(
            &ssid,
            profile_name.as_deref(),
            password.as_deref(),
            secured,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn disconnect_wifi() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(win::network::disconnect_wifi)
        .await
        .map_err(|e| e.to_string())?
}

// ── System Control Center Commands ───────────────────────────────────────────

#[tauri::command]
async fn get_system_overview() -> SystemOverview {
    tauri::async_runtime::spawn_blocking(win::system::get_system_overview)
        .await
        .unwrap_or_else(|_| win::system::get_system_overview())
}

#[tauri::command]
fn set_brightness(level: u8) -> Result<(), String> {
    win::system::set_brightness(level)
}

#[tauri::command]
fn power_action(action: String) -> Result<(), String> {
    win::system::power_action(&action)
}

#[tauri::command]
fn open_ms_settings(uri: String) {
    win::system::open_ms_settings(&uri);
}

#[tauri::command]
fn open_task_manager() {
    win::system::open_task_manager();
}

#[tauri::command]
fn open_external_url(url: String) {
    win::system::open_external_url(&url);
}

#[tauri::command]
fn get_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[tauri::command]
async fn toggle_radio(kind: String) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || win::system::toggle_radio(&kind))
        .await
        .map_err(|e| e.to_string())?
}

// ── Real System Tray Commands ────────────────────────────────────────────────

#[tauri::command]
async fn get_systray_items() -> Vec<TrayItem> {
    tauri::async_runtime::spawn_blocking(win::systray::get_systray_items)
        .await
        .unwrap_or_default()
}

#[tauri::command]
fn click_systray_item(
    id: String,
    button: String,
    double_click: bool,
    pid: u32,
    exe_path: String,
) -> Result<bool, String> {
    if win::systray::click_systray_item(&id, &button, double_click)? {
        return Ok(true);
    }
    if button == "left" {
        win::systray::activate_systray_item(pid, &exe_path)?;
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
fn activate_systray_item(pid: u32, exe_path: String) -> Result<(), String> {
    win::systray::activate_systray_item(pid, &exe_path)
}

#[tauri::command]
fn close_systray_item(pid: u32, exe_path: String) -> Result<(), String> {
    win::systray::close_systray_item(pid, &exe_path)
}

#[tauri::command]
fn open_native_tray_overflow() {
    win::systray::open_native_tray_overflow();
}

#[tauri::command]
fn quit_borda(app: AppHandle) {
    restore_windows_shell();
    app.exit(0);
}

// ── Event-Driven Background Shell Watcher ────────────────────────────────────

fn compute_should_dodge(snapshot: &WindowSnapshot, edge: Edge, monitor: &MonitorBounds) -> bool {
    if snapshot.has_maximized {
        return true;
    }
    let dodge_margin = (68.0 * monitor.scale_factor).round() as i32;
    let mon_right = monitor.x + monitor.width;
    let mon_bottom = monitor.y + monitor.height;

    let (band_l, band_t, band_r, band_b) = match edge {
        Edge::Top => (monitor.x, monitor.y, mon_right, monitor.y + dodge_margin),
        Edge::Bottom => (monitor.x, mon_bottom - dodge_margin, mon_right, mon_bottom),
        Edge::Left => (monitor.x, monitor.y, monitor.x + dodge_margin, mon_bottom),
        Edge::Right => (mon_right - dodge_margin, monitor.y, mon_right, mon_bottom),
    };

    for w in &snapshot.windows {
        if w.is_minimized || !w.on_primary_monitor {
            continue;
        }
        let [l, t, r, b] = w.rect;
        if l < band_r && r > band_l && t < band_b && b > band_t {
            return true;
        }
    }
    false
}

fn start_shell_watcher(
    app: AppHandle,
    hit_test: Arc<Mutex<HitTestState>>,
    hide_native: Arc<AtomicBool>,
    is_pill_mode: Arc<AtomicBool>,
    borda_hwnd: isize,
) {
    win::shell_hook::start_shell_event_hooks();

    std::thread::spawn(move || {
        let mut last_signature = String::new();
        let mut last_full_scan = Instant::now() - Duration::from_secs(1);
        let mut last_taskbar_guard = Instant::now();

        loop {
            // Wake every 60ms on WinEventHook/ShellHook notifications; debounce rapid event bursts
            // to max 1 scan / 100ms, with a light 1500ms periodic fallback to keep CPU near 0%.
            std::thread::sleep(Duration::from_millis(60));
            let dirty = win::shell_hook::take_windows_dirty();
            let elapsed = last_full_scan.elapsed();
            let should_scan = (dirty && elapsed >= Duration::from_millis(100))
                || elapsed >= Duration::from_millis(1500);

            if should_scan {
                last_full_scan = Instant::now();

                let (monitor, edge) = {
                    let ht = hit_test.lock();
                    (ht.monitor, ht.edge)
                };

                let snapshot = win::windows::enumerate_windows(borda_hwnd, &monitor);
                let should_dodge = compute_should_dodge(&snapshot, edge, &monitor);

                {
                    let mut ht = hit_test.lock();
                    ht.is_fullscreen = snapshot.is_fullscreen;
                    ht.should_dodge = should_dodge;
                }

                let mut sig = format!(
                    "{}:{}:{}:",
                    snapshot.foreground_hwnd, snapshot.is_fullscreen, snapshot.has_maximized
                );
                for w in &snapshot.windows {
                    sig.push_str(&format!(
                        "{}|{}|{}|{}|{}|{}|",
                        w.hwnd, w.app_id, w.title, w.is_active, w.is_flashing, w.is_minimized
                    ));
                }
                if sig != last_signature {
                    last_signature = sig;
                    let _ = app.emit("borda://windows", &snapshot);
                }
            }

            // Periodically check display/DPI changes, hidden native taskbar & topmost Z-order
            if last_taskbar_guard.elapsed() >= Duration::from_millis(900) {
                last_taskbar_guard = Instant::now();

                let (mut monitor, edge, is_fullscreen, floating_overlay) = {
                    let ht = hit_test.lock();
                    (ht.monitor, ht.edge, ht.is_fullscreen, ht.floating_overlay)
                };

                let fresh_mon = win::taskbar::get_primary_monitor_bounds(borda_hwnd);
                if !floating_overlay
                    && (fresh_mon.x != monitor.x
                        || fresh_mon.y != monitor.y
                        || fresh_mon.width != monitor.width
                        || fresh_mon.height != monitor.height
                        || (fresh_mon.scale_factor - monitor.scale_factor).abs() > 0.01)
                {
                    monitor = fresh_mon;
                    let (cx, cy, cw, ch) =
                        win::hit_test::position_canvas_for_edge(&app, borda_hwnd, edge, &monitor);
                    let mut ht = hit_test.lock();
                    ht.monitor = monitor;
                    ht.canvas_x = cx;
                    ht.canvas_y = cy;
                    ht.canvas_w = cw;
                    ht.canvas_h = ch;
                }

                if hide_native.load(Ordering::SeqCst) {
                    win::taskbar::ensure_native_taskbar_hidden();
                    if is_pill_mode.load(Ordering::SeqCst) {
                        win::taskbar::expand_work_area_full(&monitor);
                    } else {
                        let thickness_px =
                            docked_workarea_thickness_px(edge, monitor.scale_factor);
                        win::taskbar::apply_docked_work_area(edge, thickness_px, &monitor);
                    }
                }

                // Never cover native Windows Start Menu, Search, Quick Settings, or Alt+Tab
                // (but keep floating Command Palette visibly topmost even over fullscreen apps!)
                if (!is_fullscreen || floating_overlay)
                    && !win::windows::is_foreground_shell_overlay()
                {
                    win::hit_test::keep_topmost(borda_hwnd);
                }
            }
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_windows_shell();
        default_hook(info);
    }));

    unsafe {
        let _ = SetConsoleCtrlHandler(Some(console_ctrl_handler), BOOL(1));
    }

    let initial_cfg = config::load_or_create_config();
    let monitor = win::taskbar::get_primary_monitor_bounds(0);
    let hit_test_state = Arc::new(Mutex::new(HitTestState::new(0, monitor)));
    let hide_native = Arc::new(AtomicBool::new(initial_cfg.hide_native_taskbar));
    let is_pill_mode = Arc::new(AtomicBool::new(initial_cfg.mode == BarMode::Pill));

    let app_state = AppState {
        config: Mutex::new(initial_cfg.clone()),
        hit_test: Arc::clone(&hit_test_state),
        borda_hwnd: AtomicIsize::new(0),
        hide_native_taskbar: Arc::clone(&hide_native),
        is_pill_mode: Arc::clone(&is_pill_mode),
    };

    let app = tauri::Builder::default()
        .manage(app_state)
        .setup(move |app| {
            let main_win = app
                .get_webview_window("main")
                .expect("main window not found");

            let hwnd_val = main_win.hwnd().map(|h| h.0 as isize).unwrap_or(0);
            let state = app.state::<AppState>();
            state.borda_hwnd.store(hwnd_val, Ordering::SeqCst);
            state.hit_test.lock().borda_hwnd = hwnd_val;

            let (autostart, override_hotkeys, launcher_enabled, clipboard_enabled) = {
                let c = state.config.lock();
                (
                    c.autostart,
                    c.override_hotkeys,
                    c.launcher_enabled,
                    c.clipboard_history_enabled,
                )
            };
            let _ = config::apply_autostart(autostart);

            apply_shell_layout(app.handle(), &state);

            win::launcher::prewarm_index_async();
            win::clipboard::start_clipboard_listener(app.handle().clone(), clipboard_enabled);
            win::hotkeys::start_hotkey_hook(
                app.handle().clone(),
                hwnd_val,
                override_hotkeys,
                launcher_enabled,
                clipboard_enabled,
            );
            win::hit_test::start_hit_test_loop(app.handle().clone(), Arc::clone(&state.hit_test));
            start_shell_watcher(
                app.handle().clone(),
                Arc::clone(&state.hit_test),
                Arc::clone(&state.hide_native_taskbar),
                Arc::clone(&state.is_pill_mode),
                hwnd_val,
            );

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            get_config_path_str,
            reset_config,
            update_config,
            pin_app,
            unpin_app,
            reorder_pinned_apps,
            open_settings_window,
            get_monitor_bounds,
            report_interactive_rects,
            get_launcher_items,
            get_launcher_icon,
            record_app_usage,
            get_clipboard_history,
            paste_clipboard_item,
            toggle_pin_clipboard_item,
            delete_clipboard_item,
            clear_clipboard_history,
            set_launcher_window_mode,
            get_windows_snapshot,
            focus_or_toggle_window,
            focus_window,
            close_window,
            launch_app,
            launch_app_elevated,
            get_window_thumbnail,
            get_audio_state,
            set_master_volume,
            set_master_mute,
            set_app_volume,
            set_app_mute,
            set_default_audio_device,
            get_media_state,
            media_command,
            get_notifications,
            dismiss_notification,
            activate_notification,
            clear_all_notifications,
            get_network_state,
            open_network_settings,
            get_wifi_networks,
            connect_wifi,
            disconnect_wifi,
            get_system_overview,
            set_brightness,
            power_action,
            open_ms_settings,
            open_task_manager,
            open_external_url,
            get_app_version,
            toggle_radio,
            get_systray_items,
            click_systray_item,
            activate_systray_item,
            close_systray_item,
            open_native_tray_overflow,
            quit_borda,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Borda");

    app.run(|_app_handle, event| {
        if let RunEvent::Exit = event {
            win::hotkeys::shutdown_hotkey_hook();
            restore_windows_shell();
        }
    });
}

pub fn run_hotkey_helper() {
    win::hotkeys::run_hotkey_helper_from_args();
}
