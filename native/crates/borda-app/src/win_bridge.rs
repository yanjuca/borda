use crate::notch::cubic_bezier_f64;
use gpui::Window;
use parking_lot::{Condvar, Mutex};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::PCSTR;
use windows::Win32::Foundation::{BOOL, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
    DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SendInput, SetActiveWindow, SetFocus, INPUT, INPUT_0, INPUT_KEYBOARD,
    KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, VK_MENU,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
    IsWindow, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, ASFW_ANY,
    GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

const BORDA_INJECT_TAG: usize = 0x424F_5244;

static DOCK_HWND: AtomicIsize = AtomicIsize::new(0);
static PALETTE_HWND: AtomicIsize = AtomicIsize::new(0);
static FLYOUT_HWND: AtomicIsize = AtomicIsize::new(0);
static PREV_FOREGROUND_HWND: AtomicIsize = AtomicIsize::new(0);
static PALETTE_VISIBLE: AtomicBool = AtomicBool::new(false);
static FLYOUT_VISIBLE: AtomicBool = AtomicBool::new(false);
static DOCK_VISIBLE: AtomicBool = AtomicBool::new(true);
static DOCK_HOLD_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static LAST_PALETTE_RECT: OnceLock<Mutex<Option<[i32; 4]>>> = OnceLock::new();
static LAST_FLYOUT_RECT: OnceLock<Mutex<Option<[i32; 4]>>> = OnceLock::new();

const DOCK_ANIM_DURATION_MS: f64 = 1000.0;
const DOCK_MENU_REVEAL_MS: f64 = 340.0;

struct DockAnimState {
    has_geom: bool,
    rest_x: i32,
    rest_y: i32,
    rest_w: i32,
    rest_h: i32,
    hidden_x: i32,
    hidden_y: i32,
    /// 0.0 = completely hidden off-screen, 1.0 = fully visible at resting position
    current_p: f64,
    from_p: f64,
    target_p: f64,
    duration_ms: f64,
    start: Instant,
    animating: bool,
    last_applied_pos: Option<(i32, i32)>,
}

impl Default for DockAnimState {
    fn default() -> Self {
        Self {
            has_geom: false,
            rest_x: 0,
            rest_y: 0,
            rest_w: 0,
            rest_h: 0,
            hidden_x: 0,
            hidden_y: 0,
            // Start hidden off-screen so launch glides in smoothly with cubic-bezier(.04,.78,.15,.98)!
            current_p: 0.0,
            from_p: 0.0,
            target_p: 1.0,
            duration_ms: DOCK_ANIM_DURATION_MS,
            start: Instant::now(),
            animating: true,
            last_applied_pos: None,
        }
    }
}

static DOCK_ANIM: OnceLock<(Mutex<DockAnimState>, Condvar)> = OnceLock::new();

fn dock_anim_sync() -> &'static (Mutex<DockAnimState>, Condvar) {
    DOCK_ANIM.get_or_init(|| {
        let pair = (Mutex::new(DockAnimState::default()), Condvar::new());
        std::thread::spawn(|| {
            dock_animator_loop();
        });
        pair
    })
}

fn dock_ease(t: f64) -> f64 {
    cubic_bezier_f64(0.04, 0.78, 0.15, 0.98, t)
}

fn lerp_pos(st: &DockAnimState, p: f64) -> (i32, i32) {
    let x = st.hidden_x as f64 + (st.rest_x - st.hidden_x) as f64 * p;
    let y = st.hidden_y as f64 + (st.rest_y - st.hidden_y) as f64 * p;
    (x.round() as i32, y.round() as i32)
}

