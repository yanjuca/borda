use crate::flyout::{AppMenuContext, FlyoutMode, FlyoutView, WindowPreviewContext};
use crate::notch::{BG_OLED, BORDER_OLED};
use crate::palette::{PaletteMode, PaletteView};
use crate::shell::restore_native_shell;
use crate::win_bridge::{
    configure_dock_hwnd, current_local_time_hm, dock_hwnd_val, get_cursor_pos_px,
    get_dock_window_rect, get_flyout_window_rect, hwnd_from_window, position_dock_hwnd_physical,
};
use base64::Engine as _;
use borda_core::config::{self, BarMode, BordaConfig, Edge};
use borda_core::win::icons;
use borda_core::win::launcher;
use borda_core::win::taskbar;
use borda_core::win::windows::{self as win_mgr, WindowInfo, WindowSnapshot};
use gpui::{
    App, ClickEvent, Context, FontWeight, Image, ImageFormat, InteractiveElement as _, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, WindowHandle, div, img,
    prelude::FluentBuilder as _, px, rgb, rgba,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct DockAppGroup {
    pub id: String,
    pub name: String,
    pub exe_path: String,
    pub args: Option<String>,
    pub icon_data_url: Option<String>,
    pub is_pinned: bool,
    pub windows: Vec<WindowInfo>,
    pub is_active: bool,
    pub is_flashing: bool,
}

#[derive(Debug, Clone, Copy)]
struct DragReorderState {
    current_idx: usize,
    start_axis: f32,
    active: bool,
}

fn decode_png_data_url(data_url: &str) -> Option<Arc<Image>> {
    let b64 = data_url
        .strip_prefix("data:image/png;base64,")
        .or_else(|| data_url.split_once(",").map(|(_, d)| d))?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    Some(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
}

fn normalize_key(s: &str) -> String {
    s.trim().to_lowercase()
}

fn exe_file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase()
}

fn build_dock_groups(cfg: &BordaConfig, snapshot: &WindowSnapshot) -> Vec<DockAppGroup> {
    let mut groups: Vec<DockAppGroup> = Vec::new();
    let mut claimed_hwnds: HashSet<u64> = HashSet::new();

    for pin in &cfg.pinned_apps {
        let pin_id = normalize_key(&pin.id);
        let pin_exe = normalize_key(&pin.exe_path);
        let pin_name = exe_file_name(&pin.exe_path);

        let mut matched: Vec<WindowInfo> = Vec::new();
        for w in &snapshot.windows {
            if claimed_hwnds.contains(&w.hwnd) {
                continue;
            }
            let w_id = normalize_key(&w.app_id);
            let w_exe = normalize_key(&w.exe_path);
            let w_name = exe_file_name(&w.exe_path);
            let is_match = (!pin_id.is_empty() && w_id == pin_id)
                || (!pin_exe.is_empty() && w_exe == pin_exe)
                || (!pin_name.is_empty() && pin_name != "explorer.exe" && w_name == pin_name);
            if is_match {
                claimed_hwnds.insert(w.hwnd);
                matched.push(w.clone());
            }
        }

        let is_active = matched.iter().any(|w| w.is_active);
        let is_flashing = matched.iter().any(|w| w.is_flashing);
        let icon_data_url = matched
            .iter()
            .find_map(|w| w.icon_data_url.clone())
            .or_else(|| pin.icon_data_url.clone());

        groups.push(DockAppGroup {
            id: pin.id.clone(),
            name: pin.name.clone(),
            exe_path: pin.exe_path.clone(),
            args: pin.args.clone(),
            icon_data_url,
            is_pinned: true,
            windows: matched,
            is_active,
            is_flashing,
        });
    }

    let mut unpinned_idx: HashMap<String, usize> = HashMap::new();
    for w in &snapshot.windows {
        if claimed_hwnds.contains(&w.hwnd) {
            continue;
        }
        let key = if !w.app_id.is_empty() {
            normalize_key(&w.app_id)
        } else {
            normalize_key(&w.exe_path)
        };
        if let Some(&idx) = unpinned_idx.get(&key) {
            let g = &mut groups[idx];
            if w.is_active {
                g.is_active = true;
            }
            if w.is_flashing {
                g.is_flashing = true;
            }
            if g.icon_data_url.is_none() {
                g.icon_data_url = w.icon_data_url.clone();
            }
            g.windows.push(w.clone());
        } else {
            let idx = groups.len();
            unpinned_idx.insert(key, idx);
            groups.push(DockAppGroup {
                id: if !w.app_id.is_empty() {
                    w.app_id.clone()
                } else {
                    w.exe_path.clone()
                },
                name: w.app_name.clone(),
                exe_path: w.exe_path.clone(),
                args: None,
                icon_data_url: w.icon_data_url.clone(),
                is_pinned: false,
                windows: vec![w.clone()],
                is_active: w.is_active,
                is_flashing: w.is_flashing,
            });
        }
    }

    groups
}

/// Smooth cosine bell wave for 120fps GPU dock icon magnification
fn wave_scale(icon_center_px: f32, mouse_axis_px: Option<f32>, mag_strength: f32) -> f32 {
    let Some(mx) = mouse_axis_px else {
        return 1.0;
    };
    if mag_strength <= 0.01 {
        return 1.0;
    }
    let radius = 92.0_f32;
    let dist = (icon_center_px - mx).abs();
    if dist >= radius {
        return 1.0;
    }
    let t = 0.5 * (1.0 + (std::f32::consts::PI * dist / radius).cos());
    1.0 + mag_strength.clamp(0.0, 1.0) * 0.38 * t
}

pub struct DockView {
    cfg: BordaConfig,
    clock: SharedString,
    last_snapshot: WindowSnapshot,
    groups: Vec<DockAppGroup>,
    icon_cache: HashMap<String, Arc<Image>>,
    icon_inflight: HashSet<String>,
    last_focused_by_app: HashMap<String, u64>,
    last_layout_size: (i32, i32),
    hover_axis: Option<f32>,
    hover_seq: u64,
    drag_state: Option<DragReorderState>,
    suppress_next_click: bool,
    welded_fusion: bool,
    palette_window: WindowHandle<PaletteView>,
    flyout_window: WindowHandle<FlyoutView>,
    on_config_changed: Arc<dyn Fn(BordaConfig, &mut App) + Send + Sync>,
}

impl DockView {
    pub fn new(
        cfg: BordaConfig,
        palette_window: WindowHandle<PaletteView>,
        flyout_window: WindowHandle<FlyoutView>,
        on_config_changed: Arc<dyn Fn(BordaConfig, &mut App) + Send + Sync>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        if let Some(hwnd) = hwnd_from_window(window) {
            configure_dock_hwnd(hwnd);
        }

        // 1s clock + cursor-outside check for wave reset & hover window preview dismiss
        cx.spawn(async move |this, cx| {
            let mut ticks: u32 = 0;
            loop {
                cx.background_executor().timer(Duration::from_millis(120)).await;
                ticks = ticks.wrapping_add(1);

                let cursor = get_cursor_pos_px();
                let dock_r = get_dock_window_rect();
                let flyout_r = get_flyout_window_rect();
                let in_rect = |r: [i32; 4], pad: i32| {
                    cursor.is_some_and(|(x, y)| {
                        x >= r[0] - pad && x <= r[2] + pad && y >= r[1] - pad && y <= r[3] + pad
                    })
                };
                let inside_dock = dock_r.is_some_and(|r| in_rect(r, 8));
                let inside_flyout = flyout_r.is_some_and(|r| in_rect(r, 12));

                let keep_going = this.update(cx, |dock, cx| {
                    let mut changed = false;
                    if ticks % 8 == 0 {
                        let now = SharedString::from(current_local_time_hm(dock.cfg.clock_24h));
                        if dock.clock != now {
                            dock.clock = now;
                            changed = true;
                        }
                    }
                    if !inside_dock && dock.hover_axis.is_some() && dock.drag_state.is_none() {
                        dock.hover_axis = None;
                        dock.hover_seq = dock.hover_seq.wrapping_add(1);
                        changed = true;
                    }
                    if !inside_dock && !inside_flyout {
                        let _ = dock.flyout_window.update(cx, |flyout, _w, cx| {
                            flyout.dismiss_preview_if_open(cx);
                        });
                    }
                    if changed {
                        cx.notify();
                    }
                });
                if keep_going.is_err() {
                    break;
                }
            }
        })
        .detach();

        let initial_snapshot = WindowSnapshot {
            windows: Vec::new(),
            is_fullscreen: false,
            has_maximized: false,
            foreground_hwnd: 0,
        };
        let groups = build_dock_groups(&cfg, &initial_snapshot);

        let mut this = Self {
            clock: SharedString::from(current_local_time_hm(cfg.clock_24h)),
            cfg,
            last_snapshot: initial_snapshot,
            groups,
            icon_cache: HashMap::new(),
            icon_inflight: HashSet::new(),
            last_focused_by_app: HashMap::new(),
            last_layout_size: (0, 0),
            hover_axis: None,
            hover_seq: 0,
            drag_state: None,
            suppress_next_click: false,
            welded_fusion: false,
            palette_window,
            flyout_window,
            on_config_changed,
        };
        this.sync_icons_and_bounds(window, cx);
        this
    }

    pub fn set_config(&mut self, next: BordaConfig, window: &mut Window, cx: &mut Context<Self>) {
        self.cfg = next;
        self.clock = SharedString::from(current_local_time_hm(self.cfg.clock_24h));
        self.last_layout_size = (0, 0);
        self.groups = build_dock_groups(&self.cfg, &self.last_snapshot);
        self.sync_icons_and_bounds(window, cx);
        cx.notify();
    }

    pub fn set_welded_fusion(&mut self, fused: bool, cx: &mut Context<Self>) {
        if self.welded_fusion != fused {
            self.welded_fusion = fused;
            cx.notify();
        }
    }

    pub fn update_windows(
        &mut self,
        snapshot: WindowSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if snapshot.foreground_hwnd != 0 {
            if let Some(fg) = snapshot
                .windows
                .iter()
                .find(|w| w.hwnd == snapshot.foreground_hwnd)
            {
                let key = if !fg.app_id.is_empty() {
                    normalize_key(&fg.app_id)
                } else {
                    normalize_key(&fg.exe_path)
                };
                self.last_focused_by_app.insert(key, fg.hwnd);
            }
        }

        self.last_snapshot = snapshot;
        self.groups = build_dock_groups(&self.cfg, &self.last_snapshot);
        self.sync_icons_and_bounds(window, cx);
        cx.notify();
    }

    fn sync_icons_and_bounds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut to_fetch: Vec<(String, String)> = Vec::new();
        for g in &self.groups {
            let cache_key = normalize_key(&g.id);
            if self.icon_cache.contains_key(&cache_key) {
                continue;
            }
            if let Some(url) = &g.icon_data_url {
                if let Some(decoded) = decode_png_data_url(url) {
                    self.icon_cache.insert(cache_key, decoded);
                    continue;
                }
            }
            if !g.exe_path.is_empty() && !self.icon_inflight.contains(&cache_key) {
                self.icon_inflight.insert(cache_key.clone());
                to_fetch.push((cache_key, g.exe_path.clone()));
            }
        }

        if !to_fetch.is_empty() {
            cx.spawn(async move |this, cx| {
                let loaded: Vec<(String, Option<Arc<Image>>)> = cx
                    .background_executor()
                    .spawn(async move {
                        to_fetch
                            .into_iter()
                            .map(|(k, path)| {
                                let img = icons::get_icon_for_path(&path)
                                    .and_then(|u| decode_png_data_url(&u));
                                (k, img)
                            })
                            .collect()
                    })
                    .await;
                let _ = this.update(cx, |dock, cx| {
                    let mut changed = false;
                    for (k, img) in loaded {
                        if let Some(img) = img {
                            dock.icon_cache.insert(k, img);
                            changed = true;
                        }
                    }
                    if changed {
                        cx.notify();
                    }
                });
            })
            .detach();
        }

        self.apply_dock_geometry(window, cx);
    }

    fn apply_dock_geometry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hwnd = dock_hwnd_val();
        let monitor = taskbar::get_primary_monitor_bounds(hwnd);
        let scale = (window.scale_factor() as f64).max(0.5);
        let is_vertical = matches!(self.cfg.edge, Edge::Left | Edge::Right);
        let is_docked = self.cfg.mode == BarMode::Docked;
        let margin = if is_docked {
            0.0
        } else {
            (self.cfg.floating_margin as f64).max(6.0)
        };

        let item_count = self.groups.len().max(1) as f64;
        let (logical_w, logical_h) = if is_docked {
            if is_vertical {
                (56.0, monitor.height as f64 / scale)
            } else {
                (monitor.width as f64 / scale, 48.0)
            }
        } else if is_vertical {
            let h = (item_count * 44.0 + 152.0).min((monitor.height as f64 / scale) - 24.0);
            (54.0, h)
        } else {
            // Exact tight fit: 20px outer pad + N*44px icons + 10px gap + ~152px utility cluster
            let w = (item_count * 44.0 + 178.0).min((monitor.width as f64 / scale) - 24.0);
            (w, 52.0)
        };

        let phys_w = (logical_w * scale).round() as i32;
        let phys_h = (logical_h * scale).round() as i32;
        if self.last_layout_size == (phys_w, phys_h) {
            return;
        }
        self.last_layout_size = (phys_w, phys_h);

        let margin_px = (margin * scale).round() as i32;
        let (phys_x, phys_y) = match self.cfg.edge {
            Edge::Bottom => (
                monitor.x + (monitor.width - phys_w) / 2,
                monitor.y + monitor.height - phys_h - margin_px,
            ),
            Edge::Top => (
                monitor.x + (monitor.width - phys_w) / 2,
                monitor.y + margin_px,
            ),
            Edge::Left => (
                monitor.x + margin_px,
                monitor.y + (monitor.height - phys_h) / 2,
            ),
            Edge::Right => (
                monitor.x + monitor.width - phys_w - margin_px,
                monitor.y + (monitor.height - phys_h) / 2,
            ),
        };

        let (hidden_x, hidden_y) = match self.cfg.edge {
            Edge::Bottom => (phys_x, monitor.y + monitor.height + 2),
            Edge::Top => (phys_x, monitor.y - phys_h - 2),
            Edge::Left => (monitor.x - phys_w - 2, phys_y),
            Edge::Right => (monitor.x + monitor.width + 2, phys_y),
        };

        let win_handle = window.window_handle();
        cx.spawn(async move |_this, cx| {
            position_dock_hwnd_physical(phys_x, phys_y, phys_w, phys_h, hidden_x, hidden_y);
            let _ = win_handle.update(cx, |_, window, _| {
                window.refresh();
            });
        })
        .detach();
    }

    pub fn activate_index(&mut self, index: usize) {
        if let Some(group) = self.groups.get(index).cloned() {
            self.activate_group(&group, false, false);
        }
    }

    fn activate_group(&mut self, group: &DockAppGroup, shift: bool, ctrl: bool) {
        let app_id = group.id.clone();
        let exe_path = group.exe_path.clone();
        let args = group.args.clone();

        if ctrl && shift {
            std::thread::spawn(move || {
                launcher::record_app_usage(&app_id);
                let _ = win_mgr::launch_app_elevated(&exe_path, args.as_deref());
            });
            return;
        }

        if shift || group.windows.is_empty() {
            std::thread::spawn(move || {
                launcher::record_app_usage(&app_id);
                let _ = win_mgr::launch_app(&exe_path, args.as_deref());
            });
            return;
        }

        if group.windows.len() == 1 {
            let hwnd = group.windows[0].hwnd;
            std::thread::spawn(move || {
                launcher::record_app_usage(&app_id);
                win_mgr::focus_or_toggle_window(hwnd, true);
            });
            return;
        }

        let key = normalize_key(&group.id);
        let active_idx = group.windows.iter().position(|w| w.is_active);
        let target_hwnd = if let Some(idx) = active_idx {
            group.windows[(idx + 1) % group.windows.len()].hwnd
        } else if let Some(&last_hwnd) = self.last_focused_by_app.get(&key) {
            if group.windows.iter().any(|w| w.hwnd == last_hwnd) {
                last_hwnd
            } else {
                group.windows[0].hwnd
            }
        } else {
            group.windows[0].hwnd
        };
        self.last_focused_by_app.insert(key, target_hwnd);

        std::thread::spawn(move || {
            launcher::record_app_usage(&app_id);
            win_mgr::focus_window(target_hwnd);
        });
    }

    fn toggle_palette(&self, mode: PaletteMode, cx: &mut Context<Self>) {
        let _ = self.palette_window.update(cx, |palette, window, cx| {
            palette.open_mode(mode, window, cx);
        });
    }

    fn open_flyout(&self, mode: FlyoutMode, at_cursor: bool, cx: &mut Context<Self>) {
        let _ = self.flyout_window.update(cx, |flyout, window, cx| {
            flyout.open_mode(mode, at_cursor, window, cx);
        });
    }

    fn schedule_hover_preview(&mut self, group_idx: usize, cx: &mut Context<Self>) {
        self.hover_seq = self.hover_seq.wrapping_add(1);
        let seq = self.hover_seq;
        let delay = self.cfg.hover_preview_delay_ms.clamp(160, 800) as u64;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(delay))
                .await;
            let _ = this.update(cx, |dock, cx| {
                if dock.hover_seq != seq || dock.drag_state.is_some() {
                    return;
                }
                if let Some(g) = dock.groups.get(group_idx) {
                    if !g.windows.is_empty() {
                        let ctx = WindowPreviewContext {
                            app_name: g.name.clone(),
                            windows: g.windows.clone(),
                        };
                        let _ = dock.flyout_window.update(cx, |flyout, window, cx| {
                            flyout.open_window_preview(ctx, window, cx);
                        });
                    } else {
                        let _ = dock.flyout_window.update(cx, |flyout, _w, cx| {
                            flyout.dismiss_preview_if_open(cx);
                        });
                    }
                }
            });
        })
        .detach();
    }

    fn on_dock_mouse_move(&mut self, ev: &MouseMoveEvent, _w: &mut Window, cx: &mut Context<Self>) {
        let is_vertical = matches!(self.cfg.edge, Edge::Left | Edge::Right);
        let axis: f32 = if is_vertical {
            ev.position.y.into()
        } else {
            ev.position.x.into()
        };
        self.hover_axis = Some(axis);

        // Live drag-and-drop reorder of pinned apps!
        if let Some(mut drag) = self.drag_state {
            if !drag.active && (axis - drag.start_axis).abs() > 6.0 {
                drag.active = true;
                self.suppress_next_click = true;
                let _ = self.flyout_window.update(cx, |flyout, _w, cx| {
                    flyout.dismiss_preview_if_open(cx);
                });
            }
            if drag.active {
                let pinned_count = self.cfg.pinned_apps.len();
                if pinned_count > 1 {
                    let slot = ((axis - 12.0) / 44.0).floor().max(0.0) as usize;
                    let target = slot.min(pinned_count - 1);
                    if target != drag.current_idx && drag.current_idx < pinned_count {
                        let item = self.cfg.pinned_apps.remove(drag.current_idx);
                        self.cfg.pinned_apps.insert(target, item);
                        drag.current_idx = target;
                        self.groups = build_dock_groups(&self.cfg, &self.last_snapshot);
                    }
                }
            }
            self.drag_state = Some(drag);
        }

        cx.notify();
    }

    fn finish_drag_reorder(&mut self, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag_state.take() {
            if drag.active {
                let _ = config::save_config(&self.cfg);
                (self.on_config_changed)(self.cfg.clone(), cx);
            }
            cx.notify();
        }
    }
}

