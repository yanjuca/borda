use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BarMode {
    Pill,
    Docked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PillScale {
    Compact,
    Normal,
    Comfortable,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PinnedApp {
    pub id: String,
    pub name: String,
    pub exe_path: String,
    #[serde(default)]
    pub args: Option<String>,
    #[serde(default)]
    pub icon_data_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BordaConfig {
    pub edge: Edge,
    pub mode: BarMode,
    pub intellihide: bool,
    pub hide_in_fullscreen: bool,
    pub hide_native_taskbar: bool,
    pub magnification: f32,
    pub pill_scale: PillScale,
    pub autostart: bool,
    pub override_hotkeys: bool,
    pub pinned_apps: Vec<PinnedApp>,

    // Appearance & Noctalia-inspired customization
    pub theme_preset: String,
    pub accent_color: String,
    pub surface_opacity: f32,
    pub corner_radius: u32,
    pub floating_margin: u32,
    pub show_clock_date: bool,
    pub clock_24h: bool,
    pub show_clock_seconds: bool,
    pub swap_bar_ends: bool,
    pub indicator_style: String,
    pub hover_preview_delay_ms: u32,
    pub control_center_tabs: String,
    pub panel_layout: String,
    pub cc_show_brightness: bool,
    pub cc_show_bluetooth: bool,
    pub cc_show_battery: bool,
    pub cc_show_telemetry: bool,
    pub cc_show_power: bool,
    pub check_updates_on_startup: bool,
    pub launcher_enabled: bool,
    pub launcher_mode: String,
    pub clipboard_history_enabled: bool,
}

impl Default for BordaConfig {
    fn default() -> Self {
        Self {
            edge: Edge::Bottom,
            mode: BarMode::Pill,
            intellihide: true,
            hide_in_fullscreen: true,
            hide_native_taskbar: true,
            magnification: 0.35,
            pill_scale: PillScale::Compact,
            autostart: true,
            override_hotkeys: true,
            pinned_apps: Vec::new(),

            theme_preset: "abyss".to_string(),
            accent_color: "#38bdf8".to_string(),
            surface_opacity: 1.0,
            corner_radius: 16,
            floating_margin: 10,
            show_clock_date: false,
            clock_24h: true,
            show_clock_seconds: false,
            swap_bar_ends: true,
            indicator_style: "pill".to_string(),
            hover_preview_delay_ms: 500,
            control_center_tabs: "compact".to_string(),
            panel_layout: "auto".to_string(),
            cc_show_brightness: true,
            cc_show_bluetooth: true,
            cc_show_battery: true,
            cc_show_telemetry: true,
            cc_show_power: true,
            check_updates_on_startup: true,
            launcher_enabled: true,
            launcher_mode: "welded".to_string(),
            clipboard_history_enabled: true,
        }
    }
}

pub fn config_path() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("Borda").join("config.json")
}

fn dedupe_pins(pins: &mut Vec<PinnedApp>) {
    let mut seen = HashSet::new();
    pins.retain(|p| seen.insert(p.id.to_lowercase()));
}

pub fn hydrate_pin_icons(cfg: &mut BordaConfig) {
    dedupe_pins(&mut cfg.pinned_apps);
    for pin in &mut cfg.pinned_apps {
        if pin.icon_data_url.is_none() {
            pin.icon_data_url = crate::win::icons::get_icon_for_path(&pin.exe_path);
        }
    }
}

pub fn load_or_create_config() -> BordaConfig {
    let path = config_path();
    if path.exists() {
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<BordaConfig>(&raw) {
                hydrate_pin_icons(&mut cfg);
                return cfg;
            }
        }
    }

    let mut cfg = BordaConfig::default();
    cfg.pinned_apps = seed_pinned_apps_from_windows();
    let _ = save_config(&cfg);
    cfg
}

pub fn save_config(cfg: &BordaConfig) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut to_save = cfg.clone();
    dedupe_pins(&mut to_save.pinned_apps);
    for pin in &mut to_save.pinned_apps {
        pin.icon_data_url = None;
    }
    let json = serde_json::to_string_pretty(&to_save).map_err(|e| e.to_string())?;

    // Atomic write via temp file + rename so interrupted writes never corrupt config.json
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(())
}

fn seed_pinned_apps_from_windows() -> Vec<PinnedApp> {
    let mut pins = Vec::new();
    let mut seen = HashSet::new();

    if let Some(roaming) = dirs::config_dir() {
        let taskbar_pins_dir = roaming
            .join("Microsoft")
            .join("Internet Explorer")
            .join("Quick Launch")
            .join("User Pinned")
            .join("TaskBar");

        if let Ok(entries) = fs::read_dir(&taskbar_pins_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("lnk"))
                    .unwrap_or(false)
                {
                    if let Some((target, args)) = crate::win::windows::resolve_shortcut(&p) {
                        let id = target.to_lowercase();
                        if !target.is_empty() && seen.insert(id.clone()) {
                            let name = p
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or("App")
                                .to_string();
                            let icon_data_url = crate::win::icons::get_icon_for_path(&target);
                            pins.push(PinnedApp {
                                id,
                                name,
                                exe_path: target,
                                args,
                                icon_data_url,
                            });
                        }
                    }
                }
            }
        }
    }

    if pins.is_empty() {
        let explorer = r"C:\Windows\explorer.exe".to_string();
        pins.push(PinnedApp {
            id: explorer.to_lowercase(),
            name: "Explorador de Arquivos".to_string(),
            icon_data_url: crate::win::icons::get_icon_for_path(&explorer),
            exe_path: explorer,
            args: None,
        });
    }

    pins
}

pub fn apply_autostart(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::System::Registry::{
            RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
            KEY_SET_VALUE, REG_SZ,
        };

        let subkey: Vec<u16> = OsStr::new(r"Software\Microsoft\Windows\CurrentVersion\Run")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let value_name: Vec<u16> = OsStr::new("Borda")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let mut hkey = HKEY::default();
            let status = RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                0,
                KEY_SET_VALUE,
                &mut hkey,
            );
            if status.is_err() {
                return Err(format!("Falha ao abrir registro de autostart: {:?}", status));
            }

            let res = if enabled {
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                let cmd = format!("\"{}\"", exe.to_string_lossy());
                let wide: Vec<u16> = OsStr::new(&cmd)
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let bytes =
                    std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                RegSetValueExW(hkey, PCWSTR(value_name.as_ptr()), 0, REG_SZ, Some(bytes))
            } else {
                let _ = RegDeleteValueW(hkey, PCWSTR(value_name.as_ptr()));
                windows::Win32::Foundation::ERROR_SUCCESS
            };

            let _ = RegCloseKey(hkey);
            if res.is_err() {
                return Err(format!("Falha ao salvar autostart: {:?}", res));
            }
        }
    }
    Ok(())
}
