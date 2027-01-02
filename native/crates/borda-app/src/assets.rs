use gpui::{App, AssetSource, IntoElement, Result, SharedString, Styled as _, px, rgb, svg};
use std::borrow::Cow;

pub const FONT_SANS: &str = "Instrument Sans";
pub const FONT_DISPLAY: &str = "Rubik";

pub struct BordaAssets;

impl AssetSource for BordaAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let bytes: Option<&'static [u8]> = match path {
            "icons/list.svg" => Some(include_bytes!("../assets/icons/list.svg")),
            "icons/sliders-horizontal.svg" => {
                Some(include_bytes!("../assets/icons/sliders-horizontal.svg"))
            }
            "icons/magnifying-glass.svg" => {
                Some(include_bytes!("../assets/icons/magnifying-glass.svg"))
            }
            "icons/x.svg" => Some(include_bytes!("../assets/icons/x.svg")),
            "icons/app-window.svg" => Some(include_bytes!("../assets/icons/app-window.svg")),
            "icons/push-pin.svg" => Some(include_bytes!("../assets/icons/push-pin.svg")),
            "icons/push-pin-fill.svg" => Some(include_bytes!("../assets/icons/push-pin-fill.svg")),
            "icons/wifi-high.svg" => Some(include_bytes!("../assets/icons/wifi-high.svg")),
            "icons/wifi-slash.svg" => Some(include_bytes!("../assets/icons/wifi-slash.svg")),
            "icons/bluetooth.svg" => Some(include_bytes!("../assets/icons/bluetooth.svg")),
            "icons/bluetooth-slash.svg" => {
                Some(include_bytes!("../assets/icons/bluetooth-slash.svg"))
            }
            "icons/caret-down.svg" => Some(include_bytes!("../assets/icons/caret-down.svg")),
            "icons/caret-up.svg" => Some(include_bytes!("../assets/icons/caret-up.svg")),
            "icons/caret-left.svg" => Some(include_bytes!("../assets/icons/caret-left.svg")),
            "icons/caret-right.svg" => Some(include_bytes!("../assets/icons/caret-right.svg")),
            "icons/speaker-high.svg" => Some(include_bytes!("../assets/icons/speaker-high.svg")),
            "icons/speaker-low.svg" => Some(include_bytes!("../assets/icons/speaker-low.svg")),
            "icons/speaker-slash.svg" => Some(include_bytes!("../assets/icons/speaker-slash.svg")),
            "icons/headphones.svg" => Some(include_bytes!("../assets/icons/headphones.svg")),
            "icons/sun.svg" => Some(include_bytes!("../assets/icons/sun.svg")),
            "icons/cpu.svg" => Some(include_bytes!("../assets/icons/cpu.svg")),
            "icons/memory.svg" => Some(include_bytes!("../assets/icons/memory.svg")),
            "icons/arrow-down.svg" => Some(include_bytes!("../assets/icons/arrow-down.svg")),
            "icons/battery-high.svg" => Some(include_bytes!("../assets/icons/battery-high.svg")),
            "icons/battery-charging.svg" => {
                Some(include_bytes!("../assets/icons/battery-charging.svg"))
            }
            "icons/sliders.svg" => Some(include_bytes!("../assets/icons/sliders.svg")),
            "icons/power.svg" => Some(include_bytes!("../assets/icons/power.svg")),
            "icons/bell.svg" => Some(include_bytes!("../assets/icons/bell.svg")),
            "icons/trash.svg" => Some(include_bytes!("../assets/icons/trash.svg")),
            "icons/arrow-square-out.svg" => {
                Some(include_bytes!("../assets/icons/arrow-square-out.svg"))
            }
            "icons/play.svg" => Some(include_bytes!("../assets/icons/play.svg")),
            "icons/pause.svg" => Some(include_bytes!("../assets/icons/pause.svg")),
            "icons/skip-back.svg" => Some(include_bytes!("../assets/icons/skip-back.svg")),
            "icons/skip-forward.svg" => Some(include_bytes!("../assets/icons/skip-forward.svg")),
            "icons/lightning.svg" => Some(include_bytes!("../assets/icons/lightning.svg")),
            "icons/clipboard-text.svg" => {
                Some(include_bytes!("../assets/icons/clipboard-text.svg"))
            }
            _ => None,
        };
        Ok(bytes.map(Cow::Borrowed))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

pub fn load_embedded_fonts(cx: &App) {
    let fonts: Vec<Cow<'static, [u8]>> = vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/InstrumentSans-400.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/InstrumentSans-500.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/InstrumentSans-600.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/InstrumentSans-700.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Rubik-400.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Rubik-500.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Rubik-600.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Rubik-700.ttf")),
    ];
    let _ = cx.text_system().add_fonts(fonts);
}

/// Crisp GPU-rendered Phosphor SVG icon (exact match to Borda's original `@phosphor-icons/react`).
pub fn ph_icon(asset_path: &'static str, size_px: f32, color: u32) -> impl IntoElement {
    svg()
        .path(asset_path)
        .size(px(size_px))
        .flex_shrink_0()
        .text_color(rgb(color))
}