impl Render for DockView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_vertical = matches!(self.cfg.edge, Edge::Left | Edge::Right);
        let is_docked = self.cfg.mode == BarMode::Docked;
        let radius = if is_docked {
            0.0
        } else {
            (self.cfg.corner_radius as f32).clamp(10.0, 24.0)
        };
        let mag = self.cfg.magnification;
        let hover_axis = self.hover_axis;
        let dragging_idx = self.drag_state.filter(|d| d.active).map(|d| d.current_idx);
        let groups = self.groups.clone();

        let fused_bottom = self.welded_fusion && self.cfg.edge == Edge::Bottom;
        let fused_top = self.welded_fusion && self.cfg.edge == Edge::Top;

        div()
            .size_full()
            .bg(rgba(0x00000000))
            .on_mouse_move(cx.listener(Self::on_dock_mouse_move))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _w, cx| {
                    this.finish_drag_reorder(cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, _ev: &MouseUpEvent, _w, cx| {
                    this.open_flyout(FlyoutMode::BarMenu, true, cx);
                }),
            )
            .child(
                div()
                    .size_full()
                    .flex()
                    .when(is_vertical, |d| d.flex_col())
                    .items_center()
                    .justify_between()
                    .px(px(if is_vertical { 5.0 } else { 10.0 }))
                    .py(px(if is_vertical { 10.0 } else { 4.0 }))
                    .bg(rgb(BG_OLED))
                    .border_color(rgb(BORDER_OLED))
                    .when(!fused_bottom && !fused_top, |d| {
                        d.border_1().rounded(px(radius))
                    })
                    .when(fused_bottom, |d| {
                        d.border_l_1()
                            .border_r_1()
                            .border_b_1()
                            .rounded_b(px(radius))
                    })
                    .when(fused_top, |d| {
                        d.border_l_1()
                            .border_r_1()
                            .border_t_1()
                            .rounded_t(px(radius))
                    })
                    .text_color(rgb(0xf4f4f5))
                    // App Icons Strip (Pinned + Running Windows)
                    .child(
                        div()
                            .flex()
                            .when(is_vertical, |d| d.flex_col())
                            .items_center()
                            .gap(px(4.0))
                            .children(groups.into_iter().enumerate().map(|(idx, g)| {
                                let cache_key = normalize_key(&g.id);
                                let icon = self.icon_cache.get(&cache_key).cloned();
                                let initial: String = g
                                    .name
                                    .chars()
                                    .next()
                                    .unwrap_or('A')
                                    .to_uppercase()
                                    .collect();
                                let is_running = !g.windows.is_empty();
                                let is_active = g.is_active;
                                let is_flashing = g.is_flashing;
                                let is_pinned = g.is_pinned;
                                let is_dragged = dragging_idx == Some(idx);

                                // 120fps cosine wave scale based on icon slot center
                                let slot_center = 10.0 + (idx as f32) * 44.0 + 20.0;
                                let scale = if is_dragged {
                                    1.16
                                } else {
                                    wave_scale(slot_center, hover_axis, mag)
                                };
                                let icon_px = (24.0 * scale).clamp(24.0, 30.0);

                                let g_click = g.clone();
                                let g_ctx = AppMenuContext {
                                    id: g.id.clone(),
                                    name: g.name.clone(),
                                    exe_path: g.exe_path.clone(),
                                    args: g.args.clone(),
                                    is_pinned: g.is_pinned,
                                    hwnds: g.windows.iter().map(|w| w.hwnd).collect(),
                                };

                                div()
                                    .id(("dock-app", idx))
                                    .size(px(40.0))
                                    .rounded(px(11.0))
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(2.0))
                                    .bg(if is_dragged {
                                        rgb(0x27272a)
                                    } else if is_active {
                                        rgb(0x18181b)
                                    } else {
                                        rgba(0x00000000)
                                    })
                                    .hover(|s| s.bg(rgb(0x222226)))
                                    .on_hover(cx.listener(move |this, hovered: &bool, _w, cx| {
                                        if *hovered {
                                            this.schedule_hover_preview(idx, cx);
                                        }
                                    }))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, ev: &MouseDownEvent, _w, _cx| {
                                            if is_pinned {
                                                let axis: f32 = if is_vertical {
                                                    ev.position.y.into()
                                                } else {
                                                    ev.position.x.into()
                                                };
                                                this.drag_state = Some(DragReorderState {
                                                    current_idx: idx,
                                                    start_axis: axis,
                                                    active: false,
                                                });
                                            }
                                        }),
                                    )
                                    .on_mouse_up(
                                        MouseButton::Right,
                                        cx.listener(move |this, _ev: &MouseUpEvent, _w, cx| {
                                            cx.stop_propagation();
                                            this.open_flyout(
                                                FlyoutMode::AppMenu(g_ctx.clone()),
                                                true,
                                                cx,
                                            );
                                        }),
                                    )
                                    .on_click(cx.listener(move |this, ev: &ClickEvent, _w, cx| {
                                        this.finish_drag_reorder(cx);
                                        if this.suppress_next_click {
                                            this.suppress_next_click = false;
                                            return;
                                        }
                                        let _ = this.flyout_window.update(cx, |f, _w, cx| {
                                            f.dismiss_preview_if_open(cx);
                                        });
                                        let m = ev.modifiers();
                                        this.activate_group(&g_click, m.shift, m.control);
                                    }))
                                    .child(if let Some(ic) = icon {
                                        div()
                                            .size(px(icon_px))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(img(ic).size(px(icon_px)).rounded(px(6.0)))
                                    } else {
                                        div()
                                            .size(px(icon_px))
                                            .rounded(px(7.0))
                                            .bg(rgb(0x27272a))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(0xe4e4e7))
                                            .child(initial)
                                    })
                                    .child(
                                        div()
                                            .h(px(3.0))
                                            .w(px(if is_active {
                                                14.0
                                            } else if is_running {
                                                6.0
                                            } else {
                                                0.0
                                            }))
                                            .rounded(px(99.0))
                                            .bg(if is_flashing {
                                                rgb(0xf59e0b)
                                            } else if is_active {
                                                rgb(0xfafafa)
                                            } else if is_running {
                                                rgb(0x71717a)
                                            } else {
                                                rgba(0x00000000)
                                            }),
                                    )
                            })),
                    )
                    // Compact Utility Cluster (crisp geometric icons -> zero broken Windows glyphs!)
                    .child(
                        div()
                            .flex()
                            .when(is_vertical, |d| d.flex_col())
                            .items_center()
                            .gap(px(4.0))
                            // Launcher 2x2 grid icon
                            .child(
                                div()
                                    .id("dock-btn-launcher")
                                    .size(px(28.0))
                                    .rounded(px(9.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .hover(|s| s.bg(rgb(0x1f1f23)))
                                    .on_click(cx.listener(|this, _ev, _w, cx| {
                                        this.toggle_palette(PaletteMode::Launcher, cx);
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.5))
                                            .child(
                                                div()
                                                    .flex()
                                                    .gap(px(2.5))
                                                    .child(div().size(px(4.5)).rounded(px(1.5)).bg(rgb(0xd4d4d8)))
                                                    .child(div().size(px(4.5)).rounded(px(1.5)).bg(rgb(0xd4d4d8))),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .gap(px(2.5))
                                                    .child(div().size(px(4.5)).rounded(px(1.5)).bg(rgb(0xd4d4d8)))
                                                    .child(div().size(px(4.5)).rounded(px(1.5)).bg(rgb(0x71717a))),
                                            ),
                                    ),
                            )
                            // Clipboard geometric card icon
                            .child(
                                div()
                                    .id("dock-btn-clipboard")
                                    .size(px(28.0))
                                    .rounded(px(9.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .hover(|s| s.bg(rgb(0x1f1f23)))
                                    .on_click(cx.listener(|this, _ev, _w, cx| {
                                        this.toggle_palette(PaletteMode::Clipboard, cx);
                                    }))
                                    .child(
                                        div()
                                            .w(px(11.0))
                                            .h(px(13.0))
                                            .rounded(px(2.5))
                                            .border_1()
                                            .border_color(rgb(0xa1a1aa))
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .justify_center()
                                            .gap(px(2.0))
                                            .child(div().w(px(5.0)).h(px(1.5)).rounded(px(1.0)).bg(rgb(0xd4d4d8)))
                                            .child(div().w(px(5.0)).h(px(1.5)).rounded(px(1.0)).bg(rgb(0x71717a))),
                                    ),
                            )
                            // Control Center geometric toggle-sliders icon
                            .child(
                                div()
                                    .id("dock-btn-cc")
                                    .size(px(28.0))
                                    .rounded(px(9.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .hover(|s| s.bg(rgb(0x1f1f23)))
                                    .on_click(cx.listener(|this, _ev, _w, cx| {
                                        this.open_flyout(FlyoutMode::ControlCenter, false, cx);
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(3.0))
                                            .child(
                                                div()
                                                    .w(px(13.0))
                                                    .h(px(4.0))
                                                    .rounded(px(99.0))
                                                    .bg(rgb(0x3f3f46))
                                                    .flex()
                                                    .items_center()
                                                    .justify_end()
                                                    .px(px(1.0))
                                                    .child(div().size(px(3.0)).rounded(px(99.0)).bg(rgb(0xf4f4f5))),
                                            )
                                            .child(
                                                div()
                                                    .w(px(13.0))
                                                    .h(px(4.0))
                                                    .rounded(px(99.0))
                                                    .bg(rgb(0x3f3f46))
                                                    .flex()
                                                    .items_center()
                                                    .px(px(1.0))
                                                    .child(div().size(px(3.0)).rounded(px(99.0)).bg(rgb(0xa1a1aa))),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .id("dock-btn-clock")
                                    .px(px(8.0))
                                    .py(px(5.0))
                                    .rounded(px(9.0))
                                    .hover(|s| s.bg(rgb(0x1f1f23)))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xf4f4f5))
                                    .on_click(cx.listener(|this, _ev, _w, cx| {
                                        this.open_flyout(FlyoutMode::Calendar, false, cx);
                                    }))
                                    .child(self.clock.clone()),
                            )
                            .child(
                                div()
                                    .id("dock-btn-quit")
                                    .size(px(26.0))
                                    .rounded(px(8.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .hover(|s| s.bg(rgb(0x3f1d24)))
                                    .text_xs()
                                    .text_color(rgb(0x71717a))
                                    .on_click(|_ev, _w, cx| {
                                        restore_native_shell();
                                        cx.quit();
                                    })
                                    .child("✕"),
                            ),
                    ),
            )
    }
}
