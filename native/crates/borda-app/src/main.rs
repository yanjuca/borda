#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod calc;
mod dock;
mod flyout;
mod notch;
mod palette;
mod settings;
mod shell;
mod win_bridge;

use assets::BordaAssets;
use borda_core::config::{self, BarMode, BordaConfig, load_or_create_config};
use borda_core::events::{CoreEvent, create_event_bus};
use borda_core::win::{clipboard, hotkeys, launcher, systray};
use dock::{ActiveDockPanel, DockFusionSpec, DockView};
use flyout::{FlyoutMode, FlyoutView};
use gpui::{
    App, AppContext as _, Bounds, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, point, px, size,
};
use palette::{PaletteCommandId, PaletteMode, PaletteView};
use parking_lot::Mutex;
use settings::SettingsView;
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
    let shared_cfg = Arc::new(Mutex::new(cfg.clone()));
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

    gpui_platform::application()
        .with_assets(BordaAssets)
        .run(move |cx: &mut App| {
            assets::load_embedded_fonts(cx);
            cx.spawn(async move |cx| {
            let dock_slot: Arc<Mutex<Option<WindowHandle<DockView>>>> = Arc::new(Mutex::new(None));
            let palette_slot: Arc<Mutex<Option<WindowHandle<PaletteView>>>> =
                Arc::new(Mutex::new(None));
            let flyout_slot: Arc<Mutex<Option<WindowHandle<FlyoutView>>>> =
                Arc::new(Mutex::new(None));
            let settings_slot: Arc<Mutex<Option<WindowHandle<SettingsView>>>> =
                Arc::new(Mutex::new(None));

            // Unified reactive config fan-out: Dock, Palette, Flyout, Settings & Windows Shell!
            let on_config_changed: Arc<dyn Fn(BordaConfig, &mut App) + Send + Sync> = {
                let shared_cfg = Arc::clone(&shared_cfg);
                let dock_slot = Arc::clone(&dock_slot);
                let palette_slot = Arc::clone(&palette_slot);
                let flyout_slot = Arc::clone(&flyout_slot);
                let settings_slot = Arc::clone(&settings_slot);
                Arc::new(move |next_cfg: BordaConfig, cx: &mut App| {
                    let prev_shell_changed = {
                        let mut guard = shared_cfg.lock();
                        let changed = guard.mode != next_cfg.mode
                            || guard.edge != next_cfg.edge
                            || guard.hide_native_taskbar != next_cfg.hide_native_taskbar;
                        *guard = next_cfg.clone();
                        changed
                    };
                    if prev_shell_changed {
                        apply_native_shell(&next_cfg, dock_hwnd_val());
                    }
                    if let Some(dock_win) = *dock_slot.lock() {
                        let cfg_c = next_cfg.clone();
                        let _ = dock_win.update(cx, |dock, window, cx| {
                            dock.set_config(cfg_c, window, cx);
                        });
                    }
                    if let Some(pal_win) = *palette_slot.lock() {
                        let cfg_c = next_cfg.clone();
                        let _ = pal_win.update(cx, |palette, window, cx| {
                            palette.set_config(cfg_c, window, cx);
                        });
                    }
                    if let Some(fly_win) = *flyout_slot.lock() {
                        let cfg_c = next_cfg.clone();
                        let _ = fly_win.update(cx, |flyout, _w, cx| {
                            flyout.set_config(cfg_c, cx);
                        });
                    }
                    if let Some(set_win) = *settings_slot.lock() {
                        let cfg_c = next_cfg.clone();
                        if set_win
                            .update(cx, |settings, _w, cx| {
                                settings.set_config(cfg_c, cx);
                            })
                            .is_err()
                        {
                            *settings_slot.lock() = None;
                        }
                    }
                })
            };

            // Dedicated native SettingsWindow launcher (single instance, focuses if already open)
            let on_open_settings: Arc<dyn Fn(&mut App) + Send + Sync> = {
                let shared_cfg = Arc::clone(&shared_cfg);
                let settings_slot = Arc::clone(&settings_slot);
                let on_cfg = Arc::clone(&on_config_changed);
                Arc::new(move |cx: &mut App| {
                    if let Some(existing) = *settings_slot.lock() {
                        if existing
                            .update(cx, |_v, window, _cx| {
                                window.activate_window();
                            })
                            .is_ok()
                        {
                            return;
                        }
                        *settings_slot.lock() = None;
                    }

                    let cfg_now = shared_cfg.lock().clone();
                    let on_cfg_c = Arc::clone(&on_cfg);
                    let settings_slot_c = Arc::clone(&settings_slot);
                    let bounds = Bounds::centered(None, size(px(760.0), px(520.0)), cx);

                    cx.spawn(async move |cx| {
                        if let Ok(win) = cx
                            .open_window(
                                WindowOptions {
                                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                                    titlebar: Some(TitlebarOptions {
                                        title: Some("Configurações — Borda Native".into()),
                                        ..Default::default()
                                    }),
                                    focus: true,
                                    show: true,
                                    kind: WindowKind::Normal,
                                    is_resizable: true,
                                    ..Default::default()
                                },
                                move |_w, cx| cx.new(|_cx| SettingsView::new(cfg_now, on_cfg_c)),
                            )
                            .await
                        {
                            *settings_slot_c.lock() = Some(win);
                        }
                    })
                    .detach();
                })
            };

            // Built-in Command Palette command router
            let on_palette_command: Arc<dyn Fn(PaletteCommandId, &mut App) + Send + Sync> = {
                let shared_cfg = Arc::clone(&shared_cfg);
                let flyout_slot = Arc::clone(&flyout_slot);
                let on_cfg = Arc::clone(&on_config_changed);
                let on_set = Arc::clone(&on_open_settings);
                Arc::new(move |cmd: PaletteCommandId, cx: &mut App| match cmd {
                    PaletteCommandId::OpenSettings => on_set(cx),
                    PaletteCommandId::ToggleBarMode => {
                        let mut next = shared_cfg.lock().clone();
                        next.mode = if next.mode == BarMode::Docked {
                            BarMode::Pill
                        } else {
                            BarMode::Docked
                        };
                        let _ = config::save_config(&next);
                        on_cfg(next, cx);
                    }
                    PaletteCommandId::OpenControlCenter => {
                        if let Some(fly_win) = *flyout_slot.lock() {
                            let _ = fly_win.update(cx, |flyout, window, cx| {
                                flyout.open_mode(FlyoutMode::ControlCenter, false, window, cx);
                            });
                        }
                    }
                    PaletteCommandId::OpenCalendar => {
                        if let Some(fly_win) = *flyout_slot.lock() {
                            let _ = fly_win.update(cx, |flyout, window, cx| {
                                flyout.open_mode(FlyoutMode::Calendar, false, window, cx);
                            });
                        }
                    }
                    _ => {}
                })
            };

            // Welded monolith bridge: flattens Dock's top/bottom border & animates lateral width smoothly!
            let on_dock_welded: Arc<dyn Fn(DockFusionSpec, &mut App) + Send + Sync> = {
                let dock_slot = Arc::clone(&dock_slot);
                Arc::new(move |spec: DockFusionSpec, cx: &mut App| {
                    if let Some(dock_win) = *dock_slot.lock() {
                        let _ = dock_win.update(cx, |dock, window, cx| {
                            dock.set_welded_fusion(spec, window, cx);
                        });
                    }
                })
            };

            let on_active_panel_changed: Arc<dyn Fn(Option<ActiveDockPanel>, &mut App) + Send + Sync> =
                {
                    let dock_slot = Arc::clone(&dock_slot);
                    Arc::new(move |panel: Option<ActiveDockPanel>, cx: &mut App| {
                        if let Some(dock_win) = *dock_slot.lock() {
                            let _ = dock_win.update(cx, |dock, _w, cx| {
                                dock.set_active_panel(panel, cx);
                            });
                        }
                    })
                };

            // 1) Pre-warmed, hidden, focusable Command Palette + Clipboard window (dock-anchored initial bounds)
            let display_bounds = cx.update(|cx| {
                cx.primary_display()
                    .map(|d| d.bounds())
                    .unwrap_or_else(|| {
                        Bounds::new(point(px(0.0), px(0.0)), size(px(1920.0), px(1080.0)))
                    })
            });
            let cfg_init = shared_cfg.lock().clone();
            let pal_init_w = px(520.0);
            let pal_init_h = px(368.0);
            let palette_bounds = Bounds::new(
                point(
                    display_bounds.origin.x + (display_bounds.size.width - pal_init_w) / 2.0,
                    display_bounds.origin.y + display_bounds.size.height - pal_init_h - px(62.0),
                ),
                size(pal_init_w, pal_init_h),
            );
            let cfg_for_pal = cfg_init.clone();
            let on_welded_pal = Arc::clone(&on_dock_welded);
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
                    move |window, cx| {
                        cx.new(|cx| {
                            PaletteView::new(
                                cfg_for_pal,
                                on_palette_command,
                                on_welded_pal,
                                window,
                                cx,
                            )
                        })
                    },
                )
                .await
                .expect("failed to create PaletteWindow");
            *palette_slot.lock() = Some(palette_window);

            // 2) Pre-warmed, hidden, focusable FlyoutWindow (Control Center, Calendar, Context Menus, Previews)
            let fly_init_w = px(408.0);
            let fly_init_h = px(556.0);
            let flyout_bounds = Bounds::new(
                point(
                    display_bounds.origin.x + (display_bounds.size.width - fly_init_w) / 2.0,
                    display_bounds.origin.y + display_bounds.size.height - fly_init_h - px(62.0),
                ),
                size(fly_init_w, fly_init_h),
            );
            let cfg_for_flyout = cfg_init.clone();
            let on_cfg_fly = Arc::clone(&on_config_changed);
            let on_set_fly = Arc::clone(&on_open_settings);
            let on_fusion_fly = Arc::clone(&on_dock_welded);
            let on_panel_fly = Arc::clone(&on_active_panel_changed);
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
                        cx.new(|cx| {
                            FlyoutView::new(
                                cfg_for_flyout,
                                on_cfg_fly,
                                on_set_fly,
                                on_fusion_fly,
                                on_panel_fly,
                                window,
                                cx,
                            )
                        })
                    },
                )
                .await
                .expect("failed to create FlyoutWindow");
            *flyout_slot.lock() = Some(flyout_window);

            // 3) Permanent WS_EX_NOACTIVATE transparent OLED Dock window (starts off-screen for smooth 1s glide-in!)
            let init_w = px(480.0);
            let init_h = px(52.0);
            let dock_x = display_bounds.origin.x + (display_bounds.size.width - init_w) / 2.0;
            let dock_y = display_bounds.origin.y + display_bounds.size.height + px(2.0);

            let cfg_for_dock = cfg_init.clone();
            let on_cfg_dock = Arc::clone(&on_config_changed);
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
                            DockView::new(cfg_for_dock, flyout_window, on_cfg_dock, window, cx)
                        })
                    },
                )
                .await
                .expect("failed to create DockWindow");
            *dock_slot.lock() = Some(dock_window);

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

            // 4) Replace native Windows taskbar & start live event-driven window/intellihide watcher
            apply_native_shell(&cfg_init, dock_hwnd_val());
            start_shell_watcher(Arc::clone(&shared_cfg), event_tx);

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
