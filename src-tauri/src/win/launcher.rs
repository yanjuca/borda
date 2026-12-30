use crate::win::com::ComGuard;
use crate::win::icons::get_icon_for_path;
use crate::win::windows::resolve_shortcut;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::PCWSTR;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, IEnumShellItems, IShellItem, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY,
    SIGDN_PARENTRELATIVEPARSING,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherApp {
    pub id: String,
    pub name: String,
    pub exe_path: String,
    pub args: Option<String>,
    pub icon_data_url: Option<String>,
    pub launch_count: u32,
    pub last_used_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct AppUsageEntry {
    count: u32,
    last_used_ms: u64,
}

#[derive(Debug, Clone)]
struct IndexedApp {
    id: String,
    name: String,
    exe_path: String,
    args: Option<String>,
}

static INDEX_CACHE: Lazy<Mutex<Option<(Instant, Vec<IndexedApp>)>>> =
    Lazy::new(|| Mutex::new(None));

static USAGE_STATS: Lazy<Mutex<HashMap<String, AppUsageEntry>>> =
    Lazy::new(|| Mutex::new(load_usage_stats()));

const INDEX_TTL: Duration = Duration::from_secs(300);

fn stats_path() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("Borda").join("launcher_stats.json")
}

fn load_usage_stats() -> HashMap<String, AppUsageEntry> {
    let path = stats_path();
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(map) = serde_json::from_str::<HashMap<String, AppUsageEntry>>(&raw) {
            return map;
        }
    }
    HashMap::new()
}

fn save_usage_stats(snapshot: &HashMap<String, AppUsageEntry>) {
    let path = stats_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(snapshot) {
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, &path);
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn record_app_usage(app_id: &str) {
    let key = app_id.trim().to_lowercase();
    if key.is_empty() {
        return;
    }
    let snapshot = {
        let mut guard = USAGE_STATS.lock();
        let entry = guard.entry(key).or_default();
        entry.count = entry.count.saturating_add(1);
        entry.last_used_ms = now_ms();
        guard.clone()
    };
    std::thread::spawn(move || {
        save_usage_stats(&snapshot);
    });
}

fn wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn expand_env_vars(raw: &str) -> String {
    if !raw.contains('%') {
        return raw.to_string();
    }
    let wide = wide_null(raw);
    unsafe {
        let needed = ExpandEnvironmentStringsW(PCWSTR(wide.as_ptr()), None);
        if needed == 0 || needed > 4096 {
            return raw.to_string();
        }
        let mut buf = vec![0u16; needed as usize];
        let written = ExpandEnvironmentStringsW(PCWSTR(wide.as_ptr()), Some(&mut buf));
        if written == 0 {
            return raw.to_string();
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }
}

fn is_junk_shortcut_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    let junk_terms = [
        "uninstall",
        "desinstalar",
        "readme",
        "leia-me",
        "help",
        "ajuda",
        "manual",
        "website",
        "web site",
        "documentation",
        "release notes",
        "license",
        "licença",
        "changelog",
        "updater",
        "repair",
        "visit ",
        "homepage",
        "home page",
        "support",
        "suporte",
        "report a bug",
    ];
    junk_terms.iter().any(|term| lower.contains(term))
}

fn is_junk_target_exe(exe_path: &str) -> bool {
    let lower = exe_path.to_lowercase();
    let file_name = Path::new(&lower)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    matches!(
        file_name,
        "msiexec.exe" | "unins000.exe" | "unins001.exe" | "uninstall.exe" | "borda.exe"
    ) || file_name.starts_with("unins")
        || file_name.contains("uninstall")
        || file_name.contains("update.exe")
}

fn scan_start_menu_dir(
    dir: &Path,
    depth: u8,
    seen_ids: &mut HashMap<String, usize>,
    out: &mut Vec<IndexedApp>,
) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            // Skip Startup folder so auto-launch helper scripts don't pollute search
            if let Some(dir_name) = path.file_name().and_then(|s| s.to_str()) {
                if dir_name.eq_ignore_ascii_case("startup")
                    || dir_name.eq_ignore_ascii_case("inicializar")
                {
                    continue;
                }
            }
            scan_start_menu_dir(&path, depth + 1, seen_ids, out);
            continue;
        }

        let is_lnk = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("lnk"))
            .unwrap_or(false);
        if !is_lnk {
            continue;
        }

        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let name = stem.trim().to_string();
        if name.is_empty() || is_junk_shortcut_name(&name) {
            continue;
        }

        let Some((raw_target, args)) = resolve_shortcut(&path) else {
            continue;
        };
        let target = expand_env_vars(&raw_target).trim().to_string();
        if target.is_empty() {
            continue;
        }

        let target_path = Path::new(&target);
        let ext = target_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        if !matches!(ext.as_str(), "exe" | "msc" | "bat" | "cmd") {
            continue;
        }
        if !target_path.exists() || is_junk_target_exe(&target) {
            continue;
        }

        // Distinguish shortcut-launched tools sharing host exe (e.g. cmd/mmc/python) when args differ
        let base_lower = target.to_lowercase();
        let host_exe = target_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        let id = if matches!(
            host_exe.as_str(),
            "mmc.exe" | "cmd.exe" | "powershell.exe" | "pwsh.exe" | "rundll32.exe"
        ) && args.is_some()
        {
            format!("{}::{}", base_lower, name.to_lowercase())
        } else {
            base_lower
        };

        if let Some(&existing_idx) = seen_ids.get(&id) {
            // Prefer the shorter, cleaner display name when multiple shortcuts target the same exe
            if name.len() < out[existing_idx].name.len() {
                out[existing_idx].name = name;
            }
        } else {
            let idx = out.len();
            seen_ids.insert(id.clone(), idx);
            out.push(IndexedApp {
                id,
                name,
                exe_path: target,
                args,
            });
        }
    }
}

