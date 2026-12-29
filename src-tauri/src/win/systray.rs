use crate::win::icons::get_icon_for_path;
use crate::win::windows::{focus_window, get_class_name, get_process_exe_path, launch_app};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::{GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_READ, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    PostMessageW, ShowWindowAsync, GWL_EXSTYLE, GWL_STYLE, SW_RESTORE, SW_SHOW, WM_CLOSE,
    WS_CAPTION, WS_EX_TOOLWINDOW, WS_SYSMENU,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayItem {
    pub id: String,
    pub name: String,
    pub tooltip: String,
    pub exe_path: String,
    pub pid: u32,
    pub icon_data_url: Option<String>,
}

fn wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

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

fn expand_known_folder_guid(raw: &str) -> String {
    let trimmed = expand_env_vars(raw.trim());
    if trimmed.starts_with('{') {
        if let Some(end) = trimmed.find('}') {
            let guid_str = &trimmed[1..end];
            let hex: String = guid_str.chars().filter(|&c| c != '-').collect();
            if hex.len() == 32 {
                if let Ok(val) = u128::from_str_radix(&hex, 16) {
                    let guid = GUID::from_u128(val);
                    unsafe {
                        if let Ok(pwstr) = SHGetKnownFolderPath(&guid, KF_FLAG_DEFAULT, None) {
                            let base = pwstr.to_string().unwrap_or_default();
                            CoTaskMemFree(Some(pwstr.0 as *const _));
                            if !base.is_empty() {
                                let rest = &trimmed[end + 1..];
                                return format!("{}{}", base, rest);
                            }
                        }
                    }
                }
            }
        }
    }
    trimmed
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

        let wide: Vec<u16> = buf
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let len = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
        let val = String::from_utf16_lossy(&wide[..len]);
        if reg_type == REG_EXPAND_SZ {
            Some(expand_env_vars(&val))
        } else {
            Some(val)
        }
    }
}

fn running_processes_by_exe() -> HashMap<String, Vec<u32>> {
    let mut map: HashMap<String, Vec<u32>> = HashMap::new();
    let my_pid = std::process::id();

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
                let pid = entry.th32ProcessID;
                if pid > 4 && pid != my_pid {
                    let exe = get_process_exe_path(pid);
                    if !exe.is_empty() {
                        map.entry(exe.to_lowercase()).or_default().push(pid);
                    }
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

fn friendly_name(exe_path: &str, tooltip: &str) -> String {
    let clean_tip = tooltip.lines().next().unwrap_or("").trim();
    if !clean_tip.is_empty() && clean_tip.len() <= 40 {
        return clean_tip.to_string();
    }
    if let Some(stem) = Path::new(exe_path).file_stem().and_then(|s| s.to_str()) {
        let mut chars = stem.chars();
        if let Some(first) = chars.next() {
            return format!("{}{}", first.to_uppercase(), chars.as_str());
        }
    }
    "Tray App".to_string()
}

pub fn get_systray_items() -> Vec<TrayItem> {
    let running = running_processes_by_exe();
    let mut items = Vec::new();
    let mut seen_exes: HashSet<String> = HashSet::new();

    let subkey = wide_null(r"Control Panel\NotifyIconSettings");
    unsafe {
        let mut root_key = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut root_key,
        )
        .is_err()
        {
            return items;
        }

        let mut index: u32 = 0;
        loop {
            let mut name_buf = [0u16; 256];
            let mut name_len = name_buf.len() as u32;
            let status = RegEnumKeyExW(
                root_key,
                index,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            );
            index += 1;
            if status.is_err() {
                break;
            }

            let child_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let child_wide = wide_null(&child_name);
            let mut child_key = HKEY::default();
            if RegOpenKeyExW(
                root_key,
                PCWSTR(child_wide.as_ptr()),
                0,
                KEY_READ,
                &mut child_key,
            )
            .is_err()
            {
                continue;
            }

            if let Some(raw_exe) = read_reg_string(child_key, "ExecutablePath") {
                let expanded = expand_known_folder_guid(&raw_exe);
                let lower = expanded.to_lowercase();

                let skip = lower.ends_with("explorer.exe")
                    || lower.ends_with("sihost.exe")
                    || lower.ends_with("shellexperiencehost.exe")
                    || lower.ends_with("borda.exe");

                if !skip && !lower.is_empty() {
                    if let Some(pids) = running.get(&lower) {
                        if let Some(&pid) = pids.first() {
                            if seen_exes.insert(lower.clone()) {
                                let tooltip = read_reg_string(child_key, "InitialTooltip")
                                    .unwrap_or_default();
                                let name = friendly_name(&expanded, &tooltip);
                                let icon_data_url = get_icon_for_path(&expanded);
                                items.push(TrayItem {
                                    id: child_name,
                                    name,
                                    tooltip: if tooltip.is_empty() {
                                        expanded.clone()
                                    } else {
                                        tooltip
                                    },
                                    exe_path: expanded,
                                    pid,
                                    icon_data_url,
                                });
                            }
                        }
                    }
                }
            }

            let _ = RegCloseKey(child_key);
        }

        let _ = RegCloseKey(root_key);
    }

    items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    items
}

struct FindAppWinCtx {
    target_pids: HashSet<u32>,
    visible_match: HWND,
    hidden_app_match: HWND,
}

fn is_internal_os_helper_class(cls: &str) -> bool {
    matches!(
        cls,
        "IME"
            | "MSCTFIME UI"
            | "GDI+ Hook Window Class"
            | "OleMainThreadWndClass"
            | "CicMarshalWndClass"
            | "DummyDWMListenerWindow"
    )
}

unsafe extern "system" fn find_app_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut FindAppWinCtx);
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if !ctx.target_pids.contains(&pid) {
        return BOOL(1);
    }

    let cls = get_class_name(hwnd);
    if is_internal_os_helper_class(&cls) {
        return BOOL(1);
    }

    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
        return BOOL(1);
    }

    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    let looks_like_app_win = (style & (WS_CAPTION.0 | WS_SYSMENU.0)) != 0;
    if !looks_like_app_win {
        return BOOL(1);
    }

    let mut buf = [0u16; 128];
    let len = GetWindowTextW(hwnd, &mut buf);
    if len <= 0 {
        return BOOL(1);
    }
    let title = String::from_utf16_lossy(&buf[..len as usize]);
    if matches!(
        title.as_str(),
        "Default IME" | "MSCTFIME UI" | "GDI+ Window" | "OleMainThreadWndName"
    ) {
        return BOOL(1);
    }

    if IsWindowVisible(hwnd).as_bool() {
        ctx.visible_match = hwnd;
        return BOOL(0);
    } else if ctx.hidden_app_match.is_invalid() {
        ctx.hidden_app_match = hwnd;
    }

    BOOL(1)
}

