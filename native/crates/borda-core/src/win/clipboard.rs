use base64::Engine;
use image::{ImageBuffer, ImageFormat, Rgba};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::fs;
use std::io::Cursor;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use crate::events::{CoreEvent, EventSender};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_BITFIELDS, BI_RGB};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
    RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
    VK_CONTROL,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
    TranslateMessage, HWND_MESSAGE, MSG, WNDCLASSW,
};

const WM_CLIPBOARDUPDATE: u32 = 0x031D;
const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_DIBV5: u32 = 17;
const MAX_HISTORY_ITEMS: usize = 50;
const MAX_IMAGE_ITEMS: usize = 16;
const MAX_TEXT_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardItem {
    pub id: String,
    pub kind: String, // "text" | "image"
    pub text: Option<String>,
    pub preview: String,
    pub image_thumb_data_url: Option<String>,
    pub image_width: Option<u32>,
    pub image_height: Option<u32>,
    pub pinned: bool,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredEntry {
    item: ClipboardItem,
    #[serde(skip)]
    dib_bytes: Option<Vec<u8>>,
    #[serde(default)]
    image_file: Option<String>,
}

static HISTORY: Lazy<Mutex<Vec<StoredEntry>>> = Lazy::new(|| Mutex::new(load_persisted_history()));
static CLIPBOARD_EVENTS: Lazy<Mutex<Option<EventSender>>> = Lazy::new(|| Mutex::new(None));
static LISTENER_STARTED: AtomicBool = AtomicBool::new(false);
static HISTORY_ENABLED: AtomicBool = AtomicBool::new(true);
static SUPPRESS_SELF_CAPTURE: AtomicBool = AtomicBool::new(false);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub fn set_clipboard_history_enabled(enabled: bool) {
    HISTORY_ENABLED.store(enabled, Ordering::SeqCst);
}

fn wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn history_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Borda")
}

fn history_file_path() -> PathBuf {
    history_dir().join("clipboard_history.json")
}

fn images_dir() -> PathBuf {
    history_dir().join("clipboard_images")
}

fn load_persisted_history() -> Vec<StoredEntry> {
    let path = history_file_path();
    let Ok(raw) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(mut entries) = serde_json::from_str::<Vec<StoredEntry>>(&raw) else {
        return Vec::new();
    };
    let img_dir = images_dir();
    entries.retain_mut(|e| {
        if e.item.kind == "image" {
            if let Some(fname) = &e.image_file {
                let p = img_dir.join(fname);
                if let Ok(bytes) = fs::read(&p) {
                    e.dib_bytes = Some(bytes);
                    return true;
                }
            }
            return false;
        }
        true
    });
    entries
}

