use crate::win::com::ComGuard;
use crate::win::icons::{get_icon_for_hwnd, get_icon_for_uwp, prune_hwnd_cache};
use crate::win::taskbar::{primary_hmonitor, MonitorBounds};
use base64::Engine;
use image::{ImageFormat, RgbaImage};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::io::Cursor;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::{GUID, Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, CloseHandle, COLORREF, HWND, LPARAM, MAX_PATH, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    MonitorFromWindow, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HMONITOR, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::PropertiesSystem::{
    IPropertyStore, SHGetPropertyStoreForWindow, PROPERTYKEY,
};
use windows::Win32::UI::Shell::{
    IShellItem, IShellLinkW, SHCreateItemFromParsingName, SHQueryUserNotificationState,
    ShellExecuteW, ShellLink, QUNS_RUNNING_D3D_FULL_SCREEN, SIGDN_NORMALDISPLAY, SLGP_RAWPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, EnumChildWindows, EnumWindows, GetClassNameW,
    GetForegroundWindow, GetLayeredWindowAttributes, GetPropW, GetWindow, GetWindowLongPtrW,
    GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, IsZoomed, PostMessageW, SetForegroundWindow, ShowWindowAsync, ASFW_ANY,
    GWL_EXSTYLE, GWL_STYLE, GW_OWNER, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, SW_MINIMIZE,
    SW_RESTORE, SW_SHOWNORMAL, WM_CLOSE, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_THICKFRAME,
};

// PKEY_AppUserModel_ID = {9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}, pid 5
const PKEY_APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    pub hwnd: u64,
    pub title: String,
    pub pid: u32,
    pub exe_path: String,
    pub app_id: String,
    pub app_name: String,
    pub is_active: bool,
    pub is_flashing: bool,
    pub is_minimized: bool,
    pub is_maximized: bool,
    pub on_primary_monitor: bool,
    pub rect: [i32; 4],
    pub icon_data_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowSnapshot {
    pub windows: Vec<WindowInfo>,
    pub is_fullscreen: bool,
    pub has_maximized: bool,
    pub foreground_hwnd: u64,
}

struct EnumContext {
    borda_hwnd: isize,
    foreground_hwnd: HWND,
    primary_mon: HMONITOR,
    windows: Vec<WindowInfo>,
}

static APP_NAME_CACHE: Lazy<Mutex<HashMap<String, String>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));

fn wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn get_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

fn get_window_title(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        if copied <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}

pub fn get_process_exe_path(pid: u32) -> String {
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(handle);
        if ok.is_ok() && size > 0 {
            String::from_utf16_lossy(&buf[..size as usize])
        } else {
            String::new()
        }
    }
}

fn get_window_aumid(hwnd: HWND) -> Option<String> {
    let _com = ComGuard::init_sta();
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd).ok()?;
        let prop = store.GetValue(&PKEY_APP_USER_MODEL_ID).ok()?;
        let s = prop.to_string();
        if s.trim().is_empty() {
            None
        } else {
            Some(s.trim().to_string())
        }
    }
}

fn get_uwp_display_name(aumid: &str) -> Option<String> {
    let key = format!("uwp:{}", aumid.to_lowercase());
    {
        let cache = APP_NAME_CACHE.lock();
        if let Some(name) = cache.get(&key) {
            return Some(name.clone());
        }
    }
    let _com = ComGuard::init_sta();
    let shell_path = wide_null(&format!("shell:AppsFolder\\{}", aumid));
    unsafe {
        let item: IShellItem =
            SHCreateItemFromParsingName(PCWSTR(shell_path.as_ptr()), None).ok()?;
        let pwstr = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
        let name = pwstr.to_string().unwrap_or_default().trim().to_string();
        CoTaskMemFree(Some(pwstr.0 as *const _));
        if !name.is_empty() {
            APP_NAME_CACHE.lock().insert(key, name.clone());
            return Some(name);
        }
    }
    None
}

struct ChildPidCtx {
    host_pid: u32,
    child_pid: u32,
}

