use base64::Engine;
use image::{ImageBuffer, Rgba};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::Cursor;
use std::os::windows::ffi::OsStrExt;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetClassLongPtrW, GetIconInfo, SendMessageTimeoutW, GCLP_HICON, GCLP_HICONSM,
    HICON, ICONINFO, ICON_BIG, ICON_SMALL, ICON_SMALL2, SMTO_ABORTIFHUNG, WM_GETICON,
};

static ICON_CACHE: Lazy<Mutex<HashMap<String, Option<String>>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));

pub fn get_icon_for_path(exe_path: &str) -> Option<String> {
    if exe_path.is_empty() {
        return None;
    }
    let key = exe_path.to_lowercase();
    {
        let cache = ICON_CACHE.lock();
        if let Some(entry) = cache.get(&key) {
            return entry.clone();
        }
    }

    let result = extract_icon_from_path(exe_path);
    ICON_CACHE.lock().insert(key, result.clone());
    result
}

pub fn get_icon_for_hwnd(hwnd: HWND, exe_path: &str) -> Option<String> {
    let key = if !exe_path.is_empty() {
        exe_path.to_lowercase()
    } else {
        format!("hwnd:{}", hwnd.0 as usize)
    };

    {
        let cache = ICON_CACHE.lock();
        if let Some(entry) = cache.get(&key) {
            if entry.is_some() {
                return entry.clone();
            }
        }
    }

    // Try exe path first (crispest shell icon, works for Explorer/UWP wrappers too)
    let mut result = if !exe_path.is_empty() {
        extract_icon_from_path(exe_path)
    } else {
        None
    };

    // Fallback to window's live HICON
    if result.is_none() {
        result = extract_icon_from_hwnd(hwnd);
    }

    ICON_CACHE.lock().insert(key, result.clone());
    result
}

fn extract_icon_from_hwnd(hwnd: HWND) -> Option<String> {
    unsafe {
        let mut raw_icon: usize = 0;
        for kind in [ICON_BIG, ICON_SMALL2, ICON_SMALL] {
            let mut out: usize = 0;
            let ok = SendMessageTimeoutW(
                hwnd,
                WM_GETICON,
                WPARAM(kind as usize),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                40,
                Some(&mut out),
            );
            if ok.0 != 0 && out != 0 {
                raw_icon = out;
                break;
            }
        }

        if raw_icon == 0 {
            let cls = GetClassLongPtrW(hwnd, GCLP_HICON);
            if cls != 0 {
                raw_icon = cls;
            }
        }
        if raw_icon == 0 {
            let cls = GetClassLongPtrW(hwnd, GCLP_HICONSM);
            if cls != 0 {
                raw_icon = cls;
            }
        }

        if raw_icon != 0 {
            let hicon = HICON(raw_icon as *mut std::ffi::c_void);
            return hicon_to_png_data_url(hicon);
        }
    }
    None
}

fn extract_icon_from_path(path: &str) -> Option<String> {
    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut sfi = SHFILEINFOW::default();
        let res = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut sfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if res == 0 || sfi.hIcon.is_invalid() {
            return None;
        }
        let data_url = hicon_to_png_data_url(sfi.hIcon);
        let _ = DestroyIcon(sfi.hIcon);
        data_url
    }
}

pub fn hicon_to_png_data_url(hicon: HICON) -> Option<String> {
    unsafe {
        let mut info = ICONINFO::default();
        if GetIconInfo(hicon, &mut info).is_err() {
            return None;
        }

        let result = extract_rgba_from_icon_info(&info).and_then(|(w, h, rgba)| {
            let img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_raw(w, h, rgba)?;
            let mut png_bytes = Cursor::new(Vec::new());
            img.write_to(&mut png_bytes, image::ImageFormat::Png).ok()?;
            let encoded = base64::engine::general_purpose::STANDARD.encode(png_bytes.into_inner());
            Some(format!("data:image/png;base64,{}", encoded))
        });

        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(info.hbmColor);
        }
        if !info.hbmMask.is_invalid() {
            let _ = DeleteObject(info.hbmMask);
        }

        result
    }
}

unsafe fn read_bitmap_bgra(hbm: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    if hbm.is_invalid() {
        return None;
    }
    let mut bm = BITMAP::default();
    if GetObjectW(
        hbm,
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bm as *mut _ as *mut _),
    ) == 0
    {
        return None;
    }

    let width = bm.bmWidth;
    let height = bm.bmHeight;
    if width <= 0 || height <= 0 || width > 512 || height > 512 {
        return None;
    }

    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let hdc = CreateCompatibleDC(None);
    if hdc.is_invalid() {
        return None;
    }

    let lines = GetDIBits(
        hdc,
        hbm,
        0,
        height as u32,
        Some(pixels.as_mut_ptr() as *mut _),
        &mut bmi,
        DIB_RGB_COLORS,
    );
    let _ = DeleteDC(hdc);

    if lines == 0 {
        return None;
    }

    Some((width as u32, height as u32, pixels))
}

unsafe fn extract_rgba_from_icon_info(info: &ICONINFO) -> Option<(u32, u32, Vec<u8>)> {
    let (w, h, mut bgra) = read_bitmap_bgra(info.hbmColor)?;

    // Check if alpha channel is entirely zero (legacy non-alpha icon)
    let has_alpha = bgra.chunks_exact(4).any(|px| px[3] != 0);
    if !has_alpha {
        if let Some((mw, mh, mask)) = read_bitmap_bgra(info.hbmMask) {
            if mw == w && mh == h {
                for (px, mpx) in bgra.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
                    // Mask white (255) = transparent, black (0) = opaque
                    px[3] = if mpx[0] > 128 { 0 } else { 255 };
                }
            } else {
                for px in bgra.chunks_exact_mut(4) {
                    px[3] = 255;
                }
            }
        } else {
            for px in bgra.chunks_exact_mut(4) {
                px[3] = 255;
            }
        }
    }

    // Convert BGRA -> RGBA
    for px in bgra.chunks_exact_mut(4) {
        px.swap(0, 2);
    }

    Some((w, h, bgra))
}
