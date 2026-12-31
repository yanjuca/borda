use borda_core::config::{self, BarMode, BordaConfig, Edge};
use borda_core::win::{clipboard, hotkeys};
use gpui::{
    App, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px, rgb,
};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    General,
    Appearance,
    Hotkeys,
}

pub struct SettingsView {
    cfg: BordaConfig,
    tab: SettingsTab,
    on_config_changed: Arc<dyn Fn(BordaConfig, &mut App) + Send + Sync>,
}

impl SettingsView {
    pub fn new(
        cfg: BordaConfig,
        on_config_changed: Arc<dyn Fn(BordaConfig, &mut App) + Send + Sync>,
    ) -> Self {
        Self {
            cfg,
            tab: SettingsTab::General,
            on_config_changed,
        }
    }

    pub fn set_config(&mut self, cfg: BordaConfig, cx: &mut Context<Self>) {
        self.cfg = cfg;
        cx.notify();
    }

    fn update_cfg(&mut self, f: impl FnOnce(&mut BordaConfig), cx: &mut Context<Self>) {
        let mut next = self.cfg.clone();
        f(&mut next);
        let _ = config::save_config(&next);
        let _ = config::apply_autostart(next.autostart);
        hotkeys::set_override_hotkeys(next.override_hotkeys);
        hotkeys::set_launcher_enabled(next.launcher_enabled);
        hotkeys::set_clipboard_enabled(next.clipboard_history_enabled);
        clipboard::set_clipboard_history_enabled(next.clipboard_history_enabled);
        self.cfg = next.clone();
        (self.on_config_changed)(next, cx);
        cx.notify();
    }

