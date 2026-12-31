use crate::win::com::ComGuard;
use crate::win::icons::{get_icon_for_path, hicon_to_png_data_url};
use crate::win::taskbar::find_explorer_tray_hwnd;
use crate::win::windows::{focus_window, get_process_exe_path, launch_app};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicIsize, Ordering};
use crate::events::{CoreEvent, EventSender};
use windows::core::{GUID, Interface, PCWSTR, VARIANT};
use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationElement3,
    IUIAutomationInvokePattern, TreeScope_Descendants, UIA_AutomationIdPropertyId,
    UIA_InvokePatternId,
};
use windows::Win32::UI::Shell::{
    NIF_GUID, NIF_ICON, NIF_MESSAGE, NIF_STATE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETVERSION, NIS_HIDDEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, EnumChildWindows, EnumWindows, GetClassNameW, GetCursorPos,
    GetMessageW, GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId, IsWindow,
    IsWindowVisible, PostMessageW, RegisterClassW, RegisterWindowMessageW, SendMessageTimeoutW,
    SendNotifyMessageW, SetWindowPos, ShowWindowAsync, TranslateMessage, ASFW_ANY, GWL_EXSTYLE,
    GWL_STYLE, HICON, HWND_BROADCAST, HWND_TOPMOST, MSG, MSGFLT_ALLOW, SMTO_ABORTIFHUNG,
    SWP_NOACTIVATE, SW_RESTORE, SW_SHOW, WM_CLOSE, WM_CONTEXTMENU, WM_COPYDATA, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP, WNDCLASSW, WS_CAPTION, WS_CHILD,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_SYSMENU,
};

const SHELL_TRAY_SIGNATURE: u32 = 0x3475_3423;
const NIN_SELECT: u32 = 0x0400;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayItem {
    pub id: String,
    pub name: String,
    pub tooltip: String,
    pub exe_path: String,
    pub pid: u32,
    pub icon_data_url: Option<String>,
    pub is_live_tray: bool,
}

#[derive(Debug, Clone)]
struct LiveTrayIcon {
    id: String,
    hwnd: u64,
    uid: u32,
    callback_message: u32,
    version: u32,
    tooltip: String,
    pid: u32,
    exe_path: String,
    icon_data_url: Option<String>,
    hidden: bool,
}

#[repr(C)]
struct ShellTrayHeader {
    signature: u32,
    message: u32,
}

static LIVE_TRAY_ICONS: Lazy<Mutex<HashMap<String, LiveTrayIcon>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));
static PROXY_TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static PROXY_EVENTS: Lazy<Mutex<Option<EventSender>>> = Lazy::new(|| Mutex::new(None));

fn wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn utf16_cstr(slice: &[u16]) -> String {
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..end]).trim().to_string()
}

fn make_live_key(hwnd: u64, uid: u32, guid: &Option<String>) -> String {
    if let Some(g) = guid {
        format!("guid:{}", g)
    } else {
        format!("hwnd:{}:{}", hwnd, uid)
    }
}

fn friendly_name_from_exe(exe_path: &str, tooltip: &str) -> String {
    if !tooltip.is_empty() {
        if let Some(first_line) = tooltip.lines().next() {
            let trimmed = first_line.trim();
            if !trimmed.is_empty() && trimmed.len() <= 48 {
                return trimmed.to_string();
            }
        }
    }
    Path::new(exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|stem| {
            let mut chars = stem.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => "App".to_string(),
            }
        })
        .unwrap_or_else(|| "App".to_string())
}

fn broadcast_taskbar_created() {
    let msg_name = wide_null("TaskbarCreated");
    unsafe {
        let msg = RegisterWindowMessageW(PCWSTR(msg_name.as_ptr()));
        if msg != 0 {
            let _ = SendNotifyMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0));
        }
    }
}

fn emit_tray_updated() {
    if let Some(tx) = PROXY_EVENTS.lock().as_ref() {
        let items = get_systray_items();
        let _ = tx.try_send(CoreEvent::TrayUpdated(items));
    }
}

