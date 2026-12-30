use crate::win::com::run_winrt_mta;
use crate::win::taskbar::primary_hmonitor;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::process::Command;
use windows::core::PCWSTR;
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Win32::Devices::Bluetooth::{
    BluetoothFindDeviceClose, BluetoothFindFirstDevice, BluetoothFindFirstRadio,
    BluetoothFindNextDevice, BluetoothFindRadioClose, BluetoothIsConnectable,
    BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS, BLUETOOTH_FIND_RADIO_PARAMS,
};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, SetMonitorBrightness, PHYSICAL_MONITOR,
};
use windows::Win32::Foundation::{CloseHandle, FILETIME, GENERIC_READ, GENERIC_WRITE, HANDLE, HWND};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Power::{GetSystemPowerStatus, SetSuspendState, SYSTEM_POWER_STATUS};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::SystemInformation::{
    GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS: u32 = 0x0023_0498;
const IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS: u32 = 0x0023_049C;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct DisplayBrightness {
    uc_display_policy: u8,
    uc_ac_brightness: u8,
    uc_dc_brightness: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatteryState {
    pub has_battery: bool,
    pub percent: u8,
    pub is_charging: bool,
    pub is_plugged_in: bool,
    pub remaining_seconds: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrightnessState {
    pub supported: bool,
    pub level: u8,
    pub method: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BluetoothDeviceInfo {
    pub name: String,
    pub address: String,
    pub connected: bool,
    pub remembered: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BluetoothState {
    pub available: bool,
    pub enabled: bool,
    pub devices: Vec<BluetoothDeviceInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemTelemetry {
    pub user_name: String,
    pub host_name: String,
    pub uptime_seconds: u64,
    pub cpu_percent: u8,
    pub mem_percent: u8,
    pub mem_used_gb: f32,
    pub mem_total_gb: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemOverview {
    pub battery: BatteryState,
    pub brightness: BrightnessState,
    pub bluetooth: BluetoothState,
    pub wifi_radio_on: Option<bool>,
    pub telemetry: SystemTelemetry,
}

struct CpuSample {
    idle: u64,
    kernel: u64,
    user: u64,
    last_percent: u8,
}

static CPU_SAMPLE: Lazy<Mutex<CpuSample>> = Lazy::new(|| {
    Mutex::new(CpuSample {
        idle: 0,
        kernel: 0,
        user: 0,
        last_percent: 0,
    })
});

fn wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

pub fn get_battery_state() -> BatteryState {
    let mut sps = SYSTEM_POWER_STATUS::default();
    let ok = unsafe { GetSystemPowerStatus(&mut sps).is_ok() };
    if !ok {
        return BatteryState {
            has_battery: false,
            percent: 100,
            is_charging: false,
            is_plugged_in: true,
            remaining_seconds: None,
        };
    }

    let no_battery = (sps.BatteryFlag & 128) != 0 || sps.BatteryLifePercent == 255;
    let is_plugged_in = sps.ACLineStatus == 1;
    let is_charging = (sps.BatteryFlag & 8) != 0;
    let remaining_seconds = if sps.BatteryLifeTime != u32::MAX && sps.BatteryLifeTime > 0 {
        Some(sps.BatteryLifeTime)
    } else {
        None
    };

    BatteryState {
        has_battery: !no_battery,
        percent: if no_battery {
            100
        } else {
            sps.BatteryLifePercent.min(100)
        },
        is_charging,
        is_plugged_in,
        remaining_seconds,
    }
}

fn get_lcd_brightness() -> Option<u8> {
    let path = wide_null(r"\\.\LCD");
    unsafe {
        let Ok(handle) = CreateFileW(
            PCWSTR(path.as_ptr()),
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            HANDLE::default(),
        ) else {
            return None;
        };

        let mut db = DisplayBrightness::default();
        let mut returned: u32 = 0;
        let ok = DeviceIoControl(
            handle,
            IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS,
            None,
            0,
            Some(&mut db as *mut _ as *mut _),
            std::mem::size_of::<DisplayBrightness>() as u32,
            Some(&mut returned),
            None,
        )
        .is_ok();
        let _ = CloseHandle(handle);

        if !ok {
            return None;
        }
        let sps = get_battery_state();
        let level = if sps.is_plugged_in {
            db.uc_ac_brightness
        } else {
            db.uc_dc_brightness
        };
        Some(level.min(100))
    }
}

fn set_lcd_brightness(level: u8) -> bool {
    let clamped = level.min(100);
    let path = wide_null(r"\\.\LCD");
    unsafe {
        let Ok(handle) = CreateFileW(
            PCWSTR(path.as_ptr()),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            HANDLE::default(),
        ) else {
            return false;
        };

        let db = DisplayBrightness {
            uc_display_policy: 3, // apply to both AC and DC
            uc_ac_brightness: clamped,
            uc_dc_brightness: clamped,
        };
        let mut returned: u32 = 0;
        let ok = DeviceIoControl(
            handle,
            IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS,
            Some(&db as *const _ as *const _),
            std::mem::size_of::<DisplayBrightness>() as u32,
            None,
            0,
            Some(&mut returned),
            None,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        ok
    }
}

fn get_ddcci_brightness() -> Option<u8> {
    let hmon = primary_hmonitor();
    if hmon.is_invalid() {
        return None;
    }
    unsafe {
        let mut count: u32 = 0;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            return None;
        }
        let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut monitors).is_err() {
            return None;
        }

        let mut result = None;
        for m in &monitors {
            let mut min = 0u32;
            let mut cur = 0u32;
            let mut max = 0u32;
            if GetMonitorBrightness(m.hPhysicalMonitor, &mut min, &mut cur, &mut max) != 0
                && max > min
            {
                let pct = ((cur.saturating_sub(min) as f64 / (max - min) as f64) * 100.0).round();
                result = Some(pct.clamp(0.0, 100.0) as u8);
                break;
            }
        }
        let _ = DestroyPhysicalMonitors(&monitors);
        result
    }
}

fn set_ddcci_brightness(level: u8) -> bool {
    let hmon = primary_hmonitor();
    if hmon.is_invalid() {
        return false;
    }
    let clamped = level.min(100) as f64;
    unsafe {
        let mut count: u32 = 0;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            return false;
        }
        let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut monitors).is_err() {
            return false;
        }

        let mut any_ok = false;
        for m in &monitors {
            let mut min = 0u32;
            let mut cur = 0u32;
            let mut max = 0u32;
            if GetMonitorBrightness(m.hPhysicalMonitor, &mut min, &mut cur, &mut max) != 0
                && max > min
            {
                let target = min + ((clamped / 100.0) * (max - min) as f64).round() as u32;
                if SetMonitorBrightness(m.hPhysicalMonitor, target) != 0 {
                    any_ok = true;
                }
            }
        }
        let _ = DestroyPhysicalMonitors(&monitors);
        any_ok
    }
}

pub fn get_brightness_state() -> BrightnessState {
    if let Some(level) = get_lcd_brightness() {
        return BrightnessState {
            supported: true,
            level,
            method: "lcd".to_string(),
        };
    }
    if let Some(level) = get_ddcci_brightness() {
        return BrightnessState {
            supported: true,
            level,
            method: "ddcci".to_string(),
        };
    }
    BrightnessState {
        supported: false,
        level: 100,
        method: "unsupported".to_string(),
    }
}

pub fn set_brightness(level: u8) -> Result<(), String> {
    if set_lcd_brightness(level) || set_ddcci_brightness(level) {
        return Ok(());
    }
    Err("Monitor não suporta controle de brilho por hardware (LCD/DDC-CI)".to_string())
}

pub fn get_bluetooth_state() -> BluetoothState {
    unsafe {
        let params = BLUETOOTH_FIND_RADIO_PARAMS {
            dwSize: std::mem::size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32,
        };
        let mut radio_handle = HANDLE::default();
        let find_radio = BluetoothFindFirstRadio(&params, &mut radio_handle);
        let Ok(radio_finder) = find_radio else {
            return BluetoothState {
                available: false,
                enabled: false,
                devices: Vec::new(),
            };
        };

        let enabled = !radio_handle.is_invalid()
            && (BluetoothIsConnectable(radio_handle).as_bool() || !radio_handle.is_invalid());
        let _ = CloseHandle(radio_handle);
        let _ = BluetoothFindRadioClose(radio_finder);

        let mut devices = Vec::new();
        let search = BLUETOOTH_DEVICE_SEARCH_PARAMS {
            dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
            fReturnAuthenticated: true.into(),
            fReturnRemembered: true.into(),
            fReturnUnknown: false.into(),
            fReturnConnected: true.into(),
            fIssueInquiry: false.into(),
            cTimeoutMultiplier: 0,
            hRadio: HANDLE::default(),
        };

        let mut dev_info = BLUETOOTH_DEVICE_INFO {
            dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
            ..Default::default()
        };

        if let Ok(dev_finder) = BluetoothFindFirstDevice(&search, &mut dev_info) {
            loop {
                let end = dev_info
                    .szName
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(dev_info.szName.len());
                let name = String::from_utf16_lossy(&dev_info.szName[..end])
                    .trim()
                    .to_string();
                let addr_bytes = dev_info.Address.Anonymous.rgBytes;
                let address = format!(
                    "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                    addr_bytes[5],
                    addr_bytes[4],
                    addr_bytes[3],
                    addr_bytes[2],
                    addr_bytes[1],
                    addr_bytes[0]
                );

                if !name.is_empty() {
                    devices.push(BluetoothDeviceInfo {
                        name,
                        address,
                        connected: dev_info.fConnected.as_bool(),
                        remembered: dev_info.fRemembered.as_bool(),
                    });
                }

                dev_info = BLUETOOTH_DEVICE_INFO {
                    dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
                    ..Default::default()
                };
                if BluetoothFindNextDevice(dev_finder, &mut dev_info).is_err() {
                    break;
                }
            }
            let _ = BluetoothFindDeviceClose(dev_finder);
        }

        // Connected devices first, then alphabetical
        devices.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });

        BluetoothState {
            available: true,
            enabled,
            devices,
        }
    }
}

pub fn get_system_telemetry() -> SystemTelemetry {
    let user_name = std::env::var("USERNAME").unwrap_or_else(|_| "Usuário".to_string());
    let host_name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows".to_string());
    let uptime_seconds = unsafe { GetTickCount64() / 1000 };

    // Memory
    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let (mem_percent, mem_used_gb, mem_total_gb) = if unsafe { GlobalMemoryStatusEx(&mut mem).is_ok() } {
        let total = mem.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0);
        let avail = mem.ullAvailPhys as f64 / (1024.0 * 1024.0 * 1024.0);
        let used = (total - avail).max(0.0);
        (mem.dwMemoryLoad.min(100) as u8, used as f32, total as f32)
    } else {
        (0, 0.0, 0.0)
    };

    // CPU
    let mut idle_ft = FILETIME::default();
    let mut kernel_ft = FILETIME::default();
    let mut user_ft = FILETIME::default();
    let cpu_percent = if unsafe {
        GetSystemTimes(
            Some(&mut idle_ft),
            Some(&mut kernel_ft),
            Some(&mut user_ft),
        )
        .is_ok()
    } {
        let idle = filetime_to_u64(idle_ft);
        let kernel = filetime_to_u64(kernel_ft);
        let user = filetime_to_u64(user_ft);

        let mut sample = CPU_SAMPLE.lock();
        let pct = if sample.kernel > 0 {
            let d_idle = idle.saturating_sub(sample.idle);
            let d_total = kernel
                .saturating_sub(sample.kernel)
                .saturating_add(user.saturating_sub(sample.user));
            if d_total > 0 {
                let busy = d_total.saturating_sub(d_idle);
                ((busy as f64 / d_total as f64) * 100.0)
                    .round()
                    .clamp(0.0, 100.0) as u8
            } else {
                sample.last_percent
            }
        } else {
            0
        };
        sample.idle = idle;
        sample.kernel = kernel;
        sample.user = user;
        sample.last_percent = pct;
        pct
    } else {
        0
    };

    SystemTelemetry {
        user_name,
        host_name,
        uptime_seconds,
        cpu_percent,
        mem_percent,
        mem_used_gb,
        mem_total_gb,
    }
}

fn query_radio_states_mta() -> (Option<bool>, Option<bool>) {
    let Ok(op) = Radio::GetRadiosAsync() else {
        return (None, None);
    };
    let Ok(radios) = op.get() else {
        return (None, None);
    };
    let mut wifi_on = None;
    let mut bt_on = None;
    let count = radios.Size().unwrap_or(0);
    for i in 0..count {
        let Ok(r) = radios.GetAt(i) else { continue };
        let Ok(kind) = r.Kind() else { continue };
        let Ok(state) = r.State() else { continue };
        if kind == RadioKind::WiFi {
            wifi_on = Some(state == RadioState::On);
        } else if kind == RadioKind::Bluetooth {
            bt_on = Some(state == RadioState::On);
        }
    }
    (wifi_on, bt_on)
}

pub fn toggle_radio(kind_str: &str) -> Result<bool, String> {
    let target = match kind_str {
        "wifi" => RadioKind::WiFi,
        "bluetooth" => RadioKind::Bluetooth,
        _ => return Err(format!("Rádio desconhecido: {}", kind_str)),
    };

    run_winrt_mta(2500, move || {
        let radios = Radio::GetRadiosAsync()
            .map_err(|e| e.to_string())?
            .get()
            .map_err(|e| e.to_string())?;
        let count = radios.Size().unwrap_or(0);
        for i in 0..count {
            let Ok(r) = radios.GetAt(i) else { continue };
            if r.Kind().ok() == Some(target) {
                let cur = r.State().map_err(|e| e.to_string())?;
                let next = if cur == RadioState::On {
                    RadioState::Off
                } else {
                    RadioState::On
                };
                let _ = r
                    .SetStateAsync(next)
                    .map_err(|e| e.to_string())?
                    .get()
                    .map_err(|e| e.to_string())?;
                return Ok(next == RadioState::On);
            }
        }
        Err("Adaptador de rádio não encontrado".to_string())
    })
    .unwrap_or_else(|| Err("Tempo esgotado ao alternar rádio".to_string()))
}

pub fn get_system_overview() -> SystemOverview {
    let (wifi_radio_on, bt_radio_on) =
        run_winrt_mta(700, query_radio_states_mta).unwrap_or((None, None));
    let mut bluetooth = get_bluetooth_state();
    if let Some(is_on) = bt_radio_on {
        bluetooth.available = true;
        bluetooth.enabled = is_on;
    }

    SystemOverview {
        battery: get_battery_state(),
        brightness: get_brightness_state(),
        bluetooth,
        wifi_radio_on,
        telemetry: get_system_telemetry(),
    }
}

pub fn open_ms_settings(uri: &str) {
    // Allowlist strictly ms-settings: URIs
    if !uri.starts_with("ms-settings:") {
        return;
    }
    let op = wide_null("open");
    let target = wide_null(uri);
    unsafe {
        let _ = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn open_task_manager() {
    let op = wide_null("open");
    let target = wide_null("taskmgr.exe");
    unsafe {
        let _ = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn open_external_url(url: &str) {
    // Allowlist strictly official Borda GitHub URLs
    if !url.starts_with("https://github.com/yanjuca/borda") {
        return;
    }
    let op = wide_null("open");
    let target = wide_null(url);
    unsafe {
        let _ = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

pub fn power_action(action: &str) -> Result<(), String> {
    match action {
        "lock" => {
            unsafe { LockWorkStation().map_err(|e| e.to_string()) }
        }
        "sleep" => {
            let ok = unsafe { SetSuspendState(false, false, false) };
            if ok.as_bool() {
                Ok(())
            } else {
                Err("Falha ao suspender o sistema".to_string())
            }
        }
        "restart" => {
            Command::new("shutdown")
                .args(["/r", "/t", "0"])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        "shutdown" => {
            Command::new("shutdown")
                .args(["/s", "/t", "0"])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        _ => Err(format!("Ação de energia desconhecida: {}", action)),
    }
}
