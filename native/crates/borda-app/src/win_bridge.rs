use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows::core::PCSTR;
use windows::Win32::Foundation::{BOOL, HWND};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
    DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    VK_MENU,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetForegroundWindow, GetWindowLongPtrW, IsWindow,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, ASFW_ANY, GWL_EXSTYLE,
    GWL_STYLE, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SW_HIDE, SW_SHOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    WS_VISIBLE,
};

const BORDA_INJECT_TAG: usize = 0x424F_5244;

static DOCK_HWND: AtomicIsize = AtomicIsize::new(0);
static PALETTE_HWND: AtomicIsize = AtomicIsize::new(0);
static PREV_FOREGROUND_HWND: AtomicIsize = AtomicIsize::new(0);
static PALETTE_VISIBLE: AtomicBool = AtomicBool::new(false);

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

/// Non-blocking foreground activation (ZERO AttachThreadInput -> never freezes on hung apps!).
pub fn show_palette_hwnd() {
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
        disable_dwm_frame(hwnd);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
        );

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

pub fn current_local_time_hm() -> String {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let st = unsafe { GetLocalTime() };
    format!("{:02}:{:02}", st.wHour, st.wMinute)
}
