#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod calc;
mod palette;
mod win_bridge;

use borda_core::config::load_or_create_config;
use borda_core::events::{CoreEvent, create_event_bus};
use borda_core::win::{clipboard, hotkeys, launcher};
use gpui::{
    App, AppContext as _, Bounds, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, div, point,
    px, rgb, rgba, size,
};
use palette::{PaletteMode, PaletteView};
use std::time::Duration;
use win_bridge::{
    configure_dock_hwnd, configure_palette_hwnd, current_local_time_hm, hwnd_from_window,
};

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
                            .on_click(|_ev, _w, cx| {
                                hotkeys::shutdown_hotkey_hook();
                                cx.quit();
                            })
                            .child("✕"),
                    ),
            )
    }
}

fn main() {
    // Elevated keyboard hook helper mode: exits before GPUI ever initializes!
    if std::env::args().any(|a| a == "--hotkey-helper") {
        hotkeys::run_hotkey_helper_from_args();
        return;
    }

    let cfg = load_or_create_config();
    let (event_tx, event_rx) = create_event_bus();

    launcher::prewarm_index_async();
    clipboard::start_clipboard_listener(event_tx.clone(), cfg.clipboard_history_enabled);
    hotkeys::start_hotkey_hook(
        event_tx,
        0,
        cfg.override_hotkeys,
        cfg.launcher_enabled,
        cfg.clipboard_history_enabled,
    );

    gpui_platform::application().run(move |cx: &mut App| {
        cx.spawn(async move |cx| {
            // 1) Pre-warmed, hidden, focusable Command Palette + Clipboard window
            let palette_bounds =
                cx.update(|cx| Bounds::centered(None, size(px(640.0), px(404.0)), cx));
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

            // 2) Permanent WS_EX_NOACTIVATE transparent OLED Dock Pill window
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

            let dock_window = cx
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

            // Re-apply DWM/WS_POPUP/ACCENT_DISABLED after GPUI completes open_window setup
            cx.update(|cx| {
                let _ = palette_window.update(cx, |_, window, _| {
                    if let Some(hwnd) = hwnd_from_window(window) {
                        configure_palette_hwnd(hwnd);
                    }
                });
                let _ = dock_window.update(cx, |_, window, _| {
                    if let Some(hwnd) = hwnd_from_window(window) {
                        configure_dock_hwnd(hwnd);
                    }
                });
            });

            // 3) Reactive CoreEvent bus -> GPUI views (zero polling!)
            while let Ok(ev) = event_rx.recv().await {
                match ev {
                    CoreEvent::Hotkey(payload) => {
                        let mode = match payload.action.as_str() {
                            "toggle-launcher" => Some(PaletteMode::Launcher),
                            "toggle-clipboard" => Some(PaletteMode::Clipboard),
                            _ => None,
                        };
                        if let Some(mode) = mode {
                            cx.update(|cx| {
                                let _ = palette_window.update(cx, |palette, window, cx| {
                                    palette.open_mode(mode, window, cx);
                                });
                            });
                        }
                    }
                    CoreEvent::ClipboardUpdated(items) => {
                        cx.update(|cx| {
                            let _ = palette_window.update(cx, |palette, _window, cx| {
                                palette.set_clipboard_items(items, cx);
                            });
                        });
                    }
                    CoreEvent::TrayUpdated(_) => {}
                }
            }
        })
        .detach();
    });
}
