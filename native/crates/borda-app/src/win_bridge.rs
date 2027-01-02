use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::PCSTR;
use windows::Win32::Foundation::{BOOL, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
    DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, VK_MENU,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
    IsWindow, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, ASFW_ANY,
    GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

const BORDA_INJECT_TAG: usize = 0x424F_5244;

static DOCK_HWND: AtomicIsize = AtomicIsize::new(0);
static PALETTE_HWND: AtomicIsize = AtomicIsize::new(0);
static FLYOUT_HWND: AtomicIsize = AtomicIsize::new(0);
static PREV_FOREGROUND_HWND: AtomicIsize = AtomicIsize::new(0);
static PALETTE_VISIBLE: AtomicBool = AtomicBool::new(false);
static FLYOUT_VISIBLE: AtomicBool = AtomicBool::new(false);
static DOCK_VISIBLE: AtomicBool = AtomicBool::new(true);
static DOCK_HOLD_UNTIL_MS: AtomicU64 = AtomicU64::new(0);

pub fn hwnd_from_window(window: &Window) -> Option<isize> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut std::ffi::c_void,
    cb_data: usize,
}

unsafe fn clear_window_composition_accent(hwnd: HWND) {
    type SetWcaFn = unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;
    unsafe {
        if let Ok(user32) = GetModuleHandleA(PCSTR(c"user32.dll".as_ptr() as *const u8)) {
            if let Some(proc) = GetProcAddress(
                user32,
                PCSTR(c"SetWindowCompositionAttribute".as_ptr() as *const u8),
            ) {
                let set_wca: SetWcaFn = std::mem::transmute(proc);
                let mut accent = AccentPolicy {
                    accent_state: 0,
                    accent_flags: 0,
                    gradient_color: 0,
                    animation_id: 0,
                };
                let mut data = WindowCompositionAttribData {
                    attrib: 0x13,
                    pv_data: (&mut accent as *mut AccentPolicy).cast(),
                    cb_data: std::mem::size_of::<AccentPolicy>(),
                };
                let _ = set_wca(hwnd, &mut data);
            }
        }
    }
}

unsafe fn disable_dwm_frame(hwnd: HWND) {
    unsafe {
        let cur_style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let visible_bit = cur_style & (WS_VISIBLE.0 as isize);
        let popup_style = (WS_POPUP.0 as u32 as isize) | visible_bit;
        if cur_style != popup_style {
            SetWindowLongPtrW(hwnd, GWL_STYLE, popup_style);
        }

        let ncrp = DWMNCRP_DISABLED;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY,
            &ncrp as *const _ as *const _,
            std::mem::size_of_val(&ncrp) as u32,
        );
        let corner = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const _,
            std::mem::size_of_val(&corner) as u32,
        );
        let border_none = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border_none as *const _ as *const _,
            std::mem::size_of_val(&border_none) as u32,
        );
        clear_window_composition_accent(hwnd);
    }
}

pub fn configure_dock_hwnd(hwnd_val: isize) {
    DOCK_HWND.store(hwnd_val, Ordering::SeqCst);
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next_ex = ex
            | (WS_EX_NOACTIVATE.0 as isize)
            | (WS_EX_TOOLWINDOW.0 as isize)
            | (WS_EX_TOPMOST.0 as isize);
        if next_ex != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next_ex);
        }
        disable_dwm_frame(hwnd);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

pub fn configure_palette_hwnd(hwnd_val: isize) {
    PALETTE_HWND.store(hwnd_val, Ordering::SeqCst);
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next_ex = (ex & !(WS_EX_NOACTIVATE.0 as isize))
            | (WS_EX_TOOLWINDOW.0 as isize)
            | (WS_EX_TOPMOST.0 as isize);
        if next_ex != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next_ex);
        }
        disable_dwm_frame(hwnd);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

pub fn move_resize_palette_hwnd(phys_x: i32, phys_y: i32, phys_w: i32, phys_h: i32) {
    let hwnd_val = PALETTE_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        disable_dwm_frame(hwnd);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            phys_x,
            phys_y,
            phys_w.max(1),
            phys_h.max(1),
            SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/// Non-blocking foreground activation (ZERO AttachThreadInput -> never freezes on hung apps!).
pub fn reveal_palette_hwnd() {
    let hwnd_val = PALETTE_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return;
    }
    let dock_val = DOCK_HWND.load(Ordering::SeqCst);
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.is_invalid() && fg.0 as isize != hwnd_val && fg.0 as isize != dock_val {
            PREV_FOREGROUND_HWND.store(fg.0 as isize, Ordering::Release);
        }

        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        PALETTE_VISIBLE.store(true, Ordering::SeqCst);
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let _ = ShowWindow(hwnd, SW_SHOW);

        if !SetForegroundWindow(hwnd).as_bool() {
            let unlock = [INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_MENU,
                        dwFlags: KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP,
                        dwExtraInfo: BORDA_INJECT_TAG,
                        ..Default::default()
                    },
                },
            }];
            let _ = SendInput(&unlock, std::mem::size_of::<INPUT>() as i32);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

