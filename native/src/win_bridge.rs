use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::mpsc;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW,
    GetWindowLongPtrW, IsWindow, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    SetWindowsHookExW, ShowWindow, TranslateMessage, UnhookWindowsHookEx, ASFW_ANY, GWL_EXSTYLE,
    HHOOK, HWND_TOPMOST, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_INJECTED, MSG, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW, WH_KEYBOARD_LL,
    WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST,
};

const BORDA_INJECT_TAG: usize = 0x424F_5244;

static DOCK_HWND: AtomicIsize = AtomicIsize::new(0);
static PALETTE_HWND: AtomicIsize = AtomicIsize::new(0);
static PREV_FOREGROUND_HWND: AtomicIsize = AtomicIsize::new(0);
static PALETTE_VISIBLE: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    TogglePalette,
    ToggleClipboard,
}

pub fn hwnd_from_window(window: &Window) -> Option<isize> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

unsafe fn disable_dwm_frame(hwnd: HWND) {
    let corner = DWMWCP_DONOTROUND;
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const _,
            std::mem::size_of_val(&corner) as u32,
        )
    };
    let border_none = DWMWA_COLOR_NONE;
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border_none as *const _ as *const _,
            std::mem::size_of_val(&border_none) as u32,
        )
    };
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
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);

        // If Windows foreground lock blocks direct SetForegroundWindow, a synthetic zero-impact
        // ALT keyup unlocks foreground transfer without ever calling AttachThreadInput!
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

// ── Deferred-Win Low-Level Keyboard Hook (Win tap, Win+V, Alt+Space) ─────────

enum WorkerCmd {
    Action(HotkeyAction),
    ForwardWinCombo {
        win_vk: u32,
        win_scan: u16,
        key_vk: u32,
        key_scan: u16,
        key_extended: bool,
    },
    ReleaseWinPassthrough {
        win_vk: u32,
        win_scan: u16,
    },
}

static WIN_BUFFERED: AtomicBool = AtomicBool::new(false);
static WIN_PASSTHROUGH: AtomicBool = AtomicBool::new(false);
static WIN_COMBO_CONSUMED: AtomicBool = AtomicBool::new(false);
static ACTIVE_WIN_VK: AtomicU32 = AtomicU32::new(0);
static ACTIVE_WIN_SCAN: AtomicU32 = AtomicU32::new(0);
static SWALLOWED_VK: AtomicU32 = AtomicU32::new(0);
static WORKER_TX: std::sync::OnceLock<mpsc::Sender<WorkerCmd>> = std::sync::OnceLock::new();

#[inline]
fn send_worker(cmd: WorkerCmd) {
    if let Some(tx) = WORKER_TX.get() {
        let _ = tx.send(cmd);
    }
}

#[inline]
unsafe fn is_key_down(vk: VIRTUAL_KEY) -> bool {
    (unsafe { GetAsyncKeyState(vk.0 as i32) } as u16 & 0x8000) != 0
}

