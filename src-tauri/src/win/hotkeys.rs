use once_cell::sync::{Lazy, OnceCell};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::Security::{
    GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThreadId, OpenProcess, OpenProcessToken, WaitForSingleObject,
    INFINITE, PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU,
    VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, PostThreadMessageW, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED,
    LLKHF_INJECTED, MSG, SW_HIDE, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN,
    WM_SYSKEYUP,
};

const BORDA_INJECT_TAG: usize = 0x424F_5244; // "BORD"

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyPayload {
    pub action: String,
    pub index: Option<usize>,
}

enum WorkerCmd {
    Emit {
        action: &'static str,
        index: Option<usize>,
    },
    /// Forward a non-Borda Win+<Key> combo (e.g. Win+E, Win+D, Win+Shift+S, Win+Arrows, Win+.)
    /// in strict atomic order: `[Win DOWN (extended), key DOWN]` so Windows executes it natively!
    ForwardWinCombo {
        win_vk: u32,
        win_scan: u16,
        key_vk: u32,
        key_scan: u16,
        key_extended: bool,
    },
    /// Release Win through the same FIFO queue so fast combos never deliver Win UP before Win DOWN!
    ReleaseWinPassthrough {
        win_vk: u32,
        win_scan: u16,
    },
    Trace(&'static str, u32, u32, u32),
}

static OVERRIDE_HOTKEYS: AtomicBool = AtomicBool::new(true);
static LAUNCHER_ENABLED: AtomicBool = AtomicBool::new(true);
static CLIPBOARD_ENABLED: AtomicBool = AtomicBool::new(true);
static HOOK_STARTED: AtomicBool = AtomicBool::new(false);

// Deferred-Win state machine:
// While a Win key is buffered (`WIN_BUFFERED == true`, `WIN_PASSTHROUGH == false`), Windows has
// NEVER received `Win DOWN` at all -> 0.00% chance of Start Menu or native `Win+V`/`Win+A`/`Win+N`
// ever firing! The instant any non-Borda key is pressed (e.g. E, D, R, Shift, Arrows, .), we
// transition to `WIN_PASSTHROUGH = true` and atomically inject `[Win DOWN, key DOWN]`.
static WIN_BUFFERED: AtomicBool = AtomicBool::new(false);
static WIN_PASSTHROUGH: AtomicBool = AtomicBool::new(false);
static WIN_COMBO_CONSUMED: AtomicBool = AtomicBool::new(false);
static ACTIVE_WIN_VK: AtomicU32 = AtomicU32::new(0);
static ACTIVE_WIN_SCAN: AtomicU32 = AtomicU32::new(0);
static SWALLOWED_VK: AtomicU32 = AtomicU32::new(0);

static HOTKEY_APP: Lazy<Mutex<Option<AppHandle>>> = Lazy::new(|| Mutex::new(None));
static WORKER_TX: OnceCell<mpsc::Sender<WorkerCmd>> = OnceCell::new();
static HELPER_IPC_TX: Lazy<Mutex<Option<mpsc::Sender<String>>>> = Lazy::new(|| Mutex::new(None));
static HELPER_STREAM_WRITER: Lazy<Mutex<Option<TcpStream>>> = Lazy::new(|| Mutex::new(None));
static LOCAL_HOOK_TID: AtomicU32 = AtomicU32::new(0);
static HELPER_ACTIVE: AtomicBool = AtomicBool::new(false);

fn sync_helper_config() {
    if let Some(tx) = HELPER_IPC_TX.lock().as_ref() {
        let o = OVERRIDE_HOTKEYS.load(Ordering::SeqCst) as u8;
        let l = LAUNCHER_ENABLED.load(Ordering::SeqCst) as u8;
        let c = CLIPBOARD_ENABLED.load(Ordering::SeqCst) as u8;
        let _ = tx.send(format!("CFG {} {} {}\n", o, l, c));
    }
}

pub fn set_override_hotkeys(enabled: bool) {
    OVERRIDE_HOTKEYS.store(enabled, Ordering::SeqCst);
    sync_helper_config();
}

pub fn set_launcher_enabled(enabled: bool) {
    LAUNCHER_ENABLED.store(enabled, Ordering::SeqCst);
    sync_helper_config();
}

pub fn set_clipboard_enabled(enabled: bool) {
    CLIPBOARD_ENABLED.store(enabled, Ordering::SeqCst);
    sync_helper_config();
}

fn trace_log_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Borda")
        .join("hotkey_trace.log")
}