pub fn hide_palette_hwnd(restore_prev: bool) {
    let hwnd_val = PALETTE_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return;
    }
    PALETTE_VISIBLE.store(false, Ordering::SeqCst);
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        let _ = ShowWindow(hwnd, SW_HIDE);
        let prev = PREV_FOREGROUND_HWND.swap(0, Ordering::AcqRel);
        if restore_prev && prev != 0 && prev != hwnd_val {
            let prev_hwnd = HWND(prev as *mut std::ffi::c_void);
            if IsWindow(prev_hwnd).as_bool() {
                let _ = SetForegroundWindow(prev_hwnd);
            }
        }
    }
}

pub fn is_palette_visible() -> bool {
    PALETTE_VISIBLE.load(Ordering::SeqCst)
}

pub fn is_flyout_visible() -> bool {
    FLYOUT_VISIBLE.load(Ordering::SeqCst)
}

pub fn configure_flyout_hwnd(hwnd_val: isize) {
    FLYOUT_HWND.store(hwnd_val, Ordering::SeqCst);
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next_ex = (ex & !(WS_EX_NOACTIVATE.0 as isize))
            | (WS_EX_TOOLWINDOW.0 as isize)
            | (WS_EX_TOPMOST.0 as isize);
        if next_ex != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next_ex);
        }
        disable_dwm_frame(hwnd);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

pub fn move_resize_flyout_hwnd(phys_x: i32, phys_y: i32, phys_w: i32, phys_h: i32) {
    let hwnd_val = FLYOUT_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        disable_dwm_frame(hwnd);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            phys_x,
            phys_y,
            phys_w.max(1),
            phys_h.max(1),
            SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

pub fn reveal_flyout_hwnd(activate: bool) {
    let hwnd_val = FLYOUT_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        FLYOUT_VISIBLE.store(true, Ordering::SeqCst);
        if activate {
            let _ = ReleaseCapture();
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = ShowWindow(hwnd, SW_SHOW);
            if !SetForegroundWindow(hwnd).as_bool() {
                let unlock = [INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VK_MENU,
                            dwFlags: KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP,
                            dwExtraInfo: BORDA_INJECT_TAG,
                            ..Default::default()
                        },
                    },
                }];
                let _ = SendInput(&unlock, std::mem::size_of::<INPUT>() as i32);
                let _ = SetForegroundWindow(hwnd);
            }
        } else {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

pub fn get_flyout_window_rect() -> Option<[i32; 4]> {
    let hwnd_val = FLYOUT_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return None;
    }
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_ok() {
            Some([r.left, r.top, r.right, r.bottom])
        } else {
            None
        }
    }
}

pub fn hide_flyout_hwnd() {
    let hwnd_val = FLYOUT_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return;
    }
    FLYOUT_VISIBLE.store(false, Ordering::SeqCst);
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

pub fn dock_hwnd_val() -> isize {
    DOCK_HWND.load(Ordering::SeqCst)
}

pub fn keep_dock_topmost() {
    // Never raise Dock above an open welded Flyout or Palette (preserves seamless 1px border weld!)
    if is_flyout_visible() || is_palette_visible() {
        return;
    }
    let hwnd_val = DOCK_HWND.load(Ordering::SeqCst);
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

pub fn is_dock_visible() -> bool {
    DOCK_VISIBLE.load(Ordering::SeqCst)
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn is_dock_held_for_menu() -> bool {
    now_epoch_ms() < DOCK_HOLD_UNTIL_MS.load(Ordering::Acquire)
}

/// Immediately shows the Dock when opening a welded menu (even if hidden by Intellihide/fullscreen)
/// and holds it visible for 400ms so the shell watcher never races with the menu's async reveal.
pub fn reveal_dock_for_menu() {
    DOCK_HOLD_UNTIL_MS.store(now_epoch_ms().saturating_add(400), Ordering::Release);
    set_dock_visible_hwnd(true);
}

pub fn set_dock_visible_hwnd(visible: bool) {
    DOCK_VISIBLE.store(visible, Ordering::SeqCst);
    let hwnd_val = DOCK_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        let _ = ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        if visible && !is_flyout_visible() && !is_palette_visible() {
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
}

pub fn position_dock_hwnd_physical(x: i32, y: i32, w: i32, h: i32) {
    let hwnd_val = DOCK_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return;
    }
    let flags = if is_flyout_visible() || is_palette_visible() {
        SWP_NOACTIVATE | SWP_NOZORDER
    } else {
        SWP_NOACTIVATE
    };
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            w.max(1),
            h.max(1),
            flags,
        );
    }
}

pub fn get_dock_window_rect() -> Option<[i32; 4]> {
    let hwnd_val = DOCK_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return None;
    }
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_ok() {
            Some([r.left, r.top, r.right, r.bottom])
        } else {
            None
        }
    }
}

pub fn get_cursor_pos_px() -> Option<(i32, i32)> {
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_ok() {
            Some((pt.x, pt.y))
        } else {
            None
        }
    }
}

pub fn current_local_time_hm(clock_24h: bool) -> String {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let st = unsafe { GetLocalTime() };
    if clock_24h {
        format!("{:02}:{:02}", st.wHour, st.wMinute)
    } else {
        let suffix = if st.wHour >= 12 { "PM" } else { "AM" };
        let h12 = match st.wHour % 12 {
            0 => 12,
            h => h,
        };
        format!("{}:{:02} {}", h12, st.wMinute, suffix)
    }
}