unsafe fn handle_tray_copydata(cds: &COPYDATASTRUCT) {
    if cds.dwData != 1 || cds.lpData.is_null() || (cds.cbData as usize) < 8 + 24 {
        return;
    }

    let raw = std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
    let header = &*(raw.as_ptr() as *const ShellTrayHeader);
    if header.signature != SHELL_TRAY_SIGNATURE {
        return;
    }

    let payload = &raw[8..];
    if payload.len() < 24 {
        return;
    }

    let read_u32 = |off: usize| -> u32 {
        u32::from_ne_bytes([
            payload[off],
            payload[off + 1],
            payload[off + 2],
            payload[off + 3],
        ])
    };

    let cb_size = read_u32(0) as usize;
    let hwnd_raw = read_u32(4) as usize as u64;
    let uid = read_u32(8);
    let flags = read_u32(12);
    let callback_message = read_u32(16);
    let hicon_raw = read_u32(20) as usize;

    if hwnd_raw == 0 {
        return;
    }

    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == std::process::id() {
        return;
    }

    let tip = if (flags & NIF_TIP.0) != 0 && payload.len() >= 24 + 128 {
        let max_u16 = if cb_size >= 280 && payload.len() >= 280 {
            128
        } else {
            64.min((payload.len() - 24) / 2)
        };
        let slice = std::slice::from_raw_parts(payload[24..].as_ptr() as *const u16, max_u16);
        Some(utf16_cstr(slice))
    } else {
        None
    };

    let dw_state = if payload.len() >= 284 { read_u32(280) } else { 0 };
    let dw_state_mask = if payload.len() >= 288 { read_u32(284) } else { 0 };
    let version = if payload.len() >= 804 { read_u32(800) } else { 0 };

    let guid = if (flags & NIF_GUID.0) != 0 && payload.len() >= 952 {
        let g = &*(payload[936..].as_ptr() as *const GUID);
        if g.data1 != 0 || g.data2 != 0 || g.data3 != 0 {
            Some(format!("{:08X}-{:04X}-{:04X}", g.data1, g.data2, g.data3))
        } else {
            None
        }
    } else {
        None
    };

    let key = make_live_key(hwnd_raw, uid, &guid);

    match header.message {
        x if x == NIM_DELETE.0 => {
            let removed = LIVE_TRAY_ICONS.lock().remove(&key).is_some();
            if removed {
                emit_tray_updated();
            }
        }
        x if x == NIM_SETVERSION.0 => {
            let mut map = LIVE_TRAY_ICONS.lock();
            if let Some(entry) = map.get_mut(&key) {
                entry.version = version;
            }
        }
        x if x == NIM_ADD.0 || x == NIM_MODIFY.0 => {
            let exe_path = get_process_exe_path(pid);
            let icon_url = if (flags & NIF_ICON.0) != 0 && hicon_raw != 0 {
                hicon_to_png_data_url(HICON(hicon_raw as *mut std::ffi::c_void))
            } else {
                None
            };

            let mut map = LIVE_TRAY_ICONS.lock();
            let entry = map.entry(key.clone()).or_insert_with(|| LiveTrayIcon {
                id: key,
                hwnd: hwnd_raw,
                uid,
                callback_message: 0,
                version: 0,
                tooltip: String::new(),
                pid,
                exe_path: exe_path.clone(),
                icon_data_url: None,
                hidden: false,
            });

            entry.hwnd = hwnd_raw;
            entry.uid = uid;
            entry.pid = pid;
            if !exe_path.is_empty() {
                entry.exe_path = exe_path;
            }
            if (flags & NIF_MESSAGE.0) != 0 && callback_message != 0 {
                entry.callback_message = callback_message;
            }
            if let Some(t) = tip {
                if !t.is_empty() {
                    entry.tooltip = t;
                }
            }
            if let Some(img) = icon_url {
                entry.icon_data_url = Some(img);
            } else if entry.icon_data_url.is_none() && !entry.exe_path.is_empty() {
                entry.icon_data_url = get_icon_for_path(&entry.exe_path);
            }
            if (flags & NIF_STATE.0) != 0 && (dw_state_mask & NIS_HIDDEN.0) != 0 {
                entry.hidden = (dw_state & NIS_HIDDEN.0) != 0;
            }
            drop(map);
            emit_tray_updated();
        }
        _ => {}
    }
}