unsafe extern "system" fn find_corewindow_child_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut ChildPidCtx);
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid != 0 && pid != ctx.host_pid {
        ctx.child_pid = pid;
        return BOOL(0);
    }
    BOOL(1)
}

fn find_uwp_child_pid(hwnd: HWND, host_pid: u32) -> Option<u32> {
    let mut ctx = ChildPidCtx {
        host_pid,
        child_pid: 0,
    };
    unsafe {
        let _ = EnumChildWindows(
            hwnd,
            Some(find_corewindow_child_proc),
            LPARAM(&mut ctx as *mut ChildPidCtx as isize),
        );
    }
    if ctx.child_pid != 0 {
        Some(ctx.child_pid)
    } else {
        None
    }
}

fn read_pe_version_string(exe_path: &str) -> Option<String> {
    let wpath = wide_null(exe_path);
    unsafe {
        let mut handle = 0u32;
        let size = GetFileVersionInfoSizeW(PCWSTR(wpath.as_ptr()), Some(&mut handle));
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(
            PCWSTR(wpath.as_ptr()),
            0,
            size,
            data.as_mut_ptr() as *mut _,
        )
        .is_err()
        {
            return None;
        }

        let mut trans_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut trans_len: u32 = 0;
        let trans_query = wide_null(r"\VarFileInfo\Translation");
        let (lang, cp) = if VerQueryValueW(
            data.as_ptr() as *const _,
            PCWSTR(trans_query.as_ptr()),
            &mut trans_ptr,
            &mut trans_len,
        )
        .as_bool()
            && !trans_ptr.is_null()
            && trans_len >= 4
        {
            let pair = std::slice::from_raw_parts(trans_ptr as *const u16, 2);
            (pair[0], pair[1])
        } else {
            (0x0409, 0x04B0)
        };

        for field in ["FileDescription", "ProductName"] {
            let sub = wide_null(&format!(
                r"\StringFileInfo\{:04x}{:04x}\{}",
                lang, cp, field
            ));
            let mut val_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
            let mut val_len: u32 = 0;
            if VerQueryValueW(
                data.as_ptr() as *const _,
                PCWSTR(sub.as_ptr()),
                &mut val_ptr,
                &mut val_len,
            )
            .as_bool()
                && !val_ptr.is_null()
                && val_len > 1
            {
                let slice = std::slice::from_raw_parts(val_ptr as *const u16, val_len as usize);
                let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
                let s = String::from_utf16_lossy(&slice[..end]).trim().to_string();
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
    }
    None
}

fn friendly_app_name(exe_path: &str, fallback_title: &str) -> String {
    if !exe_path.is_empty() {
        let key = exe_path.to_lowercase();
        {
            let cache = APP_NAME_CACHE.lock();
            if let Some(name) = cache.get(&key) {
                return name.clone();
            }
        }

        let resolved = if key.ends_with(r"\explorer.exe") {
            "Explorador de Arquivos".to_string()
        } else if key.ends_with(r"\windowsterminal.exe") {
            "Windows Terminal".to_string()
        } else if key.ends_with(r"\code.exe") {
            "VS Code".to_string()
        } else if let Some(desc) = read_pe_version_string(exe_path) {
            desc
        } else if let Some(stem) = Path::new(exe_path).file_stem().and_then(|s| s.to_str()) {
            let mut chars = stem.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => fallback_title.to_string(),
            }
        } else {
            fallback_title.to_string()
        };

        APP_NAME_CACHE.lock().insert(key, resolved.clone());
        return resolved;
    }
    fallback_title.to_string()
}

fn is_cloaked(hwnd: HWND) -> bool {
    unsafe {
        let mut cloaked: u32 = 0;
        let res = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut _ as *mut _,
            std::mem::size_of::<u32>() as u32,
        );
        res.is_ok() && cloaked != 0
    }
}

fn is_ignored_shell_class(cls: &str) -> bool {
    matches!(
        cls,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "Windows.UI.Core.CoreWindow"
            | "TaskListThumbnailWnd"
            | "ForegroundStaging"
            | "ApplicationManager_DesktopShellWindow"
            | "BordaAppBarHelperClass"
    )
}

