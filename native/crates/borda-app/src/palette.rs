use crate::assets::{FONT_SANS, ph_icon};
use crate::calc::eval_math;
use crate::dock::DockFusionSpec;
use crate::notch::{BG_OLED, BORDER_OLED, CornerQuadrant, borda_bezier, inverted_corner};
use crate::win_bridge::{
    configure_palette_hwnd, dock_hwnd_val, get_dock_window_rect, hide_flyout_hwnd,
    hide_palette_hwnd, hwnd_from_window, is_palette_visible, move_resize_palette_hwnd,
    reveal_dock_for_menu, reveal_palette_hwnd,
};
use base64::Engine as _;
use borda_core::config::{BarMode, BordaConfig, Edge};
use borda_core::win::clipboard::{self, ClipboardItem};
use borda_core::win::launcher::{self, LauncherApp};
use borda_core::win::system;
use borda_core::win::taskbar;
use borda_core::win::windows::{self as win_mgr, WindowInfo};
use gpui::{
    Animation, AnimationExt as _, App, ClickEvent, Context, FocusHandle, Focusable, FontWeight,
    Image, ImageFormat, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    div, img, prelude::FluentBuilder as _, px, rgb, rgba,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_VISIBLE_ROWS: usize = 6;
const EAR_SIZE: f32 = 16.0;
const SEARCH_ROW_H: f32 = 54.0;
/// Fixed transparent canvas height so typing/backspacing NEVER triggers Win32 `SetWindowPos` or
/// D3D11 `IDXGISwapChain::ResizeBuffers` (100% zero-flicker 120fps GPU height animation!).
const PALETTE_CANVAS_H: f32 = 368.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteMode {
    Launcher,
    Clipboard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaletteWeld {
    /// Welded with concave 16px InvertedCorner ears above a wider Dock / Docked bar
    WeldedEars,
    /// Fused 1:1 monolith directly onto the Pill Dock (exact Print 3 & Clipboard video!)
    WeldedMonolith,
    /// Flush welded directly adjacent to a narrow Pill or vertical Left/Right Dock
    WeldedFlush,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteCommandId {
    OpenSettings,
    ToggleBarMode,
    OpenControlCenter,
    OpenCalendar,
    OpenClipboard,
    ClearClipboard,
    TaskManager,
    WindowsSettings,
    PowerLock,
    PowerSleep,
    PowerRestart,
    PowerShutdown,
}

struct BuiltinCommand {
    id: PaletteCommandId,
    title: &'static str,
    keywords: &'static str,
    badge: &'static str,
}

const BUILTIN_COMMANDS: &[BuiltinCommand] = &[
    BuiltinCommand {
        id: PaletteCommandId::OpenSettings,
        title: "Configurações do Borda",
        keywords: "configuracoes settings preferencias opcoes borda",
        badge: "Borda",
    },
    BuiltinCommand {
        id: PaletteCommandId::ToggleBarMode,
        title: "Alternar estilo da Dock (Pill / Docked)",
        keywords: "modo pill docked barra dock estilo alternar",
        badge: "Borda",
    },
    BuiltinCommand {
        id: PaletteCommandId::OpenControlCenter,
        title: "Abrir Control Center",
        keywords: "control center som volume wifi bluetooth brilho midia",
        badge: "Borda",
    },
    BuiltinCommand {
        id: PaletteCommandId::OpenCalendar,
        title: "Abrir Calendário e Notificações",
        keywords: "calendario data relogio notificacoes",
        badge: "Borda",
    },
    BuiltinCommand {
        id: PaletteCommandId::OpenClipboard,
        title: "Histórico do Clipboard",
        keywords: "clipboard transferencia copiar colar historico",
        badge: "Borda",
    },
    BuiltinCommand {
        id: PaletteCommandId::ClearClipboard,
        title: "Limpar Histórico do Clipboard",
        keywords: "limpar apagar clipboard clear historico",
        badge: "Borda",
    },
    BuiltinCommand {
        id: PaletteCommandId::TaskManager,
        title: "Gerenciador de Tarefas",
        keywords: "task manager gerenciador tarefas processos cpu ram",
        badge: "Sistema",
    },
    BuiltinCommand {
        id: PaletteCommandId::WindowsSettings,
        title: "Configurações do Windows",
        keywords: "windows settings painel sistema",
        badge: "Sistema",
    },
    BuiltinCommand {
        id: PaletteCommandId::PowerLock,
        title: "Bloquear tela",
        keywords: "bloquear lock tela senha",
        badge: "Energia",
    },
    BuiltinCommand {
        id: PaletteCommandId::PowerSleep,
        title: "Suspender computador",
        keywords: "suspender sleep dormir hibernar",
        badge: "Energia",
    },
    BuiltinCommand {
        id: PaletteCommandId::PowerRestart,
        title: "Reiniciar computador",
        keywords: "reiniciar restart reboot",
        badge: "Energia",
    },
    BuiltinCommand {
        id: PaletteCommandId::PowerShutdown,
        title: "Desligar computador",
        keywords: "desligar shutdown power off",
        badge: "Energia",
    },
];

#[derive(Clone)]
enum DisplayRow {
    Calc {
        expr: String,
        result: String,
    },
    Command {
        id: PaletteCommandId,
        title: &'static str,
        badge: &'static str,
    },
    App {
        app: LauncherApp,
        open_hwnd: Option<u64>,
    },
    Clip(ClipboardItem),
}

fn find_open_hwnd_for_app(app: &LauncherApp, open_windows: &[WindowInfo]) -> Option<u64> {
    let id_l = app.id.to_lowercase();
    let exe_l = app.exe_path.to_lowercase();
    let exe_name = std::path::Path::new(&exe_l)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let name_l = app.name.to_lowercase();

    open_windows
        .iter()
        .find(|w| {
            let w_id = w.app_id.to_lowercase();
            let w_exe = w.exe_path.to_lowercase();
            let w_exe_name = std::path::Path::new(&w_exe)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            (!id_l.is_empty() && w_id == id_l)
                || (!exe_l.is_empty() && w_exe == exe_l)
                || (!exe_name.is_empty() && exe_name != "explorer.exe" && w_exe_name == exe_name)
                || (!name_l.is_empty() && w.app_name.to_lowercase() == name_l)
        })
        .map(|w| w.hwnd)
}

fn decode_data_url_image(data_url: &str) -> Option<Arc<Image>> {
    let b64 = data_url
        .strip_prefix("data:image/png;base64,")
        .or_else(|| data_url.split_once(",").map(|(_, d)| d))?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    Some(Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
}

fn format_relative_time(ts_ms: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let diff_s = now.saturating_sub(ts_ms) / 1000;
    if diff_s < 45 {
        "agora".to_string()
    } else if diff_s < 3600 {
        format!("{}m", diff_s / 60)
    } else if diff_s < 86400 {
        format!("{}h", diff_s / 3600)
    } else {
        format!("{}d", diff_s / 86400)
    }
}

fn truncate_one_line(s: &str, max_chars: usize) -> String {
    let collapsed = s.replace(['\r', '\n', '\t'], " ");
    let trimmed = collapsed.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn app_match_score(app: &LauncherApp, q_lower: &str) -> Option<i64> {
    if q_lower.is_empty() {
        return Some((app.launch_count as i64) * 1000 + (app.last_used_ms / 10_000) as i64);
    }
    let name_l = app.name.to_lowercase();
    let exe_l = app.exe_path.to_lowercase();
    if name_l == q_lower {
        Some(100_000 + (app.launch_count as i64) * 50)
    } else if name_l.starts_with(q_lower) {
        Some(50_000 + (app.launch_count as i64) * 50 - name_l.len() as i64)
    } else if name_l.split_whitespace().any(|w| w.starts_with(q_lower)) {
        Some(30_000 + (app.launch_count as i64) * 50 - name_l.len() as i64)
    } else if let Some(pos) = name_l.find(q_lower) {
        Some(15_000 - (pos as i64) * 10 + (app.launch_count as i64) * 20)
    } else if exe_l.contains(q_lower) {
        Some(5_000 + (app.launch_count as i64) * 10)
    } else {
        None
    }
}

pub struct PaletteView {
    cfg: BordaConfig,
    mode: PaletteMode,
    weld: PaletteWeld,
    target_panel_w: f32,
    target_panel_h: f32,
    anim_from_w: f32,
    anim_from_h: f32,
    anim_seq: usize,
    hidden_blank: bool,
    closing: bool,
    query: String,
    selected_idx: usize,
    open_seq: usize,
    apps: Vec<LauncherApp>,
    open_windows: Vec<WindowInfo>,
    clipboard_items: Vec<ClipboardItem>,
    icon_cache: HashMap<String, Arc<Image>>,
    icon_inflight: HashSet<String>,
    clip_thumb_cache: HashMap<String, Arc<Image>>,
    focus_handle: FocusHandle,
    on_command: Arc<dyn Fn(PaletteCommandId, &mut App) + Send + Sync>,
    on_welded_changed: Arc<dyn Fn(DockFusionSpec, &mut App) + Send + Sync>,
    _activation_sub: Subscription,
}

impl PaletteView {
    pub fn new(
        cfg: BordaConfig,
        on_command: Arc<dyn Fn(PaletteCommandId, &mut App) + Send + Sync>,
        on_welded_changed: Arc<dyn Fn(DockFusionSpec, &mut App) + Send + Sync>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        if let Some(hwnd) = hwnd_from_window(window) {
            configure_palette_hwnd(hwnd);
        }

        let focus_handle = cx.focus_handle();
        let _activation_sub = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() && is_palette_visible() && !this.closing {
                this.dismiss_animated(false, cx);
            }
        });

        let mut this = Self {
            cfg,
            mode: PaletteMode::Launcher,
            weld: PaletteWeld::WeldedMonolith,
            target_panel_w: 520.0,
            target_panel_h: SEARCH_ROW_H,
            anim_from_w: 520.0,
            anim_from_h: 0.0,
            anim_seq: 0,
            hidden_blank: true,
            closing: false,
            query: String::new(),
            selected_idx: 0,
            open_seq: 0,
            apps: Vec::new(),
            open_windows: Vec::new(),
            clipboard_items: clipboard::get_clipboard_history(),
            icon_cache: HashMap::new(),
            icon_inflight: HashSet::new(),
            clip_thumb_cache: HashMap::new(),
            focus_handle,
            on_command,
            on_welded_changed,
            _activation_sub,
        };
        this.cache_clipboard_thumbs();
        this.refresh_apps_async(cx);
        this
    }

    pub fn set_config(&mut self, cfg: BordaConfig, window: &mut Window, cx: &mut Context<Self>) {
        self.cfg = cfg;
        if is_palette_visible() && !self.closing {
            self.sync_geometry_async(window, cx, false);
        }
        cx.notify();
    }

    pub fn set_open_windows(&mut self, windows: Vec<WindowInfo>, cx: &mut Context<Self>) {
        self.open_windows = windows;
        if is_palette_visible() && self.mode == PaletteMode::Launcher {
            cx.notify();
        }
    }

    pub fn set_clipboard_items(&mut self, items: Vec<ClipboardItem>, cx: &mut Context<Self>) {
        self.clipboard_items = items;
        self.cache_clipboard_thumbs();
        cx.notify();
    }

    fn shows_results(&self) -> bool {
        match self.mode {
            PaletteMode::Launcher => !self.query.trim().is_empty(),
            PaletteMode::Clipboard => true,
        }
    }

    fn compute_desired_height(&self, row_count: usize) -> f32 {
        if !self.shows_results() {
            return SEARCH_ROW_H;
        }
        let visible = row_count.min(MAX_VISIBLE_ROWS);
        let row_h = match self.mode {
            PaletteMode::Launcher => 42.0,
            PaletteMode::Clipboard => 46.0,
        };
        let list_h = if visible == 0 {
            54.0
        } else {
            (visible as f32) * row_h + 14.0
        };
        SEARCH_ROW_H + list_h
    }

    fn compute_weld_and_rect(
        &self,
        _panel_h: f32,
        scale_factor: f64,
    ) -> (PaletteWeld, f32, i32, i32, i32, i32) {
        let monitor = taskbar::get_primary_monitor_bounds(dock_hwnd_val());
        let scale = scale_factor.max(0.5);
        // Always use fixed PALETTE_CANVAS_H so typing/backspacing/switching NEVER resizes the HWND!
        let canvas_h = PALETTE_CANVAS_H;

        let dock_r = get_dock_window_rect().unwrap_or([
            monitor.x + monitor.width / 2 - 260,
            monitor.y + monitor.height - 62,
            monitor.x + monitor.width / 2 + 260,
            monitor.y + monitor.height - 10,
        ]);
        let dock_phys_w = (dock_r[2] - dock_r[0]).max(1);
        let dock_logical_w = (dock_phys_w as f64 / scale) as f32;
        let overlap_px = scale.round().max(1.0) as i32;
        let pad = (8.0 * scale).round() as i32;

        // Vertical dock edges (Left / Right): weld flush directly against the vertical Dock
        if matches!(self.cfg.edge, Edge::Left | Edge::Right) {
            let panel_w = 500.0_f32;
            let phys_w = (panel_w as f64 * scale).round() as i32;
            let phys_h = (canvas_h as f64 * scale).round() as i32;
            let dock_center_y = (dock_r[1] + dock_r[3]) / 2;
            let x = match self.cfg.edge {
                Edge::Left => dock_r[2] - overlap_px,
                Edge::Right => dock_r[0] - phys_w + overlap_px,
                _ => dock_r[2] - overlap_px,
            };
            let y = (dock_center_y - phys_h / 2).clamp(
                monitor.y + pad,
                (monitor.y + monitor.height - phys_h - pad).max(monitor.y + pad),
            );
            return (PaletteWeld::WeldedFlush, panel_w, x, y, phys_w, phys_h);
        }

        // 1) Docked bar OR wide Pill (>= 570px): Concave InvertedCorner ears!
        let default_welded_w = 520.0_f32;
        if self.cfg.mode == BarMode::Docked || dock_logical_w >= default_welded_w + EAR_SIZE * 2.0 + 18.0
        {
            let total_w = default_welded_w + EAR_SIZE * 2.0;
            let phys_w = (total_w as f64 * scale).round() as i32;
            let phys_h = (canvas_h as f64 * scale).round() as i32;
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
            return (
                PaletteWeld::WeldedEars,
                default_welded_w,
                x,
                y,
                phys_w,
                phys_h,
            );
        }

        // 2) Pill Dock narrower than 570px:
        //    Match exact Dock width whenever >= 420px (ZERO Dock ResizeBuffers flicker!),
        //    and expand Dock + Palette smoothly to 460px only when Dock is very narrow (< 420px).
        let fused_w = dock_logical_w.max(460.0);
        let (x, phys_w) = if dock_logical_w >= 460.0 {
            (dock_r[0], dock_phys_w)
        } else {
            let pw = (fused_w as f64 * scale).round() as i32;
            (monitor.x + (monitor.width - pw) / 2, pw)
        };
        let phys_h = (canvas_h as f64 * scale).round() as i32;
        let y = match self.cfg.edge {
            Edge::Bottom => dock_r[1] - phys_h + overlap_px,
            Edge::Top => dock_r[3] - overlap_px,
            _ => dock_r[1] - phys_h + overlap_px,
        };
        (PaletteWeld::WeldedMonolith, fused_w, x, y, phys_w, phys_h)
    }

    fn fused_spec(&self, anim_ms: u64) -> DockFusionSpec {
        if self.weld == PaletteWeld::WeldedMonolith {
            DockFusionSpec {
                min_w: Some(self.target_panel_w),
                anim_ms,
                flat_seam: true,
            }
        } else {
            DockFusionSpec::none()
        }
    }

    /// Updates target GPU height on typing/mode changes — ZERO Win32 HWND resize needed because
    /// the transparent canvas is fixed at `PALETTE_CANVAS_H` (100% flicker-free 120fps!).
    fn sync_geometry_async(&mut self, window: &mut Window, cx: &mut Context<Self>, animate: bool) {
        let row_count = if self.shows_results() {
            self.build_rows().len()
        } else {
            0
        };
        let next_h = self.compute_desired_height(row_count);
        let prev_h = self.target_panel_h;
        let (next_weld, next_w, px_x, px_y, px_w, px_h) =
            self.compute_weld_and_rect(next_h, window.scale_factor() as f64);

        let width_or_weld_changed =
            (next_w - self.target_panel_w).abs() > 0.5 || next_weld != self.weld;
        let height_changed = (next_h - prev_h).abs() > 0.5;
        if !height_changed && !width_or_weld_changed {
            return;
        }

        self.weld = next_weld;
        self.target_panel_w = next_w;
        self.target_panel_h = next_h;
        if animate {
            self.anim_from_w = self.target_panel_w;
            self.anim_from_h = prev_h;
            self.anim_seq = self.anim_seq.wrapping_add(1);
        } else {
            self.anim_from_w = self.target_panel_w;
            self.anim_from_h = next_h;
        }

        // Only touch HWND if width/weld/config actually changed (never on typing height changes!)
        if width_or_weld_changed {
            (self.on_welded_changed)(self.fused_spec(360), cx);
            let win_handle = window.window_handle();
            let seq = self.open_seq;
            cx.spawn(async move |this, cx| {
                let still_current = this
                    .update(cx, |p, _| p.open_seq == seq && is_palette_visible() && !p.closing)
                    .unwrap_or(false);
                if !still_current {
                    return;
                }
                move_resize_palette_hwnd(px_x, px_y, px_w, px_h);
                let _ = win_handle.update(cx, |_, window, _| {
                    window.refresh();
                });
            })
            .detach();
        }
    }

    fn cache_clipboard_thumbs(&mut self) {
        for item in &self.clipboard_items {
            if !self.clip_thumb_cache.contains_key(&item.id) {
                if let Some(url) = &item.image_thumb_data_url {
                    if let Some(img) = decode_data_url_image(url) {
                        self.clip_thumb_cache.insert(item.id.clone(), img);
                    }
                }
            }
        }
    }

    fn refresh_apps_async(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let apps = cx
                .background_executor()
                .spawn(async { launcher::get_launcher_items(false) })
                .await;
            let _ = this.update(cx, |palette, cx| {
                palette.apps = apps;
                palette.prefetch_visible_icons(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn prefetch_visible_icons(&mut self, cx: &mut Context<Self>) {
        let rows = self.build_rows();
        let mut to_fetch = Vec::new();
        for row in rows.into_iter().take(12) {
            if let DisplayRow::App { app, .. } = row {
                if !self.icon_cache.contains_key(&app.exe_path)
                    && !self.icon_inflight.contains(&app.exe_path)
                {
                    if let Some(url) = &app.icon_data_url {
                        if let Some(img) = decode_data_url_image(url) {
                            self.icon_cache.insert(app.exe_path.clone(), img);
                            continue;
                        }
                    }
                    self.icon_inflight.insert(app.exe_path.clone());
                    to_fetch.push(app.exe_path);
                }
            }
        }
        if to_fetch.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let loaded: Vec<(String, Option<Arc<Image>>)> = cx
                .background_executor()
                .spawn(async move {
                    to_fetch
                        .into_iter()
                        .map(|path| {
                            let img = launcher::get_launcher_icon(&path)
                                .and_then(|u| decode_data_url_image(&u));
                            (path, img)
                        })
                        .collect()
                })
                .await;
            let _ = this.update(cx, |palette, cx| {
                let mut changed = false;
                for (path, img) in loaded {
                    if let Some(img) = img {
                        palette.icon_cache.insert(path, img);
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

    pub fn open_mode(&mut self, mode: PaletteMode, window: &mut Window, cx: &mut Context<Self>) {
        // Always close any open Flyout (Control Center, Calendar, Context Menu, Window Preview)
        hide_flyout_hwnd();

        if is_palette_visible() && !self.closing && self.mode == mode {
            self.dismiss_animated(true, cx);
            return;
        }
        // Palette & Clipboard are ALWAYS welded to the Dock: reveal the Dock if Intellihide hid it!
        reveal_dock_for_menu();
        self.closing = false;
        self.mode = mode;
        self.query.clear();
        self.selected_idx = 0;
        self.open_seq = self.open_seq.wrapping_add(1);

        match mode {
            PaletteMode::Launcher => self.refresh_apps_async(cx),
            PaletteMode::Clipboard => {
                self.clipboard_items = clipboard::get_clipboard_history();
                self.cache_clipboard_thumbs();
            }
        }

        let scale = window.scale_factor() as f64;
        let dock_start_w = get_dock_window_rect()
            .map(|r| ((r[2] - r[0]).max(1) as f64 / scale.max(0.5)) as f32)
            .unwrap_or(500.0);
        let row_count = if self.shows_results() {
            self.build_rows().len()
        } else {
            0
        };
        let panel_h = self.compute_desired_height(row_count);
        let (weld, panel_w, px_x, px_y, px_w, px_h) = self.compute_weld_and_rect(panel_h, scale);

        let open_ms = match mode {
            PaletteMode::Launcher => 420,
            PaletteMode::Clipboard => 560,
        };
        self.weld = weld;
        self.target_panel_w = panel_w;
        self.target_panel_h = panel_h;
        self.anim_from_w = if weld == PaletteWeld::WeldedMonolith {
            dock_start_w.min(panel_w)
        } else {
            panel_w
        };
        self.anim_from_h = 0.0;
        self.hidden_blank = true;

        let fusion_spec = self.fused_spec(open_ms);
        let win_handle = window.window_handle();
        let focus = self.focus_handle.clone();
        let seq = self.open_seq;

        // Dispatch SetWindowPos OUTSIDE the active Window/App borrow, then reveal and start BOTH
        // Dock lateral growth & Palette liquid animation on the exact same frame (zero stale flash
        // and zero headless flat-top Dock frame!).
        cx.spawn(async move |this, cx| {
            let still_current = this.update(cx, |p, _| p.open_seq == seq).unwrap_or(false);
            if !still_current {
                return;
            }
            move_resize_palette_hwnd(px_x, px_y, px_w, px_h);
            let _ = this.update(cx, |p, cx| {
                if p.open_seq == seq {
                    p.hidden_blank = false;
                    p.anim_seq = p.anim_seq.wrapping_add(1);
                    (p.on_welded_changed)(fusion_spec, cx);
                    cx.notify();
                }
            });
            reveal_palette_hwnd();
            // Do NOT call `window.activate_window()` here: GPUI's Windows `activate()` runs
            // `set_window_placement()` on first activation, teleporting the HWND back to its
            // initial `open_window` bounds! `reveal_palette_hwnd()` already activates & focuses.
            let _ = win_handle.update(cx, |_, window, cx| {
                window.refresh();
                window.focus(&focus, cx);
            });
        })
        .detach();
    }

    pub fn dismiss_immediate(&mut self, restore_prev: bool, cx: &mut Context<Self>) {
        self.closing = false;
        self.hidden_blank = true;
        self.query.clear();
        self.selected_idx = 0;
        self.open_seq = self.open_seq.wrapping_add(1);
        (self.on_welded_changed)(DockFusionSpec::none(), cx);
        hide_palette_hwnd(restore_prev);
        cx.notify();
    }

    pub fn dismiss_animated(&mut self, restore_prev: bool, cx: &mut Context<Self>) {
        if !is_palette_visible() || self.closing {
            return;
        }
        self.closing = true;
        self.anim_from_h = self.target_panel_h;
        self.open_seq = self.open_seq.wrapping_add(1);
        self.anim_seq = self.anim_seq.wrapping_add(1);
        let close_ms = match self.mode {
            PaletteMode::Launcher => 280,
            PaletteMode::Clipboard => 300,
        };
        let close_seq = self.open_seq;
        // Start Dock shrinking back laterally IN LOCKSTEP with Palette retraction!
        if self.weld == PaletteWeld::WeldedMonolith {
            (self.on_welded_changed)(
                DockFusionSpec {
                    min_w: None,
                    anim_ms: close_ms,
                    flat_seam: true,
                },
                cx,
            );
        }
        cx.notify();

        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(close_ms + 10))
                .await;
            let _ = this.update(cx, |palette, cx| {
                if palette.open_seq == close_seq && palette.closing {
                    palette.closing = false;
                    palette.hidden_blank = true;
                    palette.query.clear();
                    palette.selected_idx = 0;
                    hide_palette_hwnd(restore_prev);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn build_rows(&self) -> Vec<DisplayRow> {
        let q = self.query.trim().to_lowercase();
        match self.mode {
            PaletteMode::Launcher => {
                let mut rows = Vec::new();
                if let Some(result) = eval_math(&self.query) {
                    rows.push(DisplayRow::Calc {
                        expr: self.query.trim().to_string(),
                        result,
                    });
                }

                // Built-in commands match when user types at least 2 chars
                if q.len() >= 2 {
                    for cmd in BUILTIN_COMMANDS {
                        if cmd.title.to_lowercase().contains(&q) || cmd.keywords.contains(&q) {
                            rows.push(DisplayRow::Command {
                                id: cmd.id,
                                title: cmd.title,
                                badge: cmd.badge,
                            });
                        }
                    }
                }

                let mut scored: Vec<(i64, &LauncherApp)> = self
                    .apps
                    .iter()
                    .filter_map(|app| app_match_score(app, &q).map(|s| (s, app)))
                    .collect();
                scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
                for (_, app) in scored.into_iter().take(40) {
                    let open_hwnd = find_open_hwnd_for_app(app, &self.open_windows);
                    rows.push(DisplayRow::App {
                        app: app.clone(),
                        open_hwnd,
                    });
                }
                rows
            }
            PaletteMode::Clipboard => self
                .clipboard_items
                .iter()
                .filter(|item| {
                    if q.is_empty() {
                        true
                    } else {
                        item.preview.to_lowercase().contains(&q)
                            || item
                                .text
                                .as_deref()
                                .unwrap_or("")
                                .to_lowercase()
                                .contains(&q)
                    }
                })
                .cloned()
                .map(DisplayRow::Clip)
                .collect(),
        }
    }

    fn activate_row(
        &mut self,
        row: DisplayRow,
        shift: bool,
        ctrl: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match row {
            DisplayRow::Calc { result, .. } => {
                let _ = clipboard::copy_text_to_clipboard(&result);
                self.dismiss_animated(true, cx);
            }
            DisplayRow::Command { id, .. } => match id {
                PaletteCommandId::OpenClipboard => {
                    self.mode = PaletteMode::Clipboard;
                    self.query.clear();
                    self.selected_idx = 0;
                    self.clipboard_items = clipboard::get_clipboard_history();
                    self.cache_clipboard_thumbs();
                    self.sync_geometry_async(window, cx, true);
                    cx.notify();
                }
                PaletteCommandId::ClearClipboard => {
                    self.clipboard_items = clipboard::clear_clipboard_history();
                    self.dismiss_animated(true, cx);
                }
                PaletteCommandId::TaskManager => {
                    self.dismiss_immediate(false, cx);
                    system::open_task_manager();
                }
                PaletteCommandId::WindowsSettings => {
                    self.dismiss_immediate(false, cx);
                    system::open_ms_settings("ms-settings:");
                }
                PaletteCommandId::PowerLock => {
                    self.dismiss_immediate(false, cx);
                    let _ = system::power_action("lock");
                }
                PaletteCommandId::PowerSleep => {
                    self.dismiss_immediate(false, cx);
                    let _ = system::power_action("sleep");
                }
                PaletteCommandId::PowerRestart => {
                    self.dismiss_immediate(false, cx);
                    let _ = system::power_action("restart");
                }
                PaletteCommandId::PowerShutdown => {
                    self.dismiss_immediate(false, cx);
                    let _ = system::power_action("shutdown");
                }
                other => {
                    self.dismiss_immediate(false, cx);
                    let cb = self.on_command.clone();
                    cb(other, cx);
                }
            },
            DisplayRow::App { app, open_hwnd } => {
                self.dismiss_immediate(false, cx);
                let id = app.id.clone();
                let exe = app.exe_path.clone();
                let args = app.args.clone();
                std::thread::spawn(move || {
                    launcher::record_app_usage(&id);
                    if ctrl && shift {
                        let _ = win_mgr::launch_app_elevated(&exe, args.as_deref());
                    } else if shift || open_hwnd.is_none() {
                        let _ = win_mgr::launch_app(&exe, args.as_deref());
                    } else if let Some(hwnd) = open_hwnd {
                        win_mgr::focus_window(hwnd);
                    }
                });
            }
            DisplayRow::Clip(item) => {
                let id = item.id.clone();
                self.dismiss_immediate(true, cx);
                std::thread::spawn(move || {
                    let _ = clipboard::paste_clipboard_item(&id, true);
                });
            }
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control;
        let rows = self.build_rows();

        match key {
            "escape" => {
                self.dismiss_animated(true, cx);
            }
            "tab" => {
                self.mode = match self.mode {
                    PaletteMode::Launcher => {
                        self.clipboard_items = clipboard::get_clipboard_history();
                        self.cache_clipboard_thumbs();
                        PaletteMode::Clipboard
                    }
                    PaletteMode::Clipboard => {
                        self.refresh_apps_async(cx);
                        PaletteMode::Launcher
                    }
                };
                self.query.clear();
                self.selected_idx = 0;
                self.sync_geometry_async(window, cx, true);
                cx.notify();
            }
            "down" => {
                if self.shows_results() && !rows.is_empty() {
                    let inverted =
                        self.mode == PaletteMode::Launcher && self.cfg.edge == Edge::Bottom;
                    self.selected_idx = if inverted {
                        if self.selected_idx == 0 {
                            rows.len() - 1
                        } else {
                            self.selected_idx - 1
                        }
                    } else {
                        (self.selected_idx + 1) % rows.len()
                    };
                    self.prefetch_visible_icons(cx);
                    cx.notify();
                }
            }
            "up" => {
                if self.shows_results() && !rows.is_empty() {
                    let inverted =
                        self.mode == PaletteMode::Launcher && self.cfg.edge == Edge::Bottom;
                    self.selected_idx = if inverted {
                        (self.selected_idx + 1) % rows.len()
                    } else if self.selected_idx == 0 {
                        rows.len() - 1
                    } else {
                        self.selected_idx - 1
                    };
                    self.prefetch_visible_icons(cx);
                    cx.notify();
                }
            }
            "enter" => {
                if self.shows_results() {
                    if let Some(row) = rows.get(self.selected_idx).cloned() {
                        self.activate_row(row, event.keystroke.modifiers.shift, ctrl, window, cx);
                    }
                }
            }
            "backspace" => {
                if ctrl {
                    self.query.clear();
                } else {
                    self.query.pop();
                }
                self.selected_idx = 0;
                self.prefetch_visible_icons(cx);
                self.sync_geometry_async(window, cx, true);
                cx.notify();
            }
            "delete" if self.mode == PaletteMode::Clipboard => {
                if let Some(DisplayRow::Clip(item)) = rows.get(self.selected_idx) {
                    let next = clipboard::delete_clipboard_item(&item.id);
                    self.clipboard_items = next;
                    self.selected_idx = self
                        .selected_idx
                        .min(self.clipboard_items.len().saturating_sub(1));
                    self.sync_geometry_async(window, cx, true);
                    cx.notify();
                }
            }
            "p" if ctrl && self.mode == PaletteMode::Clipboard => {
                if let Some(DisplayRow::Clip(item)) = rows.get(self.selected_idx) {
                    let next = clipboard::toggle_pin_clipboard_item(&item.id);
                    self.clipboard_items = next;
                    cx.notify();
                }
            }
            _ => {
                if !ctrl
                    && !event.keystroke.modifiers.alt
                    && !event.keystroke.modifiers.platform
                {
                    if let Some(ch) = &event.keystroke.key_char {
                        if !ch.chars().all(|c| c.is_control()) {
                            self.query.push_str(ch);
                            self.selected_idx = 0;
                            self.prefetch_visible_icons(cx);
                            self.sync_geometry_async(window, cx, true);
                            cx.notify();
                        }
                    }
                }
            }
        }
    }

    fn render_inner_body(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let show_results = self.shows_results();
        let rows = if show_results {
            self.build_rows()
        } else {
            Vec::new()
        };
        let total = rows.len();
        let selected_idx = self.selected_idx.min(total.saturating_sub(1));

        let start = if total <= MAX_VISIBLE_ROWS {
            0
        } else if selected_idx + 1 > MAX_VISIBLE_ROWS {
            (selected_idx + 1 - MAX_VISIBLE_ROWS).min(total - MAX_VISIBLE_ROWS)
        } else {
            0
        };
        let inverted_bottom = self.mode == PaletteMode::Launcher && self.cfg.edge == Edge::Bottom;
        let end = (start + MAX_VISIBLE_ROWS).min(total);
        let mut visible_rows: Vec<(usize, DisplayRow)> = rows
            .into_iter()
            .enumerate()
            .skip(start)
            .take(end - start)
            .collect();
        if inverted_bottom {
            visible_rows.reverse();
        }

        let placeholder = match self.mode {
            PaletteMode::Launcher => "Buscar aplicativo ou ação...",
            PaletteMode::Clipboard => "Histórico do clipboard...",
        };
        let has_query = !self.query.is_empty();
        let is_clip = self.mode == PaletteMode::Clipboard;
        let has_clips = !self.clipboard_items.is_empty();

        let search_bar = div()
            .h(px(SEARCH_ROW_H))
            .flex_shrink_0()
            .px(px(16.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(ph_icon("icons/magnifying-glass.svg", 16.0, 0x71717a))
                    .child(if !has_query {
                        div()
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .w(px(1.5))
                                    .h(px(17.0))
                                    .mr(px(1.0))
                                    .bg(rgb(0xf4f4f5)),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(0x71717a))
                                    .child(placeholder),
                            )
                    } else {
                        div()
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(0xfafafa))
                                    .child(self.query.clone()),
                            )
                            .child(
                                div()
                                    .w(px(1.5))
                                    .h(px(17.0))
                                    .ml(px(1.0))
                                    .bg(rgb(0xf4f4f5)),
                            )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .when(is_clip && has_clips, |d| {
                        d.child(
                            div()
                                .id("btn-clear-clip")
                                .px(px(6.0))
                                .py(px(3.0))
                                .rounded(px(6.0))
                                .hover(|s| s.bg(rgb(0x18181b)))
                                .text_xs()
                                .text_color(rgb(0x71717a))
                                .on_click(cx.listener(|this, _ev, window, cx| {
                                    this.clipboard_items = clipboard::clear_clipboard_history();
                                    this.selected_idx = 0;
                                    this.sync_geometry_async(window, cx, true);
                                    cx.notify();
                                }))
                                .child("Limpar"),
                        )
                    })
                    .when(has_query, |d| {
                        d.child(
                            div()
                                .id("btn-clear-query")
                                .size(px(24.0))
                                .rounded(px(6.0))
                                .hover(|s| s.bg(rgb(0x18181b)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .on_click(cx.listener(|this, _ev, window, cx| {
                                    this.query.clear();
                                    this.selected_idx = 0;
                                    this.sync_geometry_async(window, cx, true);
                                    cx.notify();
                                }))
                                .child(ph_icon("icons/x.svg", 14.0, 0x71717a)),
                        )
                    }),
            );

        let results_list = if show_results {
            Some(
                div()
                    .flex_1()
                    .px(px(10.0))
                    .when(inverted_bottom, |d| d.pt(px(10.0)))
                    .when(!inverted_bottom, |d| d.pb(px(10.0)))
                    .flex()
                    .flex_col()
                    .when(inverted_bottom, |d| d.justify_end())
                    .gap(px(2.0))
                    .when(visible_rows.is_empty(), |d| {
                        d.items_center().justify_center().child(
                            div()
                                .text_xs()
                                .text_color(rgb(0x52525b))
                                .child(match self.mode {
                                    PaletteMode::Launcher => "Nenhum resultado encontrado",
                                    PaletteMode::Clipboard => "Histórico do clipboard vazio",
                                }),
                        )
                    })
                    .children(visible_rows.into_iter().map(|(idx, row)| {
                        let is_selected = idx == selected_idx;
                        let row_for_click = row.clone();
                        let active_bar = div()
                            .w(px(3.0))
                            .h(px(18.0))
                            .rounded(px(99.0))
                            .bg(if is_selected {
                                rgb(0xffffff)
                            } else {
                                rgba(0x00000000)
                            });

                        match row {
                            DisplayRow::Calc { expr, result } => div()
                                .id(("calc-row", idx))
                                .h(px(40.0))
                                .flex()
                                .items_center()
                                .justify_between()
                                .px(px(8.0))
                                .rounded(px(10.0))
                                .bg(if is_selected {
                                    rgb(0x16161a)
                                } else {
                                    rgba(0x00000000)
                                })
                                .hover(|s| s.bg(rgb(0x111114)))
                                .on_click(cx.listener(move |this, _ev, window, cx| {
                                    this.activate_row(
                                        row_for_click.clone(),
                                        false,
                                        false,
                                        window,
                                        cx,
                                    );
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(active_bar)
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(rgb(0x71717a))
                                                .child("="),
                                        )
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(rgb(0xa1a1aa))
                                                .child(expr),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .pr(px(4.0))
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(0xffffff))
                                                .child(result),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(0x71717a))
                                                .child("Copiar"),
                                        ),
                                ),
                            DisplayRow::Command { title, badge, .. } => div()
                                .id(("cmd-row", idx))
                                .h(px(40.0))
                                .flex()
                                .items_center()
                                .justify_between()
                                .px(px(8.0))
                                .rounded(px(10.0))
                                .bg(if is_selected {
                                    rgb(0x16161a)
                                } else {
                                    rgba(0x00000000)
                                })
                                .hover(|s| s.bg(rgb(0x111114)))
                                .on_click(cx.listener(move |this, _ev, window, cx| {
                                    this.activate_row(
                                        row_for_click.clone(),
                                        false,
                                        false,
                                        window,
                                        cx,
                                    );
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(active_bar)
                                        .child(
                                            div()
                                                .size(px(22.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(ph_icon(
                                                    "icons/lightning.svg",
                                                    15.0,
                                                    if is_selected { 0xffffff } else { 0x9ca3af },
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(if is_selected {
                                                    FontWeight::MEDIUM
                                                } else {
                                                    FontWeight::NORMAL
                                                })
                                                .text_color(if is_selected {
                                                    rgb(0xffffff)
                                                } else {
                                                    rgb(0xd4d4d8)
                                                })
                                                .child(title),
                                        ),
                                )
                                .child(
                                    div()
                                        .pr(px(4.0))
                                        .text_xs()
                                        .text_color(rgb(0x71717a))
                                        .child(badge),
                                ),
                            DisplayRow::App { app, open_hwnd } => {
                                let is_open = open_hwnd.is_some();
                                let icon = self.icon_cache.get(&app.exe_path).cloned();
                                div()
                                    .id(("app-row", idx))
                                    .h(px(40.0))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px(px(8.0))
                                    .rounded(px(10.0))
                                    .bg(if is_selected {
                                        rgb(0x16161a)
                                    } else {
                                        rgba(0x00000000)
                                    })
                                    .hover(|s| s.bg(rgb(0x111114)))
                                    .on_click(cx.listener(
                                        move |this, ev: &ClickEvent, window, cx| {
                                            let m = ev.modifiers();
                                            this.activate_row(
                                                row_for_click.clone(),
                                                m.shift,
                                                m.control,
                                                window,
                                                cx,
                                            );
                                        },
                                    ))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(10.0))
                                            .child(active_bar)
                                            .child(if let Some(ic) = icon {
                                                div()
                                                    .size(px(22.0))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .child(
                                                        img(ic).size(px(20.0)).rounded(px(5.0)),
                                                    )
                                            } else {
                                                div()
                                                    .size(px(22.0))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .child(ph_icon(
                                                        "icons/app-window.svg",
                                                        17.0,
                                                        0x71717a,
                                                    ))
                                            })
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(if is_selected {
                                                        FontWeight::MEDIUM
                                                    } else {
                                                        FontWeight::NORMAL
                                                    })
                                                    .text_color(if is_selected {
                                                        rgb(0xffffff)
                                                    } else {
                                                        rgb(0xd4d4d8)
                                                    })
                                                    .child(truncate_one_line(&app.name, 46)),
                                            ),
                                    )
                                    .when(is_open, |d| {
                                        d.child(
                                            div()
                                                .pr(px(4.0))
                                                .text_xs()
                                                .text_color(rgb(0xa1a1aa))
                                                .child("Aberto"),
                                        )
                                    })
                            }
                            DisplayRow::Clip(item) => {
                                let thumb = self.clip_thumb_cache.get(&item.id).cloned();
                                let rel = format_relative_time(item.timestamp_ms);
                                let title = truncate_one_line(&item.preview, 54);
                                let pin_id = item.id.clone();
                                let pinned = item.pinned;
                                div()
                                    .id(("clip-row", idx))
                                    .h(px(44.0))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px(px(8.0))
                                    .rounded(px(10.0))
                                    .bg(if is_selected {
                                        rgb(0x16161a)
                                    } else {
                                        rgba(0x00000000)
                                    })
                                    .hover(|s| s.bg(rgb(0x111114)))
                                    .on_click(cx.listener(move |this, _ev, window, cx| {
                                        this.activate_row(
                                            row_for_click.clone(),
                                            false,
                                            false,
                                            window,
                                            cx,
                                        );
                                    }))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .flex()
                                            .items_center()
                                            .gap(px(10.0))
                                            .child(active_bar)
                                            .when_some(thumb, |d, t| {
                                                d.child(
                                                    img(t)
                                                        .h(px(26.0))
                                                        .w(px(36.0))
                                                        .rounded(px(5.0)),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .overflow_hidden()
                                                    .text_sm()
                                                    .font_weight(if is_selected {
                                                        FontWeight::MEDIUM
                                                    } else {
                                                        FontWeight::NORMAL
                                                    })
                                                    .text_color(if is_selected {
                                                        rgb(0xffffff)
                                                    } else {
                                                        rgb(0xd4d4d8)
                                                    })
                                                    .child(title),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .pr(px(4.0))
                                            .when(pinned || is_selected, |d| {
                                                d.child(
                                                    div()
                                                        .id(("pin-btn", idx))
                                                        .size(px(22.0))
                                                        .rounded(px(5.0))
                                                        .hover(|s| s.bg(rgb(0x27272a)))
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .on_click(cx.listener(
                                                            move |this, _ev, _w, cx| {
                                                                cx.stop_propagation();
                                                                this.clipboard_items =
                                                                    clipboard::toggle_pin_clipboard_item(
                                                                        &pin_id,
                                                                    );
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child(if pinned {
                                                            ph_icon(
                                                                "icons/push-pin-fill.svg",
                                                                13.0,
                                                                0xfafafa,
                                                            )
                                                        } else {
                                                            ph_icon(
                                                                "icons/push-pin.svg",
                                                                13.0,
                                                                0x71717a,
                                                            )
                                                        }),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(rgb(0x52525b))
                                                    .child(rel),
                                            ),
                                    )
                            }
                        }
                    })),
            )
        } else {
            None
        };

        let root = div()
            .w_full()
            .h_full()
            .font_family(FONT_SANS)
            .flex()
            .flex_col()
            .text_color(rgb(0xf4f4f5));

        if inverted_bottom {
            root.when_some(results_list, |d, list| d.child(list))
                .child(search_bar)
        } else {
            root.child(search_bar)
                .when_some(results_list, |d, list| d.child(list))
        }
    }
}

impl Focusable for PaletteView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PaletteView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.hidden_blank {
            return div()
                .size_full()
                .bg(rgba(0x00000000))
                .into_any_element();
        }
        let weld = self.weld;
        let edge = self.cfg.edge;
        let closing = self.closing;
        let show_results = self.shows_results();
        let panel_w = self.target_panel_w;
        let panel_h = self.target_panel_h;
        let from_w = self.anim_from_w;
        let from_h = self.anim_from_h;
        let anim_seq = self.anim_seq;
        let radius = if self.cfg.mode == BarMode::Docked {
            16.0
        } else {
            (self.cfg.corner_radius as f32).clamp(10.0, 22.0)
        };

        let body = self.render_inner_body(cx);

        // Always Welded Liquid Mode (Print 3 Monolith / Concave InvertedCorner Ears / Flush!)
        let is_top = edge == Edge::Top;
        let is_left = edge == Edge::Left;
        let is_right = edge == Edge::Right;
        let is_vertical = is_left || is_right;
        let inverted_bottom = self.mode == PaletteMode::Launcher && edge == Edge::Bottom;
        // Anchor content to bottom ONLY when expanding/retracting results above the fixed search bar;
        // when emerging/retracting the bare 54px bar from behind the Dock, use `justify_start` so
        // the top of the text is NEVER clipped during open/close!
        let anchor_bottom_content = is_top || (inverted_bottom && show_results && from_h > 1.0 && !closing);
        let show_ears = weld == PaletteWeld::WeldedEars;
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
        let anim_duration = if closing {
            match self.mode {
                PaletteMode::Launcher => Duration::from_millis(280),
                PaletteMode::Clipboard => Duration::from_millis(300),
            }
        } else if from_h <= 1.0 {
            match self.mode {
                PaletteMode::Launcher => Duration::from_millis(420),
                PaletteMode::Clipboard => Duration::from_millis(560),
            }
        } else {
            Duration::from_millis(360)
        };

        div()
            .size_full()
            .bg(rgba(0x00000000))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev, _w, cx| {
                    this.dismiss_animated(true, cx);
                }),
            )
            .flex()
            .flex_col()
            .when(!is_top && !is_vertical, |d| d.justify_end())
            .when(is_top, |d| d.justify_start())
            .when(is_vertical, |d| d.justify_center())
            .child(
                div()
                    .id("palette-liquid-shell")
                    .track_focus(&self.focus_handle)
                    .on_key_down(cx.listener(Self::on_key_down))
                    .on_mouse_down(MouseButton::Left, |_ev, _w, cx| {
                        cx.stop_propagation();
                    })
                    .w_full()
                    .flex()
                    .when(!is_top && !is_vertical, |d| d.items_end())
                    .when(is_top, |d| d.items_start())
                    .when(is_vertical, |d| d.items_center())
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .h_full()
                            .child(body)
                            .with_animation(
                                ("palette-liquid-anim", anim_seq),
                                Animation::new(anim_duration).with_easing(borda_bezier),
                                move |inner, delta| {
                                    let target_h = if closing { 0.0 } else { panel_h };
                                    let cur_h = (from_h + (target_h - from_h) * delta).max(1.0);
                                    let cur_w = if closing {
                                        (panel_w + (from_w - panel_w) * delta).max(120.0)
                                    } else if from_h <= 1.0 {
                                        (from_w + (panel_w - from_w) * delta).max(120.0)
                                    } else {
                                        panel_w
                                    };
                                    let ear_p = (cur_h / 24.0).clamp(0.0, 1.0);
                                    let content_opacity = if closing {
                                        (1.0 - delta * 1.25).clamp(0.0, 1.0)
                                    } else if from_h <= 1.0 {
                                        ((delta - 0.1) / 0.9).clamp(0.0, 1.0)
                                    } else {
                                        1.0
                                    };
                                    let row_w = if show_ears {
                                        cur_w + EAR_SIZE * 2.0
                                    } else {
                                        cur_w
                                    };

                                    div()
                                        .relative()
                                        .w(px(row_w))
                                        .h(px(cur_h))
                                        .flex()
                                        .when(!is_top && !is_vertical, |d| d.items_end())
                                        .when(is_top, |d| d.items_start())
                                        .when(is_vertical, |d| d.items_center())
                                        .justify_center()
                                        // 1) Main OLED panel body (painted first, grows laterally + vertically in lockstep with Dock!)
                                        .child(
                                            div()
                                                .w(px(cur_w))
                                                .h(px(cur_h))
                                                .overflow_hidden()
                                                .bg(rgb(BG_OLED))
                                                .border_color(rgb(BORDER_OLED))
                                                .when(!is_vertical, |d| {
                                                    d.border_l_1()
                                                        .border_r_1()
                                                        .when(!is_top, |b| {
                                                            b.border_t_1().rounded_t(px(radius))
                                                        })
                                                        .when(is_top, |b| {
                                                            b.border_b_1().rounded_b(px(radius))
                                                        })
                                                })
                                                .when(is_left, |d| {
                                                    d.border_t_1()
                                                        .border_r_1()
                                                        .border_b_1()
                                                        .rounded_r(px(radius))
                                                })
                                                .when(is_right, |d| {
                                                    d.border_t_1()
                                                        .border_l_1()
                                                        .border_b_1()
                                                        .rounded_l(px(radius))
                                                })
                                                .flex()
                                                .flex_col()
                                                .when(!anchor_bottom_content, |d| {
                                                    d.justify_start()
                                                })
                                                .when(anchor_bottom_content, |d| {
                                                    d.justify_end()
                                                })
                                                .child(
                                                    div()
                                                        .w(px(cur_w))
                                                        .h(px(panel_h))
                                                        .opacity(content_opacity)
                                                        .child(inner),
                                                ),
                                        )
                                        // 2) Concave InvertedCorner ears painted AFTER panel (zero seam!)
                                        .when(show_ears, |d| {
                                            d.child(
                                                div()
                                                    .absolute()
                                                    .left(px(0.0))
                                                    .when(!is_top, |e| e.bottom(px(0.0)))
                                                    .when(is_top, |e| e.top(px(0.0)))
                                                    .child(inverted_corner(left_q, EAR_SIZE, ear_p)),
                                            )
                                            .child(
                                                div()
                                                    .absolute()
                                                    .right(px(0.0))
                                                    .when(!is_top, |e| e.bottom(px(0.0)))
                                                    .when(is_top, |e| e.top(px(0.0)))
                                                    .child(inverted_corner(right_q, EAR_SIZE, ear_p)),
                                            )
                                        })
                                },
                            ),
                    ),
            )
            .into_any_element()
    }
}
