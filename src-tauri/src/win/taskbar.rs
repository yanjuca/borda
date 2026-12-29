use crate::config::Edge;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE,
    ABM_SETPOS, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowExW, FindWindowW,
    RegisterClassW, ShowWindow, SW_HIDE, SW_SHOW, WM_USER, WNDCLASSW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_POPUP,
};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorBounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub work_x: i32,
    pub work_y: i32,
    pub work_width: i32,
    pub work_height: i32,
    pub scale_factor: f64,
}

pub fn get_primary_monitor_bounds() -> MonitorBounds {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let dpi = GetDpiForSystem();
        let scale_factor = if dpi > 0 { dpi as f64 / 96.0 } else { 1.0 };

        if GetMonitorInfoW(hmon, &mut info).as_bool() {
            let r = info.rcMonitor;
            let w = info.rcWork;
            return MonitorBounds {
                x: r.left,
                y: r.top,
                width: r.right - r.left,
                height: r.bottom - r.top,
                work_x: w.left,
                work_y: w.top,
                work_width: w.right - w.left,
                work_height: w.bottom - w.top,
                scale_factor,
            };
        }

        MonitorBounds {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            work_x: 0,
            work_y: 0,
            work_width: 1920,
            work_height: 1080,
            scale_factor,
        }
    }
}

fn wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn set_native_taskbar_visible(visible: bool) {
    let cmd = if visible { SW_SHOW } else { SW_HIDE };
    let primary_cls = wide_null("Shell_TrayWnd");
    let secondary_cls = wide_null("Shell_SecondaryTrayWnd");

    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR(primary_cls.as_ptr()), PCWSTR::null()) {
            if !hwnd.is_invalid() {
                let _ = ShowWindow(hwnd, cmd);
            }
        }

        let mut prev = HWND::default();
        loop {
            match FindWindowExW(
                HWND::default(),
                prev,
                PCWSTR(secondary_cls.as_ptr()),
                PCWSTR::null(),
            ) {
                Ok(hwnd) if !hwnd.is_invalid() => {
                    let _ = ShowWindow(hwnd, cmd);
                    prev = hwnd;
                }
                _ => break,
            }
        }
    }
}

pub fn ensure_native_taskbar_hidden() {
    set_native_taskbar_visible(false);
}

pub struct AppBarState {
    helper_hwnd: isize,
    registered: bool,
}

static APPBAR: Mutex<AppBarState> = Mutex::new(AppBarState {
    helper_hwnd: 0,
    registered: false,
});

unsafe extern "system" fn appbar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn get_or_create_helper_hwnd(state: &mut AppBarState) -> Option<HWND> {
    if state.helper_hwnd != 0 {
        return Some(HWND(state.helper_hwnd as *mut std::ffi::c_void));
    }

    unsafe {
        let hinstance = GetModuleHandleW(None).ok()?;
        let cls_name = wide_null("BordaAppBarHelperClass");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(appbar_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(cls_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            PCWSTR(cls_name.as_ptr()),
            PCWSTR(wide_null("BordaAppBarHelper").as_ptr()),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            hinstance,
            None,
        )
        .ok()?;

        state.helper_hwnd = hwnd.0 as isize;
        Some(hwnd)
    }
}

/// Reserves screen work area on the given edge for Docked mode (physical pixels).
pub fn reserve_appbar(edge: Edge, thickness_px: i32, monitor: &MonitorBounds) {
    let mut state = APPBAR.lock();
    let Some(hwnd) = get_or_create_helper_hwnd(&mut state) else {
        return;
    };

    unsafe {
        if !state.registered {
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: hwnd,
                uCallbackMessage: WM_USER + 101,
                ..Default::default()
            };
            SHAppBarMessage(ABM_NEW, &mut abd);
            state.registered = true;
        }

        let (u_edge, rect) = match edge {
            Edge::Top => (
                ABE_TOP,
                RECT {
                    left: monitor.x,
                    top: monitor.y,
                    right: monitor.x + monitor.width,
                    bottom: monitor.y + thickness_px,
                },
            ),
            Edge::Bottom => (
                ABE_BOTTOM,
                RECT {
                    left: monitor.x,
                    top: monitor.y + monitor.height - thickness_px,
                    right: monitor.x + monitor.width,
                    bottom: monitor.y + monitor.height,
                },
            ),
            Edge::Left => (
                ABE_LEFT,
                RECT {
                    left: monitor.x,
                    top: monitor.y,
                    right: monitor.x + thickness_px,
                    bottom: monitor.y + monitor.height,
                },
            ),
            Edge::Right => (
                ABE_RIGHT,
                RECT {
                    left: monitor.x + monitor.width - thickness_px,
                    top: monitor.y,
                    right: monitor.x + monitor.width,
                    bottom: monitor.y + monitor.height,
                },
            ),
        };

        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            uEdge: u_edge,
            rc: rect,
            ..Default::default()
        };

        SHAppBarMessage(ABM_QUERYPOS, &mut abd);
        // Re-enforce exact requested thickness after QUERYPOS
        match edge {
            Edge::Top => abd.rc.bottom = abd.rc.top + thickness_px,
            Edge::Bottom => abd.rc.top = abd.rc.bottom - thickness_px,
            Edge::Left => abd.rc.right = abd.rc.left + thickness_px,
            Edge::Right => abd.rc.left = abd.rc.right - thickness_px,
        }
        SHAppBarMessage(ABM_SETPOS, &mut abd);
    }
}

pub fn release_appbar() {
    let mut state = APPBAR.lock();
    if state.registered && state.helper_hwnd != 0 {
        unsafe {
            let hwnd = HWND(state.helper_hwnd as *mut std::ffi::c_void);
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: hwnd,
                ..Default::default()
            };
            SHAppBarMessage(ABM_REMOVE, &mut abd);
        }
        state.registered = false;
    }
    if state.helper_hwnd != 0 {
        unsafe {
            let hwnd = HWND(state.helper_hwnd as *mut std::ffi::c_void);
            let _ = DestroyWindow(hwnd);
        }
        state.helper_hwnd = 0;
    }
}