fn ensure_worker_thread() -> &'static mpsc::Sender<WorkerCmd> {
    WORKER_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<WorkerCmd>();
        std::thread::spawn(move || {
            let log_path = trace_log_path();
            let _ = std::fs::write(&log_path, "");
            let mut trace_lines: u32 = 0;

            while let Ok(cmd) = rx.recv() {
                match cmd {
                    WorkerCmd::Emit { action, index } => {
                        if let Some(writer) = HELPER_STREAM_WRITER.lock().as_mut() {
                            let idx_str = index
                                .map(|i| i.to_string())
                                .unwrap_or_else(|| "-".to_string());
                            let _ = writeln!(writer, "EMIT {} {}", action, idx_str);
                            let _ = writer.flush();
                        } else if let Some(app) = HOTKEY_APP.lock().as_ref() {
                            let _ = app.emit(
                                "borda://hotkey",
                                HotkeyPayload {
                                    action: action.to_string(),
                                    index,
                                },
                            );
                        }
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
                    WorkerCmd::Trace(tag, vk, msg, flags) => {
                        if trace_lines < 250 {
                            trace_lines += 1;
                            if let Ok(mut f) = OpenOptions::new()
                                .create(true)
                                .append(true)
                                .open(&log_path)
                            {
                                let _ = writeln!(
                                    f,
                                    "{} vk=0x{:02X} msg=0x{:03X} flags=0x{:02X}",
                                    tag, vk, msg, flags
                                );
                            }
                        }
                    }
                }
            }
        });
        tx
    })
}

#[inline]
fn send_worker(cmd: WorkerCmd) {
    if let Some(tx) = WORKER_TX.get() {
        let _ = tx.send(cmd);
    }
}

