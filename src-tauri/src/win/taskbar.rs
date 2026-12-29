use crate::config::Edge;
use once_cell::sync::OnceCell;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, HMONITOR, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForSystem, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETSTATE, ABM_NEW, ABM_QUERYPOS,
    ABM_REMOVE, ABM_SETPOS, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowExW,
    GetClassNameW, GetMessageW, GetWindowRect, GetWindowThreadProcessId, IsWindow,
    IsWindowVisible, PostMessageW, RegisterClassW, SetWindowPos, ShowWindow, ShowWindowAsync,
    SystemParametersInfoW, TranslateMessage, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW,
    EVENT_OBJECT_UNCLOAKED, MSG, OBJID_WINDOW, SPIF_SENDCHANGE, SPI_GETWORKAREA, SPI_SETWORKAREA,
    SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP,
    WM_USER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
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

static ORIGINAL_WORK_AREA: Mutex<Option<RECT>> = Mutex::new(None);
static ORIGINAL_TASKBAR_STATE: Mutex<Option<usize>> = Mutex::new(None);
static APPBAR_HELPER_HWND: AtomicIsize = AtomicIsize::new(0);
static EXPLORER_TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static SUPPRESS_NATIVE_TASKBAR: AtomicBool = AtomicBool::new(false);
static SUPPRESSOR_STARTED: AtomicBool = AtomicBool::new(false);

fn wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn primary_hmonitor() -> HMONITOR {
    unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) }
}

/// Finds Explorer's real `Shell_TrayWnd`, strictly skipping Borda's own proxy window.
pub fn find_explorer_tray_hwnd() -> HWND {
    let cached = EXPLORER_TRAY_HWND.load(Ordering::SeqCst);
    if cached != 0 {
        let h = HWND(cached as *mut std::ffi::c_void);
        if unsafe { IsWindow(h).as_bool() } {
            return h;
        }
    }

    let cls = wide_null("Shell_TrayWnd");
    let my_pid = std::process::id();
    unsafe {
        let mut prev = HWND::default();
        loop {
            match FindWindowExW(HWND::default(), prev, PCWSTR(cls.as_ptr()), PCWSTR::null()) {
                Ok(hwnd) if !hwnd.is_invalid() => {
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(hwnd, Some(&mut pid));
                    if pid != my_pid {
                        EXPLORER_TRAY_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
                        return hwnd;
                    }
                    prev = hwnd;
                }
                _ => break,
            }
        }
    }
    HWND::default()
}

fn save_original_taskbar_state_once() {
    let mut guard = ORIGINAL_TASKBAR_STATE.lock();
    if guard.is_some() {
        return;
    }
    let explorer = find_explorer_tray_hwnd();
    if explorer.is_invalid() {
        return;
    }
    unsafe {
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: explorer,
            ..Default::default()
        };
        let st = SHAppBarMessage(ABM_GETSTATE, &mut abd);
        *guard = Some(st);
    }
}

fn set_explorer_autohide(autohide: bool) {
    let explorer = find_explorer_tray_hwnd();
    if explorer.is_invalid() {
        return;
    }
    unsafe {
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: explorer,
            lParam: LPARAM(if autohide { ABS_AUTOHIDE as isize } else { 0 }),
            ..Default::default()
        };
        SHAppBarMessage(ABM_SETSTATE, &mut abd);
    }
}

pub fn restore_original_taskbar_state() {
    if let Some(orig) = ORIGINAL_TASKBAR_STATE.try_lock().and_then(|g| *g) {
        let was_autohide = (orig & (ABS_AUTOHIDE as usize)) != 0;
        set_explorer_autohide(was_autohide);
    }
}

pub fn save_original_work_area_once() {
    let mut guard = ORIGINAL_WORK_AREA.lock();
    if guard.is_some() {
        return;
    }
    unsafe {
        let mut rc = RECT::default();
        if SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut rc as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            *guard = Some(rc);
        }
    }
}

pub fn set_work_area(rect: RECT) {
    unsafe {
        let mut current = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut current as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        if current == rect {
            return;
        }
        let mut target = rect;
        let _ = SystemParametersInfoW(
            SPI_SETWORKAREA,
            0,
            Some(&mut target as *mut _ as *mut _),
            SPIF_SENDCHANGE,
        );
    }
}

