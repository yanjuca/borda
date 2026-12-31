use crate::calc::eval_math;
use crate::win_bridge::{
    configure_palette_hwnd, hide_palette_hwnd, hwnd_from_window, is_palette_visible,
    show_palette_hwnd,
};
use base64::Engine as _;
use borda_core::win::clipboard::{self, ClipboardItem};
use borda_core::win::launcher::{self, LauncherApp};
use borda_core::win::windows::{self as win_mgr, WindowInfo};
use gpui::{
    App, Context, FocusHandle, Focusable, FontWeight, Image, ImageFormat, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, img,
    prelude::FluentBuilder as _, px, rgb, rgba,
};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_VISIBLE_ROWS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteMode {
    Launcher,
    Clipboard,
}

#[derive(Clone)]
enum DisplayRow {
    Calc {
        expr: String,
        result: String,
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
    mode: PaletteMode,
    query: String,
    selected_idx: usize,
    apps: Vec<LauncherApp>,
    open_windows: Vec<WindowInfo>,
    clipboard_items: Vec<ClipboardItem>,
    icon_cache: HashMap<String, Arc<Image>>,
    icon_inflight: HashSet<String>,
    clip_thumb_cache: HashMap<String, Arc<Image>>,
    focus_handle: FocusHandle,
    _activation_sub: Subscription,
}

impl PaletteView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        if let Some(hwnd) = hwnd_from_window(window) {
            configure_palette_hwnd(hwnd);
        }

        let focus_handle = cx.focus_handle();
        let _activation_sub = cx.observe_window_activation(window, |this, window, cx| {
            // Native WM_ACTIVATE dismiss: clicking outside hides immediately with zero polling!
            if !window.is_window_active() && is_palette_visible() {
                this.query.clear();
                this.selected_idx = 0;
                hide_palette_hwnd(false);
                cx.notify();
            }
        });

        let mut this = Self {
            mode: PaletteMode::Launcher,
            query: String::new(),
            selected_idx: 0,
            apps: Vec::new(),
            open_windows: Vec::new(),
            clipboard_items: clipboard::get_clipboard_history(),
            icon_cache: HashMap::new(),
            icon_inflight: HashSet::new(),
            clip_thumb_cache: HashMap::new(),
            focus_handle,
            _activation_sub,
        };
        this.cache_clipboard_thumbs();
        this.refresh_apps_async(cx);
        this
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
        if is_palette_visible() && self.mode == mode {
            self.dismiss(true, cx);
            return;
        }
        self.mode = mode;
        self.query.clear();
        self.selected_idx = 0;

        match mode {
            PaletteMode::Launcher => self.refresh_apps_async(cx),
            PaletteMode::Clipboard => {
                self.clipboard_items = clipboard::get_clipboard_history();
                self.cache_clipboard_thumbs();
            }
        }