unsafe extern "system" fn notify_child_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn proxy_tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_COPYDATA && lparam.0 != 0 {
        let cds = &*(lparam.0 as *const COPYDATASTRUCT);
        handle_tray_copydata(cds);

        // Forward to Explorer's real Shell_TrayWnd so native Windows shell stays in sync
        let explorer = find_explorer_tray_hwnd();
        if !explorer.is_invalid() && explorer != hwnd {
            let mut result: usize = 0;
            let _ = SendMessageTimeoutW(
                explorer,
                WM_COPYDATA,
                wparam,
                lparam,
                SMTO_ABORTIFHUNG,
                400,
                Some(&mut result),
            );
            return LRESULT(result as isize);
        }
        return LRESULT(1);
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Starts Borda's native `Shell_TrayWnd` proxy so real Windows tray apps send live icons,
/// tooltips, and accept genuine left/right-click context menu callbacks.
pub fn start_tray_server(events: EventSender) {
    *PROXY_EVENTS.lock() = Some(events);
    if PROXY_TRAY_HWND.load(Ordering::SeqCst) != 0 {
        return;
    }

    // Ensure Explorer's real Shell_TrayWnd is cached BEFORE we register our proxy!
    let _ = find_explorer_tray_hwnd();

    std::thread::spawn(|| unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };

        let cls_name = wide_null("Shell_TrayWnd");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proxy_tray_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(cls_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let notify_cls = wide_null("TrayNotifyWnd");
        let notify_wc = WNDCLASSW {
            lpfnWndProc: Some(notify_child_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(notify_cls.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&notify_wc);

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            PCWSTR(cls_name.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            hinstance,
            None,
        ) else {
            return;
        };

        // Create TrayNotifyWnd child so apps checking FindWindowEx(Shell_TrayWnd, "TrayNotifyWnd") succeed
        let _ = CreateWindowExW(
            Default::default(),
            PCWSTR(notify_cls.as_ptr()),
            PCWSTR::null(),
            WS_CHILD,
            0,
            0,
            0,
            0,
            hwnd,
            None,
            hinstance,
            None,
        );

        // Allow elevated/UIAccess processes to deliver Shell_NotifyIconW WM_COPYDATA across UIPI
        let _ = ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);

        // Place above Explorer's Shell_TrayWnd in Z-order so FindWindow("Shell_TrayWnd") hits us first
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOACTIVATE);
        PROXY_TRAY_HWND.store(hwnd.0 as isize, Ordering::SeqCst);

        // Ask all running Windows apps to re-register their tray icons into our proxy
        std::thread::sleep(std::time::Duration::from_millis(250));
        broadcast_taskbar_created();

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = DestroyWindow(hwnd);
        PROXY_TRAY_HWND.store(0, Ordering::SeqCst);
    });
}

pub fn stop_tray_server() {
    let raw = PROXY_TRAY_HWND.swap(0, Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let hwnd = HWND(raw as *mut std::ffi::c_void);
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        broadcast_taskbar_created();
    }
}

