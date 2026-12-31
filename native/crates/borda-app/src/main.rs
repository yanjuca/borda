#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod calc;
mod dock;
mod flyout;
mod palette;
mod shell;
mod win_bridge;

use borda_core::config::{BordaConfig, load_or_create_config};
use borda_core::events::{CoreEvent, create_event_bus};
use borda_core::win::{clipboard, hotkeys, launcher, systray};
use dock::DockView;
use flyout::{FlyoutMode, FlyoutView};
use gpui::{
    App, AppContext as _, Bounds, WindowBackgroundAppearance, WindowBounds, WindowHandle,
    WindowKind, WindowOptions, point, px, size,
};
use palette::{PaletteMode, PaletteView};
use parking_lot::Mutex;
use shell::{apply_native_shell, restore_native_shell, start_shell_watcher};
use std::sync::Arc;
use win_bridge::{
    configure_dock_hwnd, configure_flyout_hwnd, configure_palette_hwnd, dock_hwnd_val,
    hwnd_from_window,
};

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
    if cfg.hide_native_taskbar {
        systray::start_tray_server(event_tx.clone());
    }
    hotkeys::start_hotkey_hook(
        event_tx.clone(),
        0,
        cfg.override_hotkeys,
        cfg.launcher_enabled,
        cfg.clipboard_history_enabled,
    );

    let cfg_for_app = cfg.clone();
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

            // Shared handle so FlyoutView config mutations (pin/unpin, Pill/Docked) update DockView live!
            let dock_handle_slot: Arc<Mutex<Option<WindowHandle<DockView>>>> =
                Arc::new(Mutex::new(None));
            let dock_slot_for_cb = Arc::clone(&dock_handle_slot);
            let on_config_changed: Arc<dyn Fn(BordaConfig, &mut App) + Send + Sync> =
                Arc::new(move |next_cfg: BordaConfig, cx: &mut App| {
                    if let Some(dock_win) = *dock_slot_for_cb.lock() {
                        let _ = dock_win.update(cx, |dock, window, cx| {
                            dock.set_config(next_cfg, window, cx);
                        });
                    }
                });

            // 2) Pre-warmed, hidden, focusable FlyoutWindow (Control Center, Calendar, Context Menus)
            let flyout_bounds =
                cx.update(|cx| Bounds::centered(None, size(px(372.0), px(360.0)), cx));
            let cfg_for_flyout = cfg_for_app.clone();
            let flyout_window = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(flyout_bounds)),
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
                    move |window, cx| {
                        cx.new(|cx| FlyoutView::new(cfg_for_flyout, on_config_changed, window, cx))
                    },
                )
                .await
                .expect("failed to create FlyoutWindow");

            // 3) Permanent WS_EX_NOACTIVATE transparent OLED Dock window
            let display_bounds = cx.update(|cx| {
                cx.primary_display()
                    .map(|d| d.bounds())
                    .unwrap_or_else(|| {
                        Bounds::new(point(px(0.0), px(0.0)), size(px(1920.0), px(1080.0)))
                    })
            });
            let init_w = px(480.0);
            let init_h = px(50.0);
            let dock_x = display_bounds.origin.x + (display_bounds.size.width - init_w) / 2.0;
            let dock_y = display_bounds.origin.y + display_bounds.size.height - init_h - px(10.0);

            let cfg_for_dock = cfg_for_app.clone();
            let dock_window = cx
                .open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                            point(dock_x, dock_y),
                            size(init_w, init_h),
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
                    move |window, cx| {
                        cx.new(|cx| {
                            DockView::new(cfg_for_dock, palette_window, flyout_window, window, cx)
                        })
                    },
                )
                .await
                .expect("failed to create DockWindow");
            *dock_handle_slot.lock() = Some(dock_window);

            // Re-apply DWM/WS_POPUP/ACCENT_DISABLED after GPUI completes open_window setup
            cx.update(|cx| {
                let _ = palette_window.update(cx, |_, window, _| {
                    if let Some(hwnd) = hwnd_from_window(window) {
                        configure_palette_hwnd(hwnd);
                    }
                });
                let _ = flyout_window.update(cx, |_, window, _| {
                    if let Some(hwnd) = hwnd_from_window(window) {
                        configure_flyout_hwnd(hwnd);
                    }
                });
                let _ = dock_window.update(cx, |_, window, _| {
                    if let Some(hwnd) = hwnd_from_window(window) {
                        configure_dock_hwnd(hwnd);
                    }
                });
            });

            // 4) Replace native Windows taskbar & start event-driven window/intellihide watcher
            apply_native_shell(&cfg_for_app, dock_hwnd_val());
            start_shell_watcher(cfg_for_app.clone(), event_tx);

            // 5) Reactive CoreEvent bus -> GPUI views (zero polling!)
            while let Ok(ev) = event_rx.recv().await {
                match ev {
                    CoreEvent::Hotkey(payload) => match payload.action.as_str() {
                        "toggle-launcher" => {
                            cx.update(|cx| {
                                let _ = palette_window.update(cx, |palette, window, cx| {
                                    palette.open_mode(PaletteMode::Launcher, window, cx);
                                });
                            });
                        }
                        "toggle-clipboard" => {
                            cx.update(|cx| {
                                let _ = palette_window.update(cx, |palette, window, cx| {
                                    palette.open_mode(PaletteMode::Clipboard, window, cx);
                                });
                            });
                        }
                        "toggle-control-center" => {
                            cx.update(|cx| {
                                let _ = flyout_window.update(cx, |flyout, window, cx| {
                                    flyout.open_mode(FlyoutMode::ControlCenter, false, window, cx);
                                });
                            });
                        }
                        "toggle-notifications" => {
                            cx.update(|cx| {
                                let _ = flyout_window.update(cx, |flyout, window, cx| {
                                    flyout.open_mode(FlyoutMode::Calendar, false, window, cx);
                                });
                            });
                        }
                        "activate-index" => {
                            if let Some(idx) = payload.index {
                                cx.update(|cx| {
                                    let _ = dock_window.update(cx, |dock, _window, _cx| {
                                        dock.activate_index(idx);
                                    });
                                });
                            }
                        }
                        _ => {}
                    },
                    CoreEvent::ClipboardUpdated(items) => {
                        cx.update(|cx| {
                            let _ = palette_window.update(cx, |palette, _window, cx| {
                                palette.set_clipboard_items(items, cx);
                            });
                        });
                    }
                    CoreEvent::WindowsUpdated(snapshot) => {
                        let open_wins = snapshot.windows.clone();
                        cx.update(|cx| {
                            let _ = dock_window.update(cx, |dock, window, cx| {
                                dock.update_windows(snapshot, window, cx);
                            });
                            let _ = palette_window.update(cx, |palette, _window, cx| {
                                palette.set_open_windows(open_wins, cx);
                            });
                        });
                    }
                    CoreEvent::TrayUpdated(items) => {
                        cx.update(|cx| {
                            let _ = flyout_window.update(cx, |flyout, _window, cx| {
                                flyout.set_tray_items(items, cx);
                            });
                        });
                    }
                }
            }
        })
        .detach();
    });

    restore_native_shell();
}
