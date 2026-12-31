#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod win_bridge;

use gpui::{
    App, AppContext as _, Bounds, Context, FocusHandle, Focusable, FontWeight,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, WindowBackgroundAppearance,
    WindowBounds, WindowHandle, WindowKind, WindowOptions, div, point, px, rgb, rgba, size,
};
use std::time::Duration;
use win_bridge::{
    HotkeyAction, configure_dock_hwnd, configure_palette_hwnd, current_local_time_hm,
    hide_palette_hwnd, hwnd_from_window, is_palette_visible, show_palette_hwnd,
    start_poc_hotkey_hook,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaletteMode {
    Launcher,
    Clipboard,
}

struct SampleItem {
    title: &'static str,
    subtitle: &'static str,
    badge: &'static str,
}

const SAMPLE_APPS: &[SampleItem] = &[
    SampleItem { title: "Firefox", subtitle: "Navegador Web", badge: "App" },
    SampleItem { title: "Windows Terminal", subtitle: "PowerShell & CLI", badge: "App" },
    SampleItem { title: "VSCodium", subtitle: "Editor de Código", badge: "App" },
    SampleItem { title: "Spotify", subtitle: "Música & Podcasts", badge: "App" },
    SampleItem { title: "Discord", subtitle: "Comunicação", badge: "App" },
    SampleItem { title: "Explorador de Arquivos", subtitle: "Sistema", badge: "App" },
    SampleItem { title: "Configurações do Borda", subtitle: "Preferências Nativas", badge: "Borda" },
];

const SAMPLE_CLIPS: &[SampleItem] = &[
    SampleItem {
        title: "Escolher a sprint exibida na aba Backlog do projeto",
        subtitle: "Texto • há 3m",
        badge: "Texto",
    },
    SampleItem {
        title: "cargo run --release --manifest-path native/Cargo.toml",
        subtitle: "Comando • há 12m",
        badge: "Texto",
    },
    SampleItem {
        title: "https://github.com/yanjuca/borda",
        subtitle: "Link • há 28m",
        badge: "URL",
    },
];

struct PaletteView {
    mode: PaletteMode,
    query: String,
    selected_idx: usize,
    last_status: Option<String>,
    focus_handle: FocusHandle,
    _activation_sub: Subscription,
}

impl PaletteView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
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

        Self {
            mode: PaletteMode::Launcher,
            query: String::new(),
            selected_idx: 0,
            last_status: None,
            focus_handle,
            _activation_sub,
        }
    }

    fn filtered_items(&self) -> Vec<&'static SampleItem> {
        let source = match self.mode {
            PaletteMode::Launcher => SAMPLE_APPS,
            PaletteMode::Clipboard => SAMPLE_CLIPS,
        };
        let q = self.query.trim().to_lowercase();
        if q.is_empty() {
            return source.iter().collect();
        }
        source
            .iter()
            .filter(|item| {
                item.title.to_lowercase().contains(&q) || item.subtitle.to_lowercase().contains(&q)
            })
            .collect()
    }

    fn open_mode(&mut self, mode: PaletteMode, window: &mut Window, cx: &mut Context<Self>) {
        if is_palette_visible() && self.mode == mode {
            self.dismiss(true, cx);
            return;
        }
        self.mode = mode;
        self.query.clear();
        self.selected_idx = 0;
        self.last_status = None;
        show_palette_hwnd();
        window.activate_window();
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    fn dismiss(&mut self, restore_prev: bool, cx: &mut Context<Self>) {
        self.query.clear();
        self.selected_idx = 0;
        hide_palette_hwnd(restore_prev);
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let items = self.filtered_items();

        match key {
            "escape" => {
                self.dismiss(true, cx);
            }
            "down" => {
                if !items.is_empty() {
                    self.selected_idx = (self.selected_idx + 1) % items.len();
                    cx.notify();
                }
            }
            "up" => {
                if !items.is_empty() {
                    self.selected_idx = if self.selected_idx == 0 {
                        items.len() - 1
                    } else {
                        self.selected_idx - 1
                    };
                    cx.notify();
                }
            }
            "enter" => {
                if let Some(item) = items.get(self.selected_idx) {
                    self.last_status = Some(format!("Selecionado: {}", item.title));
                }
                self.dismiss(true, cx);
            }
            "backspace" => {
                self.query.pop();
                self.selected_idx = 0;
                cx.notify();
            }
            _ => {
                if !event.keystroke.modifiers.control
                    && !event.keystroke.modifiers.alt
                    && !event.keystroke.modifiers.platform
                {
                    if let Some(ch) = &event.keystroke.key_char {
                        if !ch.chars().all(|c| c.is_control()) {
                            self.query.push_str(ch);
                            self.selected_idx = 0;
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
        let items = self.filtered_items();
        let selected_idx = self.selected_idx.min(items.len().saturating_sub(1));
        let placeholder = match self.mode {
            PaletteMode::Launcher => "Buscar apps e comandos no Borda Native...",
            PaletteMode::Clipboard => "Filtrar histórico do clipboard...",
        };
        let mode_label = match self.mode {
            PaletteMode::Launcher => "COMMAND PALETTE",
            PaletteMode::Clipboard => "CLIPBOARD",
        };

        div()
            .id("palette-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x050507))
            .border_1()
            .border_color(rgb(0x27272a))
            .rounded(px(18.0))
            .overflow_hidden()
            .text_color(rgb(0xf4f4f5))
            // Search header
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(18.0))
                    .py(px(14.0))
                    .bg(rgb(0x09090b))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(0x71717a))
                                    .child("⌕"),
                            )
                            .child(if self.query.is_empty() {
                                div()
                                    .text_base()
                                    .text_color(rgb(0x71717a))
                                    .child(placeholder)
                            } else {
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(0xfafafa))
                                    .child(format!("{}│", self.query))
                            }),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .bg(rgb(0x18181b))
                            .text_xs()
                            .text_color(rgb(0xa1a1aa))
                            .child(mode_label),
                    ),
            )
            // Results list
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .p(px(8.0))
                    .gap(px(4.0))
                    .children(items.into_iter().enumerate().map(|(idx, item)| {
                        let is_selected = idx == selected_idx;
                        div()
                            .id(("palette-row", idx))
                            .flex()
                            .items_center()
                            .justify_between()
                            .px(px(12.0))
                            .py(px(10.0))
                            .rounded(px(11.0))
                            .bg(if is_selected {
                                rgb(0x18181b)
                            } else {
                                rgba(0x00000000)
                            })
                            .hover(|s| s.bg(rgb(0x141417)))
                            .on_click(cx.listener(move |this, _ev, _window, cx| {
                                this.selected_idx = idx;
                                this.dismiss(true, cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(if is_selected {
                                                FontWeight::SEMIBOLD
                                            } else {
                                                FontWeight::NORMAL
                                            })
                                            .text_color(rgb(0xf4f4f5))
                                            .child(item.title),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(0x71717a))
                                            .child(item.subtitle),
                                    ),
                            )
                            .child(
                                div()
                                    .px(px(8.0))
                                    .py(px(2.0))
                                    .rounded(px(6.0))
                                    .bg(rgb(0x27272a))
                                    .text_xs()
                                    .text_color(rgb(0xd4d4d8))
                                    .child(item.badge),
                            )
                    })),
            )
            // Minimal footer hints
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(16.0))
                    .py(px(10.0))
                    .bg(rgb(0x09090b))
                    .text_xs()
                    .text_color(rgb(0x71717a))
                    .child("↑↓ navegar  •  Enter abrir  •  Esc fechar")
                    .child("GPUI DirectX 11 • PoC Fase 0"),
            )
    }
}