/// Sends a genuine Windows tray click (left, double-left, or right-click native context menu!)
/// directly to the owning app's tray callback message.
/// Returns `Ok(true)` if handled natively by a live tray callback, or `Ok(false)` when the item
/// is a registry-discovered tray icon so the UI can present Borda's own tray context menu.
pub fn click_systray_item(id: &str, button: &str, double_click: bool) -> Result<bool, String> {
    let live = {
        let map = LIVE_TRAY_ICONS.lock();
        map.get(id).cloned()
    };

    if let Some(icon) = live {
        let hwnd = HWND(icon.hwnd as *mut std::ffi::c_void);
        if !unsafe { IsWindow(hwnd).as_bool() } {
            LIVE_TRAY_ICONS.lock().remove(id);
            return Ok(false);
        }

        if icon.callback_message == 0 {
            if button == "right" {
                return Ok(false);
            }
            activate_systray_item(icon.pid, &icon.exe_path)?;
            return Ok(true);
        }

        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }

        let is_right = button == "right";
        let raw_hwnd = icon.hwnd;
        let dispatch = move || unsafe {
            let target_hwnd = HWND(raw_hwnd as *mut std::ffi::c_void);
            let _ = AllowSetForegroundWindow(if icon.pid != 0 { icon.pid } else { ASFW_ANY });
            focus_window(raw_hwnd);

            let xy_wparam = WPARAM((((pt.y as u16) as usize) << 16) | ((pt.x as u16) as usize));
            let is_v4 = icon.version >= 4;

            let send_event = |mouse_msg: u32| {
                if is_v4 {
                    let lp = LPARAM(
                        ((((icon.uid as u16) as usize) << 16) | ((mouse_msg as u16) as usize))
                            as isize,
                    );
                    let _ = PostMessageW(target_hwnd, icon.callback_message, xy_wparam, lp);
                } else {
                    let _ = PostMessageW(
                        target_hwnd,
                        icon.callback_message,
                        WPARAM(icon.uid as usize),
                        LPARAM(mouse_msg as isize),
                    );
                }
            };

            if is_right {
                send_event(WM_RBUTTONDOWN);
                send_event(WM_RBUTTONUP);
                // Per Shell_NotifyIcon spec, WM_CONTEXTMENU is only sent for NOTIFYICON_VERSION_4;
                // sending it on v0/v3 icons cancels/re-triggers Win32 TrackPopupMenu!
                if is_v4 {
                    send_event(WM_CONTEXTMENU);
                }
            } else if double_click {
                send_event(WM_LBUTTONDBLCLK);
            } else {
                send_event(WM_LBUTTONDOWN);
                send_event(WM_LBUTTONUP);
                if is_v4 {
                    send_event(NIN_SELECT);
                }
            }
        };

        if is_right {
            // Brief 55ms delay lets Borda's TOPMOST Control Center dismiss cleanly first
            // so the native Windows tray popup menu opens unobstructed above the desktop.
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(55));
                dispatch();
            });
        } else {
            dispatch();
        }
        return Ok(true);
    }

    // Check Windows 11 live XAML Overflow / Tray UI Automation buttons (`uia:<name>`)
    if let Some(uia_name) = id.strip_prefix("uia:") {
        let target_name = uia_name.to_string();
        let is_right = button == "right";
        if is_right {
            // Brief 60ms delay lets Borda's TOPMOST Control Center close cleanly first so the
            // real native Windows tray popup menu opens unobstructed above the desktop!
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(60));
                let _ = trigger_win11_uia_tray_action(&target_name, true);
            });
            return Ok(true);
        } else if trigger_win11_uia_tray_action(&target_name, false) {
            return Ok(true);
        }
    }

    // Registry-discovered tray item fallback: signal UI to open Borda's compact tray menu
    Ok(false)
}

// ── Windows 11 Native XAML System Tray UI Automation Bridge ─────────────────
// Reads real `NotifyItemIcon` buttons inside Explorer's `TopLevelWindowForOverflowXamlIsland`
// and `Shell_TrayWnd` (`DesktopWindowContentBridge`), enabling 100% genuine native right-click
// context menus via `IUIAutomationElement3::ShowContextMenu()` with zero DLL injection!

struct FindClassCtx {
    target_class: &'static str,
    found: Vec<HWND>,
}

unsafe extern "system" fn find_windows_by_class_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut FindClassCtx);
    let mut buf = [0u16; 128];
    let len = GetClassNameW(hwnd, &mut buf);
    if len > 0 {
        let cls = String::from_utf16_lossy(&buf[..len as usize]);
        if cls == ctx.target_class {
            ctx.found.push(hwnd);
        }
    }
    BOOL(1)
}