/// Returns true if the current foreground window is a native Windows shell flyout
/// (Start Menu, Search, Quick Settings, Alt+Tab) so Borda doesn't cover it via keep_topmost.
pub fn is_foreground_shell_overlay() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() {
            return false;
        }
        let cls = get_class_name(fg);
        if matches!(
            cls.as_str(),
            "MultitaskingViewFrame"
                | "XamlExplorerHostIslandWindow"
                | "TopLevelWindowForOverflowXamlIsland"
                | "Windows.UI.Core.CoreWindow"
        ) {
            return true;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid != 0 {
            let exe = get_process_exe_path(pid).to_lowercase();
            if exe.ends_with("startmenuexperiencehost.exe")
                || exe.ends_with("searchhost.exe")
                || exe.ends_with("shellexperiencehost.exe")
            {
                return true;
            }
        }
    }
    false
}

unsafe extern "system" fn enum_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut EnumContext);

    if hwnd.0 as isize == ctx.borda_hwnd {
        return BOOL(1);
    }

    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }

    if is_cloaked(hwnd) {
        return BOOL(1);
    }

    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    let is_tool = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
    let is_app = (ex_style & WS_EX_APPWINDOW.0) != 0;
    let is_noactivate = (ex_style & WS_EX_NOACTIVATE.0) != 0;

    if is_tool {
        return BOOL(1);
    }
    if is_noactivate && !is_app {
        return BOOL(1);
    }

    // Native Windows taskbar rule: any owned window without WS_EX_APPWINDOW is excluded
    // (this cleanly hides Raycast, PowerToys Run, overlay popups, and hidden-owner tray hosts).
    if !is_app {
        let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
        if !owner.is_invalid() {
            return BOOL(1);
        }
    }

    // Respect ITaskbarList::DeleteTab property set by Windows Explorer
    let deleted_prop = wide_null("ITaskList_Deleted");
    let prop_val = GetPropW(hwnd, PCWSTR(deleted_prop.as_ptr()));
    if !prop_val.is_invalid() {
        return BOOL(1);
    }

    // Ignore 0%-opacity layered overlay windows
    if (ex_style & WS_EX_LAYERED.0) != 0 {
        let mut color_key = COLORREF(0);
        let mut alpha: u8 = 255;
        let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        if GetLayeredWindowAttributes(
            hwnd,
            Some(&mut color_key),
            Some(&mut alpha),
            Some(&mut flags),
        )
        .is_ok()
            && (flags.0 & LWA_ALPHA.0) != 0
            && alpha == 0
        {
            return BOOL(1);
        }
    }

    let cls = get_class_name(hwnd);
    if is_ignored_shell_class(&cls) {
        return BOOL(1);
    }

    let title = get_window_title(hwnd);
    if title.trim().is_empty() {
        return BOOL(1);
    }

    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err() {
        return BOOL(1);
    }
    let is_minimized = IsIconic(hwnd).as_bool();
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if !is_minimized && (width < 24 || height < 24) {
        return BOOL(1);
    }

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == std::process::id() {
        return BOOL(1);
    }

    let mut exe_path = get_process_exe_path(pid);
    let lower_exe = exe_path.to_lowercase();
    if lower_exe.ends_with("textinputhost.exe")
        || lower_exe.ends_with("startmenuexperiencehost.exe")
        || lower_exe.ends_with("searchhost.exe")
        || lower_exe.ends_with("shellexperiencehost.exe")
        || lower_exe.ends_with("lockapp.exe")
        || lower_exe.ends_with("powertoys.powerlauncher.exe")
        || (lower_exe.ends_with("raycast.exe") && (style & WS_CAPTION.0) == 0)
    {
        return BOOL(1);
    }

    // Properly resolve UWP / Store apps hosted inside ApplicationFrameHost.exe
    let (app_id, app_name, icon_data_url) = if lower_exe.ends_with("applicationframehost.exe") {
        if let Some(aumid) = get_window_aumid(hwnd) {
            exe_path = format!("shell:AppsFolder\\{}", aumid);
            let name = get_uwp_display_name(&aumid).unwrap_or_else(|| title.clone());
            let icon = get_icon_for_uwp(hwnd, &aumid);
            (format!("uwp:{}", aumid.to_lowercase()), name, icon)
        } else if let Some(child_pid) = find_uwp_child_pid(hwnd, pid) {
            let child_exe = get_process_exe_path(child_pid);
            let id = if !child_exe.is_empty() {
                child_exe.to_lowercase()
            } else {
                format!("uwp-title:{}", title.to_lowercase())
            };
            let name = friendly_app_name(&child_exe, &title);
            let icon = get_icon_for_hwnd(hwnd, &child_exe);
            if !child_exe.is_empty() {
                exe_path = child_exe;
            }
            (id, name, icon)
        } else {
            // Skip empty suspended ApplicationFrameHost shells with no CoreWindow or AUMID
            return BOOL(1);
        }
    } else {
        let id = if !lower_exe.is_empty() {
            lower_exe
        } else {
            format!("pid:{}", pid)
        };
        let name = friendly_app_name(&exe_path, &title);
        let icon = get_icon_for_hwnd(hwnd, &exe_path);
        (id, name, icon)
    };

    let win_mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    let on_primary_monitor = win_mon == ctx.primary_mon;

    let hwnd_u64 = hwnd.0 as usize as u64;
    ctx.windows.push(WindowInfo {
        hwnd: hwnd_u64,
        title,
        pid,
        exe_path,
        app_id,
        app_name,
        is_active: hwnd == ctx.foreground_hwnd,
        is_flashing: crate::win::shell_hook::is_hwnd_flashing(hwnd_u64),
        is_minimized,
        is_maximized: IsZoomed(hwnd).as_bool(),
        on_primary_monitor,
        rect: [rect.left, rect.top, rect.right, rect.bottom],
        icon_data_url,
    });

    BOOL(1)
}