fn dock_animator_loop() {
    let (lock, cvar) = dock_anim_sync();
    loop {
        let step_action: Option<(isize, i32, i32, bool, bool)> = {
            let mut st = lock.lock();
            while !st.animating || !st.has_geom || DOCK_HWND.load(Ordering::SeqCst) == 0 {
                cvar.wait(&mut st);
            }
            let hwnd_val = DOCK_HWND.load(Ordering::SeqCst);
            let elapsed_ms = st.start.elapsed().as_secs_f64() * 1000.0;
            let raw_t = (elapsed_ms / st.duration_ms.max(1.0)).clamp(0.0, 1.0);
            let eased = dock_ease(raw_t);
            let next_p = (st.from_p + (st.target_p - st.from_p) * eased).clamp(0.0, 1.0);
            st.current_p = next_p;

            let (nx, ny) = lerp_pos(&st, next_p);
            let moved = st.last_applied_pos != Some((nx, ny));
            if moved {
                st.last_applied_pos = Some((nx, ny));
            }
            let finished = raw_t >= 1.0;
            let hide_on_finish = finished && st.target_p <= 0.001;
            if finished {
                st.current_p = st.target_p;
                st.animating = false;
            }
            if moved || hide_on_finish {
                Some((hwnd_val, nx, ny, moved, hide_on_finish))
            } else {
                None
            }
        };

        if let Some((hwnd_val, nx, ny, moved, hide_on_finish)) = step_action {
            unsafe {
                let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
                if moved {
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        nx,
                        ny,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                }
                if hide_on_finish {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
            }
        }

        // ~120fps DWM compositor slide cadence
        std::thread::sleep(Duration::from_millis(8));
    }
}

pub fn hwnd_from_window(window: &Window) -> Option<isize> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut std::ffi::c_void,
    cb_data: usize,
}

unsafe fn clear_window_composition_accent(hwnd: HWND) {
    type SetWcaFn = unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;
    unsafe {
        if let Ok(user32) = GetModuleHandleA(PCSTR(c"user32.dll".as_ptr() as *const u8)) {
            if let Some(proc) = GetProcAddress(
                user32,
                PCSTR(c"SetWindowCompositionAttribute".as_ptr() as *const u8),
            ) {
                let set_wca: SetWcaFn = std::mem::transmute(proc);
                let mut accent = AccentPolicy {
                    accent_state: 0,
                    accent_flags: 0,
                    gradient_color: 0,
                    animation_id: 0,
                };
                let mut data = WindowCompositionAttribData {
                    attrib: 0x13,
                    pv_data: (&mut accent as *mut AccentPolicy).cast(),
                    cb_data: std::mem::size_of::<AccentPolicy>(),
                };
                let _ = set_wca(hwnd, &mut data);
            }
        }
    }
}

unsafe fn disable_dwm_frame(hwnd: HWND) {
    unsafe {
        let cur_style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let visible_bit = cur_style & (WS_VISIBLE.0 as isize);
        let popup_style = (WS_POPUP.0 as u32 as isize) | visible_bit;
        if cur_style != popup_style {
            SetWindowLongPtrW(hwnd, GWL_STYLE, popup_style);
        }

        let ncrp = DWMNCRP_DISABLED;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY,
            &ncrp as *const _ as *const _,
            std::mem::size_of_val(&ncrp) as u32,
        );
        let corner = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const _,
            std::mem::size_of_val(&corner) as u32,
        );
        let border_none = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border_none as *const _ as *const _,
            std::mem::size_of_val(&border_none) as u32,
        );
        clear_window_composition_accent(hwnd);
    }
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

pub fn move_resize_palette_hwnd(phys_x: i32, phys_y: i32, phys_w: i32, phys_h: i32) {
    let hwnd_val = PALETTE_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return;
    }
    let next = [phys_x, phys_y, phys_w.max(1), phys_h.max(1)];
    let cache = LAST_PALETTE_RECT.get_or_init(|| Mutex::new(None));
    let same_rect = {
        let mut guard = cache.lock();
        if *guard == Some(next) {
            true
        } else {
            *guard = Some(next);
            false
        }
    };
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        // Never call `disable_dwm_frame` or `SWP_FRAMECHANGED` here (already set in `configure_palette_hwnd`):
        // avoiding frame rebuilds & redundant size changes prevents D3D11 `ResizeBuffers` 1-frame flickers!
        if same_rect {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        } else {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                next[0],
                next[1],
                next[2],
                next[3],
                SWP_NOACTIVATE,
            );
        }
    }
}