struct DockView {
    clock: SharedString,
    palette_window: WindowHandle<PaletteView>,
}

impl DockView {
    fn new(
        palette_window: WindowHandle<PaletteView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        if let Some(hwnd) = hwnd_from_window(window) {
            configure_dock_hwnd(hwnd);
        }

        // Lightweight 1s clock ticker on GPUI executor
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let now = SharedString::from(current_local_time_hm());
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

        Self {
            clock: SharedString::from(current_local_time_hm()),
            palette_window,
        }
    }

    fn toggle_palette(&self, mode: PaletteMode, cx: &mut Context<Self>) {
        let _ = self.palette_window.update(cx, |palette, window, cx| {
            palette.open_mode(mode, window, cx);
        });
    }
}

impl Render for DockView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000000))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(14.0))
                    .h(px(44.0))
                    .bg(rgb(0x050507))
                    .border_1()
                    .border_color(rgb(0x27272a))
                    .rounded(px(16.0))
                    .text_color(rgb(0xf4f4f5))
                    .child(
                        div()
                            .id("dock-btn-launcher")
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(10.0))
                            .bg(rgb(0x18181b))
                            .hover(|s| s.bg(rgb(0x27272a)))
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .on_click(cx.listener(|this, _ev, _w, cx| {
                                this.toggle_palette(PaletteMode::Launcher, cx);
                            }))
                            .child("⌘ Palette (Win)"),
                    )
                    .child(
                        div()
                            .id("dock-btn-clipboard")
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(10.0))
                            .bg(rgb(0x18181b))
                            .hover(|s| s.bg(rgb(0x27272a)))
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .on_click(cx.listener(|this, _ev, _w, cx| {
                                this.toggle_palette(PaletteMode::Clipboard, cx);
                            }))
                            .child("Clipboard (Win+V)"),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0xe4e4e7))
                            .child(self.clock.clone()),
                    )
                    .child(
                        div()
                            .id("dock-btn-quit")
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(8.0))
                            .hover(|s| s.bg(rgb(0x3f1d24)))
                            .text_xs()
                            .text_color(rgb(0xa1a1aa))
                            .on_click(|_ev, _w, cx| cx.quit())
                            .child("✕"),
                    ),
            )
    }
}