fn persist_history_async(snapshot: Vec<StoredEntry>) {
    std::thread::spawn(move || {
        let dir = history_dir();
        let _ = fs::create_dir_all(&dir);
        let img_dir = images_dir();
        let _ = fs::create_dir_all(&img_dir);

        // Persist pinned items + up to 25 recent items so history survives restarts cleanly
        let to_save: Vec<StoredEntry> = snapshot
            .into_iter()
            .filter(|e| e.item.pinned || e.item.kind == "text")
            .take(35)
            .collect();

        // Save DIB payload for any pinned image not yet on disk
        let mut kept_files = std::collections::HashSet::new();
        let mut final_list = Vec::with_capacity(to_save.len());
        for mut entry in to_save {
            if entry.item.kind == "image" {
                let fname = entry
                    .image_file
                    .clone()
                    .unwrap_or_else(|| format!("{}.dib", entry.item.id));
                let full_path = img_dir.join(&fname);
                if !full_path.exists() {
                    if let Some(bytes) = &entry.dib_bytes {
                        let _ = fs::write(&full_path, bytes);
                    }
                }
                kept_files.insert(fname.clone());
                entry.image_file = Some(fname);
            }
            final_list.push(entry);
        }

        // Prune orphaned image files
        if let Ok(dir_entries) = fs::read_dir(&img_dir) {
            for de in dir_entries.flatten() {
                if let Some(name) = de.file_name().to_str() {
                    if !kept_files.contains(name) {
                        let _ = fs::remove_file(de.path());
                    }
                }
            }
        }

        if let Ok(json) = serde_json::to_string_pretty(&final_list) {
            let path = history_file_path();
            let tmp = path.with_extension("json.tmp");
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
    });
}

fn emit_history_updated(items: &[ClipboardItem]) {
    if let Some(tx) = CLIPBOARD_EVENTS.lock().as_ref() {
        let _ = tx.try_send(CoreEvent::ClipboardUpdated(items.to_vec()));
    }
}

fn sort_and_trim(entries: &mut Vec<StoredEntry>) {
    entries.sort_by(|a, b| {
        b.item
            .pinned
            .cmp(&a.item.pinned)
            .then_with(|| b.item.timestamp_ms.cmp(&a.item.timestamp_ms))
    });

    // Keep all pinned items + cap unpinned items and total unpinned images
    let mut unpinned_count = 0usize;
    let mut unpinned_images = 0usize;
    entries.retain(|e| {
        if e.item.pinned {
            return true;
        }
        if e.item.kind == "image" {
            unpinned_images += 1;
            if unpinned_images > MAX_IMAGE_ITEMS {
                return false;
            }
        }
        unpinned_count += 1;
        unpinned_count <= MAX_HISTORY_ITEMS
    });
}

fn make_text_preview(text: &str) -> String {
    let trimmed = text.trim();
    let mut out = String::new();
    for ch in trimmed.chars().take(240) {
        out.push(ch);
    }
    out
}

/// Checks Microsoft's standard sensitive-content clipboard formats set by password managers
/// (Bitwarden, 1Password, KeePass, Windows Hello, etc.) so secrets are NEVER recorded.
unsafe fn is_excluded_from_history() -> bool {
    let exclude_fmt = RegisterClipboardFormatW(PCWSTR(
        wide_null("ExcludeClipboardContentFromMonitorProcessing").as_ptr(),
    ));
    if exclude_fmt != 0 && IsClipboardFormatAvailable(exclude_fmt).is_ok() {
        return true;
    }

    let can_include_fmt = RegisterClipboardFormatW(PCWSTR(
        wide_null("CanIncludeInClipboardHistory").as_ptr(),
    ));
    if can_include_fmt != 0 && IsClipboardFormatAvailable(can_include_fmt).is_ok() {
        if let Ok(handle) = GetClipboardData(can_include_fmt) {
            let hglobal = HGLOBAL(handle.0);
            let ptr = GlobalLock(hglobal) as *const u32;
            if !ptr.is_null() {
                let allowed = *ptr != 0;
                let _ = GlobalUnlock(hglobal);
                if !allowed {
                    return true;
                }
            }
        }
    }

    false
}

unsafe fn read_clipboard_text() -> Option<String> {
    if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() {
        return None;
    }
    let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
    let hglobal = HGLOBAL(handle.0);
    let byte_len = GlobalSize(hglobal);
    if byte_len < 2 || byte_len > MAX_TEXT_BYTES * 2 {
        return None;
    }
    let ptr = GlobalLock(hglobal) as *const u16;
    if ptr.is_null() {
        return None;
    }
    let max_u16 = byte_len / 2;
    let slice = std::slice::from_raw_parts(ptr, max_u16);
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let text = String::from_utf16_lossy(&slice[..end]);
    let _ = GlobalUnlock(hglobal);

    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

/// Decodes a Windows CF_DIB payload (24bpp or 32bpp BI_RGB / BI_BITFIELDS) into a compact PNG thumbnail.
fn dib_to_thumb_png(dib: &[u8]) -> Option<(u32, u32, String)> {
    if dib.len() < std::mem::size_of::<BITMAPINFOHEADER>() {
        return None;
    }
    let hdr = unsafe { &*(dib.as_ptr() as *const BITMAPINFOHEADER) };
    let hdr_size = hdr.biSize as usize;
    if hdr_size < std::mem::size_of::<BITMAPINFOHEADER>() || hdr_size > dib.len() {
        return None;
    }
    let w = hdr.biWidth;
    let raw_h = hdr.biHeight;
    let h = raw_h.unsigned_abs();
    let top_down = raw_h < 0;
    if w <= 0 || h == 0 || w > 8192 || h > 8192 {
        return None;
    }
    let w_u = w as u32;
    let bpp = hdr.biBitCount;
    let comp = hdr.biCompression;
    if !(bpp == 32 || bpp == 24) || !(comp == BI_RGB.0 || comp == BI_BITFIELDS.0) {
        return None;
    }

    let palette_bytes = if comp == BI_BITFIELDS.0 && hdr_size == 40 {
        12usize
    } else {
        (hdr.biClrUsed as usize) * 4
    };
    let pixel_offset = hdr_size + palette_bytes;
    if pixel_offset >= dib.len() {
        return None;
    }

    let bytes_per_pixel = (bpp / 8) as usize;
    let stride = ((w_u as usize * bytes_per_pixel + 3) / 4) * 4;
    let needed = stride.checked_mul(h as usize)?;
    if pixel_offset + needed > dib.len() {
        return None;
    }

    let src = &dib[pixel_offset..pixel_offset + needed];
    let mut rgba = vec![0u8; (w_u as usize) * (h as usize) * 4];
    for row in 0..(h as usize) {
        let src_row = if top_down { row } else { (h as usize) - 1 - row };
        let src_line = &src[src_row * stride..src_row * stride + (w_u as usize) * bytes_per_pixel];
        let dst_line = &mut rgba[row * (w_u as usize) * 4..(row + 1) * (w_u as usize) * 4];
        if bpp == 32 {
            for x in 0..(w_u as usize) {
                dst_line[x * 4] = src_line[x * 4 + 2];
                dst_line[x * 4 + 1] = src_line[x * 4 + 1];
                dst_line[x * 4 + 2] = src_line[x * 4];
                dst_line[x * 4 + 3] = 255;
            }
        } else {
            for x in 0..(w_u as usize) {
                dst_line[x * 4] = src_line[x * 3 + 2];
                dst_line[x * 4 + 1] = src_line[x * 3 + 1];
                dst_line[x * 4 + 2] = src_line[x * 3];
                dst_line[x * 4 + 3] = 255;
            }
        }
    }

    let img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_raw(w_u, h, rgba)?;
    let max_w: f32 = 320.0;
    let max_h: f32 = 160.0;
    let ratio = (max_w / w_u as f32).min(max_h / h as f32).min(1.0);
    let dst_w = ((w_u as f32) * ratio).round().max(1.0) as u32;
    let dst_h = ((h as f32) * ratio).round().max(1.0) as u32;

    let thumb = if dst_w != w_u || dst_h != h {
        image::imageops::resize(&img, dst_w, dst_h, image::imageops::FilterType::Triangle)
    } else {
        img
    };

    let mut png_bytes = Cursor::new(Vec::new());
    thumb.write_to(&mut png_bytes, ImageFormat::Png).ok()?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(png_bytes.into_inner());
    Some((w_u, h, format!("data:image/png;base64,{}", encoded)))
}

unsafe fn read_clipboard_dib() -> Option<Vec<u8>> {
    // Support both CF_DIB and CF_DIBV5 (used by Windows 11 Snipping Tool / Win+Shift+S!)
    let fmt = if IsClipboardFormatAvailable(CF_DIB).is_ok() {
        CF_DIB
    } else if IsClipboardFormatAvailable(CF_DIBV5).is_ok() {
        CF_DIBV5
    } else {
        return None;
    };
    let handle = GetClipboardData(fmt).ok()?;
    let hglobal = HGLOBAL(handle.0);
    let byte_len = GlobalSize(hglobal);
    // Cap at 32 MB raw DIB so huge uncompressed images never bloat RAM
    if byte_len < 40 || byte_len > 32 * 1024 * 1024 {
        return None;
    }
    let ptr = GlobalLock(hglobal) as *const u8;
    if ptr.is_null() {
        return None;
    }
    let bytes = std::slice::from_raw_parts(ptr, byte_len).to_vec();
    let _ = GlobalUnlock(hglobal);
    Some(bytes)
}

fn capture_current_clipboard() {
    if !HISTORY_ENABLED.load(Ordering::Relaxed) || SUPPRESS_SELF_CAPTURE.load(Ordering::Relaxed) {
        return;
    }

    // Retry briefly in case the source app still holds the clipboard open for a few ms
    let mut captured_text: Option<String> = None;
    let mut captured_dib: Option<Vec<u8>> = None;

    for _ in 0..4 {
        let opened = unsafe { OpenClipboard(HWND::default()).is_ok() };
        if opened {
            unsafe {
                if !is_excluded_from_history() {
                    captured_text = read_clipboard_text();
                    if captured_text.is_none() {
                        captured_dib = read_clipboard_dib();
                    }
                }
                let _ = CloseClipboard();
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }

    let ts = now_ms();
    let seq = NEXT_ID.fetch_add(1, Ordering::Relaxed);

    if let Some(text) = captured_text {
        let preview = make_text_preview(&text);
        let (items, snapshot) = {
            let mut guard = HISTORY.lock();
            if let Some(existing) = guard
                .iter_mut()
                .find(|e| e.item.kind == "text" && e.item.text.as_deref() == Some(text.as_str()))
            {
                existing.item.timestamp_ms = ts;
            } else {
                guard.push(StoredEntry {
                    item: ClipboardItem {
                        id: format!("cb-{}-{}", ts, seq),
                        kind: "text".to_string(),
                        text: Some(text),
                        preview,
                        image_thumb_data_url: None,
                        image_width: None,
                        image_height: None,
                        pinned: false,
                        timestamp_ms: ts,
                    },
                    dib_bytes: None,
                    image_file: None,
                });
            }
            sort_and_trim(&mut guard);
            let items: Vec<ClipboardItem> = guard.iter().map(|e| e.item.clone()).collect();
            (items, guard.clone())
        };
        emit_history_updated(&items);
        persist_history_async(snapshot);
    } else if let Some(dib) = captured_dib {
        if let Some((w, h, thumb_url)) = dib_to_thumb_png(&dib) {
            let preview = format!("Imagem · {} × {}", w, h);
            let (items, snapshot) = {
                let mut guard = HISTORY.lock();
                if let Some(existing) = guard.iter_mut().find(|e| {
                    e.item.kind == "image"
                        && e.dib_bytes.as_deref() == Some(dib.as_slice())
                }) {
                    existing.item.timestamp_ms = ts;
                } else {
                    guard.push(StoredEntry {
                        item: ClipboardItem {
                            id: format!("cb-{}-{}", ts, seq),
                            kind: "image".to_string(),
                            text: None,
                            preview,
                            image_thumb_data_url: Some(thumb_url),
                            image_width: Some(w),
                            image_height: Some(h),
                            pinned: false,
                            timestamp_ms: ts,
                        },
                        dib_bytes: Some(dib),
                        image_file: None,
                    });
                }
                sort_and_trim(&mut guard);
                let items: Vec<ClipboardItem> = guard.iter().map(|e| e.item.clone()).collect();
                (items, guard.clone())
            };
            emit_history_updated(&items);
            persist_history_async(snapshot);
        }
    }
}

unsafe extern "system" fn clipboard_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CLIPBOARDUPDATE {
        capture_current_clipboard();
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub fn start_clipboard_listener(events: EventSender, enabled: bool) {
    *CLIPBOARD_EVENTS.lock() = Some(events);
    HISTORY_ENABLED.store(enabled, Ordering::SeqCst);
    if LISTENER_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }

    std::thread::spawn(|| unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        let cls_name = wide_null("BordaClipboardListenerClass");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(clipboard_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(cls_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let Ok(hwnd) = CreateWindowExW(
            Default::default(),
            PCWSTR(cls_name.as_ptr()),
            PCWSTR::null(),
            Default::default(),
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            None,
            hinstance,
            None,
        ) else {
            return;
        };

        let _ = AddClipboardFormatListener(hwnd);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = RemoveClipboardFormatListener(hwnd);
    });
}

pub fn get_clipboard_history() -> Vec<ClipboardItem> {
    HISTORY.lock().iter().map(|e| e.item.clone()).collect()
}

pub fn toggle_pin_clipboard_item(id: &str) -> Vec<ClipboardItem> {
    let (items, snapshot) = {
        let mut guard = HISTORY.lock();
        if let Some(entry) = guard.iter_mut().find(|e| e.item.id == id) {
            entry.item.pinned = !entry.item.pinned;
        }
        sort_and_trim(&mut guard);
        let items: Vec<ClipboardItem> = guard.iter().map(|e| e.item.clone()).collect();
        (items, guard.clone())
    };
    emit_history_updated(&items);
    persist_history_async(snapshot);
    items
}

pub fn delete_clipboard_item(id: &str) -> Vec<ClipboardItem> {
    let (items, snapshot) = {
        let mut guard = HISTORY.lock();
        guard.retain(|e| e.item.id != id);
        let items: Vec<ClipboardItem> = guard.iter().map(|e| e.item.clone()).collect();
        (items, guard.clone())
    };
    emit_history_updated(&items);
    persist_history_async(snapshot);
    items
}

pub fn clear_clipboard_history() -> Vec<ClipboardItem> {
    let (items, snapshot) = {
        let mut guard = HISTORY.lock();
        guard.retain(|e| e.item.pinned);
        let items: Vec<ClipboardItem> = guard.iter().map(|e| e.item.clone()).collect();
        (items, guard.clone())
    };
    emit_history_updated(&items);
    persist_history_async(snapshot);
    items
}

fn write_bytes_to_clipboard(format: u32, raw_bytes: &[u8]) -> Result<(), String> {
    SUPPRESS_SELF_CAPTURE.store(true, Ordering::SeqCst);
    let result = (|| unsafe {
        let mut opened = false;
        for _ in 0..5 {
            if OpenClipboard(HWND::default()).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(12));
        }
        if !opened {
            return Err("Clipboard ocupado por outro aplicativo".to_string());
        }
        let _ = EmptyClipboard();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, raw_bytes.len())
            .map_err(|e| format!("Falha ao alocar memória do clipboard: {}", e))?;
        let dst = GlobalLock(hmem) as *mut u8;
        if dst.is_null() {
            let _ = CloseClipboard();
            return Err("Falha ao travar memória do clipboard".to_string());
        }
        std::ptr::copy_nonoverlapping(raw_bytes.as_ptr(), dst, raw_bytes.len());
        let _ = GlobalUnlock(hmem);
        let res = SetClipboardData(format, HANDLE(hmem.0));
        let _ = CloseClipboard();
        res.map(|_| ())
            .map_err(|e| format!("Falha ao gravar no clipboard: {}", e))
    })();

    // Keep suppression active briefly so our own WM_CLIPBOARDUPDATE doesn't duplicate/re-capture
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(150));
        SUPPRESS_SELF_CAPTURE.store(false, Ordering::SeqCst);
    });

    result
}

