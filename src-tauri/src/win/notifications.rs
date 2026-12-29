use crate::win::com::run_winrt_mta;
use crate::win::icons::get_icon_for_hwnd;
use crate::win::shell_hook::{clear_hwnd_flashing, get_flashing_hwnds};
use crate::win::windows::{focus_window, get_process_exe_path};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{GetWindowTextW, GetWindowThreadProcessId, IsWindow};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationItem {
    pub id: String,
    pub source: String, // "toast" | "alert"
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub hwnd: Option<u64>,
    pub toast_id: Option<u32>,
    pub icon_data_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationsState {
    pub items: Vec<NotificationItem>,
    pub toast_access_granted: bool,
}

static DISMISSED_IDS: Lazy<Mutex<HashSet<String>>> = Lazy::new(|| Mutex::new(HashSet::new()));

fn read_window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

fn read_winrt_toasts_mta() -> (bool, Vec<NotificationItem>) {
    let Ok(listener) = UserNotificationListener::Current() else {
        return (false, Vec::new());
    };
    let access = listener
        .GetAccessStatus()
        .unwrap_or(UserNotificationListenerAccessStatus::Unspecified);
    if access != UserNotificationListenerAccessStatus::Allowed {
        return (false, Vec::new());
    }

    let Ok(op) = listener.GetNotificationsAsync(NotificationKinds::Toast) else {
        return (true, Vec::new());
    };
    let Ok(list) = op.get() else {
        return (true, Vec::new());
    };

    let mut out = Vec::new();
    let count = list.Size().unwrap_or(0);
    for i in 0..count {
        let Ok(notif) = list.GetAt(i) else { continue };
        let toast_id = notif.Id().unwrap_or(0);
        let id = format!("toast:{}", toast_id);
        if DISMISSED_IDS.lock().contains(&id) {
            continue;
        }

        let app_name = notif
            .AppInfo()
            .and_then(|a| a.DisplayInfo())
            .and_then(|d| d.DisplayName())
            .map(|s| s.to_string())
            .unwrap_or_else(|_| "Windows".to_string());

        let mut lines = Vec::new();
        if let Ok(inner) = notif.Notification() {
            if let Ok(visual) = inner.Visual() {
                if let Ok(binding_name) = KnownNotificationBindings::ToastGeneric() {
                    if let Ok(binding) = visual.GetBinding(&binding_name) {
                        if let Ok(texts) = binding.GetTextElements() {
                            let tcount = texts.Size().unwrap_or(0);
                            for j in 0..tcount {
                                if let Ok(el) = texts.GetAt(j) {
                                    if let Ok(s) = el.Text() {
                                        let text = s.to_string();
                                        if !text.trim().is_empty() {
                                            lines.push(text);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let title = lines.first().cloned().unwrap_or_else(|| app_name.clone());
        let body = if lines.len() > 1 {
            lines[1..].join(" ")
        } else {
            String::new()
        };

        out.push(NotificationItem {
            id,
            source: "toast".to_string(),
            app_name,
            title,
            body,
            hwnd: None,
            toast_id: Some(toast_id),
            icon_data_url: None,
        });
    }

    (true, out)
}

pub fn get_notifications() -> NotificationsState {
    let (toast_access_granted, mut items) =
        run_winrt_mta(900, read_winrt_toasts_mta).unwrap_or((false, Vec::new()));

    // Merge real-time flashing/urgent application alerts (HSHELL_FLASH)
    for hwnd_val in get_flashing_hwnds() {
        let hwnd = HWND(hwnd_val as *mut std::ffi::c_void);
        if !unsafe { IsWindow(hwnd).as_bool() } {
            clear_hwnd_flashing(hwnd_val);
            continue;
        }
        let id = format!("flash:{}", hwnd_val);
        let title = read_window_title(hwnd);
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        let exe = get_process_exe_path(pid);
        let app_name = std::path::Path::new(&exe)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Aplicativo")
            .to_string();
        let icon = get_icon_for_hwnd(hwnd, &exe);

        items.push(NotificationItem {
            id,
            source: "alert".to_string(),
            app_name,
            title: if title.is_empty() {
                "Requer atenção".to_string()
            } else {
                title
            },
            body: "Solicitando atenção na barra".to_string(),
            hwnd: Some(hwnd_val),
            toast_id: None,
            icon_data_url: icon,
        });
    }

    NotificationsState {
        items,
        toast_access_granted,
    }
}

pub fn dismiss_notification(id: &str, hwnd: Option<u64>, toast_id: Option<u32>) {
    if let Some(h) = hwnd {
        clear_hwnd_flashing(h);
        return;
    }
    if let Some(tid) = toast_id {
        let _ = run_winrt_mta(600, move || {
            if let Ok(listener) = UserNotificationListener::Current() {
                let _ = listener.RemoveNotification(tid);
            }
        });
    }
    DISMISSED_IDS.lock().insert(id.to_string());
}

pub fn activate_notification(id: &str, hwnd: Option<u64>, toast_id: Option<u32>) {
    if let Some(h) = hwnd {
        clear_hwnd_flashing(h);
        focus_window(h);
        return;
    }
    dismiss_notification(id, None, toast_id);
}

pub fn clear_all_notifications() {
    for h in get_flashing_hwnds() {
        clear_hwnd_flashing(h);
    }
    let _ = run_winrt_mta(600, || {
        if let Ok(listener) = UserNotificationListener::Current() {
            let _ = listener.ClearNotifications();
        }
    });
}