#[inline]
unsafe fn is_key_currently_down(vk: VIRTUAL_KEY) -> bool {
    (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0
}

unsafe extern "system" fn keyboard_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam.0 != 0 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);

        // Pass through ONLY our own tagged SendInput events (and generic injected events that
        // aren't Win keys, so third-party remappers sending VK_LWIN still get caught if needed!)
        if kb.dwExtraInfo == BORDA_INJECT_TAG {
            return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
        }
        let is_injected = (kb.flags.0 & LLKHF_INJECTED.0) != 0;
        let vk = kb.vkCode;
        let is_win_vk = vk == VK_LWIN.0 as u32 || vk == VK_RWIN.0 as u32;
        if is_injected && !is_win_vk {
            return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
        }

        let scan = kb.scanCode as u16;
        let is_extended = (kb.flags.0 & LLKHF_EXTENDED.0) != 0;
        let msg = wparam.0 as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

        let any_feature_enabled = LAUNCHER_ENABLED.load(Ordering::Relaxed)
            || OVERRIDE_HOTKEYS.load(Ordering::Relaxed)
            || CLIPBOARD_ENABLED.load(Ordering::Relaxed);

        if is_win_vk {
            if is_down {
                if !any_feature_enabled {
                    return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
                }

                // Self-heal if a previous WIN_PASSTHROUGH missed its Win UP (e.g. Win+L lock screen
                // or Snipping Tool capture overlay): if win32k says Win is NOT currently held, reset!
                if WIN_PASSTHROUGH.load(Ordering::Relaxed)
                    && !is_key_currently_down(VK_LWIN)
                    && !is_key_currently_down(VK_RWIN)
                {
                    WIN_PASSTHROUGH.store(false, Ordering::Release);
                    WIN_BUFFERED.store(false, Ordering::Release);
                    WIN_COMBO_CONSUMED.store(false, Ordering::Release);
                    send_worker(WorkerCmd::Trace("WIN_HEAL_RESET", vk, msg, kb.flags.0));
                }

                if !WIN_BUFFERED.load(Ordering::Relaxed) && !WIN_PASSTHROUGH.load(Ordering::Relaxed) {
                    // Only skip buffering when Ctrl or Alt is ALREADY held (e.g. Ctrl+Win+Arrows
                    // for Virtual Desktops — which NEVER triggers Start Menu).
                    let ctrl_or_alt_held =
                        is_key_currently_down(VK_CONTROL) || is_key_currently_down(VK_MENU);
                    if ctrl_or_alt_held {
                        send_worker(WorkerCmd::Trace("WIN_DOWN_MOD_PASS", vk, msg, kb.flags.0));
                        return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
                    }

                    WIN_BUFFERED.store(true, Ordering::Release);
                    WIN_PASSTHROUGH.store(false, Ordering::Release);
                    WIN_COMBO_CONSUMED.store(false, Ordering::Release);
                    ACTIVE_WIN_VK.store(vk, Ordering::Relaxed);
                    ACTIVE_WIN_SCAN.store(scan as u32, Ordering::Relaxed);
                    send_worker(WorkerCmd::Trace("WIN_DOWN_BUF", vk, msg, kb.flags.0));
                }

                if WIN_PASSTHROUGH.load(Ordering::Relaxed) {
                    return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
                }
                // SWALLOW Win DOWN! Windows has ZERO knowledge Win was pressed.
                return LRESULT(1);
            } else if is_up {
                let was_buffered = WIN_BUFFERED.swap(false, Ordering::AcqRel);
                let was_passthrough = WIN_PASSTHROUGH.swap(false, Ordering::AcqRel);
                let was_consumed = WIN_COMBO_CONSUMED.swap(false, Ordering::AcqRel);
                SWALLOWED_VK.store(0, Ordering::Relaxed);

                if was_passthrough {
                    send_worker(WorkerCmd::Trace("WIN_UP_PASS_REL", vk, msg, kb.flags.0));
                    send_worker(WorkerCmd::ReleaseWinPassthrough {
                        win_vk: vk,
                        win_scan: scan,
                    });
                    return LRESULT(1);
                }

                if was_buffered {
                    if !was_consumed && LAUNCHER_ENABLED.load(Ordering::Relaxed) {
                        send_worker(WorkerCmd::Trace("WIN_UP_LAUNCHER", vk, msg, kb.flags.0));
                        send_worker(WorkerCmd::Emit {
                            action: "toggle-launcher",
                            index: None,
                        });
                    } else if !was_consumed && !LAUNCHER_ENABLED.load(Ordering::Relaxed) {
                        send_worker(WorkerCmd::ForwardWinCombo {
                            win_vk: vk,
                            win_scan: scan,
                            key_vk: vk,
                            key_scan: scan,
                            key_extended: true,
                        });
                        send_worker(WorkerCmd::ReleaseWinPassthrough {
                            win_vk: vk,
                            win_scan: scan,
                        });
                    } else {
                        send_worker(WorkerCmd::Trace("WIN_UP_CONSUMED", vk, msg, kb.flags.0));
                    }
                    return LRESULT(1);
                }
                send_worker(WorkerCmd::Trace("WIN_UP_UNBUF", vk, msg, kb.flags.0));
            }
            return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
        }

        // Swallow matching KeyUp for a Borda hotkey we intercepted so focused apps see no stray keyup
        if is_up && SWALLOWED_VK.load(Ordering::Relaxed) == vk {
            SWALLOWED_VK.store(0, Ordering::Relaxed);
            return LRESULT(1);
        }

        // While Win is buffered (Windows hasn't seen Win DOWN yet), decide on the very first keydown:
        // - Borda shortcut (Win+V, Win+A, Win+N, Win+1..9) -> swallow BOTH Win & Key forever!
        // - Any other key (Win+E, Win+D, Win+R, Win+Shift+S, Win+Arrows, Win+., Win+L) ->
        //   transition to passthrough & atomically inject `[Win DOWN, key DOWN]`!
        if is_down && WIN_BUFFERED.load(Ordering::Relaxed) && !WIN_PASSTHROUGH.load(Ordering::Relaxed) {
            // Swallow auto-repeat of an already-consumed Borda hotkey so holding Win+V never double-toggles
            if WIN_COMBO_CONSUMED.load(Ordering::Relaxed) && SWALLOWED_VK.load(Ordering::Relaxed) == vk {
                return LRESULT(1);
            }

            let ctrl_held = is_key_currently_down(VK_CONTROL);
            let alt_held = is_key_currently_down(VK_MENU);

            if !ctrl_held && !alt_held {
                // Win + V -> Borda Clipboard History
                if vk == 0x56 && CLIPBOARD_ENABLED.load(Ordering::Relaxed) {
                    WIN_COMBO_CONSUMED.store(true, Ordering::Release);
                    SWALLOWED_VK.store(vk, Ordering::Relaxed);
                    send_worker(WorkerCmd::Trace("COMBO_WIN_V", vk, msg, kb.flags.0));
                    send_worker(WorkerCmd::Emit {
                        action: "toggle-clipboard",
                        index: None,
                    });
                    return LRESULT(1);
                }

                if OVERRIDE_HOTKEYS.load(Ordering::Relaxed) {
                    // Win + A -> Borda Control Center
                    if vk == 0x41 {
                        WIN_COMBO_CONSUMED.store(true, Ordering::Release);
                        SWALLOWED_VK.store(vk, Ordering::Relaxed);
                        send_worker(WorkerCmd::Trace("COMBO_WIN_A", vk, msg, kb.flags.0));
                        send_worker(WorkerCmd::Emit {
                            action: "toggle-control-center",
                            index: None,
                        });
                        return LRESULT(1);
                    }
                    // Win + N -> Borda Notification & Calendar Center
                    if vk == 0x4E {
                        WIN_COMBO_CONSUMED.store(true, Ordering::Release);
                        SWALLOWED_VK.store(vk, Ordering::Relaxed);
                        send_worker(WorkerCmd::Trace("COMBO_WIN_N", vk, msg, kb.flags.0));
                        send_worker(WorkerCmd::Emit {
                            action: "toggle-notifications",
                            index: None,
                        });
                        return LRESULT(1);
                    }
                    // Win + 1..9 -> Focus/Launch 1st..9th app on Borda bar
                    if (0x31..=0x39).contains(&vk) {
                        let idx = (vk - 0x31) as usize;
                        WIN_COMBO_CONSUMED.store(true, Ordering::Release);
                        SWALLOWED_VK.store(vk, Ordering::Relaxed);
                        send_worker(WorkerCmd::Trace("COMBO_WIN_NUM", vk, msg, kb.flags.0));
                        send_worker(WorkerCmd::Emit {
                            action: "activate-index",
                            index: Some(idx),
                        });
                        return LRESULT(1);
                    }
                }
            }

            // Don't drop out of Borda buffering for a bare modifier key unless followed by another key?
            // No: Win+Shift+S needs Win+Shift delivered to Windows before S! Just forward cleanly.
            let is_mod = vk == VK_LCONTROL.0 as u32
                || vk == VK_RCONTROL.0 as u32
                || vk == VK_LMENU.0 as u32
                || vk == VK_RMENU.0 as u32
                || vk == VK_LSHIFT.0 as u32
                || vk == VK_RSHIFT.0 as u32;
            let _ = is_mod;

            WIN_PASSTHROUGH.store(true, Ordering::Release);
            let win_vk = ACTIVE_WIN_VK.load(Ordering::Relaxed);
            let win_scan = ACTIVE_WIN_SCAN.load(Ordering::Relaxed) as u16;
            send_worker(WorkerCmd::Trace("COMBO_NATIVE_FWD", vk, msg, kb.flags.0));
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

    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

fn is_current_process_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

fn spawn_local_hook_thread() {
    if LOCAL_HOOK_TID.load(Ordering::SeqCst) != 0 || HELPER_ACTIVE.load(Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| unsafe {
        let tid = GetCurrentThreadId();
        LOCAL_HOOK_TID.store(tid, Ordering::SeqCst);
        let hmod: HINSTANCE = GetModuleHandleW(None).map(Into::into).unwrap_or_default();
        let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_ll_proc), hmod, 0) else {
            LOCAL_HOOK_TID.store(0, Ordering::SeqCst);
            send_worker(WorkerCmd::Trace("HOOK_INSTALL_FAILED", 0, 0, 0));
            return;
        };
        send_worker(WorkerCmd::Trace("HOOK_INSTALLED", 0, 0, 0));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = UnhookWindowsHookEx(hook);
        LOCAL_HOOK_TID.store(0, Ordering::SeqCst);
    });
}

