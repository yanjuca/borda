mod config;
mod win;

use config::{BarMode, BordaConfig, Edge, PinnedApp};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};
use win::audio::AudioState;
use win::hit_test::{HitTestState, RectF};
use win::network::NetworkState;
use win::systray::TrayItem;
use win::taskbar::MonitorBounds;
use win::windows::WindowSnapshot;
use windows::Win32::Foundation::BOOL;
use windows::Win32::System::Console::SetConsoleCtrlHandler;

const DOCKED_THICKNESS_HORIZONTAL: f64 = 46.0;
const DOCKED_THICKNESS_VERTICAL: f64 = 50.0;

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

fn apply_shell_layout(state: &AppState) {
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

    match cfg.mode {
        BarMode::Docked => {
            let thickness_px =
                (docked_thickness_logical(cfg.edge) * monitor.scale_factor).round() as i32;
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

    let (cx, cy, cw, ch) = win::hit_test::position_canvas_for_edge(hwnd, cfg.edge, &monitor);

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
}

/// Lock-safe cleanup: shows native Windows taskbar FIRST (no locks needed),
/// then releases AppBar and restores work area.
fn restore_windows_shell() {
    win::taskbar::set_native_taskbar_visible(true);
    win::taskbar::release_appbar();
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

    if layout_changed {
        apply_shell_layout(&state);
    } else {
        // Lightweight update — never spam AppBar/SPI_SETWORKAREA when dragging sliders!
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

// ── Window Management Commands ───────────────────────────────────────────────

#[tauri::command]
fn get_windows_snapshot(state: State<'_, AppState>) -> WindowSnapshot {
    let hwnd = state.borda_hwnd.load(Ordering::SeqCst);
    let monitor = state.hit_test.lock().monitor;
    win::windows::enumerate_windows(hwnd, &monitor)
}

#[tauri::command]
fn focus_or_toggle_window(hwnd: u64, allow_minimize: bool) {
    win::windows::focus_or_toggle_window(hwnd, allow_minimize);
}

#[tauri::command]
fn focus_window(hwnd: u64) {
    win::windows::focus_window(hwnd);
}

#[tauri::command]
fn close_window(hwnd: u64) {
    win::windows::close_window(hwnd);
}

#[tauri::command]
fn launch_app(exe_path: String, args: Option<String>) -> Result<(), String> {
    win::windows::launch_app(&exe_path, args.as_deref())
}

// ── Audio Commands ───────────────────────────────────────────────────────────

#[tauri::command]
fn get_audio_state() -> Result<AudioState, String> {
    win::audio::get_audio_state()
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

// ── Network Commands ─────────────────────────────────────────────────────────

#[tauri::command]
fn get_network_state() -> NetworkState {
    win::network::get_network_state()
}

#[tauri::command]
fn open_network_settings() {
    win::network::open_network_settings();
}

// ── System Tray Commands ─────────────────────────────────────────────────────

#[tauri::command]
fn get_systray_items() -> Vec<TrayItem> {
    win::systray::get_systray_items()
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

// ── Background Shell Watcher ─────────────────────────────────────────────────

/// 2D multi-monitor-safe dodge check: only triggers when a visible window on the primary
/// monitor actually intersects Borda's edge band in BOTH X and Y.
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
    std::thread::spawn(move || {
        let mut last_signature = String::new();
        let mut last_taskbar_guard = Instant::now();

        loop {
            std::thread::sleep(Duration::from_millis(220));

            let (mut monitor, edge) = {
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
                    "{}|{}|{}|{}|{}|",
                    w.hwnd, w.app_id, w.title, w.is_active, w.is_minimized
                ));
            }
            if sig != last_signature {
                last_signature = sig;
                let _ = app.emit("borda://windows", &snapshot);
            }

            // Periodically check display/DPI changes, hidden native taskbar & topmost Z-order
            if last_taskbar_guard.elapsed() >= Duration::from_millis(900) {
                last_taskbar_guard = Instant::now();

                let fresh_mon = win::taskbar::get_primary_monitor_bounds(borda_hwnd);
                if fresh_mon.x != monitor.x
                    || fresh_mon.y != monitor.y
                    || fresh_mon.width != monitor.width
                    || fresh_mon.height != monitor.height
                    || (fresh_mon.scale_factor - monitor.scale_factor).abs() > 0.01
                {
                    monitor = fresh_mon;
                    let (cx, cy, cw, ch) =
                        win::hit_test::position_canvas_for_edge(borda_hwnd, edge, &monitor);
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
                    }
                }

                // Never cover native Windows Start Menu, Search, Quick Settings, or Alt+Tab
                if !snapshot.is_fullscreen && !win::windows::is_foreground_shell_overlay() {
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

            let autostart = state.config.lock().autostart;
            let _ = config::apply_autostart(autostart);

            apply_shell_layout(&state);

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
            update_config,
            pin_app,
            unpin_app,
            reorder_pinned_apps,
            get_monitor_bounds,
            report_interactive_rects,
            get_windows_snapshot,
            focus_or_toggle_window,
            focus_window,
            close_window,
            launch_app,
            get_audio_state,
            set_master_volume,
            set_master_mute,
            set_app_volume,
            set_app_mute,
            set_default_audio_device,
            get_network_state,
            open_network_settings,
            get_systray_items,
            activate_systray_item,
            close_systray_item,
            open_native_tray_overflow,
            quit_borda,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Borda");

    app.run(|_app_handle, event| {
        if let RunEvent::Exit = event {
            restore_windows_shell();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_windows_subsystems() {
        let mon = win::taskbar::get_primary_monitor_bounds(0);
        println!(
            "Monitor: {}x{} work={}x{} scale={}",
            mon.width, mon.height, mon.work_width, mon.work_height, mon.scale_factor
        );
        assert!(mon.width > 0 && mon.height > 0);

        let snap = win::windows::enumerate_windows(0, &mon);
        println!(
            "Windows: count={} fullscreen={} maximized={} fg={}",
            snap.windows.len(),
            snap.is_fullscreen,
            snap.has_maximized,
            snap.foreground_hwnd
        );
        for w in &snap.windows {
            println!(
                "  - [{}] '{}' hwnd={} zoom={} min={} primary={} icon={}",
                w.app_name,
                w.title,
                w.hwnd,
                w.is_maximized,
                w.is_minimized,
                w.on_primary_monitor,
                w.icon_data_url.is_some()
            );
        }

        let audio = win::audio::get_audio_state().expect("WASAPI audio state should succeed");
        println!(
            "Audio: vol={:.0}% muted={} default='{}' devices={} sessions={}",
            audio.master_volume * 100.0,
            audio.master_muted,
            audio.default_device_name,
            audio.devices.len(),
            audio.sessions.len()
        );

        let net = win::network::get_network_state();
        println!(
            "Network: connected={} type={} adapter='{}' ipv4={} speed={}Mbps",
            net.connected, net.connection_type, net.adapter_name, net.ipv4, net.link_speed_mbps
        );

        let tray = win::systray::get_systray_items();
        println!("System Tray items: {}", tray.len());
    }
}