pub fn paste_clipboard_item(id: &str, auto_paste: bool) -> Result<(), String> {
    let target = {
        let mut guard = HISTORY.lock();
        let found = guard.iter_mut().find(|e| e.item.id == id).cloned();
        if let Some(entry) = guard.iter_mut().find(|e| e.item.id == id) {
            entry.item.timestamp_ms = now_ms();
        }
        sort_and_trim(&mut guard);
        let items: Vec<ClipboardItem> = guard.iter().map(|e| e.item.clone()).collect();
        emit_history_updated(&items);
        found
    }
    .ok_or_else(|| "Item não encontrado no histórico".to_string())?;

    if target.item.kind == "text" {
        let text = target.item.text.unwrap_or_default();
        let wide = wide_null(&text);
        let bytes =
            unsafe { std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2) };
        write_bytes_to_clipboard(CF_UNICODETEXT, bytes)?;
    } else if let Some(dib) = target.dib_bytes {
        write_bytes_to_clipboard(CF_DIB, &dib)?;
    } else {
        return Err("Dados da imagem indisponíveis".to_string());
    }

    if auto_paste {
        // Wait briefly for Borda to release focus back to the previous app, then send Ctrl+V!
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(95));
            unsafe {
                let inputs = [
                    INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VK_CONTROL,
                                wScan: 0x1D,
                                ..Default::default()
                            },
                        },
                    },
                    INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VIRTUAL_KEY(0x56), // 'V'
                                wScan: 0x2F,
                                ..Default::default()
                            },
                        },
                    },
                    INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VIRTUAL_KEY(0x56),
                                wScan: 0x2F,
                                dwFlags: KEYEVENTF_KEYUP,
                                ..Default::default()
                            },
                        },
                    },
                    INPUT {
                        r#type: INPUT_KEYBOARD,
                        Anonymous: INPUT_0 {
                            ki: KEYBDINPUT {
                                wVk: VK_CONTROL,
                                wScan: 0x1D,
                                dwFlags: KEYEVENTF_KEYUP,
                                ..Default::default()
                            },
                        },
                    },
                ];
                let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
            }
        });
    }

    Ok(())
}

pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    let wide = wide_null(text);
    let bytes = unsafe { std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2) };
    write_bytes_to_clipboard(CF_UNICODETEXT, bytes)
}