pub fn enumerate_windows(borda_hwnd: isize, monitor: &MonitorBounds) -> WindowSnapshot {
    unsafe {
        let fg = GetForegroundWindow();
        let primary_mon = primary_hmonitor();
        let mut ctx = EnumContext {
            borda_hwnd,
            foreground_hwnd: fg,
            primary_mon,
            windows: Vec::new(),
        };

        let _ = EnumWindows(
            Some(enum_window_proc),
            LPARAM(&mut ctx as *mut EnumContext as isize),
        );

        // Sort deterministically by HWND so focusing a window NEVER reorders taskbar items
        ctx.windows.sort_by_key(|w| w.hwnd);

        let active_hwnds: HashSet<u64> = ctx.windows.iter().map(|w| w.hwnd).collect();
        prune_hwnd_cache(&active_hwnds);
        crate::win::shell_hook::prune_flashing_hwnds(&active_hwnds);

        let is_fullscreen = detect_fullscreen(fg, borda_hwnd, primary_mon, monitor);
        let has_maximized = ctx
            .windows
            .iter()
            .any(|w| w.on_primary_monitor && !w.is_minimized && w.is_maximized);

        WindowSnapshot {
            windows: ctx.windows,
            is_fullscreen,
            has_maximized,
            foreground_hwnd: fg.0 as usize as u64,
        }
    }
}