    fn render_toggle_row(
        &self,
        id: &'static str,
        title: &'static str,
        subtitle: &'static str,
        checked: bool,
        on_toggle: impl Fn(&mut Self, &gpui::ClickEvent, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(id)
            .px(px(14.0))
            .py(px(12.0))
            .rounded(px(12.0))
            .bg(rgb(0x0c0c0f))
            .hover(|s| s.bg(rgb(0x121216)))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .on_click(cx.listener(on_toggle))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(0xf4f4f5))
                            .child(title),
                    )
                    .child(div().text_xs().text_color(rgb(0x71717a)).child(subtitle)),
            )
            .child(
                div()
                    .w(px(38.0))
                    .h(px(22.0))
                    .rounded(px(99.0))
                    .p(px(3.0))
                    .bg(if checked { rgb(0xf4f4f5) } else { rgb(0x27272a) })
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .ml(px(if checked { 16.0 } else { 0.0 }))
                            .size(px(16.0))
                            .rounded(px(99.0))
                            .bg(if checked { rgb(0x050507) } else { rgb(0x71717a) }),
                    ),
            )
    }

    fn render_segmented_row<T: Copy + PartialEq + 'static>(
        &self,
        row_id: &'static str,
        title: &'static str,
        subtitle: &'static str,
        current: T,
        options: Vec<(&'static str, T)>,
        apply: impl Fn(&mut BordaConfig, T) + Clone + 'static,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .px(px(14.0))
            .py(px(12.0))
            .rounded(px(12.0))
            .bg(rgb(0x0c0c0f))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(0xf4f4f5))
                            .child(title),
                    )
                    .child(div().text_xs().text_color(rgb(0x71717a)).child(subtitle)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .p(px(3.0))
                    .rounded(px(10.0))
                    .bg(rgb(0x18181b))
                    .children(options.into_iter().enumerate().map(|(i, (label, val))| {
                        let active = current == val;
                        let apply_c = apply.clone();
                        div()
                            .id((SharedString::from(row_id), i))
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(7.0))
                            .bg(if active {
                                rgb(0xf4f4f5)
                            } else {
                                rgb(0x18181b)
                            })
                            .hover(|s| {
                                s.bg(if active {
                                    rgb(0xf4f4f5)
                                } else {
                                    rgb(0x27272a)
                                })
                            })
                            .text_xs()
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if active {
                                rgb(0x050507)
                            } else {
                                rgb(0xa1a1aa)
                            })
                            .on_click(cx.listener(move |this, _ev, _w, cx| {
                                let a = apply_c.clone();
                                this.update_cfg(move |c| a(c, val), cx);
                            }))
                            .child(label)
                    })),
            )
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = [
            (SettingsTab::General, "Geral"),
            (SettingsTab::Appearance, "Aparência"),
            (SettingsTab::Hotkeys, "Atalhos & Palette"),
        ];

        div()
            .size_full()
            .flex()
            .bg(rgb(0x050507))
            .text_color(rgb(0xf4f4f5))
            // Sidebar
            .child(
                div()
                    .w(px(196.0))
                    .h_full()
                    .p(px(14.0))
                    .bg(rgb(0x08080b))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .px(px(10.0))
                            .pb(px(10.0))
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0xfafafa))
                                    .child("Borda Native"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0x71717a))
                                    .child("GPUI • DirectX 11"),
                            ),
                    )
                    .children(tabs.into_iter().enumerate().map(|(i, (tab, label))| {
                        let active = self.tab == tab;
                        div()
                            .id(("settings-tab", i))
                            .px(px(12.0))
                            .py(px(9.0))
                            .rounded(px(10.0))
                            .bg(if active { rgb(0x18181b) } else { rgb(0x08080b) })
                            .hover(|s| s.bg(rgb(0x141418)))
                            .text_sm()
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if active {
                                rgb(0xfafafa)
                            } else {
                                rgb(0xa1a1aa)
                            })
                            .on_click(cx.listener(move |this, _ev, _w, cx| {
                                this.tab = tab;
                                cx.notify();
                            }))
                            .child(label)
                    })),
            )
            // Content Area
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .p(px(20.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(match self.tab {
                        SettingsTab::General => div()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(self.render_segmented_row(
                                "mode",
                                "Estilo da Barra",
                                "Pill flutuante compacta ou Docked de ponta a ponta",
                                self.cfg.mode,
                                vec![("Pill", BarMode::Pill), ("Docked", BarMode::Docked)],
                                |c, v| c.mode = v,
                                cx,
                            ))
                            .child(self.render_segmented_row(
                                "edge",
                                "Posição na Tela",
                                "Escolha em qual borda a dock fica ancorada",
                                self.cfg.edge,
                                vec![
                                    ("Baixo", Edge::Bottom),
                                    ("Topo", Edge::Top),
                                    ("Esq.", Edge::Left),
                                    ("Dir.", Edge::Right),
                                ],
                                |c, v| c.edge = v,
                                cx,
                            ))
                            .child(self.render_toggle_row(
                                "tgl-hide-tb",
                                "Substituir barra nativa do Windows",
                                "Oculta a taskbar padrão e expande a área útil",
                                self.cfg.hide_native_taskbar,
                                |this, _ev, _w, cx| {
                                    this.update_cfg(
                                        |c| c.hide_native_taskbar = !c.hide_native_taskbar,
                                        cx,
                                    );
                                },
                                cx,
                            ))
                            .child(self.render_toggle_row(
                                "tgl-intellihide",
                                "Intellihide (ocultar ao sobrepor)",
                                "Esconde a pill quando uma janela encosta nela",
                                self.cfg.intellihide,
                                |this, _ev, _w, cx| {
                                    this.update_cfg(|c| c.intellihide = !c.intellihide, cx);
                                },
                                cx,
                            ))
                            .child(self.render_toggle_row(
                                "tgl-fullscreen",
                                "Ocultar em tela cheia",
                                "Mantém a dock invisível sobre jogos e vídeos",
                                self.cfg.hide_in_fullscreen,
                                |this, _ev, _w, cx| {
                                    this.update_cfg(
                                        |c| c.hide_in_fullscreen = !c.hide_in_fullscreen,
                                        cx,
                                    );
                                },
                                cx,
                            ))
                            .child(self.render_toggle_row(
                                "tgl-autostart",
                                "Iniciar com o Windows",
                                "Abre o Borda automaticamente no login",
                                self.cfg.autostart,
                                |this, _ev, _w, cx| {
                                    this.update_cfg(|c| c.autostart = !c.autostart, cx);
                                },
                                cx,
                            ))
                            .into_any_element(),
                        SettingsTab::Appearance => {
                            let mag_bucket = if self.cfg.magnification < 0.1 {
                                0
                            } else if self.cfg.magnification < 0.5 {
                                35
                            } else if self.cfg.magnification < 0.85 {
                                70
                            } else {
                                100
                            };
                            let rad_bucket = if self.cfg.corner_radius <= 12 {
                                10
                            } else if self.cfg.corner_radius <= 18 {
                                16
                            } else {
                                22
                            };
                            let margin_bucket = if self.cfg.floating_margin <= 7 {
                                6
                            } else if self.cfg.floating_margin <= 13 {
                                10
                            } else {
                                16
                            };

                            div()
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(self.render_segmented_row(
                                    "mag",
                                    "Magnificação Elástica (GPU)",
                                    "Aumenta suavemente os ícones sob o cursor",
                                    mag_bucket,
                                    vec![("Off", 0), ("35%", 35), ("70%", 70), ("100%", 100)],
                                    |c, v| c.magnification = (v as f32) / 100.0,
                                    cx,
                                ))
                                .child(self.render_segmented_row(
                                    "rad",
                                    "Arredondamento da Pill",
                                    "Raio dos cantos externos da dock flutuante",
                                    rad_bucket,
                                    vec![("10px", 10), ("16px", 16), ("22px", 22)],
                                    |c, v| c.corner_radius = v,
                                    cx,
                                ))
                                .child(self.render_segmented_row(
                                    "margin",
                                    "Margem Flutuante",
                                    "Distância entre a pill e a borda do monitor",
                                    margin_bucket,
                                    vec![("6px", 6), ("10px", 10), ("16px", 16)],
                                    |c, v| c.floating_margin = v,
                                    cx,
                                ))
                                .child(self.render_toggle_row(
                                    "tgl-24h",
                                    "Relógio 24 horas",
                                    "Alterna entre formato 24h e AM/PM",
                                    self.cfg.clock_24h,
                                    |this, _ev, _w, cx| {
                                        this.update_cfg(|c| c.clock_24h = !c.clock_24h, cx);
                                    },
                                    cx,
                                ))
                                .into_any_element()
                        }
                        SettingsTab::Hotkeys => {
                            let is_floating = self.cfg.launcher_mode != "welded";
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(self.render_toggle_row(
                                    "tgl-launcher",
                                    "Command Palette na tecla Win",
                                    "Substitui o toque isolado da tecla Windows",
                                    self.cfg.launcher_enabled,
                                    |this, _ev, _w, cx| {
                                        this.update_cfg(
                                            |c| c.launcher_enabled = !c.launcher_enabled,
                                            cx,
                                        );
                                    },
                                    cx,
                                ))
                                .child(self.render_segmented_row(
                                    "palette-mode",
                                    "Posição da Command Palette",
                                    "Flutuante no centro da tela ou ancorada acima da dock",
                                    is_floating,
                                    vec![("Flutuante", true), ("Ancorada", false)],
                                    |c, fl| {
                                        c.launcher_mode = if fl {
                                            "floating".to_string()
                                        } else {
                                            "welded".to_string()
                                        };
                                    },
                                    cx,
                                ))
                                .child(self.render_toggle_row(
                                    "tgl-clip",
                                    "Histórico do Clipboard (Win+V)",
                                    "Substitui o histórico nativo do Windows",
                                    self.cfg.clipboard_history_enabled,
                                    |this, _ev, _w, cx| {
                                        this.update_cfg(
                                            |c| {
                                                c.clipboard_history_enabled =
                                                    !c.clipboard_history_enabled
                                            },
                                            cx,
                                        );
                                    },
                                    cx,
                                ))
                                .child(self.render_toggle_row(
                                    "tgl-override",
                                    "Atalhos Win+A, Win+N e Win+1..9",
                                    "Control Center, Notificações e apps rápidos da dock",
                                    self.cfg.override_hotkeys,
                                    |this, _ev, _w, cx| {
                                        this.update_cfg(
                                            |c| c.override_hotkeys = !c.override_hotkeys,
                                            cx,
                                        );
                                    },
                                    cx,
                                ))
                                .into_any_element()
                        }
                    }),
            )
    }
}