fn main() {
    let (hotkey_tx, hotkey_rx) = async_channel::unbounded::<HotkeyAction>();
    start_poc_hotkey_hook(hotkey_tx);

    gpui_platform::application().run(move |cx: &mut App| {
        cx.spawn(async move |cx| {
            // 1) Pre-warmed, hidden, focusable Command Palette window (zero resizing, instant Show/Hide)
            let palette_bounds = cx
                .update(|cx| Bounds::centered(None, size(px(640.0), px(420.0)), cx));
            let palette_window = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(palette_bounds)),
                        titlebar: None,
                        focus: false,
                        show: false,
                        kind: WindowKind::PopUp,
                        is_movable: false,
                        is_resizable: false,
                        is_minimizable: false,
                        window_background: WindowBackgroundAppearance::Transparent,
                        ..Default::default()
                    },
                    |window, cx| cx.new(|cx| PaletteView::new(window, cx)),
                )
                .await
                .expect("failed to create PaletteWindow");

            // 2) Permanent WS_EX_NOACTIVATE transparent OLED Dock Pill window at bottom-center
            let display_bounds = cx.update(|cx| {
                cx.primary_display()
                    .map(|d| d.bounds())
                    .unwrap_or_else(|| {
                        Bounds::new(point(px(0.0), px(0.0)), size(px(1920.0), px(1080.0)))
                    })
            });
            let dock_w = px(390.0);
            let dock_h = px(46.0);
            let dock_x = display_bounds.origin.x + (display_bounds.size.width - dock_w) / 2.0;
            let dock_y = display_bounds.origin.y + display_bounds.size.height - dock_h - px(14.0);

            let _dock_window = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                            point(dock_x, dock_y),
                            size(dock_w, dock_h),
                        ))),
                        titlebar: None,
                        focus: false,
                        show: true,
                        kind: WindowKind::PopUp,
                        is_movable: false,
                        is_resizable: false,
                        is_minimizable: false,
                        window_background: WindowBackgroundAppearance::Transparent,
                        ..Default::default()
                    },
                    move |window, cx| cx.new(|cx| DockView::new(palette_window, window, cx)),
                )
                .await
                .expect("failed to create DockWindow");

            // 3) Wire global hotkey events straight into GPUI async loop (zero polling!)
            while let Ok(action) = hotkey_rx.recv().await {
                let mode = match action {
                    HotkeyAction::TogglePalette => PaletteMode::Launcher,
                    HotkeyAction::ToggleClipboard => PaletteMode::Clipboard,
                };
                cx.update(|cx| {
                    let _ = palette_window.update(cx, |palette, window, cx| {
                        palette.open_mode(mode, window, cx);
                    });
                });
            }
        })
        .detach();
    });
}