fn stop_local_hook_thread() {
    let tid = LOCAL_HOOK_TID.swap(0, Ordering::SeqCst);
    if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

fn spawn_elevated_helper_server() {
    let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
        return;
    };
    let Ok(addr) = listener.local_addr() else {
        return;
    };
    let port = addr.port();
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let token = format!("{:x}-{:x}", pid, nanos);
    let expected_token = token.clone();

    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let Ok(read_stream) = stream.try_clone() else {
                continue;
            };
            let mut reader = BufReader::new(read_stream);
            let mut hello = String::new();
            if reader.read_line(&mut hello).is_err() {
                continue;
            }
            let Some(tok) = hello.trim().strip_prefix("HELLO ") else {
                continue;
            };
            if tok != expected_token {
                continue;
            }

            HELPER_ACTIVE.store(true, Ordering::SeqCst);
            stop_local_hook_thread();

            let (tx, rx) = mpsc::channel::<String>();
            *HELPER_IPC_TX.lock() = Some(tx);
            sync_helper_config();

            std::thread::spawn(move || {
                let mut writer = stream;
                while let Ok(cmd) = rx.recv() {
                    if writer.write_all(cmd.as_bytes()).is_err() || writer.flush().is_err() {
                        break;
                    }
                }
            });

            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("EMIT ") {
                    let mut parts = rest.split_whitespace();
                    if let Some(action) = parts.next() {
                        let index = parts.next().and_then(|s| s.parse::<usize>().ok());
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
                }
                line.clear();
            }

            *HELPER_IPC_TX.lock() = None;
            HELPER_ACTIVE.store(false, Ordering::SeqCst);
            spawn_local_hook_thread();
            break;
        }
    });

    if let Ok(exe) = std::env::current_exe() {
        let exe_w: Vec<u16> = exe
            .as_os_str()
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let args = format!(
            "--hotkey-helper --port {} --parent-pid {} --token {}",
            port, pid, token
        );
        let args_w: Vec<u16> = args.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let _ = ShellExecuteW(
                None,
                w!("runas"),
                PCWSTR(exe_w.as_ptr()),
                PCWSTR(args_w.as_ptr()),
                None,
                SW_HIDE,
            );
        }
    }
}