fn collect_pids_for_exe(pid: u32, exe_path: &str) -> HashSet<u32> {
    let mut set = HashSet::new();
    set.insert(pid);
    if !exe_path.is_empty() {
        let running = running_processes_by_exe();
        if let Some(pids) = running.get(&exe_path.to_lowercase()) {
            for &p in pids {
                set.insert(p);
            }
        }
    }
    set
}

pub fn activate_systray_item(pid: u32, exe_path: &str) -> Result<(), String> {
    let target_pids = collect_pids_for_exe(pid, exe_path);
    let mut ctx = FindAppWinCtx {
        target_pids,
        visible_match: HWND::default(),
        hidden_app_match: HWND::default(),
    };

    unsafe {
        let _ = EnumWindows(
            Some(find_app_window_proc),
            LPARAM(&mut ctx as *mut FindAppWinCtx as isize),
        );
        if !ctx.visible_match.is_invalid() {
            let _ = ShowWindowAsync(ctx.visible_match, SW_RESTORE);
            focus_window(ctx.visible_match.0 as usize as u64);
            return Ok(());
        }
    }

    // Prefer re-launching single-instance tray apps (Discord, Steam, Spotify, ShareX)
    // over blindly calling SW_SHOW on an internal hidden window.
    if !exe_path.is_empty() && launch_app(exe_path, None).is_ok() {
        return Ok(());
    }

    if !ctx.hidden_app_match.is_invalid() {
        unsafe {
            let _ = ShowWindowAsync(ctx.hidden_app_match, SW_SHOW);
            let _ = ShowWindowAsync(ctx.hidden_app_match, SW_RESTORE);
        }
        focus_window(ctx.hidden_app_match.0 as usize as u64);
    }

    Ok(())
}

/// Gracefully requests close via WM_CLOSE on real app windows (never silently hard-kills with TerminateProcess).
pub fn close_systray_item(pid: u32, exe_path: &str) -> Result<(), String> {
    let target_pids = collect_pids_for_exe(pid, exe_path);
    let mut ctx = FindAppWinCtx {
        target_pids,
        visible_match: HWND::default(),
        hidden_app_match: HWND::default(),
    };
    unsafe {
        let _ = EnumWindows(
            Some(find_app_window_proc),
            LPARAM(&mut ctx as *mut FindAppWinCtx as isize),
        );
        let target = if !ctx.visible_match.is_invalid() {
            ctx.visible_match
        } else {
            ctx.hidden_app_match
        };
        if !target.is_invalid() {
            let _ = PostMessageW(target, WM_CLOSE, WPARAM(0), LPARAM(0));
            return Ok(());
        }
    }
    Err("Nenhuma janela fechável encontrada para este app da bandeja".to_string())
}

pub fn open_native_tray_overflow() {
    // Open Windows 11 taskbar tray settings / icons page safely
    let _ = launch_app("ms-settings:taskbar", None);
}
