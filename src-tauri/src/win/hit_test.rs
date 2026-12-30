use crate::config::{BarMode, Edge};
use crate::win::taskbar::MonitorBounds;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, IsWindow,
    SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_EX_NOACTIVATE,
};

static PREV_FOREGROUND_HWND: AtomicIsize = AtomicIsize::new(0);

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RectF {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisibilityPayload {
    pub visible: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DragHoverPayload {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone)]
pub struct HitTestState {
    pub borda_hwnd: isize,
    pub monitor: MonitorBounds,
    pub canvas_x: i32,
    pub canvas_y: i32,
    pub canvas_w: i32,
    pub canvas_h: i32,
    pub edge: Edge,
    pub mode: BarMode,
    pub intellihide: bool,
    pub hide_in_fullscreen: bool,
    pub is_fullscreen: bool,
    pub should_dodge: bool,
    pub has_open_panel: bool,
    pub floating_overlay: bool,
    pub panel_opened_at: Option<Instant>,
    pub interactive_rects: Vec<RectF>,
    pub currently_visible: bool,
    pub click_through: bool,
}

impl HitTestState {
    pub fn new(borda_hwnd: isize, monitor: MonitorBounds) -> Self {
        Self {
            borda_hwnd,
            monitor,
            canvas_x: monitor.x,
            canvas_y: monitor.y,
            canvas_w: monitor.width,
            canvas_h: 460,
            edge: Edge::Bottom,
            mode: BarMode::Pill,
            intellihide: true,
            hide_in_fullscreen: true,
            is_fullscreen: false,
            should_dodge: false,
            has_open_panel: false,
            floating_overlay: false,
            panel_opened_at: None,
            interactive_rects: Vec::new(),
            currently_visible: true,
            click_through: true,
        }
    }
}

pub fn set_click_through(app: &AppHandle, ignore_cursor: bool) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_ignore_cursor_events(ignore_cursor);
    }
}

pub fn compute_canvas_for_edge(edge: Edge, monitor: &MonitorBounds) -> (i32, i32, i32, i32) {
    let vertical_depth = (540.0 * monitor.scale_factor).round() as i32;
    let horizontal_depth = (530.0 * monitor.scale_factor).round() as i32;
    match edge {
        Edge::Top => (
            monitor.x,
            monitor.y,
            monitor.width,
            horizontal_depth.min(monitor.height),
        ),
        Edge::Bottom => {
            let h = horizontal_depth.min(monitor.height);
            (monitor.x, monitor.y + monitor.height - h, monitor.width, h)
        }
        Edge::Left => (
            monitor.x,
            monitor.y,
            vertical_depth.min(monitor.width),
            monitor.height,
        ),
        Edge::Right => {
            let w = vertical_depth.min(monitor.width);
            (monitor.x + monitor.width - w, monitor.y, w, monitor.height)
        }
    }
}

pub fn position_canvas_rect(
    app: &AppHandle,
    hwnd_val: isize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) {
    // Resize & position via Tauri WebviewWindow first so Tao & WebView2 controller bounds
    // match exact physical pixels (prevents bottom/edge gaps on 125%/150%/175% DPI scaling).
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_size(tauri::Size::Physical(tauri::PhysicalSize::new(
            w.max(1) as u32,
            h.max(1) as u32,
        )));
        let _ = win.set_position(tauri::Position::Physical(tauri::PhysicalPosition::new(
            x, y,
        )));
    }

    if hwnd_val != 0 {
        unsafe {
            let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
        }
    }
}

pub fn position_canvas_for_edge(
    app: &AppHandle,
    hwnd_val: isize,
    edge: Edge,
    monitor: &MonitorBounds,
) -> (i32, i32, i32, i32) {
    let (x, y, w, h) = compute_canvas_for_edge(edge, monitor);
    position_canvas_rect(app, hwnd_val, x, y, w, h);
    (x, y, w, h)
}

/// Temporarily toggles `WS_EX_NOACTIVATE` on Borda's main HWND so the Command Palette
/// can accept real keyboard input without spawning a second WebView2 renderer process.
pub fn set_window_focusable(hwnd_val: isize, focusable: bool, restore_prev_focus: bool) {
    if hwnd_val == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if focusable {
            let fg = GetForegroundWindow();
            if !fg.is_invalid() && fg.0 as isize != hwnd_val {
                PREV_FOREGROUND_HWND.store(fg.0 as isize, Ordering::Release);
            }
            let next_ex = ex & !(WS_EX_NOACTIVATE.0 as isize);
            if next_ex != ex {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next_ex);
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
                );
            }
            crate::win::windows::focus_window(hwnd_val as u64);
        } else {
            let next_ex = ex | (WS_EX_NOACTIVATE.0 as isize);
            if next_ex != ex {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next_ex);
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE,
                );
            }
            let prev = PREV_FOREGROUND_HWND.swap(0, Ordering::AcqRel);
            if restore_prev_focus && prev != 0 && prev != hwnd_val {
                let fg = GetForegroundWindow();
                let prev_hwnd = HWND(prev as *mut std::ffi::c_void);
                if fg == hwnd && IsWindow(prev_hwnd).as_bool() {
                    crate::win::windows::focus_window(prev as u64);
                }
            }
        }
    }
}