pub fn expand_work_area_full(monitor: &MonitorBounds) {
    save_original_work_area_once();
    set_work_area(RECT {
        left: monitor.x,
        top: monitor.y,
        right: monitor.x + monitor.width,
        bottom: monitor.y + monitor.height,
    });
}

pub fn restore_original_work_area() {
    let saved = ORIGINAL_WORK_AREA.try_lock().and_then(|g| *g);
    let mon = get_primary_monitor_bounds(0);
    let full = RECT {
        left: mon.x,
        top: mon.y,
        right: mon.x + mon.width,
        bottom: mon.y + mon.height,
    };

    if let Some(rc) = saved {
        if rc != full {
            set_work_area(rc);
            return;
        }
    }

    unsafe {
        let tray = find_explorer_tray_hwnd();
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: tray,
            ..Default::default()
        };
        let state = SHAppBarMessage(ABM_GETSTATE, &mut abd);
        let is_autohide = (state & (ABS_AUTOHIDE as usize)) != 0;
        if !is_autohide && !tray.is_invalid() {
            let mut tr = RECT::default();
            if GetWindowRect(tray, &mut tr).is_ok() {
                let th = tr.bottom - tr.top;
                if th > 10 && th < 120 && tr.top >= mon.y + mon.height - 120 {
                    set_work_area(RECT {
                        left: mon.x,
                        top: mon.y,
                        right: mon.x + mon.width,
                        bottom: tr.top,
                    });
                    return;
                }
            }
        }
    }
    set_work_area(full);
}

pub fn get_primary_monitor_bounds(borda_hwnd: isize) -> MonitorBounds {
    unsafe {
        let hmon = primary_hmonitor();
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };

        let mut dpi: u32 = 0;
        if borda_hwnd != 0 {
            let hwnd = HWND(borda_hwnd as *mut std::ffi::c_void);
            dpi = GetDpiForWindow(hwnd);
        }
        if dpi == 0 {
            let mut dpi_x: u32 = 0;
            let mut dpi_y: u32 = 0;
            if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok()
                && dpi_x > 0
            {
                dpi = dpi_x;
            }
        }
        if dpi == 0 {
            dpi = GetDpiForSystem();
        }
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

fn hide_explorer_taskbar_windows() {
    let my_pid = std::process::id();
    let primary_cls = wide_null("Shell_TrayWnd");
    let secondary_cls = wide_null("Shell_SecondaryTrayWnd");

    unsafe {
        let mut prev = HWND::default();
        loop {
            match FindWindowExW(
                HWND::default(),
                prev,
                PCWSTR(primary_cls.as_ptr()),
                PCWSTR::null(),
            ) {
                Ok(hwnd) if !hwnd.is_invalid() => {
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(hwnd, Some(&mut pid));
                    if pid != my_pid {
                        EXPLORER_TRAY_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
                        if IsWindowVisible(hwnd).as_bool() {
                            let _ = ShowWindowAsync(hwnd, SW_HIDE);
                            let _ = SetWindowPos(
                                hwnd,
                                HWND::default(),
                                0,
                                0,
                                0,
                                0,
                                SWP_HIDEWINDOW
                                    | SWP_NOACTIVATE
                                    | SWP_NOMOVE
                                    | SWP_NOSIZE
                                    | SWP_NOZORDER,
                            );
                        }
                    }
                    prev = hwnd;
                }
                _ => break,
            }
        }

        let mut prev2 = HWND::default();
        loop {
            match FindWindowExW(
                HWND::default(),
                prev2,
                PCWSTR(secondary_cls.as_ptr()),
                PCWSTR::null(),
            ) {
                Ok(hwnd) if !hwnd.is_invalid() => {
                    if IsWindowVisible(hwnd).as_bool() {
                        let _ = ShowWindowAsync(hwnd, SW_HIDE);
                    }
                    prev2 = hwnd;
                }
                _ => break,
            }
        }
    }
}

/// 0ms event-driven WinEventHook that instantaneously blocks Explorer from flickering
/// `Shell_TrayWnd` or `Shell_SecondaryTrayWnd` back onto the screen.
unsafe extern "system" fn taskbar_suppress_winevent_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if id_object != OBJID_WINDOW.0 || hwnd.is_invalid() {
        return;
    }
    if !SUPPRESS_NATIVE_TASKBAR.load(Ordering::Relaxed) {
        return;
    }

    let explorer = EXPLORER_TRAY_HWND.load(Ordering::Relaxed);
    let is_target = if explorer != 0 && hwnd.0 as isize == explorer {
        true
    } else {
        let mut buf = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut buf);
        if len > 0 {
            let cls = String::from_utf16_lossy(&buf[..len as usize]);
            cls == "Shell_TrayWnd" || cls == "Shell_SecondaryTrayWnd"
        } else {
            false
        }
    };

    if is_target {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid != std::process::id() {
            let _ = ShowWindowAsync(hwnd, SW_HIDE);
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                0,
                0,
                0,
                0,
                SWP_HIDEWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
            );
        }
    }
}