fn scan_uwp_apps(
    seen_ids: &mut HashMap<String, usize>,
    seen_names: &HashSet<String>,
    out: &mut Vec<IndexedApp>,
) {
    let _com = ComGuard::init_sta();
    let folder_w = wide_null("shell:AppsFolder");

    unsafe {
        let Ok(folder): Result<IShellItem, _> =
            SHCreateItemFromParsingName(PCWSTR(folder_w.as_ptr()), None)
        else {
            return;
        };
        let Ok(enum_items): Result<IEnumShellItems, _> =
            folder.BindToHandler(None, &BHID_EnumItems)
        else {
            return;
        };

        loop {
            let mut batch: [Option<IShellItem>; 32] = Default::default();
            let mut fetched: u32 = 0;
            let hr = enum_items.Next(&mut batch, Some(&mut fetched));
            if fetched == 0 {
                break;
            }

            for slot in batch.into_iter().take(fetched as usize) {
                let Some(item) = slot else { continue };

                let display_name = item
                    .GetDisplayName(SIGDN_NORMALDISPLAY)
                    .ok()
                    .map(|pw| {
                        let s = pw.to_string().unwrap_or_default().trim().to_string();
                        CoTaskMemFree(Some(pw.0 as *const _));
                        s
                    })
                    .unwrap_or_default();

                if display_name.is_empty()
                    || is_junk_shortcut_name(&display_name)
                    || seen_names.contains(&display_name.to_lowercase())
                {
                    continue;
                }

                let parsing = item
                    .GetDisplayName(SIGDN_PARENTRELATIVEPARSING)
                    .ok()
                    .map(|pw| {
                        let s = pw.to_string().unwrap_or_default().trim().to_string();
                        CoTaskMemFree(Some(pw.0 as *const _));
                        s
                    })
                    .unwrap_or_default();

                // Focus on packaged UWP / Store apps (AUMIDs always contain '!') so Win32 apps
                // keep their exact exe_path from Start Menu shortcuts for 1:1 open-window matching.
                if !parsing.contains('!') {
                    continue;
                }

                let lower_aumid = parsing.to_lowercase();
                if lower_aumid.contains("borda") {
                    continue;
                }
                let id = format!("uwp:{}", lower_aumid);
                if seen_ids.contains_key(&id) {
                    continue;
                }

                let idx = out.len();
                seen_ids.insert(id.clone(), idx);
                out.push(IndexedApp {
                    id,
                    name: display_name,
                    exe_path: format!("shell:AppsFolder\\{}", parsing),
                    args: None,
                });
            }

            if hr.is_err() || fetched < 32 {
                break;
            }
        }
    }
}

