use crate::notch::{BG_OLED, BORDER_OLED, CornerQuadrant, borda_bezier, inverted_corner};
use crate::shell::{apply_native_shell, restore_native_shell};
use crate::win_bridge::{
    configure_flyout_hwnd, dock_hwnd_val, get_cursor_pos_px, get_dock_window_rect,
    hide_flyout_hwnd, hide_palette_hwnd, hwnd_from_window, is_flyout_visible,
    is_palette_visible, move_resize_flyout_hwnd, reveal_dock_for_menu, reveal_flyout_hwnd,
};
use base64::Engine as _;
use borda_core::config::{self, BarMode, BordaConfig, Edge, PinnedApp};
use borda_core::win::audio::{self, AudioState};
use borda_core::win::media::{self, MediaState};
use borda_core::win::network::{self, NetworkState};
use borda_core::win::notifications::{self, NotificationsState};
use borda_core::win::system::{self, SystemOverview};
use borda_core::win::systray::{self, TrayItem};
use borda_core::win::taskbar;
use borda_core::win::windows::{self as win_mgr, WindowInfo};
use gpui::{
    Animation, AnimationExt as _, App, Context, FocusHandle, Focusable, FontWeight, Image,
    ImageFormat, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseUpEvent,
    ObjectFit, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledImage as _, Subscription, Window, div, img, prelude::FluentBuilder as _, px,
    rgb, rgba,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::System::SystemInformation::GetLocalTime;

#[derive(Debug, Clone)]
pub struct AppMenuContext {
    pub id: String,
    pub name: String,
    pub exe_path: String,
    pub args: Option<String>,
    pub is_pinned: bool,
    pub hwnds: Vec<u64>,
}

#[derive(Debug, Clone)]
pub struct WindowPreviewContext {
    pub app_name: String,
    pub windows: Vec<WindowInfo>,
}

#[derive(Debug, Clone)]
pub enum FlyoutMode {
    ControlCenter,
    Calendar,
    AppMenu(AppMenuContext),
    TrayMenu(TrayItem),
    BarMenu,
    WindowPreview(WindowPreviewContext),
}

fn decode_png_data_url(data_url: &str) -> Option<Arc<Image>> {
    let b64 = data_url
        .strip_prefix("data:image/png;base64,")
        .or_else(|| data_url.split_once(",").map(|(_, d)| d))?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    Some(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
}

fn truncate_str(s: &str, max: usize) -> String {
    let clean = s.replace(['\r', '\n'], " ");
    let trimmed = clean.trim();
    if trimmed.chars().count() <= max {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn month_name_pt(m: u16) -> &'static str {
    match m {
        1 => "Janeiro",
        2 => "Fevereiro",
        3 => "Março",
        4 => "Abril",
        5 => "Maio",
        6 => "Junho",
        7 => "Julho",
        8 => "Agosto",
        9 => "Setembro",
        10 => "Outubro",
        11 => "Novembro",
        12 => "Dezembro",
        _ => "",
    }
}

fn weekday_name_pt(dow: u16) -> &'static str {
    match dow {
        0 => "Domingo",
        1 => "Segunda-feira",
        2 => "Terça-feira",
        3 => "Quarta-feira",
        4 => "Quinta-feira",
        5 => "Sexta-feira",
        6 => "Sábado",
        _ => "",
    }
}

fn days_in_month(year: i32, month: u16) -> u16 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
            if leap { 29 } else { 28 }
        }
        _ => 30,
    }
}

/// Sakamoto's algorithm: returns 0 = Sunday .. 6 = Saturday
fn first_weekday_of_month(year: i32, month: u16) -> u16 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    let m = month as usize;
    ((y + y / 4 - y / 100 + y / 400 + T[m - 1] + 1) % 7) as u16
}

fn flyout_dimensions(mode: &FlyoutMode, has_media: bool, has_brightness: bool, has_tray: bool) -> (f32, f32) {
    match mode {
        FlyoutMode::ControlCenter => {
            // Exact non-clipping budget: 24px card pad + 56px toggles + 68px audio + 34px footer + gaps
            let mut h = 232.0;
            if has_brightness {
                h += 62.0;
            }
            if has_media {
                h += 76.0;
            }
            if has_tray {
                h += 58.0;
            }
            (376.0, h)
        }
        FlyoutMode::Calendar => (360.0, 448.0),
        FlyoutMode::AppMenu(ctx) => {
            let rows = 3 + if ctx.hwnds.is_empty() { 0 } else { 1 };
            (236.0, (rows as f32) * 36.0 + 44.0)
        }
        FlyoutMode::TrayMenu(_) => (236.0, 166.0),
        FlyoutMode::BarMenu => (236.0, 214.0),
        FlyoutMode::WindowPreview(ctx) => {
            let count = ctx.windows.len().clamp(1, 3) as f32;
            (count * 224.0 + 32.0, 186.0)
        }
    }
}