fn find_win11_tray_bridge_hwnds() -> Vec<HWND> {
    let mut bridges = Vec::new();
    unsafe {
        // 1. Overflow XAML Island (holds all hidden tray icons like PowerToys, Figma, Raycast, etc.)
        let mut ov_ctx = FindClassCtx {
            target_class: "TopLevelWindowForOverflowXamlIsland",
            found: Vec::new(),
        };
        let _ = EnumWindows(
            Some(find_windows_by_class_proc),
            LPARAM(&mut ov_ctx as *mut FindClassCtx as isize),
        );

        let mut containers = ov_ctx.found;

        // 2. Explorer's primary Shell_TrayWnd (holds any user-pinned visible tray icons)
        let explorer = find_explorer_tray_hwnd();
        if !explorer.is_invalid() {
            containers.push(explorer);
        }

        for container in containers {
            let mut br_ctx = FindClassCtx {
                target_class: "Windows.UI.Composition.DesktopWindowContentBridge",
                found: Vec::new(),
            };
            let _ = EnumChildWindows(
                container,
                Some(find_windows_by_class_proc),
                LPARAM(&mut br_ctx as *mut FindClassCtx as isize),
            );
            bridges.extend(br_ctx.found);
        }
    }
    bridges
}

fn collect_win11_uia_tray_names() -> Vec<String> {
    let _com = ComGuard::init_mta();
    let bridges = find_win11_tray_bridge_hwnds();
    if bridges.is_empty() {
        return Vec::new();
    }

    let mut names = Vec::new();
    let mut seen = HashSet::new();

    unsafe {
        let Ok(uia): Result<IUIAutomation, _> =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
        else {
            return names;
        };
        let Ok(cond) = uia.CreatePropertyCondition(
            UIA_AutomationIdPropertyId,
            &VARIANT::from("NotifyItemIcon"),
        ) else {
            return names;
        };

        for bridge in bridges {
            let Ok(root) = uia.ElementFromHandle(bridge) else {
                continue;
            };
            let Ok(arr) = root.FindAll(TreeScope_Descendants, &cond) else {
                continue;
            };
            let count = arr.Length().unwrap_or(0);
            for i in 0..count {
                let Ok(el) = arr.GetElement(i) else {
                    continue;
                };
                if let Ok(bstr) = el.CurrentName() {
                    let name = bstr.to_string().trim().to_string();
                    if !name.is_empty() && seen.insert(name.to_lowercase()) {
                        names.push(name);
                    }
                }
            }
        }
    }

    names
}

fn trigger_win11_uia_tray_action(target_name: &str, right_click: bool) -> bool {
    let _com = ComGuard::init_mta();
    let bridges = find_win11_tray_bridge_hwnds();
    if bridges.is_empty() {
        return false;
    }

    let target_lower = target_name.to_lowercase();
    let target_first = target_lower.lines().next().unwrap_or("").trim().to_string();

    unsafe {
        let Ok(uia): Result<IUIAutomation, _> =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
        else {
            return false;
        };
        let Ok(cond) = uia.CreatePropertyCondition(
            UIA_AutomationIdPropertyId,
            &VARIANT::from("NotifyItemIcon"),
        ) else {
            return false;
        };

        let mut matched: Option<IUIAutomationElement> = None;

        'outer: for bridge in bridges {
            let Ok(root) = uia.ElementFromHandle(bridge) else {
                continue;
            };
            let Ok(arr) = root.FindAll(TreeScope_Descendants, &cond) else {
                continue;
            };
            let count = arr.Length().unwrap_or(0);
            for i in 0..count {
                let Ok(el) = arr.GetElement(i) else {
                    continue;
                };
                let Ok(bstr) = el.CurrentName() else {
                    continue;
                };
                let name = bstr.to_string().trim().to_lowercase();
                let first = name.lines().next().unwrap_or("").trim();
                if name == target_lower
                    || (!target_first.is_empty() && first == target_first)
                    || (!target_first.is_empty() && name.starts_with(&target_first))
                {
                    matched = Some(el);
                    break 'outer;
                }
            }
        }

        let Some(el) = matched else {
            return false;
        };

        if right_click {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            if let Ok(el3) = el.cast::<IUIAutomationElement3>() {
                if el3.ShowContextMenu().is_ok() {
                    return true;
                }
            }
            false
        } else if let Ok(unk) = el.GetCurrentPattern(UIA_InvokePatternId) {
            if let Ok(invoke) = unk.cast::<IUIAutomationInvokePattern>() {
                return invoke.Invoke().is_ok();
            }
            false
        } else {
            false
        }
    }
}

