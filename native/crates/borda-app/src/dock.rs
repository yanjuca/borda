use crate::flyout::{AppMenuContext, FlyoutMode, FlyoutView};
use crate::palette::{PaletteMode, PaletteView};
use crate::shell::restore_native_shell;
use crate::win_bridge::{
    configure_dock_hwnd, current_local_time_hm, dock_hwnd_val, hwnd_from_window,
    position_dock_hwnd_physical,
};
use base64::Engine as _;
use borda_core::config::{BarMode, BordaConfig, Edge};
use borda_core::win::icons;
use borda_core::win::launcher;
use borda_core::win::taskbar;
use borda_core::win::windows::{self as win_mgr, WindowInfo, WindowSnapshot};
use gpui::{
    ClickEvent, Context, FontWeight, Image, ImageFormat, InteractiveElement as _, IntoElement,
    MouseButton, MouseDownEvent, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, WindowHandle, div, img,
    prelude::FluentBuilder as _, px, rgb, rgba, size,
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

    // 1. Pinned apps in exact configured order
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

    // 2. Unpinned running windows grouped by app_id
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

pub struct DockView {
    cfg: BordaConfig,
    clock: SharedString,
    last_snapshot: WindowSnapshot,
    groups: Vec<DockAppGroup>,
    icon_cache: HashMap<String, Arc<Image>>,
    icon_inflight: HashSet<String>,
    last_focused_by_app: HashMap<String, u64>,
    last_layout_size: (i32, i32),
    palette_window: WindowHandle<PaletteView>,
    flyout_window: WindowHandle<FlyoutView>,
}

impl DockView {
    pub fn new(
        cfg: BordaConfig,
        palette_window: WindowHandle<PaletteView>,
        flyout_window: WindowHandle<FlyoutView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        if let Some(hwnd) = hwnd_from_window(window) {
            configure_dock_hwnd(hwnd);
        }

        let clock_24h = cfg.clock_24h;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let now = SharedString::from(current_local_time_hm(clock_24h));
                let keep_going = this.update(cx, |dock, cx| {
                    if dock.clock != now {
                        dock.clock = now;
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
            palette_window,
            flyout_window,
        };
        this.sync_icons_and_bounds(window, cx);
        this
    }

    pub fn set_config(&mut self, next: BordaConfig, window: &mut Window, cx: &mut Context<Self>) {
        self.cfg = next;
        self.last_layout_size = (0, 0);
        self.groups = build_dock_groups(&self.cfg, &self.last_snapshot);
        self.sync_icons_and_bounds(window, cx);
        cx.notify();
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
        // 1. Decode inline data URLs & kick off async extraction for missing icons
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

        // 2. Resize & re-center DockWindow tightly to match current app count (zero wasted canvas!)
        self.apply_dock_geometry(window);
    }

    fn apply_dock_geometry(&mut self, window: &mut Window) {
        let hwnd = dock_hwnd_val();
        let monitor = taskbar::get_primary_monitor_bounds(hwnd);
        let scale = monitor.scale_factor.max(0.5);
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
            let h = (item_count * 44.0 + 168.0).min((monitor.height as f64 / scale) - 24.0);
            (54.0, h)
        } else {
            let w = (item_count * 44.0 + 196.0).min((monitor.width as f64 / scale) - 24.0);
            (w, 50.0)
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

        window.resize(size(px(logical_w as f32), px(logical_h as f32)));
        position_dock_hwnd_physical(phys_x, phys_y, phys_w, phys_h);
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

        // Multiple windows: focus last-used window, or cycle to next if already active!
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

        let groups = self.groups.clone();

        div()
            .size_full()
            .bg(rgba(0x00000000))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _ev: &MouseDownEvent, _w, cx| {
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
                    .bg(rgb(0x050507))
                    .border_1()
                    .border_color(rgb(0x27272a))
                    .rounded(px(radius))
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
                                    .bg(if is_active {
                                        rgb(0x18181b)
                                    } else {
                                        rgba(0x00000000)
                                    })
                                    .hover(|s| s.bg(rgb(0x222226)))
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(move |this, _ev: &MouseDownEvent, _w, cx| {
                                            cx.stop_propagation();
                                            this.open_flyout(
                                                FlyoutMode::AppMenu(g_ctx.clone()),
                                                true,
                                                cx,
                                            );
                                        }),
                                    )
                                    .on_click(cx.listener(move |this, ev: &ClickEvent, _w, _cx| {
                                        let m = ev.modifiers();
                                        this.activate_group(&g_click, m.shift, m.control);
                                    }))
                                    .child(if let Some(ic) = icon {
                                        div()
                                            .size(px(26.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(img(ic).size(px(25.0)).rounded(px(5.0)))
                                    } else {
                                        div()
                                            .size(px(26.0))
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
                                    // Running / Active / Flashing Indicator Pill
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
                    // Compact Utility Cluster (Palette, Clipboard, Clock, Quit)
                    .child(
                        div()
                            .flex()
                            .when(is_vertical, |d| d.flex_col())
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .id("dock-btn-launcher")
                                    .size(px(30.0))
                                    .rounded(px(9.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .hover(|s| s.bg(rgb(0x1f1f23)))
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xd4d4d8))
                                    .on_click(cx.listener(|this, _ev, _w, cx| {
                                        this.toggle_palette(PaletteMode::Launcher, cx);
                                    }))
                                    .child("⌘"),
                            )
                            .child(
                                div()
                                    .id("dock-btn-clipboard")
                                    .size(px(30.0))
                                    .rounded(px(9.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .hover(|s| s.bg(rgb(0x1f1f23)))
                                    .text_xs()
                                    .text_color(rgb(0xa1a1aa))
                                    .on_click(cx.listener(|this, _ev, _w, cx| {
                                        this.toggle_palette(PaletteMode::Clipboard, cx);
                                    }))
                                    .child("⧉"),
                            )
                            .child(
                                div()
                                    .id("dock-btn-cc")
                                    .size(px(30.0))
                                    .rounded(px(9.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .hover(|s| s.bg(rgb(0x1f1f23)))
                                    .text_xs()
                                    .text_color(rgb(0xa1a1aa))
                                    .on_click(cx.listener(|this, _ev, _w, cx| {
                                        this.open_flyout(FlyoutMode::ControlCenter, false, cx);
                                    }))
                                    .child("⚙"),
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