unsafe fn detect_fullscreen(
    fg: HWND,
    borda_hwnd: isize,
    primary_mon: HMONITOR,
    monitor: &MonitorBounds,
) -> bool {
    if fg.is_invalid() || fg.0 as isize == borda_hwnd {
        return false;
    }
    if !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
        return false;
    }

    // Only consider fullscreen apps on the primary monitor where Borda lives
    if MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) != primary_mon {
        return false;
    }

    let cls = get_class_name(fg);
    if is_ignored_shell_class(&cls) {
        return false;
    }

    // Exclusive Direct3D / Vulkan fullscreen game on this monitor
    if let Ok(state) = SHQueryUserNotificationState() {
        if state == QUNS_RUNNING_D3D_FULL_SCREEN {
            return true;
        }
    }

    // Use DWM extended frame bounds (actual visible rect without invisible 7px shadow overhang)
    let mut rect = RECT::default();
    let dwm_ok = DwmGetWindowAttribute(
        fg,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut rect as *mut _ as *mut _,
        std::mem::size_of::<RECT>() as u32,
    )
    .is_ok();
    if !dwm_ok && GetWindowRect(fg, &mut rect).is_err() {
        return false;
    }

    let covers_screen = rect.left <= monitor.x
        && rect.top <= monitor.y
        && rect.right >= monitor.x + monitor.width
        && rect.bottom >= monitor.y + monitor.height;

    if !covers_screen {
        return false;
    }

    // Normal maximized windows (even frameless/Electron/WPF apps) are zoomed OR carry chrome;
    // true borderless fullscreen games and F11/YouTube fullscreen are neither zoomed nor chromed.
    let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
    let has_window_chrome = (style & (WS_CAPTION.0 | WS_THICKFRAME.0)) != 0;
    let zoomed = IsZoomed(fg).as_bool();

    !zoomed && !has_window_chrome
}

pub fn focus_or_toggle_window(hwnd_val: u64, allow_minimize_if_active: bool) {
    unsafe {
        let hwnd = HWND(hwnd_val as usize as *mut std::ffi::c_void);
        if hwnd.is_invalid() {
            return;
        }
        let fg = GetForegroundWindow();
        if allow_minimize_if_active && fg == hwnd && !IsIconic(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_MINIMIZE);
            return;
        }
        focus_window_inner(hwnd);
    }
}

pub fn focus_window(hwnd_val: u64) {
    unsafe {
        let hwnd = HWND(hwnd_val as usize as *mut std::ffi::c_void);
        if !hwnd.is_invalid() {
            focus_window_inner(hwnd);
        }
    }
}

unsafe fn focus_window_inner(hwnd: HWND) {
    if IsIconic(hwnd).as_bool() {
        let _ = ShowWindowAsync(hwnd, SW_RESTORE);
    }
    let _ = AllowSetForegroundWindow(ASFW_ANY);
    let _ = BringWindowToTop(hwnd);
    if !SetForegroundWindow(hwnd).as_bool() {
        // Non-blocking foreground unlock: avoids AttachThreadInput, which can freeze
        // Borda's UI thread if the previous foreground app is hung or elevated.
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
            KEYEVENTF_KEYUP, VK_MENU,
        };
        let unlock = [INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_MENU,
                    dwFlags: KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        }];
        let _ = SendInput(&unlock, std::mem::size_of::<INPUT>() as i32);
        let _ = SetForegroundWindow(hwnd);
    }
}