// ── Registry Fallback Merge (for apps that ignore TaskbarCreated) ────────────

fn expand_env_vars(raw: &str) -> String {
    if !raw.contains('%') {
        return raw.to_string();
    }
    let wide = wide_null(raw);
    unsafe {
        let needed = ExpandEnvironmentStringsW(PCWSTR(wide.as_ptr()), None);
        if needed == 0 || needed > 4096 {
            return raw.to_string();
        }
        let mut buf = vec![0u16; needed as usize];
        let written = ExpandEnvironmentStringsW(PCWSTR(wide.as_ptr()), Some(&mut buf));
        if written == 0 {
            return raw.to_string();
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }
}

fn read_reg_string(hkey: HKEY, value_name: &str) -> Option<String> {
    let wname = wide_null(value_name);
    let mut reg_type = REG_VALUE_TYPE::default();
    let mut buf_size: u32 = 0;

    unsafe {
        if RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            Some(&mut reg_type),
            None,
            Some(&mut buf_size),
        )
        .is_err()
            || buf_size == 0
        {
            return None;
        }
        if reg_type != REG_SZ && reg_type != REG_EXPAND_SZ {
            return None;
        }

        let mut buf = vec![0u8; buf_size as usize];
        if RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr()),
            Some(&mut buf_size),
        )
        .is_err()
        {
            return None;
        }

        let wide = std::slice::from_raw_parts(buf.as_ptr() as *const u16, (buf_size / 2) as usize);
        let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
        let s = String::from_utf16_lossy(&wide[..end]).trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    }
}