        show_palette_hwnd();
        window.activate_window();
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub fn dismiss(&mut self, restore_prev: bool, cx: &mut Context<Self>) {
        self.query.clear();
        self.selected_idx = 0;
        hide_palette_hwnd(restore_prev);
        cx.notify();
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

    fn activate_row(&mut self, row: DisplayRow, shift: bool, ctrl: bool, cx: &mut Context<Self>) {
        match row {
            DisplayRow::Calc { result, .. } => {
                let _ = clipboard::copy_text_to_clipboard(&result);
                self.dismiss(true, cx);
            }
            DisplayRow::App { app, open_hwnd } => {
                self.dismiss(false, cx);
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
                self.dismiss(true, cx);
                std::thread::spawn(move || {
                    let _ = clipboard::paste_clipboard_item(&id, true);
                });
            }
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control;
        let rows = self.build_rows();

        match key {
            "escape" => {
                self.dismiss(true, cx);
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
                cx.notify();
            }
            "down" => {
                if !rows.is_empty() {
                    self.selected_idx = (self.selected_idx + 1) % rows.len();
                    self.prefetch_visible_icons(cx);
                    cx.notify();
                }
            }
            "up" => {
                if !rows.is_empty() {
                    self.selected_idx = if self.selected_idx == 0 {
                        rows.len() - 1
                    } else {
                        self.selected_idx - 1
                    };
                    cx.notify();
                }
            }
            "enter" => {
                if let Some(row) = rows.get(self.selected_idx).cloned() {
                    self.activate_row(row, event.keystroke.modifiers.shift, ctrl, cx);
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
                cx.notify();
            }
            "delete" if self.mode == PaletteMode::Clipboard => {
                if let Some(DisplayRow::Clip(item)) = rows.get(self.selected_idx) {
                    let next = clipboard::delete_clipboard_item(&item.id);
                    self.clipboard_items = next;
                    self.selected_idx = self
                        .selected_idx
                        .min(self.clipboard_items.len().saturating_sub(1));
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
                            cx.notify();
                        }
                    }
                }
            }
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
        let rows = self.build_rows();
        let total = rows.len();
        let selected_idx = self.selected_idx.min(total.saturating_sub(1));

        // Windowed slice around selected_idx so items NEVER overflow or clip through the rounded card!
        let start = if total <= MAX_VISIBLE_ROWS {
            0
        } else if selected_idx + 1 > MAX_VISIBLE_ROWS {
            (selected_idx + 1 - MAX_VISIBLE_ROWS).min(total - MAX_VISIBLE_ROWS)
        } else {
            0
        };
        let end = (start + MAX_VISIBLE_ROWS).min(total);
        let visible_rows: Vec<(usize, DisplayRow)> = rows
            .into_iter()
            .enumerate()
            .skip(start)
            .take(end - start)
            .collect();

        let placeholder = match self.mode {
            PaletteMode::Launcher => "Buscar apps ou calcular (ex: 1280 / 16)...",
            PaletteMode::Clipboard => "Filtrar histórico do clipboard...",
        };
        let mode_badge = match self.mode {
            PaletteMode::Launcher => "PALETTE",
            PaletteMode::Clipboard => "CLIPBOARD",
        };
        let footer_hint = match self.mode {
            PaletteMode::Launcher => "↑↓ navegar  •  Enter abrir  •  Tab clipboard  •  Esc fechar",
            PaletteMode::Clipboard => "Enter colar  •  Ctrl+P fixar  •  Del apagar  •  Tab apps",
        };

        // Pure transparent outer root (matches DockView) -> zero dark corner triangles!
        div()
            .size_full()
            .bg(rgba(0x00000000))
            .child(
                div()
                    .id("palette-card")
                    .track_focus(&self.focus_handle)
                    .on_key_down(cx.listener(Self::on_key_down))
                    .size_full()
                    .flex()
                    .flex_col()
                    .p(px(12.0))
                    .gap(px(8.0))
                    .bg(rgb(0x050507))
                    .border_1()
                    .border_color(rgb(0x27272a))
                    .rounded(px(18.0))
                    .text_color(rgb(0xf4f4f5))
                    // Inset search bar (never touches outer rounded corners!)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(14.0))
                            .py(px(11.0))
                            .rounded(px(12.0))
                            .bg(rgb(0x0c0c0f))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(div().text_sm().text_color(rgb(0x71717a)).child("⌕"))
                                    .child(if self.query.is_empty() {
                                        div()
                                            .text_sm()
                                            .text_color(rgb(0x71717a))
                                            .child(placeholder)
                                    } else {
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgb(0xfafafa))
                                            .child(format!("{}│", self.query))
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .when(self.mode == PaletteMode::Clipboard && !self.clipboard_items.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .id("btn-clear-clip")
                                                .px(px(8.0))
                                                .py(px(3.0))
                                                .rounded(px(6.0))
                                                .bg(rgb(0x18181b))
                                                .hover(|s| s.bg(rgb(0x3f1d24)))
                                                .text_xs()
                                                .text_color(rgb(0xa1a1aa))
                                                .on_click(cx.listener(|this, _ev, _w, cx| {
                                                    this.clipboard_items = clipboard::clear_clipboard_history();
                                                    this.selected_idx = 0;
                                                    cx.notify();
                                                }))
                                                .child("Limpar"),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id("btn-switch-mode")
                                            .px(px(8.0))
                                            .py(px(3.0))
                                            .rounded(px(6.0))
                                            .bg(rgb(0x18181b))
                                            .hover(|s| s.bg(rgb(0x27272a)))
                                            .text_xs()
                                            .text_color(rgb(0xa1a1aa))
                                            .on_click(cx.listener(|this, _ev, _w, cx| {
                                                this.mode = match this.mode {
                                                    PaletteMode::Launcher => {
                                                        this.clipboard_items = clipboard::get_clipboard_history();
                                                        this.cache_clipboard_thumbs();
                                                        PaletteMode::Clipboard
                                                    }
                                                    PaletteMode::Clipboard => {
                                                        this.refresh_apps_async(cx);
                                                        PaletteMode::Launcher
                                                    }
                                                };
                                                this.query.clear();
                                                this.selected_idx = 0;
                                                cx.notify();
                                            }))
                                            .child(mode_badge),
                                    ),
                            ),
                    )
                    // Results viewport (fixed max 6 rows -> zero overflow)
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .when(visible_rows.is_empty(), |d| {
                                d.items_center().justify_center().child(
                                    div()
                                        .text_sm()
                                        .text_color(rgb(0x52525b))
                                        .child(match self.mode {
                                            PaletteMode::Launcher => "Nenhum aplicativo encontrado",
                                            PaletteMode::Clipboard => "Histórico do clipboard vazio",
                                        }),
                                )
                            })
                            .children(visible_rows.into_iter().map(|(idx, row)| {
                                let is_selected = idx == selected_idx;
                                let row_for_click = row.clone();
                                match row {
                                    DisplayRow::Calc { expr, result } => div()
                                        .id(("calc-row", idx))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .px(px(14.0))
                                        .py(px(10.0))
                                        .rounded(px(11.0))
                                        .bg(if is_selected {
                                            rgb(0x16202a)
                                        } else {
                                            rgb(0x0d1117)
                                        })
                                        .on_click(cx.listener(move |this, _ev, _w, cx| {
                                            this.activate_row(row_for_click.clone(), false, false, cx);
                                        }))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(10.0))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(rgb(0x38bdf8))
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
                                                .gap(px(8.0))
                                                .child(
                                                    div()
                                                        .text_base()
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(rgb(0xfafafa))
                                                        .child(result),
                                                )
                                                .child(
                                                    div()
                                                        .px(px(7.0))
                                                        .py(px(2.0))
                                                        .rounded(px(6.0))
                                                        .bg(rgb(0x1e293b))
                                                        .text_xs()
                                                        .text_color(rgb(0x7dd3fc))
                                                        .child("Copiar"),
                                                ),
                                        ),
                                    DisplayRow::App { app, open_hwnd } => {
                                        let is_open = open_hwnd.is_some();
                                        let icon = self.icon_cache.get(&app.exe_path).cloned();
                                        let initial: String = app
                                            .name
                                            .chars()
                                            .next()
                                            .unwrap_or('A')
                                            .to_uppercase()
                                            .collect();
                                        div()
                                            .id(("app-row", idx))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .px(px(12.0))
                                            .py(px(8.0))
                                            .rounded(px(11.0))
                                            .bg(if is_selected {
                                                rgb(0x18181b)
                                            } else {
                                                rgba(0x00000000)
                                            })
                                            .hover(|s| s.bg(rgb(0x141417)))
                                            .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _w, cx| {
                                                let m = ev.modifiers();
                                                this.activate_row(row_for_click.clone(), m.shift, m.control, cx);
                                            }))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(11.0))
                                                    .child(if let Some(ic) = icon {
                                                        div()
                                                            .size(px(26.0))
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .child(
                                                                img(ic)
                                                                    .size(px(24.0))
                                                                    .rounded(px(6.0)),
                                                            )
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
                                                            .text_color(rgb(0xd4d4d8))
                                                            .child(initial)
                                                    })
                                                    .child(
                                                        div()
                                                            .text_sm()
                                                            .font_weight(if is_selected {
                                                                FontWeight::SEMIBOLD
                                                            } else {
                                                                FontWeight::NORMAL
                                                            })
                                                            .text_color(rgb(0xf4f4f5))
                                                            .child(truncate_one_line(&app.name, 48)),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(6.0))
                                                    .when(is_open, |d| {
                                                        d.child(
                                                            div()
                                                                .size(px(6.0))
                                                                .rounded(px(99.0))
                                                                .bg(rgb(0x38bdf8)),
                                                        )
                                                    })
                                                    .child(
                                                        div()
                                                            .px(px(7.0))
                                                            .py(px(2.0))
                                                            .rounded(px(6.0))
                                                            .bg(if is_open {
                                                                rgb(0x16202a)
                                                            } else {
                                                                rgb(0x27272a)
                                                            })
                                                            .text_xs()
                                                            .text_color(if is_open {
                                                                rgb(0x7dd3fc)
                                                            } else {
                                                                rgb(0xa1a1aa)
                                                            })
                                                            .child(if is_open {
                                                                SharedString::from("Aberto")
                                                            } else if app.launch_count > 0 {
                                                                SharedString::from("Recente")
                                                            } else {
                                                                SharedString::from("App")
                                                            }),
                                                    ),
                                            )
                                    }
                                    DisplayRow::Clip(item) => {
                                        let thumb = self.clip_thumb_cache.get(&item.id).cloned();
                                        let rel = format_relative_time(item.timestamp_ms);
                                        let title = truncate_one_line(&item.preview, 54);
                                        let pin_id = item.id.clone();
                                        let pinned = item.pinned;
                                        div()
                                            .id(("clip-row", idx))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .px(px(12.0))
                                            .py(px(8.0))
                                            .rounded(px(11.0))
                                            .bg(if is_selected {
                                                rgb(0x18181b)
                                            } else {
                                                rgba(0x00000000)
                                            })
                                            .hover(|s| s.bg(rgb(0x141417)))
                                            .on_click(cx.listener(move |this, _ev, _w, cx| {
                                                this.activate_row(row_for_click.clone(), false, false, cx);
                                            }))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(10.0))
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
                                                            .text_sm()
                                                            .font_weight(if is_selected {
                                                                FontWeight::MEDIUM
                                                            } else {
                                                                FontWeight::NORMAL
                                                            })
                                                            .text_color(rgb(0xf4f4f5))
                                                            .child(title),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(8.0))
                                                    .child(
                                                        div()
                                                            .id(("pin-btn", idx))
                                                            .px(px(6.0))
                                                            .py(px(2.0))
                                                            .rounded(px(6.0))
                                                            .bg(if pinned {
                                                                rgb(0x27272a)
                                                            } else {
                                                                rgba(0x00000000)
                                                            })
                                                            .text_xs()
                                                            .text_color(if pinned {
                                                                rgb(0xfafafa)
                                                            } else {
                                                                rgb(0x52525b)
                                                            })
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
                                                            .child(if pinned { "★" } else { "☆" }),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(rgb(0x71717a))
                                                            .child(rel),
                                                    ),
                                            )
                                    }
                                }
                            })),
                    )
                    // Subtle footer row (no extra background box touching outer rounded corners)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(8.0))
                            .pt(px(2.0))
                            .text_xs()
                            .text_color(rgb(0x52525b))
                            .child(footer_hint)
                            .child(if total > 0 {
                                format!("{}/{}", selected_idx + 1, total)
                            } else {
                                "Borda Native".to_string()
                            }),
                    ),
            )
    }
}