const EAR_SIZE: f32 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WeldStyle {
    Floating,
    WeldedEars,
    WeldedFlush,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToggleKind {
    ControlCenter,
    Calendar,
}

fn toggle_kind_of(mode: &FlyoutMode) -> Option<ToggleKind> {
    match mode {
        FlyoutMode::ControlCenter => Some(ToggleKind::ControlCenter),
        FlyoutMode::Calendar => Some(ToggleKind::Calendar),
        _ => None,
    }
}

pub struct FlyoutView {
    cfg: BordaConfig,
    mode: FlyoutMode,
    weld_style: WeldStyle,
    target_panel_w: f32,
    target_panel_h: f32,
    open_seq: usize,
    closing: bool,
    last_blur_dismiss: Option<(Instant, ToggleKind)>,
    refresh_seq: u64,
    audio: Option<AudioState>,
    media: Option<MediaState>,
    network: Option<NetworkState>,
    overview: Option<SystemOverview>,
    notifications: NotificationsState,
    tray_items: Vec<TrayItem>,
    tray_icons: HashMap<String, Arc<Image>>,
    preview_thumbs: HashMap<u64, Arc<Image>>,
    media_thumb: Option<Arc<Image>>,
    focus_handle: FocusHandle,
    on_config_changed: Arc<dyn Fn(BordaConfig, &mut App) + Send + Sync>,
    on_open_settings: Arc<dyn Fn(&mut App) + Send + Sync>,
    on_reset_dock_fusion: Arc<dyn Fn(&mut App) + Send + Sync>,
    _activation_sub: Subscription,
}

impl FlyoutView {
    pub fn new(
        cfg: BordaConfig,
        on_config_changed: Arc<dyn Fn(BordaConfig, &mut App) + Send + Sync>,
        on_open_settings: Arc<dyn Fn(&mut App) + Send + Sync>,
        on_reset_dock_fusion: Arc<dyn Fn(&mut App) + Send + Sync>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        if let Some(hwnd) = hwnd_from_window(window) {
            configure_flyout_hwnd(hwnd);
        }

        let focus_handle = cx.focus_handle();
        let _activation_sub = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active()
                && is_flyout_visible()
                && !this.closing
                && !matches!(this.mode, FlyoutMode::WindowPreview(_))
            {
                if let Some(kind) = toggle_kind_of(&this.mode) {
                    this.last_blur_dismiss = Some((Instant::now(), kind));
                }
                this.dismiss_animated(cx);
            }
        });

        Self {
            cfg,
            mode: FlyoutMode::ControlCenter,
            weld_style: WeldStyle::Floating,
            target_panel_w: 376.0,
            target_panel_h: 360.0,
            open_seq: 0,
            closing: false,
            last_blur_dismiss: None,
            refresh_seq: 0,
            audio: None,
            media: None,
            network: None,
            overview: None,
            notifications: NotificationsState {
                items: Vec::new(),
                toast_access_granted: true,
            },
            tray_items: Vec::new(),
            tray_icons: HashMap::new(),
            preview_thumbs: HashMap::new(),
            media_thumb: None,
            focus_handle,
            on_config_changed,
            on_open_settings,
            on_reset_dock_fusion,
            _activation_sub,
        }
    }

    pub fn is_showing_preview(&self) -> bool {
        is_flyout_visible() && matches!(self.mode, FlyoutMode::WindowPreview(_))
    }

    pub fn is_showing_interactive_flyout(&self) -> bool {
        is_flyout_visible() && !matches!(self.mode, FlyoutMode::WindowPreview(_))
    }

    pub fn dismiss_preview_if_open(&mut self, cx: &mut Context<Self>) {
        if self.is_showing_preview() {
            hide_flyout_hwnd();
            cx.notify();
        }
    }

    pub fn dismiss_animated(&mut self, cx: &mut Context<Self>) {
        if !is_flyout_visible() || self.closing {
            return;
        }
        let is_welded = !matches!(self.weld_style, WeldStyle::Floating);
        self.refresh_seq = self.refresh_seq.wrapping_add(1);
        if !is_welded {
            hide_flyout_hwnd();
            cx.notify();
            return;
        }
        let close_ms = match self.mode {
            FlyoutMode::Calendar => 340,
            _ => 320,
        };
        self.closing = true;
        self.open_seq = self.open_seq.wrapping_add(1);
        let close_seq = self.open_seq;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(close_ms + 10))
                .await;
            let _ = this.update(cx, |flyout, cx| {
                if flyout.open_seq == close_seq && flyout.closing {
                    flyout.closing = false;
                    hide_flyout_hwnd();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn compute_weld_and_rect(
        &self,
        mode: &FlyoutMode,
        panel_w: f32,
        panel_h: f32,
        at_cursor: bool,
        scale_factor: f64,
    ) -> (WeldStyle, i32, i32, i32, i32) {
        let monitor = taskbar::get_primary_monitor_bounds(dock_hwnd_val());
        let scale = scale_factor.max(0.5);
        let can_weld = matches!(mode, FlyoutMode::ControlCenter | FlyoutMode::Calendar)
            && matches!(self.cfg.edge, Edge::Bottom | Edge::Top);

        let dock_r = get_dock_window_rect().unwrap_or([
            monitor.x + monitor.width / 2 - 200,
            monitor.y + monitor.height - 60,
            monitor.x + monitor.width / 2 + 200,
            monitor.y + monitor.height - 10,
        ]);
        let dock_logical_w = ((dock_r[2] - dock_r[0]) as f64 / scale) as f32;

        if can_weld {
            let use_ears = dock_logical_w >= panel_w + EAR_SIZE * 2.0 + 18.0;
            let weld = if use_ears {
                WeldStyle::WeldedEars
            } else {
                WeldStyle::WeldedFlush
            };
            let total_w = if use_ears {
                panel_w + EAR_SIZE * 2.0
            } else {
                panel_w
            };
            let phys_w = (total_w as f64 * scale).round() as i32;
            let phys_h = (panel_h as f64 * scale).round() as i32;
            let overlap_px = (1.0 * scale).round().max(1.0) as i32;
            let pad = (8.0 * scale).round() as i32;

            // Center panel smoothly on the dock (exact Print 1 & Print 2 alignment!)
            let dock_center_x = (dock_r[0] + dock_r[2]) / 2;
            let mut x = dock_center_x - phys_w / 2;
            x = x.clamp(
                monitor.x + pad,
                (monitor.x + monitor.width - phys_w - pad).max(monitor.x + pad),
            );

            let y = match self.cfg.edge {
                Edge::Bottom => dock_r[1] - phys_h + overlap_px,
                Edge::Top => dock_r[3] - overlap_px,
                _ => dock_r[1] - phys_h + overlap_px,
            };
            return (weld, x, y, phys_w, phys_h);
        }

        let (x, y, pw, ph) = self.compute_anchored_rect(panel_w, panel_h, at_cursor, scale_factor);
        (WeldStyle::Floating, x, y, pw, ph)
    }

    pub fn open_window_preview(
        &mut self,
        ctx: WindowPreviewContext,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_showing_interactive_flyout() || is_palette_visible() || ctx.windows.is_empty() {
            return;
        }
        let hwnds: Vec<u64> = ctx.windows.iter().take(3).map(|w| w.hwnd).collect();
        self.closing = false;
        self.mode = FlyoutMode::WindowPreview(ctx);
        self.weld_style = WeldStyle::Floating;
        self.open_seq = self.open_seq.wrapping_add(1);
        self.refresh_seq = self.refresh_seq.wrapping_add(1);
        let req_seq = self.refresh_seq;

        let (w, h) = flyout_dimensions(&self.mode, false, false, false);
        self.target_panel_w = w;
        self.target_panel_h = h;
        let (px_x, px_y, px_w, px_h) =
            self.compute_anchored_rect(w, h, true, window.scale_factor() as f64);
        let win_handle = window.window_handle();
        cx.notify();

        // Dispatch SetWindowPos OUTSIDE the active Window/App borrow so WM_SIZE is never
        // dropped by GPUI re-entrancy!
        cx.spawn(async move |this, cx| {
            let should_show = this
                .update(cx, |flyout, _| {
                    flyout.refresh_seq == req_seq && !is_palette_visible()
                })
                .unwrap_or(false);
            if !should_show {
                return;
            }
            move_resize_flyout_hwnd(px_x, px_y, px_w, px_h);
            let _ = win_handle.update(cx, |_, window, _| {
                window.refresh();
            });
            reveal_flyout_hwnd(false);
        })
        .detach();

        // Capture real DWM thumbnails asynchronously on background thread
        cx.spawn(async move |this, cx| {
            let captured: Vec<(u64, Option<Arc<Image>>)> = cx
                .background_executor()
                .spawn(async move {
                    hwnds
                        .into_iter()
                        .map(|h| {
                            let img = win_mgr::capture_window_thumbnail(h)
                                .and_then(|u| decode_png_data_url(&u));
                            (h, img)
                        })
                        .collect()
                })
                .await;
            let _ = this.update(cx, |flyout, cx| {
                if flyout.refresh_seq != req_seq {
                    return;
                }
                let mut changed = false;
                for (h, img) in captured {
                    if let Some(img) = img {
                        flyout.preview_thumbs.insert(h, img);
                        changed = true;
                    }
                }
                if changed && flyout.is_showing_preview() {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn set_config(&mut self, cfg: BordaConfig, cx: &mut Context<Self>) {
        self.cfg = cfg;
        cx.notify();
    }

    pub fn set_tray_items(&mut self, items: Vec<TrayItem>, cx: &mut Context<Self>) {
        for item in &items {
            if !self.tray_icons.contains_key(&item.id) {
                if let Some(url) = &item.icon_data_url {
                    if let Some(decoded) = decode_png_data_url(url) {
                        self.tray_icons.insert(item.id.clone(), decoded);
                    }
                }
            }
        }
        self.tray_items = items;
        if is_flyout_visible() {
            cx.notify();
        }
    }

    fn compute_anchored_rect(
        &self,
        w_logical: f32,
        h_logical: f32,
        at_cursor: bool,
        scale_factor: f64,
    ) -> (i32, i32, i32, i32) {
        let monitor = taskbar::get_primary_monitor_bounds(dock_hwnd_val());
        let scale = scale_factor.max(0.5);
        let phys_w = (w_logical as f64 * scale).round() as i32;
        let phys_h = (h_logical as f64 * scale).round() as i32;
        let gap = (10.0 * scale).round() as i32;
        let pad = (12.0 * scale).round() as i32;

        let dock_r = get_dock_window_rect().unwrap_or([
            monitor.x + monitor.width / 2 - 200,
            monitor.y + monitor.height - 60,
            monitor.x + monitor.width / 2 + 200,
            monitor.y + monitor.height - 10,
        ]);

        let anchor_x = if at_cursor {
            get_cursor_pos_px()
                .map(|(x, _)| x)
                .unwrap_or((dock_r[0] + dock_r[2]) / 2)
        } else {
            dock_r[2] - phys_w / 2
        };

        let (mut x, mut y) = match self.cfg.edge {
            Edge::Bottom => (anchor_x - phys_w / 2, dock_r[1] - phys_h - gap),
            Edge::Top => (anchor_x - phys_w / 2, dock_r[3] + gap),
            Edge::Left => (dock_r[2] + gap, (dock_r[1] + dock_r[3]) / 2 - phys_h / 2),
            Edge::Right => (
                dock_r[0] - phys_w - gap,
                (dock_r[1] + dock_r[3]) / 2 - phys_h / 2,
            ),
        };

        x = x.clamp(monitor.x + pad, (monitor.x + monitor.width - phys_w - pad).max(monitor.x + pad));
        y = y.clamp(monitor.y + pad, (monitor.y + monitor.height - phys_h - pad).max(monitor.y + pad));

        (x, y, phys_w, phys_h)
    }

    pub fn open_mode(
        &mut self,
        mode: FlyoutMode,
        at_cursor: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Strictly mutually exclusive with Command Palette / Clipboard!
        hide_palette_hwnd(false);
        (self.on_reset_dock_fusion)(cx);

        let cur_kind = toggle_kind_of(&self.mode);
        let req_kind = toggle_kind_of(&mode);

        // Toggle closed if clicking the same icon/hotkey while already open!
        if is_flyout_visible() && !self.closing && cur_kind.is_some() && cur_kind == req_kind {
            self.last_blur_dismiss = None;
            self.dismiss_animated(cx);
            return;
        }

        // If clicking the same Dock icon (e.g. Clock or CC) caused WM_ACTIVATE(WA_INACTIVE) on
        // mouse-down right before mouse-up `on_click`, let the close finish instead of re-opening!
        if let (Some(rk), Some((at, bk))) = (req_kind, self.last_blur_dismiss) {
            if rk == bk && at.elapsed() < Duration::from_millis(380) {
                self.last_blur_dismiss = None;
                return;
            }
        }
        self.last_blur_dismiss = None;

        if is_flyout_visible() {
            hide_flyout_hwnd();
        }

        // Control Center & Calendar are ALWAYS welded to the Dock: reveal the Dock if Intellihide hid it!
        if matches!(mode, FlyoutMode::ControlCenter | FlyoutMode::Calendar) {
            reveal_dock_for_menu();
        }

        self.closing = false;
        self.mode = mode.clone();
        self.open_seq = self.open_seq.wrapping_add(1);
        self.refresh_seq = self.refresh_seq.wrapping_add(1);
        let has_media = self.media.as_ref().is_some_and(|m| m.available);
        let has_brightness = self.overview.as_ref().is_some_and(|o| o.brightness.supported);
        let has_tray = !self.tray_items.is_empty();
        let (w, h) = flyout_dimensions(&self.mode, has_media, has_brightness, has_tray);
        self.target_panel_w = w;
        self.target_panel_h = h;

        let (weld, px_x, px_y, px_w, px_h) =
            self.compute_weld_and_rect(&self.mode, w, h, at_cursor, window.scale_factor() as f64);
        self.weld_style = weld;
        let win_handle = window.window_handle();
        let focus = self.focus_handle.clone();
        let target_open_seq = self.open_seq;
        cx.notify();

        // Dispatch SetWindowPos OUTSIDE the active Window/App borrow so GPUI's WM_SIZE
        // callback updates viewport_size and D3D11 swapchain cleanly without clipping!
        // IMPORTANT: guard by `open_seq` (NOT `refresh_seq`), because `refresh_control_center_async`
        // below immediately bumps `refresh_seq`!
        cx.spawn(async move |this, cx| {
            let still_current = this
                .update(cx, |flyout, _| flyout.open_seq == target_open_seq)
                .unwrap_or(false);
            if !still_current {
                return;
            }
            move_resize_flyout_hwnd(px_x, px_y, px_w, px_h);
            reveal_flyout_hwnd(true);
            // Do NOT call `window.activate_window()` here: GPUI's Windows `activate()` runs
            // `set_window_placement()` on first activation, teleporting the HWND back to its
            // initial `open_window` bounds! `reveal_flyout_hwnd(true)` already activates & focuses.
            let _ = win_handle.update(cx, |_, window, cx| {
                window.refresh();
                window.focus(&focus, cx);
            });
        })
        .detach();

        match mode {
            FlyoutMode::ControlCenter => self.refresh_control_center_async(window, cx),
            FlyoutMode::Calendar => self.refresh_notifications_async(cx),
            FlyoutMode::AppMenu(_)
            | FlyoutMode::TrayMenu(_)
            | FlyoutMode::BarMenu
            | FlyoutMode::WindowPreview(_) => {}
        }
    }

    fn refresh_control_center_async(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_seq = self.refresh_seq.wrapping_add(1);
        let req_seq = self.refresh_seq;
        let scale = window.scale_factor() as f64;
        let win_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let (aud, med, net, ov, tray) = cx
                .background_executor()
                .spawn(async {
                    let aud = audio::get_audio_state().ok();
                    let med = media::get_media_state();
                    let net = network::get_network_state();
                    let ov = system::get_system_overview();
                    let tray = systray::get_systray_items();
                    (aud, med, net, ov, tray)
                })
                .await;

            let mut next_rect: Option<(i32, i32, i32, i32)> = None;
            let _ = this.update(cx, |flyout, cx| {
                if flyout.refresh_seq != req_seq
                    || !matches!(flyout.mode, FlyoutMode::ControlCenter)
                    || !is_flyout_visible()
                {
                    return;
                }
                flyout.audio = aud;
                flyout.media_thumb = med
                    .thumbnail_data_url
                    .as_deref()
                    .and_then(decode_png_data_url);
                flyout.media = Some(med);
                flyout.network = Some(net);
                flyout.overview = Some(ov);
                flyout.set_tray_items(tray, cx);

                let has_media = flyout.media.as_ref().is_some_and(|m| m.available);
                let has_brightness = flyout
                    .overview
                    .as_ref()
                    .is_some_and(|o| o.brightness.supported);
                let has_tray = !flyout.tray_items.is_empty();
                let (w, h) = flyout_dimensions(&flyout.mode, has_media, has_brightness, has_tray);
                flyout.target_panel_w = w;
                flyout.target_panel_h = h;
                let (weld, x, y, pw, ph) =
                    flyout.compute_weld_and_rect(&flyout.mode, w, h, false, scale);
                flyout.weld_style = weld;
                next_rect = Some((x, y, pw, ph));
                cx.notify();
            });
            // Resize OUTSIDE this.update(...) so WM_SIZE is never dropped by re-entrancy!
            if let Some((px_x, px_y, px_w, px_h)) = next_rect {
                move_resize_flyout_hwnd(px_x, px_y, px_w, px_h);
                let _ = win_handle.update(cx, |_, window, _| {
                    window.refresh();
                });
            }
        })
        .detach();
    }

    fn run_bg_and_refresh_cc(
        &mut self,
        work: impl FnOnce() + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.refresh_seq = self.refresh_seq.wrapping_add(1);
        let req_seq = self.refresh_seq;
        let win_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            cx.background_executor().spawn(async move { work() }).await;
            cx.background_executor()
                .timer(Duration::from_millis(80))
                .await;
            let _ = win_handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |flyout, cx| {
                    if flyout.refresh_seq == req_seq
                        && matches!(flyout.mode, FlyoutMode::ControlCenter)
                        && is_flyout_visible()
                    {
                        flyout.refresh_control_center_async(window, cx);
                    }
                });
            });
        })
        .detach();
    }

    fn refresh_notifications_async(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let notifs = cx
                .background_executor()
                .spawn(async { notifications::get_notifications() })
                .await;
            let _ = this.update(cx, |flyout, cx| {
                flyout.notifications = notifs;
                cx.notify();
            });
        })
        .detach();
    }

    fn commit_config(&mut self, next: BordaConfig, cx: &mut Context<Self>) {
        let _ = config::save_config(&next);
        self.cfg = next.clone();
        let cb = self.on_config_changed.clone();
        cb(next, cx);
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key.as_str() == "escape" {
            self.dismiss_animated(cx);
        }
    }

    fn render_control_center(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let wifi_on = self
            .overview
            .as_ref()
            .and_then(|o| o.wifi_radio_on)
            .unwrap_or_else(|| self.network.as_ref().is_some_and(|n| n.connected));
        let net_label = self
            .network
            .as_ref()
            .map(|n| {
                if n.connected {
                    if !n.adapter_name.is_empty() {
                        truncate_str(&n.adapter_name, 14)
                    } else {
                        n.connection_type.clone()
                    }
                } else {
                    "Desconectado".to_string()
                }
            })
            .unwrap_or_else(|| "Rede".to_string());

        let bt_on = self
            .overview
            .as_ref()
            .is_some_and(|o| o.bluetooth.enabled);
        let bt_count = self
            .overview
            .as_ref()
            .map(|o| o.bluetooth.devices.iter().filter(|d| d.connected).count())
            .unwrap_or(0);
        let bt_label = if bt_count > 0 {
            format!("{} conectado(s)", bt_count)
        } else if bt_on {
            "Ativado".to_string()
        } else {
            "Desativado".to_string()
        };

        let vol = self
            .audio
            .as_ref()
            .map(|a| (a.master_volume * 100.0).round() as i32)
            .unwrap_or(50);
        let muted = self.audio.as_ref().is_some_and(|a| a.master_muted);
        let device_name = self
            .audio
            .as_ref()
            .map(|a| truncate_str(&a.default_device_name, 26))
            .unwrap_or_else(|| "Saída padrão".to_string());
        let devices = self
            .audio
            .as_ref()
            .map(|a| a.devices.clone())
            .unwrap_or_default();

        let brightness = self
            .overview
            .as_ref()
            .filter(|o| o.brightness.supported)
            .map(|o| o.brightness.level);

        let media = self.media.as_ref().filter(|m| m.available).cloned();
        let media_thumb = self.media_thumb.clone();
        let tray_items = self.tray_items.clone();
        let telemetry = self.overview.as_ref().map(|o| o.telemetry.clone());
        let battery = self.overview.as_ref().map(|o| o.battery.clone());
        let is_docked = self.cfg.mode == BarMode::Docked;

        div()
            .flex()
            .flex_col()
            .size_full()
            .gap(px(8.0))
            // Quick toggles row
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("cc-wifi")
                            .flex_1()
                            .px(px(12.0))
                            .py(px(10.0))
                            .rounded(px(12.0))
                            .bg(if wifi_on { rgb(0x16202a) } else { rgb(0x111114) })
                            .hover(|s| s.bg(if wifi_on { rgb(0x1c2b3a) } else { rgb(0x18181b) }))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .on_click(cx.listener(|this, _ev, window, cx| {
                                this.run_bg_and_refresh_cc(|| {
                                    let _ = system::toggle_radio("wifi");
                                }, window, cx);
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if wifi_on { rgb(0x7dd3fc) } else { rgb(0xd4d4d8) })
                                    .child("Wi-Fi"),
                            )
                            .child(div().text_xs().text_color(rgb(0xa1a1aa)).child(net_label)),
                    )
                    .child(
                        div()
                            .id("cc-bt")
                            .flex_1()
                            .px(px(12.0))
                            .py(px(10.0))
                            .rounded(px(12.0))
                            .bg(if bt_on { rgb(0x16202a) } else { rgb(0x111114) })
                            .hover(|s| s.bg(if bt_on { rgb(0x1c2b3a) } else { rgb(0x18181b) }))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .on_click(cx.listener(|this, _ev, window, cx| {
                                this.run_bg_and_refresh_cc(|| {
                                    let _ = system::toggle_radio("bluetooth");
                                }, window, cx);
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if bt_on { rgb(0x7dd3fc) } else { rgb(0xd4d4d8) })
                                    .child("Bluetooth"),
                            )
                            .child(div().text_xs().text_color(rgb(0xa1a1aa)).child(bt_label)),
                    )
                    .child(
                        div()
                            .id("cc-mode")
                            .px(px(12.0))
                            .py(px(10.0))
                            .rounded(px(12.0))
                            .bg(rgb(0x111114))
                            .hover(|s| s.bg(rgb(0x18181b)))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .on_click(cx.listener(|this, _ev, _w, cx| {
                                let mut next = this.cfg.clone();
                                next.mode = if next.mode == BarMode::Docked {
                                    BarMode::Pill
                                } else {
                                    BarMode::Docked
                                };
                                apply_native_shell(&next, dock_hwnd_val());
                                this.commit_config(next, cx);
                                hide_flyout_hwnd();
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xf4f4f5))
                                    .child(if is_docked { "Docked" } else { "Pill" }),
                            )
                            .child(div().text_xs().text_color(rgb(0x71717a)).child("Modo")),
                    ),
            )
            // Audio volume & device switcher
            .child(
                div()
                    .px(px(12.0))
                    .py(px(10.0))
                    .rounded(px(12.0))
                    .bg(rgb(0x0c0c0f))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .id("cc-audio-dev")
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(0xd4d4d8))
                                    .hover(|s| s.text_color(rgb(0xffffff)))
                                    .on_click(cx.listener(move |this, _ev, window, cx| {
                                        if devices.len() > 1 {
                                            let cur = devices
                                                .iter()
                                                .position(|d| d.is_default)
                                                .unwrap_or(0);
                                            let next_id = devices[(cur + 1) % devices.len()].id.clone();
                                            this.run_bg_and_refresh_cc(move || {
                                                let _ = audio::set_default_audio_device(&next_id);
                                            }, window, cx);
                                        }
                                    }))
                                    .child(device_name),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .id("cc-mute")
                                            .px(px(7.0))
                                            .py(px(2.0))
                                            .rounded(px(6.0))
                                            .bg(if muted { rgb(0x3f1d24) } else { rgb(0x18181b) })
                                            .text_xs()
                                            .text_color(if muted { rgb(0xfca5a5) } else { rgb(0xa1a1aa) })
                                            .on_click(cx.listener(move |this, _ev, window, cx| {
                                                this.run_bg_and_refresh_cc(move || {
                                                    let _ = audio::set_master_mute(!muted);
                                                }, window, cx);
                                            }))
                                            .child(if muted { "Mudo" } else { "Som" }),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(0xf4f4f5))
                                            .child(format!("{}%", vol)),
                                    ),
                            ),
                    )
                    // Interactive 10-step volume bar
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .children((1..=10).map(|step| {
                                let target = step * 10;
                                let active = !muted && vol >= target - 4;
                                div()
                                    .id(("vol-step", step as usize))
                                    .flex_1()
                                    .h(px(8.0))
                                    .rounded(px(4.0))
                                    .bg(if active { rgb(0xf4f4f5) } else { rgb(0x27272a) })
                                    .hover(|s| s.bg(rgb(0x7dd3fc)))
                                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                                        let v = (target as f32) / 100.0;
                                        if let Some(a) = &mut this.audio {
                                            a.master_volume = v;
                                            a.master_muted = false;
                                        }
                                        std::thread::spawn(move || {
                                            let _ = audio::set_master_mute(false);
                                            let _ = audio::set_master_volume(v);
                                        });
                                        cx.notify();
                                    }))
                            })),
                    ),
            )
            // Brightness (if supported)
            .when_some(brightness, |d, level| {
                d.child(
                    div()
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(12.0))
                        .bg(rgb(0x0c0c0f))
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().text_xs().text_color(rgb(0xd4d4d8)).child("Brilho"))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(format!("{}%", level)),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .children((1..=10).map(|step| {
                                    let target = (step * 10) as u8;
                                    let active = level >= target.saturating_sub(4);
                                    div()
                                        .id(("bri-step", step as usize))
                                        .flex_1()
                                        .h(px(7.0))
                                        .rounded(px(4.0))
                                        .bg(if active { rgb(0xfde68a) } else { rgb(0x27272a) })
                                        .hover(|s| s.bg(rgb(0xfef08a)))
                                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                                            if let Some(ov) = &mut this.overview {
                                                ov.brightness.level = target;
                                            }
                                            std::thread::spawn(move || {
                                                let _ = system::set_brightness(target);
                                            });
                                            cx.notify();
                                        }))
                                })),
                        ),
                )
            })
            // Media Player (if active)
            .when_some(media, |d, m| {
                d.child(
                    div()
                        .px(px(12.0))
                        .py(px(10.0))
                        .rounded(px(12.0))
                        .bg(rgb(0x0c0c0f))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .when_some(media_thumb, |inner, thumb| {
                                    inner.child(img(thumb).size(px(38.0)).rounded(px(8.0)))
                                })
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(0xfafafa))
                                                .child(truncate_str(&m.title, 24)),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(0x71717a))
                                                .child(truncate_str(&m.artist, 24)),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .id("med-prev")
                                        .size(px(26.0))
                                        .rounded(px(8.0))
                                        .bg(rgb(0x18181b))
                                        .hover(|s| s.bg(rgb(0x27272a)))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_xs()
                                        .on_click(cx.listener(|this, _ev, window, cx| {
                                            this.run_bg_and_refresh_cc(|| {
                                                let _ = media::media_command("previous");
                                            }, window, cx);
                                        }))
                                        .child("⏮"),
                                )
                                .child(
                                    div()
                                        .id("med-play")
                                        .size(px(28.0))
                                        .rounded(px(8.0))
                                        .bg(rgb(0x27272a))
                                        .hover(|s| s.bg(rgb(0x3f3f46)))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_xs()
                                        .on_click(cx.listener(|this, _ev, window, cx| {
                                            this.run_bg_and_refresh_cc(|| {
                                                let _ = media::media_command("play_pause");
                                            }, window, cx);
                                        }))
                                        .child(if m.is_playing { "⏸" } else { "▶" }),
                                )
                                .child(
                                    div()
                                        .id("med-next")
                                        .size(px(26.0))
                                        .rounded(px(8.0))
                                        .bg(rgb(0x18181b))
                                        .hover(|s| s.bg(rgb(0x27272a)))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_xs()
                                        .on_click(cx.listener(|this, _ev, window, cx| {
                                            this.run_bg_and_refresh_cc(|| {
                                                let _ = media::media_command("next");
                                            }, window, cx);
                                        }))
                                        .child("⏭"),
                                ),
                        ),
                )
            })
            // Systray items strip (if any)
            .when(!tray_items.is_empty(), |d| {
                d.child(
                    div()
                        .px(px(10.0))
                        .py(px(8.0))
                        .rounded(px(12.0))
                        .bg(rgb(0x0c0c0f))
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .children(tray_items.into_iter().take(8).enumerate().map(|(idx, item)| {
                            let icon = self.tray_icons.get(&item.id).cloned();
                            let initial: String = item
                                .name
                                .chars()
                                .next()
                                .unwrap_or('•')
                                .to_uppercase()
                                .collect();
                            let item_id = item.id.clone();
                            let pid = item.pid;
                            let exe = item.exe_path.clone();
                            let item_for_right = item.clone();
                            div()
                                .id(("tray-item", idx))
                                .size(px(30.0))
                                .rounded(px(8.0))
                                .bg(rgb(0x18181b))
                                .hover(|s| s.bg(rgb(0x27272a)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .on_mouse_up(
                                    MouseButton::Right,
                                    cx.listener(move |this, _ev: &MouseUpEvent, window, cx| {
                                        cx.stop_propagation();
                                        let item_c = item_for_right.clone();
                                        if item_c.is_live_tray {
                                            let id_r = item_c.id.clone();
                                            if systray::click_systray_item(&id_r, "right", false)
                                                .unwrap_or(false)
                                            {
                                                hide_flyout_hwnd();
                                                cx.notify();
                                                return;
                                            }
                                        }
                                        this.open_mode(FlyoutMode::TrayMenu(item_c), true, window, cx);
                                    }),
                                )
                                .on_click(cx.listener(move |_this, _ev, _w, _cx| {
                                    hide_flyout_hwnd();
                                    let id_c = item_id.clone();
                                    let exe_c = exe.clone();
                                    std::thread::spawn(move || {
                                        if !systray::click_systray_item(&id_c, "left", false)
                                            .unwrap_or(false)
                                        {
                                            let _ = systray::activate_systray_item(pid, &exe_c);
                                        }
                                    });
                                }))
                                .child(if let Some(ic) = icon {
                                    div()
                                        .size(px(18.0))
                                        .child(img(ic).size(px(18.0)).rounded(px(4.0)))
                                } else {
                                    div().text_xs().text_color(rgb(0xd4d4d8)).child(initial)
                                })
                        })),
                )
            })
            // Telemetry & Quick Power Footer
            .child(
                div()
                    .mt_auto()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .text_xs()
                            .text_color(rgb(0x71717a))
                            .when_some(telemetry, |d, t| {
                                d.child(format!("CPU {}%", t.cpu_percent))
                                    .child(format!("RAM {:.1}/{:.0}GB", t.mem_used_gb, t.mem_total_gb))
                            })
                            .when_some(battery.filter(|b| b.has_battery), |d, b| {
                                d.child(format!(
                                    "{}{}%",
                                    if b.is_charging { "⚡" } else { "🔋" },
                                    b.percent
                                ))
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .id("pwr-lock")
                                    .px(px(7.0))
                                    .py(px(4.0))
                                    .rounded(px(7.0))
                                    .bg(rgb(0x18181b))
                                    .hover(|s| s.bg(rgb(0x27272a)))
                                    .text_xs()
                                    .on_click(|_ev, _w, _cx| {
                                        hide_flyout_hwnd();
                                        let _ = system::power_action("lock");
                                    })
                                    .child("Bloquear"),
                            )
                            .child(
                                div()
                                    .id("pwr-sleep")
                                    .px(px(7.0))
                                    .py(px(4.0))
                                    .rounded(px(7.0))
                                    .bg(rgb(0x18181b))
                                    .hover(|s| s.bg(rgb(0x27272a)))
                                    .text_xs()
                                    .on_click(|_ev, _w, _cx| {
                                        hide_flyout_hwnd();
                                        let _ = system::power_action("sleep");
                                    })
                                    .child("Suspender"),
                            ),
                    ),
            )
    }

    fn render_calendar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let st = unsafe { GetLocalTime() };
        let year = st.wYear as i32;
        let month = st.wMonth;
        let today = st.wDay;
        let start_dow = first_weekday_of_month(year, month) as usize;
        let total_days = days_in_month(year, month);

        let mut cells: Vec<Option<u16>> = Vec::with_capacity(42);
        for _ in 0..start_dow {
            cells.push(None);
        }
        for d in 1..=total_days {
            cells.push(Some(d));
        }
        while cells.len() % 7 != 0 {
            cells.push(None);
        }

        let weeks: Vec<Vec<Option<u16>>> = cells.chunks(7).map(|c| c.to_vec()).collect();
        let notifs = self.notifications.items.clone();

        div()
            .flex()
            .flex_col()
            .size_full()
            .gap(px(10.0))
            // Header
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .px(px(4.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xfafafa))
                                    .child(format!("{} {}", month_name_pt(month), year)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0x71717a))
                                    .child(format!("{}, {} de {}", weekday_name_pt(st.wDayOfWeek), today, month_name_pt(month))),
                            ),
                    )
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xf4f4f5))
                            .child(format!("{:02}:{:02}", st.wHour, st.wMinute)),
                    ),
            )
            // Calendar grid
            .child(
                div()
                    .px(px(8.0))
                    .py(px(8.0))
                    .rounded(px(12.0))
                    .bg(rgb(0x0c0c0f))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex()
                            .children(["D", "S", "T", "Q", "Q", "S", "S"].into_iter().map(|lbl| {
                                div()
                                    .flex_1()
                                    .flex()
                                    .justify_center()
                                    .text_xs()
                                    .text_color(rgb(0x52525b))
                                    .child(lbl)
                            })),
                    )
                    .children(weeks.into_iter().map(|week| {
                        div().flex().children(week.into_iter().map(|day_opt| {
                            let is_today = day_opt == Some(today);
                            div()
                                .flex_1()
                                .h(px(24.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(7.0))
                                .bg(if is_today {
                                    rgb(0xf4f4f5)
                                } else {
                                    rgba(0x00000000)
                                })
                                .text_xs()
                                .font_weight(if is_today {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if is_today {
                                    rgb(0x050507)
                                } else {
                                    rgb(0xd4d4d8)
                                })
                                .child(
                                    day_opt
                                        .map(|d| SharedString::from(d.to_string()))
                                        .unwrap_or_else(|| SharedString::from("")),
                                )
                        }))
                    })),
            )
            // Notifications section
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(4.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xa1a1aa))
                                    .child(format!("Notificações ({})", notifs.len())),
                            )
                            .when(!notifs.is_empty(), |d| {
                                d.child(
                                    div()
                                        .id("notif-clear")
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded(px(6.0))
                                        .bg(rgb(0x18181b))
                                        .hover(|s| s.bg(rgb(0x27272a)))
                                        .text_xs()
                                        .text_color(rgb(0xa1a1aa))
                                        .on_click(cx.listener(|this, _ev, _w, cx| {
                                            notifications::clear_all_notifications();
                                            this.notifications.items.clear();
                                            cx.notify();
                                        }))
                                        .child("Limpar"),
                                )
                            }),
                    )
                    .when(notifs.is_empty(), |d| {
                        d.child(
                            div()
                                .flex_1()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .text_color(rgb(0x52525b))
                                .child("Nenhuma notificação pendente"),
                        )
                    })
                    .children(notifs.into_iter().take(2).enumerate().map(|(idx, n)| {
                        let id = n.id.clone();
                        let hwnd = n.hwnd;
                        let toast_id = n.toast_id;
                        div()
                            .id(("notif-item", idx))
                            .px(px(10.0))
                            .py(px(8.0))
                            .rounded(px(10.0))
                            .bg(rgb(0x0c0c0f))
                            .hover(|s| s.bg(rgb(0x141418)))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .on_click(cx.listener(move |this, _ev, _w, cx| {
                                notifications::activate_notification(&id, hwnd, toast_id);
                                hide_flyout_hwnd();
                                this.refresh_notifications_async(cx);
                            }))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xf4f4f5))
                                    .child(truncate_str(
                                        if !n.title.is_empty() { &n.title } else { &n.app_name },
                                        40,
                                    )),
                            )
                            .when(!n.body.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(0x71717a))
                                        .child(truncate_str(&n.body, 48)),
                                )
                            })
                    })),
            )
    }

    fn render_app_menu(&mut self, ctx: AppMenuContext, cx: &mut Context<Self>) -> impl IntoElement {
        let exe_open = ctx.exe_path.clone();
        let args_open = ctx.args.clone();
        let exe_adm = ctx.exe_path.clone();
        let args_adm = ctx.args.clone();
        let pin_ctx = ctx.clone();
        let hwnds = ctx.hwnds.clone();

        div()
            .flex()
            .flex_col()
            .size_full()
            .gap(px(4.0))
            .child(
                div()
                    .px(px(10.0))
                    .py(px(4.0))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(0x71717a))
                    .child(truncate_str(&ctx.name, 26)),
            )
            .child(
                div()
                    .id("ctx-open-new")
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(9.0))
                    .hover(|s| s.bg(rgb(0x18181b)))
                    .text_xs()
                    .text_color(rgb(0xf4f4f5))
                    .on_click(move |_ev, _w, _cx| {
                        hide_flyout_hwnd();
                        let e = exe_open.clone();
                        let a = args_open.clone();
                        std::thread::spawn(move || {
                            let _ = win_mgr::launch_app(&e, a.as_deref());
                        });
                    })
                    .child("Abrir nova janela"),
            )
            .child(
                div()
                    .id("ctx-open-admin")
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(9.0))
                    .hover(|s| s.bg(rgb(0x18181b)))
                    .text_xs()
                    .text_color(rgb(0xf4f4f5))
                    .on_click(move |_ev, _w, _cx| {
                        hide_flyout_hwnd();
                        let e = exe_adm.clone();
                        let a = args_adm.clone();
                        std::thread::spawn(move || {
                            let _ = win_mgr::launch_app_elevated(&e, a.as_deref());
                        });
                    })
                    .child("Executar como Administrador"),
            )
            .child(
                div()
                    .id("ctx-toggle-pin")
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(9.0))
                    .hover(|s| s.bg(rgb(0x18181b)))
                    .text_xs()
                    .text_color(rgb(0xf4f4f5))
                    .on_click(cx.listener(move |this, _ev, _w, cx| {
                        let mut next = this.cfg.clone();
                        if pin_ctx.is_pinned {
                            let target = pin_ctx.id.to_lowercase();
                            next.pinned_apps.retain(|p| p.id.to_lowercase() != target);
                        } else {
                            next.pinned_apps.push(PinnedApp {
                                id: pin_ctx.id.clone(),
                                name: pin_ctx.name.clone(),
                                exe_path: pin_ctx.exe_path.clone(),
                                args: pin_ctx.args.clone(),
                                icon_data_url: None,
                            });
                        }
                        this.commit_config(next, cx);
                        hide_flyout_hwnd();
                    }))
                    .child(if ctx.is_pinned {
                        "Desafixar da dock"
                    } else {
                        "Fixar na dock"
                    }),
            )
            .when(!hwnds.is_empty(), |d| {
                d.child(
                    div()
                        .id("ctx-close-all")
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(9.0))
                        .hover(|s| s.bg(rgb(0x3f1d24)))
                        .text_xs()
                        .text_color(rgb(0xfca5a5))
                        .on_click(move |_ev, _w, _cx| {
                            hide_flyout_hwnd();
                            for h in &hwnds {
                                win_mgr::close_window(*h);
                            }
                        })
                        .child("Fechar janelas"),
                )
            })
    }

    fn render_tray_menu(&mut self, item: TrayItem, _cx: &mut Context<Self>) -> impl IntoElement {
        let title = if !item.tooltip.is_empty() {
            item.tooltip.clone()
        } else {
            item.name.clone()
        };
        let open_pid = item.pid;
        let open_exe = item.exe_path.clone();
        let close_pid = item.pid;
        let close_exe = item.exe_path.clone();

        div()
            .flex()
            .flex_col()
            .size_full()
            .gap(px(4.0))
            .child(
                div()
                    .px(px(10.0))
                    .py(px(4.0))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(0x71717a))
                    .child(truncate_str(&title, 26)),
            )
            .child(
                div()
                    .id("tray-ctx-open")
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(9.0))
                    .hover(|s| s.bg(rgb(0x18181b)))
                    .text_xs()
                    .text_color(rgb(0xf4f4f5))
                    .on_click(move |_ev, _w, _cx| {
                        hide_flyout_hwnd();
                        let exe = open_exe.clone();
                        std::thread::spawn(move || {
                            let _ = systray::activate_systray_item(open_pid, &exe);
                        });
                    })
                    .child("Abrir aplicativo"),
            )
            .child(
                div()
                    .id("tray-ctx-native")
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(9.0))
                    .hover(|s| s.bg(rgb(0x18181b)))
                    .text_xs()
                    .text_color(rgb(0xf4f4f5))
                    .on_click(|_ev, _w, _cx| {
                        hide_flyout_hwnd();
                        std::thread::spawn(|| {
                            systray::open_native_tray_overflow();
                        });
                    })
                    .child("Bandeja nativa do Windows"),
            )
            .child(
                div()
                    .id("tray-ctx-close")
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(9.0))
                    .hover(|s| s.bg(rgb(0x3f1d24)))
                    .text_xs()
                    .text_color(rgb(0xfca5a5))
                    .on_click(move |_ev, _w, _cx| {
                        hide_flyout_hwnd();
                        let exe = close_exe.clone();
                        std::thread::spawn(move || {
                            let _ = systray::close_systray_item(close_pid, &exe);
                        });
                    })
                    .child("Encerrar aplicativo"),
            )
    }

    fn render_bar_menu(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let is_docked = self.cfg.mode == BarMode::Docked;
        div()
            .flex()
            .flex_col()
            .size_full()
            .gap(px(4.0))
            .child(
                div()
                    .id("bar-borda-settings")
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(9.0))
                    .hover(|s| s.bg(rgb(0x18181b)))
                    .text_xs()
                    .text_color(rgb(0xf4f4f5))
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        hide_flyout_hwnd();
                        (this.on_open_settings)(cx);
                    }))
                    .child("Configurações do Borda"),
            )
            .child(
                div()
                    .id("bar-toggle-mode")
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(9.0))
                    .hover(|s| s.bg(rgb(0x18181b)))
                    .text_xs()
                    .text_color(rgb(0xf4f4f5))
                    .on_click(cx.listener(|this, _ev, _w, cx| {
                        let mut next = this.cfg.clone();
                        next.mode = if next.mode == BarMode::Docked {
                            BarMode::Pill
                        } else {
                            BarMode::Docked
                        };
                        apply_native_shell(&next, dock_hwnd_val());
                        this.commit_config(next, cx);
                        hide_flyout_hwnd();
                    }))
                    .child(if is_docked {
                        "Mudar para modo Pill"
                    } else {
                        "Mudar para modo Docked"
                    }),
            )
            .child(
                div()
                    .id("bar-taskmgr")
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(9.0))
                    .hover(|s| s.bg(rgb(0x18181b)))
                    .text_xs()
                    .text_color(rgb(0xf4f4f5))
                    .on_click(|_ev, _w, _cx| {
                        hide_flyout_hwnd();
                        system::open_task_manager();
                    })
                    .child("Gerenciador de Tarefas"),
            )
            .child(
                div()
                    .id("bar-win-settings")
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(9.0))
                    .hover(|s| s.bg(rgb(0x18181b)))
                    .text_xs()
                    .text_color(rgb(0xf4f4f5))
                    .on_click(|_ev, _w, _cx| {
                        hide_flyout_hwnd();
                        system::open_ms_settings("ms-settings:");
                    })
                    .child("Configurações do Windows"),
            )
            .child(
                div()
                    .id("bar-quit")
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(9.0))
                    .hover(|s| s.bg(rgb(0x3f1d24)))
                    .text_xs()
                    .text_color(rgb(0xfca5a5))
                    .on_click(|_ev, _w, cx| {
                        restore_native_shell();
                        cx.quit();
                    })
                    .child("Sair do Borda"),
            )
    }

    fn render_window_preview(
        &mut self,
        ctx: WindowPreviewContext,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let wins: Vec<WindowInfo> = ctx.windows.into_iter().take(3).collect();
        div()
            .flex()
            .flex_col()
            .size_full()
            .gap(px(8.0))
            .child(
                div()
                    .px(px(4.0))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(0xa1a1aa))
                    .child(truncate_str(&ctx.app_name, 34)),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .gap(px(8.0))
                    .children(wins.into_iter().enumerate().map(|(i, w)| {
                        let hwnd = w.hwnd;
                        let thumb = self.preview_thumbs.get(&hwnd).cloned();
                        let title = if w.title.is_empty() {
                            w.app_name.clone()
                        } else {
                            w.title.clone()
                        };
                        div()
                            .id(("win-prev", i))
                            .flex_1()
                            .min_w(px(0.0))
                            .h_full()
                            .p(px(7.0))
                            .rounded(px(10.0))
                            .bg(rgb(0x0c0c0f))
                            .hover(|s| s.bg(rgb(0x16161b)))
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .on_click(cx.listener(move |_this, _ev, _w, cx| {
                                hide_flyout_hwnd();
                                std::thread::spawn(move || {
                                    win_mgr::focus_window(hwnd);
                                });
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .overflow_hidden()
                                            .text_xs()
                                            .text_color(rgb(0xe4e4e7))
                                            .child(truncate_str(&title, 22)),
                                    )
                                    .child(
                                        div()
                                            .id(("win-prev-close", i))
                                            .size(px(18.0))
                                            .rounded(px(5.0))
                                            .hover(|s| s.bg(rgb(0x3f1d24)))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_xs()
                                            .text_color(rgb(0xa1a1aa))
                                            .on_click(cx.listener(move |_this, _ev, _w, cx| {
                                                cx.stop_propagation();
                                                win_mgr::close_window(hwnd);
                                                hide_flyout_hwnd();
                                                cx.notify();
                                            }))
                                            .child("×"),
                                    ),
                            )
                            .child(
                                div()
                                    .h(px(94.0))
                                    .w_full()
                                    .rounded(px(6.0))
                                    .bg(rgb(0x141418))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .overflow_hidden()
                                    .child(if let Some(t) = thumb {
                                        img(t)
                                            .h(px(94.0))
                                            .w_full()
                                            .object_fit(ObjectFit::Contain)
                                            .rounded(px(6.0))
                                            .into_any_element()
                                    } else {
                                        div()
                                            .text_xs()
                                            .text_color(rgb(0x52525b))
                                            .child("Prévia")
                                            .into_any_element()
                                    }),
                            )
                    })),
            )
    }
}