pub fn keep_topmost(hwnd_val: isize) {
    if hwnd_val == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        );
    }
}

pub fn start_hit_test_loop(app: AppHandle, state: Arc<Mutex<HitTestState>>) {
    std::thread::spawn(move || {
        let mut edge_bump_since: Option<Instant> = None;
        let mut leave_since: Option<Instant> = None;
        let mut was_mouse_down = false;
        let mut was_esc_down = false;
        let mut dragging_inside = false;
        let mut tick_count: u32 = 0;

        // External file/object drag-hover-to-focus (native Windows taskbar behavior)
        let mut ext_drag_hover_since: Option<Instant> = None;
        let mut ext_drag_anchor: (f64, f64) = (0.0, 0.0);
        let mut ext_drag_last_fired: Option<Instant> = None;

        // Start fully click-through so desktop is immediately clickable until cursor enters pill
        set_click_through(&app, true);

        loop {
            std::thread::sleep(Duration::from_millis(24));
            tick_count = tick_count.wrapping_add(1);

            let mut pt = POINT::default();
            if unsafe { GetCursorPos(&mut pt).is_err() } {
                continue;
            }

            let lbutton_down = unsafe { (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0 };
            let rbutton_down = unsafe { (GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000) != 0 };
            let mouse_down = lbutton_down || rbutton_down;
            let esc_down = unsafe { (GetAsyncKeyState(VK_ESCAPE.0 as i32) as u16 & 0x8000) != 0 };

            let just_clicked = mouse_down && !was_mouse_down;
            let just_pressed_esc = esc_down && !was_esc_down;
            was_mouse_down = mouse_down;
            was_esc_down = esc_down;

            if !mouse_down {
                dragging_inside = false;
                ext_drag_hover_since = None;
                ext_drag_last_fired = None;
            }

            let mut emit_vis: Option<VisibilityPayload> = None;
            let mut emit_dismiss = false;
            let mut emit_drag_hover: Option<DragHoverPayload> = None;
            let mut apply_ct: Option<bool> = None;

            {
                let mut st = state.lock();
                let mon = st.monitor;
                let scale = mon.scale_factor.max(0.5);

                // Periodically self-heal HWND bounds against Windows SPI_SETWORKAREA pushes (~every 240ms)
                let mut actual_x = st.canvas_x;
                let mut actual_y = st.canvas_y;
                if st.borda_hwnd != 0 && (tick_count % 10 == 0) {
                    let hwnd = HWND(st.borda_hwnd as *mut std::ffi::c_void);
                    let mut wr = RECT::default();
                    if unsafe { GetWindowRect(hwnd, &mut wr).is_ok() } {
                        let wr_w = wr.right - wr.left;
                        let wr_h = wr.bottom - wr.top;
                        if wr.left != st.canvas_x
                            || wr.top != st.canvas_y
                            || wr_w != st.canvas_w
                            || wr_h != st.canvas_h
                        {
                            unsafe {
                                let _ = SetWindowPos(
                                    hwnd,
                                    HWND_TOPMOST,
                                    st.canvas_x,
                                    st.canvas_y,
                                    st.canvas_w,
                                    st.canvas_h,
                                    SWP_NOACTIVATE,
                                );
                                if GetWindowRect(hwnd, &mut wr).is_ok() {
                                    actual_x = wr.left;
                                    actual_y = wr.top;
                                }
                            }
                        } else {
                            actual_x = wr.left;
                            actual_y = wr.top;
                        }
                    }
                }

                let local_x = (pt.x - actual_x) as f64 / scale;
                let local_y = (pt.y - actual_y) as f64 / scale;

                let click_pad = 3.0;
                let inside_click = st.interactive_rects.iter().any(|r| {
                    r.width > 1.0
                        && r.height > 1.0
                        && local_x >= r.x - click_pad
                        && local_x <= r.x + r.width + click_pad
                        && local_y >= r.y - click_pad
                        && local_y <= r.y + r.height + click_pad
                });

                // Keep pointer capture intact while dragging a slider or dock item!
                if just_clicked && inside_click && (st.currently_visible || st.floating_overlay) {
                    dragging_inside = true;
                }

                // External drag (user holding LBUTTON from another app, e.g. dragging a file over Borda)
                let external_drag = lbutton_down && !dragging_inside;
                if external_drag && inside_click && st.currently_visible {
                    let moved_far = (local_x - ext_drag_anchor.0).abs() > 14.0
                        || (local_y - ext_drag_anchor.1).abs() > 14.0;
                    if ext_drag_hover_since.is_none() || moved_far {
                        ext_drag_hover_since = Some(Instant::now());
                        ext_drag_anchor = (local_x, local_y);
                    } else if let Some(since) = ext_drag_hover_since {
                        let cooldown_ok = ext_drag_last_fired
                            .map(|t| t.elapsed() >= Duration::from_millis(650))
                            .unwrap_or(true);
                        if since.elapsed() >= Duration::from_millis(420) && cooldown_ok {
                            ext_drag_last_fired = Some(Instant::now());
                            emit_drag_hover = Some(DragHoverPayload {
                                x: local_x,
                                y: local_y,
                            });
                        }
                    }
                } else {
                    ext_drag_hover_since = None;
                }

                let hover_pad = 18.0;
                let inside_hover_zone = st.interactive_rects.iter().any(|r| {
                    r.width > 1.0
                        && r.height > 1.0
                        && local_x >= r.x - hover_pad
                        && local_x <= r.x + r.width + hover_pad
                        && local_y >= r.y - hover_pad
                        && local_y <= r.y + r.height + hover_pad
                });

                // Dismiss open panel on Escape or outside click (after a 160ms grace window so opening click never self-dismisses)
                if st.has_open_panel {
                    let grace_elapsed = st
                        .panel_opened_at
                        .map(|t| t.elapsed() >= Duration::from_millis(160))
                        .unwrap_or(true);
                    if just_pressed_esc || (!inside_click && just_clicked && grace_elapsed) {
                        emit_dismiss = true;
                    }
                }

                // 2D multi-monitor-safe edge friction detection ("atritozinho")
                let within_x = pt.x >= mon.x && pt.x < mon.x + mon.width;
                let within_y = pt.y >= mon.y && pt.y < mon.y + mon.height;
                let on_edge = match st.edge {
                    Edge::Top => within_x && pt.y >= mon.y && pt.y <= mon.y + 2,
                    Edge::Bottom => {
                        within_x && pt.y <= mon.y + mon.height && pt.y >= mon.y + mon.height - 3
                    }
                    Edge::Left => within_y && pt.x >= mon.x && pt.x <= mon.x + 2,
                    Edge::Right => {
                        within_y && pt.x <= mon.x + mon.width && pt.x >= mon.x + mon.width - 3
                    }
                };

                if !st.floating_overlay {
                    let desired_visible = if st.is_fullscreen && st.hide_in_fullscreen {
                        edge_bump_since = None;
                        leave_since = None;
                        false
                    } else if st.mode == BarMode::Docked || !st.intellihide {
                        edge_bump_since = None;
                        leave_since = None;
                        true
                    } else if !st.should_dodge {
                        edge_bump_since = None;
                        leave_since = None;
                        true
                    } else if st.has_open_panel || dragging_inside {
                        leave_since = None;
                        true
                    } else if st.currently_visible {
                        if inside_hover_zone || on_edge {
                            leave_since = None;
                            true
                        } else {
                            let since = leave_since.get_or_insert_with(Instant::now);
                            since.elapsed() < Duration::from_millis(450)
                        }
                    } else if on_edge {
                        let since = edge_bump_since.get_or_insert_with(Instant::now);
                        if since.elapsed() >= Duration::from_millis(80) {
                            leave_since = None;
                            true
                        } else {
                            false
                        }
                    } else {
                        edge_bump_since = None;
                        false
                    };

                    if desired_visible != st.currently_visible {
                        st.currently_visible = desired_visible;
                        let reason = if st.is_fullscreen && st.hide_in_fullscreen {
                            "fullscreen"
                        } else if desired_visible {
                            "active"
                        } else {
                            "intellihide"
                        };
                        emit_vis = Some(VisibilityPayload {
                            visible: desired_visible,
                            reason: reason.to_string(),
                        });
                    }
                }

                // Stay click-through during external OS drags so Windows OLE drag-and-drop never cancels!
                let desired_click_through = if st.floating_overlay {
                    external_drag || (!inside_click && !dragging_inside)
                } else {
                    !st.currently_visible || external_drag || (!inside_click && !dragging_inside)
                };
                if desired_click_through != st.click_through {
                    st.click_through = desired_click_through;
                    apply_ct = Some(desired_click_through);
                }
            }

            if let Some(ct) = apply_ct {
                set_click_through(&app, ct);
            }
            if let Some(payload) = emit_drag_hover {
                let _ = app.emit("borda://external-drag-hover", payload);
            }
            if emit_dismiss {
                let _ = app.emit("borda://dismiss", ());
            }
            if let Some(payload) = emit_vis {
                let _ = app.emit("borda://visibility", payload);
            }
        }
    });
}
