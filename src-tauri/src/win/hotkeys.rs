use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use tauri::{AppHandle, Emitter};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN,
    WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyPayload {
    pub action: String,
    pub index: Option<usize>,
}

static OVERRIDE_HOTKEYS: AtomicBool = AtomicBool::new(true);
static HOOK_STARTED: AtomicBool = AtomicBool::new(false);
static WIN_KEY_DOWN: AtomicBool = AtomicBool::new(false);
static SWALLOWED_WIN_COMBO: AtomicBool = AtomicBool::new(false);
static SWALLOWED_VK: AtomicU32 = AtomicU32::new(0);
static HOTKEY_APP: Lazy<Mutex<Option<AppHandle>>> = Lazy::new(|| Mutex::new(None));

pub fn set_override_hotkeys(enabled: bool) {
    OVERRIDE_HOTKEYS.store(enabled, Ordering::SeqCst);
}

/// Masks Start Menu in `win32k` using unassigned VK `0xE8` (avoids triggering Windows input
/// language switching that `Win+Ctrl` can cause), AND cleanly releases the held Win key via
/// an injected `KEYEVENTF_KEYUP` when we swallow the hardware `Win UP` so downstream hooks
/// like `Raycast.UIAccess` (which ignore `LLKHF_INJECTED`) never mistake `Win+A/N/1..9` for
/// a solo `Win` tap!
unsafe fn mask_start_menu_only() {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0xE8),
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0xE8),
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
    ];
    let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
}

unsafe fn release_win_key_injected(win_vk: u32) {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0xE8),
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0xE8),
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(win_vk as u16),
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
    ];
    let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
}

fn emit_hotkey(action: &str, index: Option<usize>) {
    if let Some(app) = HOTKEY_APP.lock().as_ref() {
        let _ = app.emit(
            "borda://hotkey",
            HotkeyPayload {
                action: action.to_string(),
                index,
            },
        );
    }
}

unsafe extern "system" fn keyboard_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam.0 != 0 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);

        // Always pass through injected keys immediately so we never recurse or delay them
        if (kb.flags.0 & LLKHF_INJECTED.0) != 0 {
            return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
        }

        let vk = kb.vkCode;
        let msg = wparam.0 as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

        if vk == VK_LWIN.0 as u32 || vk == VK_RWIN.0 as u32 {
            if is_down {
                WIN_KEY_DOWN.store(true, Ordering::Relaxed);
            } else if is_up {
                WIN_KEY_DOWN.store(false, Ordering::Relaxed);
                // If we swallowed a Borda Win+Key combo during this hold, swallow the hardware
                // Win UP and release Win via injected SendInput so Raycast / Start never pop up!
                if SWALLOWED_WIN_COMBO.swap(false, Ordering::AcqRel) {
                    release_win_key_injected(vk);
                    return LRESULT(1);
                }
            }
            return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
        }

        // Swallow matching KeyUp for a key we just intercepted so focused apps see no stray keyup
        if is_up && SWALLOWED_VK.load(Ordering::Relaxed) == vk {
            SWALLOWED_VK.store(0, Ordering::Relaxed);
            return LRESULT(1);
        }

        if OVERRIDE_HOTKEYS.load(Ordering::Relaxed) && is_down {
            let win_held = WIN_KEY_DOWN.load(Ordering::Relaxed)
                || (GetAsyncKeyState(VK_LWIN.0 as i32) as u16 & 0x8000) != 0
                || (GetAsyncKeyState(VK_RWIN.0 as i32) as u16 & 0x8000) != 0;

            if win_held {
                let ctrl_held = (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                let alt_held = (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;

                if !ctrl_held && !alt_held {
                    // Win + A -> Borda Control Center (with Media Player)
                    if vk == 0x41 {
                        SWALLOWED_WIN_COMBO.store(true, Ordering::Release);
                        SWALLOWED_VK.store(vk, Ordering::Relaxed);
                        mask_start_menu_only();
                        emit_hotkey("toggle-control-center", None);
                        return LRESULT(1);
                    }
                    // Win + N -> Borda Notification & Calendar Center
                    if vk == 0x4E {
                        SWALLOWED_WIN_COMBO.store(true, Ordering::Release);
                        SWALLOWED_VK.store(vk, Ordering::Relaxed);
                        mask_start_menu_only();
                        emit_hotkey("toggle-notifications", None);
                        return LRESULT(1);
                    }
                    // Win + 1..9 -> Focus/Launch 1st..9th app on Borda bar
                    if (0x31..=0x39).contains(&vk) {
                        let idx = (vk - 0x31) as usize;
                        SWALLOWED_WIN_COMBO.store(true, Ordering::Release);
                        SWALLOWED_VK.store(vk, Ordering::Relaxed);
                        mask_start_menu_only();
                        emit_hotkey("activate-index", Some(idx));
                        return LRESULT(1);
                    }
                }
            }
        }
    }

    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

pub fn start_hotkey_hook(app: AppHandle, enabled: bool) {
    *HOTKEY_APP.lock() = Some(app);
    OVERRIDE_HOTKEYS.store(enabled, Ordering::SeqCst);
    if HOOK_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }

    std::thread::spawn(|| unsafe {
        let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_ll_proc), None, 0) else {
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