impl Focusable for FlyoutView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for FlyoutView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mode = self.mode.clone();
        let open_seq = self.open_seq;
        let closing = self.closing;
        let weld = self.weld_style;
        let edge = self.cfg.edge;
        let panel_w = self.target_panel_w;
        let panel_h = self.target_panel_h;

        let body = match mode {
            FlyoutMode::ControlCenter => self.render_control_center(cx).into_any_element(),
            FlyoutMode::Calendar => self.render_calendar(cx).into_any_element(),
            FlyoutMode::AppMenu(ctx) => self.render_app_menu(ctx, cx).into_any_element(),
            FlyoutMode::TrayMenu(item) => self.render_tray_menu(item, cx).into_any_element(),
            FlyoutMode::BarMenu => self.render_bar_menu(cx).into_any_element(),
            FlyoutMode::WindowPreview(ctx) => self.render_window_preview(ctx, cx).into_any_element(),
        };

        let anim_duration = if closing {
            match &self.mode {
                FlyoutMode::Calendar => Duration::from_millis(340),
                _ => Duration::from_millis(320),
            }
        } else {
            match &self.mode {
                FlyoutMode::Calendar => Duration::from_millis(720),
                FlyoutMode::ControlCenter => Duration::from_millis(620),
                _ => Duration::from_millis(320),
            }
        };

        // Welded Liquid Notch Mode (Prints 1 & 2): emerges seamlessly out of the Dock edge
        // with GPU concave InvertedCorner fillets and zero seam line!
        if !matches!(weld, WeldStyle::Floating) {
            let is_top = edge == Edge::Top;
            let show_ears = weld == WeldStyle::WeldedEars;
            let left_q = if is_top {
                CornerQuadrant::Tr
            } else {
                CornerQuadrant::Br
            };
            let right_q = if is_top {
                CornerQuadrant::Tl
            } else {
                CornerQuadrant::Bl
            };

            let total_w = if show_ears {
                panel_w + EAR_SIZE * 2.0
            } else {
                panel_w
            };

            return div()
                .size_full()
                .bg(rgba(0x00000000))
                .flex()
                .flex_col()
                .when(!is_top, |d| d.justify_end())
                .when(is_top, |d| d.justify_start())
                .child(
                    div()
                        .id("flyout-liquid-shell")
                        .track_focus(&self.focus_handle)
                        .on_key_down(cx.listener(Self::on_key_down))
                        .w_full()
                        .flex()
                        .when(!is_top, |d| d.items_end())
                        .when(is_top, |d| d.items_start())
                        .justify_center()
                        .child(
                            div()
                                .w_full()
                                .h_full()
                                .child(body)
                                .with_animation(
                                    ("flyout-liquid-anim", open_seq),
                                    Animation::new(anim_duration).with_easing(borda_bezier),
                                    move |inner, delta| {
                                        let p = if closing { 1.0 - delta } else { delta };
                                        let cur_h = (panel_h * p).max(1.0);
                                        let content_opacity = ((p - 0.12) / 0.88).clamp(0.0, 1.0);

                                        div()
                                            .relative()
                                            .w(px(total_w))
                                            .h(px(cur_h))
                                            .flex()
                                            .when(!is_top, |d| d.items_end())
                                            .when(is_top, |d| d.items_start())
                                            .justify_center()
                                            // 1) Main OLED panel body (painted first)
                                            .child(
                                                div()
                                                    .w(px(panel_w))
                                                    .h(px(cur_h))
                                                    .overflow_hidden()
                                                    .bg(rgb(BG_OLED))
                                                    .border_color(rgb(BORDER_OLED))
                                                    .border_l_1()
                                                    .border_r_1()
                                                    .when(!is_top, |d| {
                                                        d.border_t_1().rounded_t(px(18.0))
                                                    })
                                                    .when(is_top, |d| {
                                                        d.border_b_1().rounded_b(px(18.0))
                                                    })
                                                    .text_color(rgb(0xf4f4f5))
                                                    .flex()
                                                    .flex_col()
                                                    .when(!is_top, |d| d.justify_start())
                                                    .when(is_top, |d| d.justify_end())
                                                    .child(
                                                        div()
                                                            .w(px(panel_w))
                                                            .h(px(panel_h))
                                                            .p(px(14.0))
                                                            .opacity(content_opacity)
                                                            .child(inner),
                                                    ),
                                            )
                                            // 2) Concave InvertedCorner ears painted AFTER panel so their
                                            //    +1px overlap cleanly erases the panel's vertical border
                                            //    inside the fillet height (zero seam, zero border sticks!)
                                            .when(show_ears, |d| {
                                                d.child(
                                                    div()
                                                        .absolute()
                                                        .left(px(0.0))
                                                        .when(!is_top, |e| e.bottom(px(0.0)))
                                                        .when(is_top, |e| e.top(px(0.0)))
                                                        .child(inverted_corner(left_q, EAR_SIZE, p)),
                                                )
                                                .child(
                                                    div()
                                                        .absolute()
                                                        .right(px(0.0))
                                                        .when(!is_top, |e| e.bottom(px(0.0)))
                                                        .when(is_top, |e| e.top(px(0.0)))
                                                        .child(inverted_corner(right_q, EAR_SIZE, p)),
                                                )
                                            })
                                    },
                                ),
                        ),
                )
                .into_any_element();
        }

        // Floating cards (Context Menus & Window Previews)
        div()
            .size_full()
            .bg(rgba(0x00000000))
            .child(
                div()
                    .id("flyout-card")
                    .track_focus(&self.focus_handle)
                    .on_key_down(cx.listener(Self::on_key_down))
                    .size_full()
                    .flex()
                    .flex_col()
                    .p(px(12.0))
                    .bg(rgb(BG_OLED))
                    .border_1()
                    .border_color(rgb(BORDER_OLED))
                    .rounded(px(16.0))
                    .text_color(rgb(0xf4f4f5))
                    .child(body)
                    .with_animation(
                        ("flyout-open-anim", open_seq),
                        Animation::new(Duration::from_millis(320)).with_easing(borda_bezier),
                        |el, delta| el.opacity(0.2 + 0.8 * delta).mt(px((1.0 - delta) * 8.0)),
                    ),
            )
            .into_any_element()
    }
}