fn build_app_index() -> Vec<IndexedApp> {
    let mut out = Vec::new();
    let mut seen_ids = HashMap::new();

    if let Ok(program_data) = std::env::var("ProgramData") {
        let common_start = PathBuf::from(program_data)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs");
        scan_start_menu_dir(&common_start, 0, &mut seen_ids, &mut out);
    }

    if let Some(roaming) = dirs::config_dir() {
        let user_start = roaming
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs");
        scan_start_menu_dir(&user_start, 0, &mut seen_ids, &mut out);
    }

    // Ensure Explorer is always searchable even if no Start Menu shortcut exists
    let explorer = r"C:\Windows\explorer.exe".to_string();
    let explorer_id = explorer.to_lowercase();
    if !seen_ids.contains_key(&explorer_id) {
        seen_ids.insert(explorer_id.clone(), out.len());
        out.push(IndexedApp {
            id: explorer_id,
            name: "Explorador de Arquivos".to_string(),
            exe_path: explorer,
            args: None,
        });
    }

    let seen_names: HashSet<String> = out.iter().map(|a| a.name.to_lowercase()).collect();
    scan_uwp_apps(&mut seen_ids, &seen_names, &mut out);

    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

pub fn prewarm_index_async() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(2));
        let indexed = build_app_index();
        // Pre-warm icons for the top 8 most-used apps so the very first Win press renders instantly
        let stats = USAGE_STATS.lock().clone();
        let mut ranked: Vec<&IndexedApp> = indexed.iter().collect();
        ranked.sort_by(|a, b| {
            let sa = stats.get(&a.id);
            let sb = stats.get(&b.id);
            sb.map(|e| e.count)
                .unwrap_or(0)
                .cmp(&sa.map(|e| e.count).unwrap_or(0))
                .then_with(|| {
                    sb.map(|e| e.last_used_ms)
                        .unwrap_or(0)
                        .cmp(&sa.map(|e| e.last_used_ms).unwrap_or(0))
                })
        });
        for app in ranked.into_iter().take(8) {
            let _ = get_icon_for_path(&app.exe_path);
        }
        *INDEX_CACHE.lock() = Some((Instant::now(), indexed));
    });
}

pub fn get_launcher_items(force_refresh: bool) -> Vec<LauncherApp> {
    let indexed = {
        let guard = INDEX_CACHE.lock();
        let fresh = !force_refresh
            && guard
                .as_ref()
                .map(|(ts, _)| ts.elapsed() < INDEX_TTL)
                .unwrap_or(false);
        if fresh {
            guard.as_ref().unwrap().1.clone()
        } else {
            drop(guard);
            let built = build_app_index();
            *INDEX_CACHE.lock() = Some((Instant::now(), built.clone()));
            built
        }
    };

    let stats = USAGE_STATS.lock().clone();

    let mut items: Vec<LauncherApp> = indexed
        .into_iter()
        .map(|app| {
            let usage = stats.get(&app.id);
            LauncherApp {
                id: app.id,
                name: app.name,
                exe_path: app.exe_path,
                args: app.args,
                icon_data_url: None,
                launch_count: usage.map(|u| u.count).unwrap_or(0),
                last_used_ms: usage.map(|u| u.last_used_ms).unwrap_or(0),
            }
        })
        .collect();

    // Sort by frequency -> recency -> alphabetical
    items.sort_by(|a, b| {
        b.launch_count
            .cmp(&a.launch_count)
            .then_with(|| b.last_used_ms.cmp(&a.last_used_ms))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    // Hydrate top 10 icons immediately so empty-query top-7 renders with zero pop-in
    for item in items.iter_mut().take(10) {
        item.icon_data_url = get_icon_for_path(&item.exe_path);
    }

    items
}

pub fn get_launcher_icon(exe_path: &str) -> Option<String> {
    get_icon_for_path(exe_path)
}