pub fn shutdown_hotkey_hook() {
    if let Some(tx) = HELPER_IPC_TX.lock().take() {
        let _ = tx.send("QUIT\n".to_string());
    }
    stop_local_hook_thread();
}

pub fn run_hotkey_helper_from_args() {
    let args: Vec<String> = std::env::args().collect();
    let mut port: Option<u16> = None;
    let mut parent_pid: Option<u32> = None;
    let mut token: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--port" if i + 1 < args.len() => {
                port = args[i + 1].parse().ok();
                i += 2;
            }
            "--parent-pid" if i + 1 < args.len() => {
                parent_pid = args[i + 1].parse().ok();
                i += 2;
            }
            "--token" if i + 1 < args.len() => {
                token = Some(args[i + 1].clone());
                i += 2;
            }
            _ => i += 1,
        }
    }

    let (Some(port), Some(token)) = (port, token) else {
        return;
    };

    let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) else {
        return;
    };
    if writeln!(stream, "HELLO {}", token).is_err() || stream.flush().is_err() {
        return;
    }
    let Ok(read_stream) = stream.try_clone() else {
        return;
    };
    *HELPER_STREAM_WRITER.lock() = Some(stream);
    let _ = ensure_worker_thread();

    let hook_tid = unsafe { GetCurrentThreadId() };

    if let Some(pid) = parent_pid {
        std::thread::spawn(move || unsafe {
            if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                let _ = WaitForSingleObject(handle, INFINITE);
                let _ = CloseHandle(handle);
            }
            let _ = PostThreadMessageW(hook_tid, WM_QUIT, WPARAM(0), LPARAM(0));
        });
    }

    std::thread::spawn(move || {
        let mut reader = BufReader::new(read_stream);
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap_or(0) > 0 {
            let trimmed = line.trim();
            if trimmed == "QUIT" {
                break;
            }
            if let Some(rest) = trimmed.strip_prefix("CFG ") {
                let mut parts = rest.split_whitespace();
                if let (Some(o), Some(l), Some(c)) = (parts.next(), parts.next(), parts.next()) {
                    OVERRIDE_HOTKEYS.store(o == "1", Ordering::SeqCst);
                    LAUNCHER_ENABLED.store(l == "1", Ordering::SeqCst);
                    CLIPBOARD_ENABLED.store(c == "1", Ordering::SeqCst);
                }
            }
            line.clear();
        }
        unsafe {
            let _ = PostThreadMessageW(hook_tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    });

    unsafe {
        let hmod: HINSTANCE = GetModuleHandleW(None).map(Into::into).unwrap_or_default();
        let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_ll_proc), hmod, 0) else {
            send_worker(WorkerCmd::Trace("HELPER_HOOK_FAILED", 0, 0, 0));
            return;
        };
        send_worker(WorkerCmd::Trace("HELPER_HOOK_INSTALLED", 0, 0, 0));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = UnhookWindowsHookEx(hook);
    }
}

pub fn start_hotkey_hook(
    app: AppHandle,
    _borda_hwnd: isize,
    override_hotkeys: bool,
    launcher_enabled: bool,
    clipboard_enabled: bool,
) {
    *HOTKEY_APP.lock() = Some(app);
    OVERRIDE_HOTKEYS.store(override_hotkeys, Ordering::SeqCst);
    LAUNCHER_ENABLED.store(launcher_enabled, Ordering::SeqCst);
    CLIPBOARD_ENABLED.store(clipboard_enabled, Ordering::SeqCst);
    let _ = ensure_worker_thread();
    if HOOK_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }

    spawn_local_hook_thread();
    if !is_current_process_elevated() {
        spawn_elevated_helper_server();
    }
}
