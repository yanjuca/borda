use once_cell::sync::Lazy;
use parking_lot::Mutex;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DeregisterShellHookWindow, DestroyWindow, DispatchMessageW,
    GetMessageW, RegisterClassW, RegisterShellHookWindow, RegisterWindowMessageW, TranslateMessage,
    EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE, EVENT_OBJECT_NAMECHANGE, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, HSHELL_WINDOWACTIVATED,
    HSHELL_WINDOWCREATED, HSHELL_WINDOWDESTROYED, MSG, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

const HSHELL_FLASH: u32 = 0x8006;

static WINDOWS_DIRTY: AtomicBool = AtomicBool::new(true);
static SHELL_HOOK_STARTED: AtomicBool = AtomicBool::new(false);
static FLASHING_HWNDS: Lazy<Mutex<HashSet<u64>>> = Lazy::new(|| Mutex::new(HashSet::new()));
static SHELL_HOOK_MSG_ID: Lazy<Mutex<u32>> = Lazy::new(|| Mutex::new(0));

fn wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn mark_windows_dirty() {
    WINDOWS_DIRTY.store(true, Ordering::Release);
}

pub fn take_windows_dirty() -> bool {
    WINDOWS_DIRTY.swap(false, Ordering::AcqRel)
}

pub fn is_hwnd_flashing(hwnd: u64) -> bool {
    FLASHING_HWNDS.lock().contains(&hwnd)
}

pub fn clear_hwnd_flashing(hwnd: u64) {
    if FLASHING_HWNDS.lock().remove(&hwnd) {
        mark_windows_dirty();
    }
}

pub fn prune_flashing_hwnds(active: &HashSet<u64>) {
    FLASHING_HWNDS.lock().retain(|h| active.contains(h));
}

pub fn get_flashing_hwnds() -> Vec<u64> {
    FLASHING_HWNDS.lock().iter().copied().collect()
}

unsafe extern "system" fn window_events_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if id_object != OBJID_WINDOW.0 || hwnd.is_invalid() {
        return;
    }
    if event == EVENT_SYSTEM_FOREGROUND {
        FLASHING_HWNDS.lock().remove(&(hwnd.0 as usize as u64));
    }
    mark_windows_dirty();
}

unsafe extern "system" fn shell_hook_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let hook_msg = *SHELL_HOOK_MSG_ID.lock();
    if hook_msg != 0 && msg == hook_msg {
        let code = wparam.0 as u32;
        let target_hwnd = lparam.0 as usize as u64;
        if code == HSHELL_FLASH {
            if target_hwnd != 0 {
                FLASHING_HWNDS.lock().insert(target_hwnd);
                mark_windows_dirty();
            }
        } else if code == HSHELL_WINDOWACTIVATED
            || code == HSHELL_WINDOWDESTROYED
            || code == HSHELL_WINDOWCREATED
        {
            if code != HSHELL_WINDOWCREATED && target_hwnd != 0 {
                FLASHING_HWNDS.lock().remove(&target_hwnd);
            }
            mark_windows_dirty();
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub fn start_shell_event_hooks() {
    if SHELL_HOOK_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }

    std::thread::spawn(|| unsafe {
        let _h1 = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(window_events_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let _h2 = SetWinEventHook(
            EVENT_SYSTEM_MINIMIZESTART,
            EVENT_SYSTEM_MINIMIZEEND,
            None,
            Some(window_events_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let _h3 = SetWinEventHook(
            EVENT_OBJECT_CREATE,
            EVENT_OBJECT_HIDE,
            None,
            Some(window_events_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let _h4 = SetWinEventHook(
            EVENT_OBJECT_NAMECHANGE,
            EVENT_OBJECT_NAMECHANGE,
            None,
            Some(window_events_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );

        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        let cls_name = wide_null("BordaShellHookClass");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(shell_hook_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(cls_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            PCWSTR(cls_name.as_ptr()),
            PCWSTR(wide_null("BordaShellHook").as_ptr()),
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
            return;
        };

        let msg_name = wide_null("SHELLHOOK");
        *SHELL_HOOK_MSG_ID.lock() = RegisterWindowMessageW(PCWSTR(msg_name.as_ptr()));
        let _ = RegisterShellHookWindow(hwnd);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = DeregisterShellHookWindow(hwnd);
        let _ = DestroyWindow(hwnd);
    });
}
