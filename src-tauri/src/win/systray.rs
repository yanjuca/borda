use crate::win::icons::get_icon_for_path;
use crate::win::windows::{focus_window, get_process_exe_path, launch_app};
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
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_READ, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetWindowThreadProcessId, PostMessageW, ShowWindow, SW_RESTORE,
    SW_SHOW, WM_CLOSE,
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

fn expand_known_folder_guid(raw: &str) -> String {
    let trimmed = raw.trim();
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
    trimmed.to_string()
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
        if reg_type != REG_SZ {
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
        Some(String::from_utf16_lossy(&wide[..len]))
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

/// Discovers active Windows 11 system tray apps by cross-referencing
/// HKCU\Control Panel\NotifyIconSettings with currently running processes.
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

                // Skip noisy internal Windows shell binaries that aren't user tray apps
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

struct FindPidWinCtx {
    target_pid: u32,
    found: HWND,
}

unsafe extern "system" fn find_pid_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut FindPidWinCtx);
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == ctx.target_pid {
        let mut buf = [0u16; 64];
        let len = windows::Win32::UI::WindowsAndMessaging::GetWindowTextW(hwnd, &mut buf);
        if len > 0 {
            ctx.found = hwnd;
            return BOOL(0);
        }
    }
    BOOL(1)
}

pub fn activate_systray_item(pid: u32, exe_path: &str) -> Result<(), String> {
    // First try to restore/focus an existing window of that process
    let mut ctx = FindPidWinCtx {
        target_pid: pid,
        found: HWND::default(),
    };
    unsafe {
        let _ = EnumWindows(
            Some(find_pid_window_proc),
            LPARAM(&mut ctx as *mut FindPidWinCtx as isize),
        );
        if !ctx.found.is_invalid() {
            let _ = ShowWindow(ctx.found, SW_SHOW);
            let _ = ShowWindow(ctx.found, SW_RESTORE);
            focus_window(ctx.found.0 as usize as u64);
            return Ok(());
        }
    }

    // Single-instance tray apps (Discord, Steam, Spotify, ShareX, etc.) reopen their UI when launched again
    if !exe_path.is_empty() {
        launch_app(exe_path, None)?;
    }
    Ok(())
}

pub fn close_systray_item(pid: u32) -> Result<(), String> {
    // Try graceful WM_CLOSE on any window owned by PID, then fallback to TerminateProcess
    let mut ctx = FindPidWinCtx {
        target_pid: pid,
        found: HWND::default(),
    };
    unsafe {
        let _ = EnumWindows(
            Some(find_pid_window_proc),
            LPARAM(&mut ctx as *mut FindPidWinCtx as isize),
        );
        if !ctx.found.is_invalid() {
            let _ = PostMessageW(ctx.found, WM_CLOSE, WPARAM(0), LPARAM(0));
            return Ok(());
        }

        if let Ok(handle) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let _ = TerminateProcess(handle, 0);
            let _ = CloseHandle(handle);
            return Ok(());
        }
    }
    Err("Não foi possível encerrar o processo".to_string())
}

pub fn open_native_tray_overflow() {
    let cls = wide_null("NotifyIconOverflowWindow");
    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) {
            if !hwnd.is_invalid() {
                let _ = ShowWindow(hwnd, SW_SHOW);
                focus_window(hwnd.0 as usize as u64);
            }
        }
    }
}
