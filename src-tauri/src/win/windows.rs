use crate::win::icons::get_icon_for_hwnd;
use crate::win::taskbar::MonitorBounds;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM, MAX_PATH, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{
    IShellLinkW, SHQueryUserNotificationState, ShellExecuteW, ShellLink,
    QUNS_RUNNING_D3D_FULL_SCREEN, SLGP_RAWPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, EnumWindows, GetClassNameW, GetForegroundWindow,
    GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, PostMessageW,
    SetForegroundWindow, ShowWindow, ASFW_ANY, GWL_EXSTYLE, GWL_STYLE, GW_OWNER, SW_MINIMIZE,
    SW_RESTORE, SW_SHOWNORMAL, WM_CLOSE, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_THICKFRAME,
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
    pub is_minimized: bool,
    pub is_maximized: bool,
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
    windows: Vec<WindowInfo>,
}

fn get_class_name(hwnd: HWND) -> String {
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

fn friendly_app_name(exe_path: &str, fallback_title: &str) -> String {
    if let Some(stem) = Path::new(exe_path).file_stem().and_then(|s| s.to_str()) {
        if !stem.is_empty() {
            let mut chars = stem.chars();
            if let Some(first) = chars.next() {
                return format!("{}{}", first.to_uppercase(), chars.as_str());
            }
        }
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
    let is_tool = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
    let is_app = (ex_style & WS_EX_APPWINDOW.0) != 0;
    let is_noactivate = (ex_style & WS_EX_NOACTIVATE.0) != 0;

    if is_tool && !is_app {
        return BOOL(1);
    }
    if is_noactivate && !is_app {
        return BOOL(1);
    }

    let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
    if !owner.is_invalid() && !is_app {
        return BOOL(1);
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
    if !is_minimized && (rect.right - rect.left <= 0 || rect.bottom - rect.top <= 0) {
        return BOOL(1);
    }

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == std::process::id() {
        return BOOL(1);
    }

    let exe_path = get_process_exe_path(pid);
    // Filter out ApplicationFrameHost without real window or SearchHost/StartMenuExperienceHost
    let lower_exe = exe_path.to_lowercase();
    if lower_exe.ends_with("textinputhost.exe")
        || lower_exe.ends_with("startmenuexperiencehost.exe")
        || lower_exe.ends_with("searchhost.exe")
        || lower_exe.ends_with("shellexperiencehost.exe")
        || lower_exe.ends_with("lockapp.exe")
    {
        return BOOL(1);
    }

    let app_id = if !lower_exe.is_empty() {
        lower_exe.clone()
    } else {
        format!("pid:{}", pid)
    };
    let app_name = friendly_app_name(&exe_path, &title);
    let icon_data_url = get_icon_for_hwnd(hwnd, &exe_path);

    ctx.windows.push(WindowInfo {
        hwnd: hwnd.0 as usize as u64,
        title,
        pid,
        exe_path,
        app_id,
        app_name,
        is_active: hwnd == ctx.foreground_hwnd,
        is_minimized,
        is_maximized: IsZoomed(hwnd).as_bool(),
        rect: [rect.left, rect.top, rect.right, rect.bottom],
        icon_data_url,
    });

    BOOL(1)
}

pub fn enumerate_windows(borda_hwnd: isize, monitor: &MonitorBounds) -> WindowSnapshot {
    unsafe {
        let fg = GetForegroundWindow();
        let mut ctx = EnumContext {
            borda_hwnd,
            foreground_hwnd: fg,
            windows: Vec::new(),
        };

        let _ = EnumWindows(
            Some(enum_window_proc),
            LPARAM(&mut ctx as *mut EnumContext as isize),
        );

        let is_fullscreen = detect_fullscreen(fg, borda_hwnd, monitor);
        let has_maximized = ctx
            .windows
            .iter()
            .any(|w| !w.is_minimized && w.is_maximized);

        WindowSnapshot {
            windows: ctx.windows,
            is_fullscreen,
            has_maximized,
            foreground_hwnd: fg.0 as usize as u64,
        }
    }
}

unsafe fn detect_fullscreen(fg: HWND, borda_hwnd: isize, monitor: &MonitorBounds) -> bool {
    if let Ok(state) = SHQueryUserNotificationState() {
        if state == QUNS_RUNNING_D3D_FULL_SCREEN {
            return true;
        }
    }

    if fg.is_invalid() || fg.0 as isize == borda_hwnd {
        return false;
    }
    if !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
        return false;
    }
    let cls = get_class_name(fg);
    if is_ignored_shell_class(&cls) {
        return false;
    }

    let mut rect = RECT::default();
    if GetWindowRect(fg, &mut rect).is_err() {
        return false;
    }

    // Window must cover the entire monitor bounds
    let covers_screen = rect.left <= monitor.x
        && rect.top <= monitor.y
        && rect.right >= monitor.x + monitor.width
        && rect.bottom >= monitor.y + monitor.height;

    if !covers_screen {
        return false;
    }

    // Normal maximized desktop windows keep WS_CAPTION / WS_THICKFRAME even with custom titlebars;
    // true borderless fullscreen games and F11/video fullscreen strip those styles or aren't zoomed.
    let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
    let has_window_chrome = (style & (WS_CAPTION.0 | WS_THICKFRAME.0)) != 0;
    let zoomed = IsZoomed(fg).as_bool();

    !has_window_chrome || !zoomed
}

pub fn focus_or_toggle_window(hwnd_val: u64, allow_minimize_if_active: bool) {
    unsafe {
        let hwnd = HWND(hwnd_val as usize as *mut std::ffi::c_void);
        if hwnd.is_invalid() {
            return;
        }
        let fg = GetForegroundWindow();
        if allow_minimize_if_active && fg == hwnd && !IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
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
        let _ = ShowWindow(hwnd, SW_RESTORE);
    }
    let _ = AllowSetForegroundWindow(ASFW_ANY);

    let fg = GetForegroundWindow();
    let fg_tid = GetWindowThreadProcessId(fg, None);
    let cur_tid = GetCurrentThreadId();
    let target_tid = GetWindowThreadProcessId(hwnd, None);

    let attached_fg = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
    let attached_target =
        target_tid != 0 && target_tid != cur_tid && AttachThreadInput(cur_tid, target_tid, true).as_bool();

    let _ = BringWindowToTop(hwnd);
    let _ = SetForegroundWindow(hwnd);

    if attached_target {
        let _ = AttachThreadInput(cur_tid, target_tid, false);
    }
    if attached_fg {
        let _ = AttachThreadInput(cur_tid, fg_tid, false);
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
    let op: Vec<u16> = OsStr::new("open")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let file: Vec<u16> = OsStr::new(exe_path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let params: Vec<u16> = OsStr::new(args.unwrap_or(""))
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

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

pub fn resolve_shortcut(lnk_path: &Path) -> Option<(String, Option<String>)> {
    unsafe {
        let com_init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| -> Option<(String, Option<String>)> {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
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
        })();

        if com_init.is_ok() {
            CoUninitialize();
        }
        result
    }
}