pub fn start_taskbar_suppressor_hook() {
    if SUPPRESSOR_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| unsafe {
        let _h1 = SetWinEventHook(
            EVENT_OBJECT_SHOW,
            EVENT_OBJECT_SHOW,
            None,
            Some(taskbar_suppress_winevent_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let _h2 = SetWinEventHook(
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_LOCATIONCHANGE,
            None,
            Some(taskbar_suppress_winevent_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let _h3 = SetWinEventHook(
            EVENT_OBJECT_UNCLOAKED,
            EVENT_OBJECT_UNCLOAKED,
            None,
            Some(taskbar_suppress_winevent_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

pub fn set_native_taskbar_visible(visible: bool) {
    save_original_taskbar_state_once();
    SUPPRESS_NATIVE_TASKBAR.store(!visible, Ordering::SeqCst);

    if !visible {
        start_taskbar_suppressor_hook();
        // Put Explorer's native taskbar into ABS_AUTOHIDE so it releases its work-area lock
        // and Borda becomes the sole official Windows AppBar!
        set_explorer_autohide(true);
        hide_explorer_taskbar_windows();
    } else {
        restore_original_taskbar_state();
        let explorer = find_explorer_tray_hwnd();
        let secondary_cls = wide_null("Shell_SecondaryTrayWnd");
        unsafe {
            if !explorer.is_invalid() {
                let _ = ShowWindow(explorer, SW_SHOW);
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
                        let _ = ShowWindow(hwnd, SW_SHOW);
                        prev = hwnd;
                    }
                    _ => break,
                }
            }
        }
    }
}

pub fn ensure_native_taskbar_hidden() {
    if SUPPRESS_NATIVE_TASKBAR.load(Ordering::Relaxed) {
        hide_explorer_taskbar_windows();
    }
}

// ── Dedicated Win32 Message-Loop Thread for Official AppBar Ownership ────────

enum AppBarCmd {
    Reserve {
        edge: Edge,
        thickness_px: i32,
        monitor: MonitorBounds,
        hide_native_taskbar: bool,
        ack: mpsc::SyncSender<()>,
    },
    Release,
}

static APPBAR_TX: OnceCell<Mutex<mpsc::Sender<AppBarCmd>>> = OnceCell::new();
const WM_BORDA_APPBAR_WAKE: u32 = WM_APP + 42;

unsafe extern "system" fn appbar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn ensure_appbar_thread() -> &'static Mutex<mpsc::Sender<AppBarCmd>> {
    APPBAR_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<AppBarCmd>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<isize>(1);

        std::thread::spawn(move || unsafe {
            let Ok(hinstance) = GetModuleHandleW(None) else {
                let _ = ready_tx.send(0);
                return;
            };
            let cls_name = wide_null("BordaAppBarHelperClass");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(appbar_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: PCWSTR(cls_name.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let Ok(hwnd) = CreateWindowExW(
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
            ) else {
                let _ = ready_tx.send(0);
                return;
            };

            APPBAR_HELPER_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
            let _ = ready_tx.send(hwnd.0 as isize);

            let mut registered = false;
            let mut msg = MSG::default();

            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_BORDA_APPBAR_WAKE {
                    while let Ok(cmd) = rx.try_recv() {
                        match cmd {
                            AppBarCmd::Reserve {
                                edge,
                                thickness_px,
                                monitor,
                                hide_native_taskbar,
                                ack,
                            } => {
                                if !registered {
                                    let mut abd = APPBARDATA {
                                        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                                        hWnd: hwnd,
                                        uCallbackMessage: WM_USER + 101,
                                        ..Default::default()
                                    };
                                    SHAppBarMessage(ABM_NEW, &mut abd);
                                    registered = true;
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
                                match edge {
                                    Edge::Top => abd.rc.bottom = abd.rc.top + thickness_px,
                                    Edge::Bottom => abd.rc.top = abd.rc.bottom - thickness_px,
                                    Edge::Left => abd.rc.right = abd.rc.left + thickness_px,
                                    Edge::Right => abd.rc.left = abd.rc.right - thickness_px,
                                }
                                SHAppBarMessage(ABM_SETPOS, &mut abd);

                                if hide_native_taskbar {
                                    apply_docked_work_area(edge, thickness_px, &monitor);
                                }
                                let _ = ack.send(());
                            }
                            AppBarCmd::Release => {
                                if registered {
                                    let mut abd = APPBARDATA {
                                        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                                        hWnd: hwnd,
                                        ..Default::default()
                                    };
                                    SHAppBarMessage(ABM_REMOVE, &mut abd);
                                    registered = false;
                                }
                            }
                        }
                    }
                } else {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            if registered {
                let mut abd = APPBARDATA {
                    cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                    hWnd: hwnd,
                    ..Default::default()
                };
                SHAppBarMessage(ABM_REMOVE, &mut abd);
            }
            let _ = DestroyWindow(hwnd);
            APPBAR_HELPER_HWND.store(0, Ordering::SeqCst);
        });

        let _ = ready_rx.recv();
        Mutex::new(tx)
    })
}

fn wake_appbar_thread() {
    let raw = APPBAR_HELPER_HWND.load(Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let hwnd = HWND(raw as *mut std::ffi::c_void);
            let _ = PostMessageW(hwnd, WM_BORDA_APPBAR_WAKE, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn apply_docked_work_area(edge: Edge, thickness_px: i32, monitor: &MonitorBounds) {
    save_original_work_area_once();
    let work = match edge {
        Edge::Top => RECT {
            left: monitor.x,
            top: monitor.y + thickness_px,
            right: monitor.x + monitor.width,
            bottom: monitor.y + monitor.height,
        },
        Edge::Bottom => RECT {
            left: monitor.x,
            top: monitor.y,
            right: monitor.x + monitor.width,
            bottom: monitor.y + monitor.height - thickness_px,
        },
        Edge::Left => RECT {
            left: monitor.x + thickness_px,
            top: monitor.y,
            right: monitor.x + monitor.width,
            bottom: monitor.y + monitor.height,
        },
        Edge::Right => RECT {
            left: monitor.x,
            top: monitor.y,
            right: monitor.x + monitor.width - thickness_px,
            bottom: monitor.y + monitor.height,
        },
    };
    set_work_area(work);
}

pub fn reserve_appbar(
    edge: Edge,
    thickness_px: i32,
    monitor: &MonitorBounds,
    hide_native_taskbar: bool,
) {
    save_original_work_area_once();
    let (ack_tx, ack_rx) = mpsc::sync_channel::<()>(1);
    let tx_lock = ensure_appbar_thread();
    if let Some(tx) = tx_lock.try_lock() {
        let _ = tx.send(AppBarCmd::Reserve {
            edge,
            thickness_px,
            monitor: *monitor,
            hide_native_taskbar,
            ack: ack_tx,
        });
    }
    wake_appbar_thread();
    // Wait briefly so ABM_SETPOS / SPI_SETWORKAREA completes BEFORE we position Borda's canvas
    let _ = ack_rx.recv_timeout(std::time::Duration::from_millis(600));
}

pub fn release_appbar() {
    let raw = APPBAR_HELPER_HWND.load(Ordering::SeqCst);
    if raw == 0 {
        return;
    }
    if let Some(tx_lock) = APPBAR_TX.get() {
        if let Some(tx) = tx_lock.try_lock() {
            let _ = tx.send(AppBarCmd::Release);
            wake_appbar_thread();
            return;
        }
    }
    unsafe {
        let hwnd = HWND(raw as *mut std::ffi::c_void);
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            ..Default::default()
        };
        SHAppBarMessage(ABM_REMOVE, &mut abd);
    }
}