fn running_processes_by_basename() -> HashMap<String, (u32, String)> {
    let mut map = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return map;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let name = utf16_cstr(&entry.szExeFile).to_lowercase();
                if !name.is_empty() && !map.contains_key(&name) {
                    let full = get_process_exe_path(entry.th32ProcessID);
                    map.insert(name, (entry.th32ProcessID, full));
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    map
}

fn is_ignored_tray_exe(basename: &str) -> bool {
    matches!(
        basename,
        "explorer.exe"
            | "borda.exe"
            | "shellexperiencehost.exe"
            | "startmenuexperiencehost.exe"
            | "searchhost.exe"
            | "runtimebroker.exe"
            | "svchost.exe"
            | "sihost.exe"
            | "taskhostw.exe"
            | "dwm.exe"
            | "ctfmon.exe"
            | "securityhealthsystray.exe"
    )
}

pub fn get_systray_items() -> Vec<TrayItem> {
    let mut items = Vec::new();
    let mut seen_exes = HashSet::new();

    // 1. Live tray icons captured directly from Shell_NotifyIconW WM_COPYDATA
    {
        let mut map = LIVE_TRAY_ICONS.lock();
        map.retain(|_, v| unsafe { IsWindow(HWND(v.hwnd as *mut std::ffi::c_void)).as_bool() });
        for icon in map.values() {
            if icon.hidden {
                continue;
            }
            if !icon.exe_path.is_empty() {
                seen_exes.insert(icon.exe_path.to_lowercase());
            }
            let name = friendly_name_from_exe(&icon.exe_path, &icon.tooltip);
            items.push(TrayItem {
                id: icon.id.clone(),
                name,
                tooltip: if icon.tooltip.is_empty() {
                    icon.exe_path.clone()
                } else {
                    icon.tooltip.clone()
                },
                exe_path: icon.exe_path.clone(),
                pid: icon.pid,
                icon_data_url: icon.icon_data_url.clone(),
                is_live_tray: true,
            });
        }
    }

    // 2. Read NotifyIconSettings registry table for metadata (icon, exe_path, pid, tooltip)
    struct RegTrayEntry {
        exe_path: String,
        pid: u32,
        tooltip: String,
        name: String,
    }
    let procs = running_processes_by_basename();
    let mut reg_entries: Vec<RegTrayEntry> = Vec::new();
    let mut reg_seen_exes = HashSet::new();
    let base_key_w = wide_null(r"Control Panel\NotifyIconSettings");
    unsafe {
        let mut root_hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(base_key_w.as_ptr()),
            0,
            KEY_READ,
            &mut root_hkey,
        )
        .is_ok()
        {
            let mut idx = 0u32;
            loop {
                let mut name_buf = [0u16; 256];
                let mut name_len = name_buf.len() as u32;
                let st = RegEnumKeyExW(
                    root_hkey,
                    idx,
                    windows::core::PWSTR(name_buf.as_mut_ptr()),
                    &mut name_len,
                    None,
                    windows::core::PWSTR::null(),
                    None,
                    None,
                );
                if st.is_err() {
                    break;
                }
                idx += 1;

                let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                let sub_w = wide_null(&sub_name);
                let mut sub_hkey = HKEY::default();
                if RegOpenKeyExW(root_hkey, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut sub_hkey)
                    .is_ok()
                {
                    if let Some(raw_exe) = read_reg_string(sub_hkey, "ExecutablePath") {
                        let expanded = expand_env_vars(&raw_exe);
                        let basename = Path::new(&expanded)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("")
                            .to_lowercase();

                        if !basename.is_empty() && !is_ignored_tray_exe(&basename) {
                            if let Some((pid, real_exe)) = procs.get(&basename) {
                                let resolved_exe = if !real_exe.is_empty() {
                                    real_exe.clone()
                                } else {
                                    expanded
                                };
                                if reg_seen_exes.insert(resolved_exe.to_lowercase()) {
                                    let tooltip = read_reg_string(sub_hkey, "InitialTooltip")
                                        .unwrap_or_else(|| basename.clone());
                                    let name = friendly_name_from_exe(&resolved_exe, &tooltip);
                                    reg_entries.push(RegTrayEntry {
                                        exe_path: resolved_exe,
                                        pid: *pid,
                                        tooltip,
                                        name,
                                    });
                                }
                            }
                        }
                    }
                    let _ = RegCloseKey(sub_hkey);
                }
            }
            let _ = RegCloseKey(root_hkey);
        }
    }

    // 3. Windows 11 live UIA NotifyItemIcon icons (supports genuine native right-click menus!)
    let uia_names = collect_win11_uia_tray_names();
    for uia_name in uia_names {
        let uia_lower = uia_name.to_lowercase();
        let uia_first = uia_lower.lines().next().unwrap_or("").trim().to_string();

        // Skip Windows Security clutter unless user explicitly wants it; keep all real apps
        let matched_reg = reg_entries.iter().find(|r| {
            let r_tip = r.tooltip.to_lowercase();
            let r_name = r.name.to_lowercase();
            let r_stem = Path::new(&r.exe_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            (!r_tip.is_empty() && (uia_lower.contains(&r_tip) || r_tip.contains(&uia_first)))
                || (!r_name.is_empty()
                    && (uia_lower.contains(&r_name) || r_name.contains(&uia_first)))
                || (r_stem.len() >= 3 && uia_lower.contains(&r_stem))
        });

        let (exe_path, pid, icon_data_url) = if let Some(r) = matched_reg {
            if !seen_exes.insert(r.exe_path.to_lowercase()) {
                continue;
            }
            (
                r.exe_path.clone(),
                r.pid,
                get_icon_for_path(&r.exe_path),
            )
        } else {
            // Try matching against running processes by first word of tooltip (e.g. "PowerToys", "Raycast")
            let first_word = uia_first
                .split(|c: char| !c.is_alphanumeric())
                .find(|w| w.len() >= 3)
                .unwrap_or("");
            if let Some((_, (pid, exe))) = procs.iter().find(|(bname, _)| {
                !is_ignored_tray_exe(bname)
                    && !first_word.is_empty()
                    && bname.contains(first_word)
            }) {
                if !exe.is_empty() && !seen_exes.insert(exe.to_lowercase()) {
                    continue;
                }
                (exe.clone(), *pid, get_icon_for_path(exe))
            } else {
                (String::new(), 0, None)
            }
        };

        let display_name = friendly_name_from_exe(&exe_path, &uia_name);
        items.push(TrayItem {
            id: format!("uia:{}", uia_name),
            name: display_name,
            tooltip: uia_name,
            exe_path,
            pid,
            icon_data_url,
            is_live_tray: true,
        });
    }

    // 4. Add any remaining registry-detected tray apps not yet represented
    for r in reg_entries {
        if seen_exes.insert(r.exe_path.to_lowercase()) {
            items.push(TrayItem {
                id: format!("reg:{}", r.exe_path.to_lowercase()),
                name: r.name,
                tooltip: r.tooltip,
                icon_data_url: get_icon_for_path(&r.exe_path),
                exe_path: r.exe_path,
                pid: r.pid,
                is_live_tray: false,
            });
        }
    }

    items.sort_by(|a, b| {
        b.is_live_tray
            .cmp(&a.is_live_tray)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    items
}

struct FindPidWinCtx {
    target_pid: u32,
    found_hwnd: HWND,
}

unsafe extern "system" fn find_window_by_pid_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut FindPidWinCtx);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid != ctx.target_pid {
        return BOOL(1);
    }

    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    let is_tool = (ex & WS_EX_TOOLWINDOW.0) != 0;
    let has_app_chrome = (style & (WS_CAPTION.0 | WS_SYSMENU.0)) != 0;

    let mut title_buf = [0u16; 128];
    let tlen = GetWindowTextW(hwnd, &mut title_buf);

    if !is_tool && (has_app_chrome || tlen > 0 || IsWindowVisible(hwnd).as_bool()) {
        ctx.found_hwnd = hwnd;
        return BOOL(0);
    }
    BOOL(1)
}

pub fn activate_systray_item(pid: u32, exe_path: &str) -> Result<(), String> {
    let mut ctx = FindPidWinCtx {
        target_pid: pid,
        found_hwnd: HWND::default(),
    };
    unsafe {
        let _ = EnumWindows(
            Some(find_window_by_pid_proc),
            LPARAM(&mut ctx as *mut FindPidWinCtx as isize),
        );
    }

    if !ctx.found_hwnd.is_invalid() {
        unsafe {
            let _ = ShowWindowAsync(ctx.found_hwnd, SW_SHOW);
            let _ = ShowWindowAsync(ctx.found_hwnd, SW_RESTORE);
        }
        focus_window(ctx.found_hwnd.0 as usize as u64);
        return Ok(());
    }

    if !exe_path.is_empty() {
        return launch_app(exe_path, None);
    }
    Err("Não foi possível ativar o item da bandeja".to_string())
}

pub fn close_systray_item(pid: u32, _exe_path: &str) -> Result<(), String> {
    let mut ctx = FindPidWinCtx {
        target_pid: pid,
        found_hwnd: HWND::default(),
    };
    unsafe {
        let _ = EnumWindows(
            Some(find_window_by_pid_proc),
            LPARAM(&mut ctx as *mut FindPidWinCtx as isize),
        );
    }
    if !ctx.found_hwnd.is_invalid() {
        unsafe {
            let _ = PostMessageW(ctx.found_hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        return Ok(());
    }
    // Headless background tray app: cleanly terminate the process when explicitly closed
    if pid != 0 && pid != std::process::id() {
        unsafe {
            if let Ok(handle) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                let res = TerminateProcess(handle, 0);
                let _ = CloseHandle(handle);
                if res.is_ok() {
                    return Ok(());
                }
            }
        }
    }
    Err("Não foi possível encerrar este aplicativo da bandeja".to_string())
}

pub fn open_native_tray_overflow() {
    unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
            VK_B, VK_LWIN, VK_RETURN,
        };
        let make_key = |vk: VIRTUAL_KEY, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: if up {
                        KEYEVENTF_KEYUP
                    } else {
                        Default::default()
                    },
                    ..Default::default()
                },
            },
        };
        let inputs = [
            make_key(VK_LWIN, false),
            make_key(VK_B, false),
            make_key(VK_B, true),
            make_key(VK_LWIN, true),
            make_key(VK_RETURN, false),
            make_key(VK_RETURN, true),
        ];
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}
