use crate::config::{BarMode, Edge};
use crate::win::taskbar::MonitorBounds;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, HWND_TOPMOST,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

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
            canvas_h: 440,
            edge: Edge::Bottom,
            mode: BarMode::Pill,
            intellihide: true,
            hide_in_fullscreen: true,
            is_fullscreen: false,
            should_dodge: false,
            has_open_panel: false,
            interactive_rects: Vec::new(),
            currently_visible: true,
            click_through: false,
        }
    }
}

pub fn apply_window_ex_styles(hwnd_val: isize, click_through: bool) {
    if hwnd_val == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        ex |= WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0;
        if click_through {
            ex |= WS_EX_TRANSPARENT.0;
        } else {
            ex &= !WS_EX_TRANSPARENT.0;
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
    }
}

pub fn position_canvas_for_edge(
    hwnd_val: isize,
    edge: Edge,
    monitor: &MonitorBounds,
) -> (i32, i32, i32, i32) {
    let canvas_depth = (460.0 * monitor.scale_factor).round() as i32;
    let (x, y, w, h) = match edge {
        Edge::Top => (monitor.x, monitor.y, monitor.width, canvas_depth.min(monitor.height)),
        Edge::Bottom => {
            let h = canvas_depth.min(monitor.height);
            (monitor.x, monitor.y + monitor.height - h, monitor.width, h)
        }
        Edge::Left => (monitor.x, monitor.y, canvas_depth.min(monitor.width), monitor.height),
        Edge::Right => {
            let w = canvas_depth.min(monitor.width);
            (monitor.x + monitor.width - w, monitor.y, w, monitor.height)
        }
    };

    if hwnd_val != 0 {
        unsafe {
            let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
        }
    }

    (x, y, w, h)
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
        let mut revealed_by_bump = false;

        loop {
            std::thread::sleep(Duration::from_millis(20));

            let mut pt = POINT::default();
            let got_cursor = unsafe { GetCursorPos(&mut pt).is_ok() };
            if !got_cursor {
                continue;
            }

            let mut emit_vis: Option<VisibilityPayload> = None;
            let mut apply_ct: Option<(isize, bool)> = None;

            {
                let mut st = state.lock();
                let mon = st.monitor;
                let scale = mon.scale_factor.max(0.5);

                // Local CSS logical coordinates inside the Tauri canvas
                let local_x = (pt.x - st.canvas_x) as f64 / scale;
                let local_y = (pt.y - st.canvas_y) as f64 / scale;

                let pad = if st.has_open_panel { 10.0 } else { 6.0 };
                let inside_interactive = st.interactive_rects.iter().any(|r| {
                    r.width > 1.0
                        && r.height > 1.0
                        && local_x >= r.x - pad
                        && local_x <= r.x + r.width + pad
                        && local_y >= r.y - pad
                        && local_y <= r.y + r.height + pad
                });

                // Check if cursor is brushing the active screen edge ("atritozinho")
                let on_edge = match st.edge {
                    Edge::Top => pt.y <= mon.y + 2,
                    Edge::Bottom => pt.y >= mon.y + mon.height - 3,
                    Edge::Left => pt.x <= mon.x + 2,
                    Edge::Right => pt.x >= mon.x + mon.width - 3,
                };

                // Compute desired visibility
                let desired_visible = if st.is_fullscreen && st.hide_in_fullscreen {
                    edge_bump_since = None;
                    leave_since = None;
                    revealed_by_bump = false;
                    false
                } else if st.mode == BarMode::Docked || !st.intellihide {
                    edge_bump_since = None;
                    leave_since = None;
                    revealed_by_bump = false;
                    true
                } else if !st.should_dodge {
                    // Desktop clear / no overlapping window
                    edge_bump_since = None;
                    leave_since = None;
                    revealed_by_bump = false;
                    true
                } else {
                    // Pill mode + Intellihide + window is maximized/overlapping
                    if st.has_open_panel {
                        leave_since = None;
                        true
                    } else if st.currently_visible {
                        if inside_interactive || on_edge {
                            leave_since = None;
                            true
                        } else {
                            let since = leave_since.get_or_insert_with(Instant::now);
                            if since.elapsed() >= Duration::from_millis(320) {
                                revealed_by_bump = false;
                                false
                            } else {
                                true
                            }
                        }
                    } else {
                        // Currently hidden: require a deliberate ~75ms edge brush ("atritozinho")
                        if on_edge {
                            let since = edge_bump_since.get_or_insert_with(Instant::now);
                            if since.elapsed() >= Duration::from_millis(75) {
                                revealed_by_bump = true;
                                leave_since = None;
                                true
                            } else {
                                false
                            }
                        } else {
                            edge_bump_since = None;
                            revealed_by_bump
                        }
                    }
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

                let desired_click_through = !st.currently_visible || !inside_interactive;
                if desired_click_through != st.click_through {
                    st.click_through = desired_click_through;
                    apply_ct = Some((st.borda_hwnd, desired_click_through));
                }
            }

            if let Some((hwnd, ct)) = apply_ct {
                apply_window_ex_styles(hwnd, ct);
            }
            if let Some(payload) = emit_vis {
                let _ = app.emit("borda://visibility", payload);
            }
        }
    });
}