/// Non-blocking foreground activation (ZERO AttachThreadInput -> never freezes on hung apps!).
pub fn reveal_palette_hwnd() {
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
        let _ = SetActiveWindow(hwnd);
        let _ = SetFocus(hwnd);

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
            let _ = SetActiveWindow(hwnd);
            let _ = SetFocus(hwnd);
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

pub fn is_flyout_visible() -> bool {
    FLYOUT_VISIBLE.load(Ordering::SeqCst)
}

pub fn configure_flyout_hwnd(hwnd_val: isize) {
    FLYOUT_HWND.store(hwnd_val, Ordering::SeqCst);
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

pub fn move_resize_flyout_hwnd(phys_x: i32, phys_y: i32, phys_w: i32, phys_h: i32) {
    let hwnd_val = FLYOUT_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return;
    }
    let next = [phys_x, phys_y, phys_w.max(1), phys_h.max(1)];
    let cache = LAST_FLYOUT_RECT.get_or_init(|| Mutex::new(None));
    let same_rect = {
        let mut guard = cache.lock();
        if *guard == Some(next) {
            true
        } else {
            *guard = Some(next);
            false
        }
    };
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        // Avoid `disable_dwm_frame` + `SWP_FRAMECHANGED` + redundant ResizeBuffers on every open!
        if same_rect {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        } else {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                next[0],
                next[1],
                next[2],
                next[3],
                SWP_NOACTIVATE,
            );
        }
    }
}

pub fn reveal_flyout_hwnd(activate: bool) {
    let hwnd_val = FLYOUT_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        FLYOUT_VISIBLE.store(true, Ordering::SeqCst);
        if activate {
            let _ = ReleaseCapture();
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetActiveWindow(hwnd);
            let _ = SetFocus(hwnd);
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
                let _ = SetActiveWindow(hwnd);
                let _ = SetFocus(hwnd);
            }
        } else {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

pub fn get_flyout_window_rect() -> Option<[i32; 4]> {
    let hwnd_val = FLYOUT_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return None;
    }
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_ok() {
            Some([r.left, r.top, r.right, r.bottom])
        } else {
            None
        }
    }
}

pub fn hide_flyout_hwnd() {
    let hwnd_val = FLYOUT_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return;
    }
    FLYOUT_VISIBLE.store(false, Ordering::SeqCst);
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

pub fn dock_hwnd_val() -> isize {
    DOCK_HWND.load(Ordering::SeqCst)
}

pub fn keep_dock_topmost() {
    // Never raise Dock above an open welded Flyout or Palette (preserves seamless 1px border weld!)
    if is_flyout_visible() || is_palette_visible() {
        return;
    }
    let hwnd_val = DOCK_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        );
    }
}