unsafe extern "system" fn keyboard_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam.0 != 0 {
        let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if kb.dwExtraInfo == BORDA_INJECT_TAG {
            return unsafe { CallNextHookEx(HHOOK::default(), code, wparam, lparam) };
        }
        let is_injected = (kb.flags.0 & LLKHF_INJECTED.0) != 0;
        let vk = kb.vkCode;
        let is_win_vk = vk == VK_LWIN.0 as u32 || vk == VK_RWIN.0 as u32;
        if is_injected && !is_win_vk {
            return unsafe { CallNextHookEx(HHOOK::default(), code, wparam, lparam) };
        }

        let scan = kb.scanCode as u16;
        let is_extended = (kb.flags.0 & LLKHF_EXTENDED.0) != 0;
        let msg = wparam.0 as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

        // Alt+Space -> also toggles Command Palette in PoC
        if is_down && vk == VK_SPACE.0 as u32 && unsafe { is_key_down(VK_MENU) } && !unsafe { is_key_down(VK_CONTROL) } {
            SWALLOWED_VK.store(vk, Ordering::Relaxed);
            send_worker(WorkerCmd::Action(HotkeyAction::TogglePalette));
            return LRESULT(1);
        }

        if is_win_vk {
            if is_down {
                if WIN_PASSTHROUGH.load(Ordering::Relaxed)
                    && !unsafe { is_key_down(VK_LWIN) }
                    && !unsafe { is_key_down(VK_RWIN) }
                {
                    WIN_PASSTHROUGH.store(false, Ordering::Release);
                    WIN_BUFFERED.store(false, Ordering::Release);
                    WIN_COMBO_CONSUMED.store(false, Ordering::Release);
                }

                if !WIN_BUFFERED.load(Ordering::Relaxed) && !WIN_PASSTHROUGH.load(Ordering::Relaxed) {
                    if unsafe { is_key_down(VK_CONTROL) || is_key_down(VK_MENU) } {
                        return unsafe { CallNextHookEx(HHOOK::default(), code, wparam, lparam) };
                    }
                    WIN_BUFFERED.store(true, Ordering::Release);
                    WIN_PASSTHROUGH.store(false, Ordering::Release);
                    WIN_COMBO_CONSUMED.store(false, Ordering::Release);
                    ACTIVE_WIN_VK.store(vk, Ordering::Relaxed);
                    ACTIVE_WIN_SCAN.store(scan as u32, Ordering::Relaxed);
                }

                if WIN_PASSTHROUGH.load(Ordering::Relaxed) {
                    return unsafe { CallNextHookEx(HHOOK::default(), code, wparam, lparam) };
                }
                return LRESULT(1);
            } else if is_up {
                let was_buffered = WIN_BUFFERED.swap(false, Ordering::AcqRel);
                let was_passthrough = WIN_PASSTHROUGH.swap(false, Ordering::AcqRel);
                let was_consumed = WIN_COMBO_CONSUMED.swap(false, Ordering::AcqRel);

                if was_passthrough {
                    send_worker(WorkerCmd::ReleaseWinPassthrough {
                        win_vk: vk,
                        win_scan: scan,
                    });
                    return LRESULT(1);
                }
                if was_buffered {
                    if !was_consumed {
                        send_worker(WorkerCmd::Action(HotkeyAction::TogglePalette));
                    }
                    return LRESULT(1);
                }
            }
            return unsafe { CallNextHookEx(HHOOK::default(), code, wparam, lparam) };
        }

        if is_up && SWALLOWED_VK.load(Ordering::Relaxed) == vk {
            SWALLOWED_VK.store(0, Ordering::Relaxed);
            return LRESULT(1);
        }

        if is_down && WIN_BUFFERED.load(Ordering::Relaxed) && !WIN_PASSTHROUGH.load(Ordering::Relaxed) {
            if WIN_COMBO_CONSUMED.load(Ordering::Relaxed) && SWALLOWED_VK.load(Ordering::Relaxed) == vk {
                return LRESULT(1);
            }
            if !unsafe { is_key_down(VK_CONTROL) || is_key_down(VK_MENU) } && vk == 0x56 {
                WIN_COMBO_CONSUMED.store(true, Ordering::Release);
                SWALLOWED_VK.store(vk, Ordering::Relaxed);
                send_worker(WorkerCmd::Action(HotkeyAction::ToggleClipboard));
                return LRESULT(1);
            }

            WIN_PASSTHROUGH.store(true, Ordering::Release);
            let win_vk = ACTIVE_WIN_VK.load(Ordering::Relaxed);
            let win_scan = ACTIVE_WIN_SCAN.load(Ordering::Relaxed) as u16;
            send_worker(WorkerCmd::ForwardWinCombo {
                win_vk: if win_vk != 0 { win_vk } else { VK_LWIN.0 as u32 },
                win_scan: if win_scan != 0 { win_scan } else { 0x5B },
                key_vk: vk,
                key_scan: scan,
                key_extended: is_extended,
            });
            return LRESULT(1);
        }
    }

    unsafe { CallNextHookEx(HHOOK::default(), code, wparam, lparam) }
}

pub fn start_poc_hotkey_hook(ui_tx: async_channel::Sender<HotkeyAction>) {
    let (tx, rx) = mpsc::channel::<WorkerCmd>();
    let _ = WORKER_TX.set(tx);

    std::thread::spawn(move || {
        while let Ok(cmd) = rx.recv() {
            match cmd {
                WorkerCmd::Action(action) => {
                    let _ = ui_tx.send_blocking(action);
                }
                WorkerCmd::ForwardWinCombo {
                    win_vk,
                    win_scan,
                    key_vk,
                    key_scan,
                    key_extended,
                } => unsafe {
                    let key_flags = if key_extended {
                        KEYEVENTF_EXTENDEDKEY
                    } else {
                        Default::default()
                    };
                    let inputs = [
                        INPUT {
                            r#type: INPUT_KEYBOARD,
                            Anonymous: INPUT_0 {
                                ki: KEYBDINPUT {
                                    wVk: VIRTUAL_KEY(win_vk as u16),
                                    wScan: win_scan,
                                    dwFlags: KEYEVENTF_EXTENDEDKEY,
                                    dwExtraInfo: BORDA_INJECT_TAG,
                                    ..Default::default()
                                },
                            },
                        },
                        INPUT {
                            r#type: INPUT_KEYBOARD,
                            Anonymous: INPUT_0 {
                                ki: KEYBDINPUT {
                                    wVk: VIRTUAL_KEY(key_vk as u16),
                                    wScan: key_scan,
                                    dwFlags: key_flags,
                                    dwExtraInfo: BORDA_INJECT_TAG,
                                    ..Default::default()
                                },
                            },
                        },
                    ];
                    let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
                },
                WorkerCmd::ReleaseWinPassthrough { win_vk, win_scan } => unsafe {
                    let inputs = [INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VIRTUAL_KEY(win_vk as u16),
                                wScan: win_scan,
                                dwFlags: KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP,
                                dwExtraInfo: BORDA_INJECT_TAG,
                                ..Default::default()
                            },
                        },
                    }];
                    let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
                },
            }
        }
    });

    std::thread::spawn(|| unsafe {
        let hmod: HINSTANCE = GetModuleHandleW(None).map(Into::into).unwrap_or_default();
        let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_ll_proc), hmod, 0) else {
            return;
        };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = UnhookWindowsHookEx(hook);
    });
}
