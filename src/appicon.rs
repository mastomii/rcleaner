//! The real icon of an installed app, read from its executable or .ico and cached as a texture.

use std::collections::HashMap;
use std::sync::Mutex;

use egui::{Context, TextureHandle};

struct Cache {
    icons: HashMap<String, Option<TextureHandle>>,
    pass: u64,
    loaded: u32,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

/// How many icons may be read from disk in one frame, so a long list never stalls the UI.
const PER_FRAME: u32 = 6;

/// A registry DisplayIcon value (`"C:\app\app.exe",0`) reduced to the file it names.
pub fn clean_path(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    if let Some(i) = s.rfind(',') {
        if s[i + 1..].trim().trim_start_matches('-').chars().all(|c| c.is_ascii_digit()) {
            s = &s[..i];
        }
    }
    let s = s.trim().trim_matches('"').trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// When the installer recorded no icon: the most likely main executable in the app's install
/// folder (or, failing that, the folder its uninstaller lives in).
pub fn guess(location: &str, uninstall: &str, name: &str) -> Option<String> {
    use std::path::{Path, PathBuf};
    let mut dirs: Vec<PathBuf> = Vec::new();
    let loc = location.trim().trim_matches('"');
    if !loc.is_empty() {
        dirs.push(PathBuf::from(loc));
    }
    // the uninstaller's own folder, unless it is a shared system tool such as msiexec
    let un = uninstall.trim();
    let exe = if let Some(rest) = un.strip_prefix('"') {
        rest.split('"').next().unwrap_or("").to_string()
    } else {
        let low = un.to_lowercase();
        low.find(".exe").map(|i| un[..i + 4].to_string()).unwrap_or_default()
    };
    if let Some(parent) = Path::new(&exe).parent() {
        let low = parent.to_string_lossy().to_lowercase();
        if !low.is_empty() && !low.contains("\\windows") && !low.contains("package cache") && !low.contains("installshield") {
            dirs.push(parent.to_path_buf());
        }
    }
    let key = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let want = key(name);
    const SKIP: [&str; 10] = ["unins", "setup", "install", "update", "crash", "helper", "report", "redist", "service", "elevat"];
    let mut best: Option<(i64, PathBuf)> = None;
    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        for sub in [dir.clone(), dir.join("bin")] {
            let Ok(rd) = std::fs::read_dir(&sub) else { continue };
            for e in rd.flatten().take(400) {
                let p = e.path();
                if !p.extension().map(|x| x.eq_ignore_ascii_case("exe")).unwrap_or(false) {
                    continue;
                }
                let stem = key(&p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
                if stem.is_empty() || SKIP.iter().any(|w| stem.contains(w)) {
                    continue;
                }
                // a name that matches the app wins; among the rest the biggest file is the app
                let size = e.metadata().map(|m| m.len()).unwrap_or(0) as i64;
                let named = if want.contains(&stem) || stem.contains(&want) { 1 } else { 0 };
                let score = named * (1i64 << 50) + size;
                if best.as_ref().map(|b| score > b.0).unwrap_or(true) {
                    best = Some((score, p));
                }
            }
        }
        if best.is_some() {
            break;
        }
    }
    best.map(|b| b.1.to_string_lossy().to_string())
}

/// The icon for `path`, or None while it is still waiting its turn or when the file has none.
pub fn get(ctx: &Context, path: &str) -> Option<TextureHandle> {
    let mut guard = CACHE.lock().ok()?;
    let cache = guard.get_or_insert_with(|| Cache { icons: HashMap::new(), pass: 0, loaded: 0 });
    if let Some(hit) = cache.icons.get(path) {
        return hit.clone();
    }
    let pass = ctx.cumulative_pass_nr();
    if cache.pass != pass {
        cache.pass = pass;
        cache.loaded = 0;
    }
    if cache.loaded >= PER_FRAME {
        ctx.request_repaint();
        return None;
    }
    cache.loaded += 1;
    let tex = read(path).map(|(w, h, rgba)| {
        let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
        ctx.load_texture(format!("appicon:{path}"), img, egui::TextureOptions::LINEAR)
    });
    cache.icons.insert(path.to_string(), tex.clone());
    tex
}

#[cfg(not(windows))]
fn read(_path: &str) -> Option<(usize, usize, Vec<u8>)> {
    None
}

#[cfg(windows)]
fn read(path: &str) -> Option<(usize, usize, Vec<u8>)> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS};
    use windows_sys::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

    if !std::path::Path::new(path).is_file() {
        return None;
    }
    let wide: Vec<u16> = std::ffi::OsStr::new(path).encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        let mut info: SHFILEINFOW = std::mem::zeroed();
        let ok = SHGetFileInfoW(wide.as_ptr(), 0, &mut info, std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
        if ok == 0 || info.hIcon.is_null() {
            return None;
        }
        let mut ii: ICONINFO = std::mem::zeroed();
        let mut out = None;
        if GetIconInfo(info.hIcon, &mut ii) != 0 {
            if !ii.hbmColor.is_null() {
                let mut bm: BITMAP = std::mem::zeroed();
                GetObjectW(ii.hbmColor as _, std::mem::size_of::<BITMAP>() as i32, &mut bm as *mut _ as *mut _);
                let (w, h) = (bm.bmWidth.max(0) as usize, bm.bmHeight.max(0) as usize);
                if w > 0 && h > 0 && w <= 256 && h <= 256 {
                    let mut bi: BITMAPINFO = std::mem::zeroed();
                    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                    bi.bmiHeader.biWidth = w as i32;
                    bi.bmiHeader.biHeight = -(h as i32);
                    bi.bmiHeader.biPlanes = 1;
                    bi.bmiHeader.biBitCount = 32;
                    bi.bmiHeader.biCompression = BI_RGB as u32;
                    let mut buf = vec![0u8; w * h * 4];
                    let dc = GetDC(std::ptr::null_mut());
                    let lines = GetDIBits(dc, ii.hbmColor, 0, h as u32, buf.as_mut_ptr() as *mut _, &mut bi, DIB_RGB_COLORS);
                    ReleaseDC(std::ptr::null_mut(), dc);
                    if lines > 0 {
                        // BGRA -> RGBA; old icons carry no alpha at all, so treat those as opaque
                        let flat = buf.chunks_exact(4).all(|px| px[3] == 0);
                        for px in buf.chunks_exact_mut(4) {
                            px.swap(0, 2);
                            if flat {
                                px[3] = 255;
                            }
                        }
                        out = Some((w, h, buf));
                    }
                }
                DeleteObject(ii.hbmColor as _);
            }
            if !ii.hbmMask.is_null() {
                DeleteObject(ii.hbmMask as _);
            }
        }
        DestroyIcon(info.hIcon);
        out
    }
}