pub fn close_window(hwnd_val: u64) {
    unsafe {
        let hwnd = HWND(hwnd_val as usize as *mut std::ffi::c_void);
        if !hwnd.is_invalid() {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn launch_app(exe_path: &str, args: Option<&str>) -> Result<(), String> {
    launch_app_with_verb(exe_path, args, "open")
}

pub fn launch_app_elevated(exe_path: &str, args: Option<&str>) -> Result<(), String> {
    launch_app_with_verb(exe_path, args, "runas")
}

fn launch_app_with_verb(exe_path: &str, args: Option<&str>, verb: &str) -> Result<(), String> {
    let _com = ComGuard::init_sta();
    let op = wide_null(verb);
    let file = wide_null(exe_path);
    let params = wide_null(args.unwrap_or(""));

    unsafe {
        let res = ShellExecuteW(
            HWND::default(),
            PCWSTR(op.as_ptr()),
            PCWSTR(file.as_ptr()),
            if args.is_some() {
                PCWSTR(params.as_ptr())
            } else {
                PCWSTR::null()
            },
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        if (res.0 as isize) <= 32 {
            return Err(format!("Falha ao abrir {}", exe_path));
        }
    }
    Ok(())
}

/// Captures a live scaled PNG thumbnail of a non-minimized window using PrintWindow (PW_RENDERFULLCONTENT).
pub fn capture_window_thumbnail(hwnd_val: u64) -> Option<String> {
    unsafe {
        let hwnd = HWND(hwnd_val as usize as *mut std::ffi::c_void);
        if hwnd.is_invalid() || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }

        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return None;
        }
        let src_w = (rect.right - rect.left).max(0);
        let src_h = (rect.bottom - rect.top).max(0);
        if src_w < 32 || src_h < 32 || src_w > 8192 || src_h > 8192 {
            return None;
        }

        let screen_dc = GetDC(HWND::default());
        if screen_dc.is_invalid() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_invalid() {
            let _ = ReleaseDC(HWND::default(), screen_dc);
            return None;
        }

        let hbmp = CreateCompatibleBitmap(screen_dc, src_w, src_h);
        if hbmp.is_invalid() {
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(HWND::default(), screen_dc);
            return None;
        }

        let old_obj = SelectObject(mem_dc, hbmp);
        // PW_RENDERFULLCONTENT (2) captures hardware-accelerated Chromium/DWM/WinUI windows
        let mut ok = PrintWindow(hwnd, mem_dc, PRINT_WINDOW_FLAGS(2)).as_bool();
        if !ok {
            ok = PrintWindow(hwnd, mem_dc, PRINT_WINDOW_FLAGS(0)).as_bool();
        }

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: src_w,
                biHeight: -src_h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut pixels = vec![0u8; (src_w as usize) * (src_h as usize) * 4];
        let lines = if ok {
            GetDIBits(
                mem_dc,
                hbmp,
                0,
                src_h as u32,
                Some(pixels.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };

        SelectObject(mem_dc, old_obj);
        let _ = DeleteObject(hbmp);
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(HWND::default(), screen_dc);

        if lines == 0 {
            return None;
        }

        // Convert BGRA -> opaque RGBA
        for px in pixels.chunks_exact_mut(4) {
            px.swap(0, 2);
            px[3] = 255;
        }

        let full_img = RgbaImage::from_raw(src_w as u32, src_h as u32, pixels)?;
        let max_w: f32 = 240.0;
        let max_h: f32 = 144.0;
        let ratio = (max_w / src_w as f32).min(max_h / src_h as f32).min(1.0);
        let dst_w = ((src_w as f32) * ratio).round().max(1.0) as u32;
        let dst_h = ((src_h as f32) * ratio).round().max(1.0) as u32;

        let resized = image::imageops::resize(
            &full_img,
            dst_w,
            dst_h,
            image::imageops::FilterType::Triangle,
        );

        let mut buf = Cursor::new(Vec::new());
        resized.write_to(&mut buf, ImageFormat::Png).ok()?;
        let encoded = base64::engine::general_purpose::STANDARD.encode(buf.into_inner());
        Some(format!("data:image/png;base64,{}", encoded))
    }
}

pub fn resolve_shortcut(lnk_path: &Path) -> Option<(String, Option<String>)> {
    let _com = ComGuard::init_sta();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;

        let wide_lnk: Vec<u16> = lnk_path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        persist.Load(PCWSTR(wide_lnk.as_ptr()), STGM_READ).ok()?;

        let mut target_buf = [0u16; MAX_PATH as usize];
        link.GetPath(&mut target_buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .ok()?;
        let target_len = target_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(target_buf.len());
        let target = String::from_utf16_lossy(&target_buf[..target_len]);

        let mut args_buf = [0u16; 1024];
        let args = if link.GetArguments(&mut args_buf).is_ok() {
            let len = args_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(args_buf.len());
            let s = String::from_utf16_lossy(&args_buf[..len]);
            if s.trim().is_empty() {
                None
            } else {
                Some(s)
            }
        } else {
            None
        };

        if target.is_empty() {
            None
        } else {
            Some((target, args))
        }
    }
}