pub fn is_dock_visible() -> bool {
    DOCK_VISIBLE.load(Ordering::SeqCst)
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn is_dock_held_for_menu() -> bool {
    now_epoch_ms() < DOCK_HOLD_UNTIL_MS.load(Ordering::Acquire)
}

/// Immediately shows the Dock when opening a welded menu (even if hidden by Intellihide/fullscreen)
/// and holds it visible for 400ms so the shell watcher never races with the menu's async reveal.
pub fn reveal_dock_for_menu() {
    DOCK_HOLD_UNTIL_MS.store(now_epoch_ms().saturating_add(400), Ordering::Release);
    set_dock_visible_with_duration(true, DOCK_MENU_REVEAL_MS);
}

pub fn set_dock_visible_hwnd(visible: bool) {
    set_dock_visible_with_duration(visible, DOCK_ANIM_DURATION_MS);
}

fn set_dock_visible_with_duration(visible: bool, duration_ms: f64) {
    DOCK_VISIBLE.store(visible, Ordering::SeqCst);
    let hwnd_val = DOCK_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return;
    }

    let (lock, cvar) = dock_anim_sync();
    let (has_geom, start_pos, need_show) = {
        let mut st = lock.lock();
        let target_p = if visible { 1.0 } else { 0.0 };
        st.from_p = st.current_p;
        st.target_p = target_p;
        st.duration_ms = duration_ms;
        st.start = Instant::now();
        st.animating = true;
        let pos = if st.has_geom {
            let p = lerp_pos(&st, st.current_p);
            st.last_applied_pos = Some(p);
            p
        } else {
            (0, 0)
        };
        (st.has_geom, pos, visible)
    };

    if need_show {
        unsafe {
            let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
            if has_geom {
                let z_flags = if is_flyout_visible() || is_palette_visible() {
                    SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER
                } else {
                    SWP_NOSIZE | SWP_NOACTIVATE
                };
                let _ = SetWindowPos(hwnd, HWND_TOPMOST, start_pos.0, start_pos.1, 0, 0, z_flags);
            }
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
    cvar.notify_all();
}

pub fn position_dock_hwnd_physical(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    hidden_x: i32,
    hidden_y: i32,
) {
    let hwnd_val = DOCK_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return;
    }

    let (lock, cvar) = dock_anim_sync();
    let (cur_x, cur_y, should_wake) = {
        let mut st = lock.lock();
        let first_geom = !st.has_geom;
        st.has_geom = true;
        st.rest_x = x;
        st.rest_y = y;
        st.rest_w = w.max(1);
        st.rest_h = h.max(1);
        st.hidden_x = hidden_x;
        st.hidden_y = hidden_y;
        if first_geom {
            // Smooth 1s cubic-bezier(.04,.78,.15,.98) glide-in right on startup!
            st.current_p = 0.0;
            st.from_p = 0.0;
            st.target_p = if is_dock_visible() { 1.0 } else { 0.0 };
            st.duration_ms = DOCK_ANIM_DURATION_MS;
            st.start = Instant::now();
            st.animating = st.target_p > 0.0;
        }
        let pos = lerp_pos(&st, st.current_p);
        st.last_applied_pos = Some(pos);
        (pos.0, pos.1, st.animating)
    };

    let flags = if is_flyout_visible() || is_palette_visible() {
        SWP_NOACTIVATE | SWP_NOZORDER
    } else {
        SWP_NOACTIVATE
    };
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            cur_x,
            cur_y,
            w.max(1),
            h.max(1),
            flags,
        );
    }
    if should_wake {
        cvar.notify_all();
    }
}

/// Returns the Dock's true RESTING physical rect `[left, top, right, bottom]` so welded menus
/// (Command Palette, Clipboard, Control Center, Calendar) and Intellihide always align to the
/// resting Dock position rather than a mid-slide animation coordinate!
pub fn get_dock_window_rect() -> Option<[i32; 4]> {
    let (lock, _) = dock_anim_sync();
    {
        let st = lock.lock();
        if st.has_geom {
            return Some([
                st.rest_x,
                st.rest_y,
                st.rest_x + st.rest_w,
                st.rest_y + st.rest_h,
            ]);
        }
    }
    let hwnd_val = DOCK_HWND.load(Ordering::SeqCst);
    if hwnd_val == 0 {
        return None;
    }
    unsafe {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_ok() {
            Some([r.left, r.top, r.right, r.bottom])
        } else {
            None
        }
    }
}

pub fn get_cursor_pos_px() -> Option<(i32, i32)> {
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_ok() {
            Some((pt.x, pt.y))
        } else {
            None
        }
    }
}

pub fn current_local_time_hm(clock_24h: bool) -> String {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let st = unsafe { GetLocalTime() };
    if clock_24h {
        format!("{:02}:{:02}", st.wHour, st.wMinute)
    } else {
        let suffix = if st.wHour >= 12 { "PM" } else { "AM" };
        let h12 = match st.wHour % 12 {
            0 => 12,
            h => h,
        };
        format!("{}:{:02} {}", h12, st.wMinute, suffix)
    }
}
