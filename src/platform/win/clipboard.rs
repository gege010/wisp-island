//! Reading and writing the Windows clipboard for the history in `crate::clip`.
//! Apps can ask that something is not kept (password managers do); that is
//! respected.

use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Cryptography::*;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Shell::{DROPFILES, DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::util::{from_wide_buf, wide, wide_path};
use crate::clip::{Clips, MAX_TEXT, What};

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
/// Pictures larger than this are left to Windows.
const MAX_PICTURE: usize = 160 << 20;
/// Marks what Wisp put back from its own history, so it is not kept twice.
const OWN: &str = "WispClip";
pub const THUMB: u32 = 64;

pub enum Found {
    /// Another program still holds the clipboard; try again in a moment.
    Busy,
    Nothing,
    What(What, String),
    /// An encoded picture (PNG or BMP) that still has to be saved.
    Picture(Vec<u8>, String),
}

fn format(name: &str) -> u32 {
    unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) }
}

/// Copies the bytes of one format while the clipboard is open.
unsafe fn bytes(fmt: u32, max: usize) -> Option<Vec<u8>> {
    unsafe {
        let h = GetClipboardData(fmt);
        if h.is_null() {
            return None;
        }
        let n = GlobalSize(h);
        if n == 0 || n > max {
            return None;
        }
        let p = GlobalLock(h) as *const u8;
        if p.is_null() {
            return None;
        }
        let out = std::slice::from_raw_parts(p, n).to_vec();
        GlobalUnlock(h);
        Some(out)
    }
}

/// Reads what was just copied.
pub fn read(hwnd: HWND) -> Found {
    unsafe {
        let has = |f: u32| IsClipboardFormatAvailable(f) != 0;
        if [OWN, "ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore"].iter().any(|n| has(format(n))) {
            return Found::Nothing;
        }
        let from = owner();
        if OpenClipboard(hwnd) == 0 {
            return Found::Busy;
        }
        let secret = bytes(format("CanIncludeInClipboardHistory"), 64).is_some_and(|b| b.iter().take(4).all(|x| *x == 0));
        let found = if secret {
            Found::Nothing
        } else if has(CF_HDROP) {
            let h = GetClipboardData(CF_HDROP);
            if h.is_null() { Found::Nothing } else { Found::What(What::Files(dropped(h as HDROP)), from) }
        } else if has(CF_UNICODETEXT) {
            match bytes(CF_UNICODETEXT, (MAX_TEXT + 1) * 2) {
                Some(b) => {
                    let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                    Found::What(What::Text(from_wide_buf(&w)), from)
                }
                None => Found::Nothing,
            }
        } else if let Some(png) = has(format("PNG")).then(|| bytes(format("PNG"), MAX_PICTURE)).flatten() {
            Found::Picture(png, from)
        } else if has(CF_DIB) {
            bytes(CF_DIB, MAX_PICTURE).and_then(|d| bmp(&d)).map_or(Found::Nothing, |b| Found::Picture(b, from))
        } else {
            Found::Nothing
        };
        CloseClipboard();
        found
    }
}

/// The files in a file drop.
pub fn dropped(h: HDROP) -> Vec<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    unsafe {
        let n = DragQueryFileW(h, u32::MAX, std::ptr::null_mut(), 0).min(200);
        (0..n)
            .filter_map(|i| {
                let len = DragQueryFileW(h, i, std::ptr::null_mut(), 0) as usize;
                let mut buf = vec![0u16; len + 1];
                let got = DragQueryFileW(h, i, buf.as_mut_ptr(), buf.len() as u32) as usize;
                (got > 0).then(|| PathBuf::from(std::ffi::OsString::from_wide(&buf[..got.min(len)])))
            })
            .collect()
    }
}

/// A bitmap as programs copy it, with the file header a decoder wants.
fn bmp(dib: &[u8]) -> Option<Vec<u8>> {
    let u32_at = |i: usize| dib.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let head = u32_at(0)? as usize;
    if !(40..=124).contains(&head) {
        return None;
    }
    let bits = u16::from_le_bytes([*dib.get(14)?, *dib.get(15)?]) as u32;
    let masks = if head == 40 && u32_at(16)? == 3 { 12 } else { 0 };
    let used = u32_at(32)?;
    let colours = if used > 0 { used.min(256) } else if bits <= 8 { 1 << bits } else { 0 } as usize;
    let at = 14 + head + masks + colours * 4;
    let mut out = Vec::with_capacity(14 + dib.len());
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(14 + dib.len() as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(at as u32).to_le_bytes());
    out.extend_from_slice(dib);
    Some(out)
}

/// The program something was copied from: the owner of the clipboard, or
/// whatever is in front.
fn owner() -> String {
    unsafe {
        let h = GetClipboardOwner();
        let h = if h.is_null() { GetForegroundWindow() } else { h };
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut n) != 0;
        CloseHandle(p);
        let path = String::from_utf16_lossy(&buf[..if ok { n as usize } else { 0 }]);
        app_name(&path)
    }
}

fn app_name(path: &str) -> String {
    let stem = path.rsplit('\\').next().unwrap_or_default();
    let stem = stem.strip_suffix(".exe").or(stem.strip_suffix(".EXE")).unwrap_or(stem);
    let known = [
        ("msedge", "Edge"), ("winword", "Word"), ("excel", "Excel"), ("powerpnt", "PowerPoint"), ("code", "VS Code"),
        ("windowsterminal", "Terminal"), ("snippingtool", "Snipping Tool"), ("screenclippinghost", "Snipping Tool"),
        ("svchost", ""), ("rundll32", ""), ("applicationframehost", ""), ("textinputhost", ""), ("wisp", "Wisp"),
    ];
    if let Some((_, name)) = known.iter().find(|(k, _)| stem.eq_ignore_ascii_case(k)) {
        return name.to_string();
    }
    let mut c = stem.chars();
    c.next().map(|f| f.to_uppercase().chain(c.take(23)).collect()).unwrap_or_default()
}

/// Puts something from the history back. The second copy is not kept again.
pub fn write(hwnd: HWND, what: &What) -> bool {
    match what {
        What::Text(t) => put(hwnd, &[(CF_UNICODETEXT, wide(t).iter().flat_map(|u| u.to_le_bytes()).collect())]),
        What::Files(f) => {
            let there: Vec<&PathBuf> = f.iter().filter(|p| p.exists()).collect();
            !there.is_empty() && put(hwnd, &[(CF_HDROP, drop_list(&there))])
        }
        What::Picture { file, .. } => {
            let Ok(png) = std::fs::read(file) else { return false };
            let mut all = Vec::with_capacity(2);
            if let Some(dib) = super::wic::to_dib(&png) {
                all.push((CF_DIB, dib));
            }
            all.push((format("PNG"), png));
            put(hwnd, &all)
        }
    }
}

fn drop_list(files: &[&PathBuf]) -> Vec<u8> {
    let head = DROPFILES { pFiles: std::mem::size_of::<DROPFILES>() as u32, pt: POINT { x: 0, y: 0 }, fNC: 0, fWide: 1 };
    let mut out = unsafe { std::slice::from_raw_parts(&head as *const _ as *const u8, std::mem::size_of::<DROPFILES>()) }.to_vec();
    for f in files {
        out.extend(wide_path(f).iter().flat_map(|u| u.to_le_bytes()));
    }
    out.extend_from_slice(&[0, 0]);
    out
}

fn put(hwnd: HWND, all: &[(u32, Vec<u8>)]) -> bool {
    unsafe {
        let open = (0..8).any(|i| {
            if i > 0 {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            OpenClipboard(hwnd) != 0
        });
        if !open {
            return false;
        }
        EmptyClipboard();
        let mut ok = true;
        for (fmt, data) in all.iter().chain([&(format(OWN), vec![1u8])]) {
            let h = GlobalAlloc(GMEM_MOVEABLE, data.len());
            let p = if h.is_null() { std::ptr::null_mut() } else { GlobalLock(h) as *mut u8 };
            if p.is_null() {
                ok = false;
                continue;
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            GlobalUnlock(h);
            if SetClipboardData(*fmt, h).is_null() {
                GlobalFree(h);
                ok = false;
            }
        }
        CloseClipboard();
        ok
    }
}

/// Encrypts with the key of this Windows account, or undoes it.
fn protect(data: &[u8], on: bool) -> Option<Vec<u8>> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        let n = std::ptr::null();
        let ok = if on {
            CryptProtectData(&input, std::ptr::null(), n, std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, std::ptr::null_mut(), n, std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 || out.pbData.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as HLOCAL);
        Some(v)
    }
}

pub fn folder(data: &Path) -> PathBuf {
    data.join("clipboard")
}

/// Pinned things are kept over a restart, readable only by this account.
pub fn save(data: &Path, clips: &Clips) {
    let file = folder(data).join("pinned.bin");
    if !clips.items.iter().any(|c| c.pinned) {
        let _ = std::fs::remove_file(file);
        return;
    }
    let _ = std::fs::create_dir_all(folder(data));
    if let Some(b) = protect(&clips.to_json(), true) {
        let _ = crate::config::write_atomic(&file, &b);
    }
}

/// Loads the pinned things and removes the pictures of everything else.
pub fn load(data: &Path) -> Clips {
    let dir = folder(data);
    let mut clips = std::fs::read(dir.join("pinned.bin")).ok().and_then(|b| protect(&b, false)).map(|b| Clips::from_json(&b)).unwrap_or_default();
    for c in &mut clips.items {
        if let What::Picture { file, .. } = &c.what {
            c.thumb = std::fs::read(file).ok().and_then(|b| super::wic::decode_square(&b, THUMB)).and_then(|(w, h, px)| crate::gfx::Picture::from_rgba(w, h, &px));
        }
    }
    tidy(data, &clips, true);
    clips
}

/// Deletes pictures in Wisp's own clipboard folder that nothing refers to.
pub fn tidy(data: &Path, clips: &Clips, only_pinned: bool) {
    let used: Vec<&PathBuf> = clips.items.iter().filter(|c| c.pinned || !only_pinned).filter_map(|c| match &c.what { What::Picture { file, .. } => Some(file), _ => None }).collect();
    for e in std::fs::read_dir(folder(data)).into_iter().flatten().flatten() {
        let p = e.path();
        let ours = p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("clip-")) && p.extension().is_some_and(|x| x == "png");
        if ours && !used.contains(&&p) {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Saves a copied picture as PNG and makes its small preview.
pub fn keep_picture(data: &Path, raw: &[u8]) -> Option<(What, (u32, u32, Vec<u8>))> {
    let dir = folder(data);
    std::fs::create_dir_all(&dir).ok()?;
    let id = crate::transfer::random_key(8);
    let file = dir.join(format!("clip-{id}.png"));
    let (w, h) = super::wic::save_png(raw, &file)?;
    let thumb = super::wic::decode_square(raw, THUMB)?;
    Some((What::Picture { file, w, h }, thumb))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for (p, n) in [(r"C:\x\msedge.exe", "Edge"), (r"C:\x\notepad.exe", "Notepad"), ("", ""), (r"C:\x\svchost.exe", "")] {
            assert_eq!(app_name(p), n);
        }
    }

    #[test]
    fn secrets_come_back() {
        let e = protect(b"hello", true).unwrap();
        assert!(!e.windows(5).any(|w| w == b"hello"));
        assert_eq!(protect(&e, false).unwrap(), b"hello");
        assert!(protect(b"junk", false).is_none());
    }

    #[test]
    fn pictures_are_kept_and_tidied() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let d = std::env::temp_dir().join(format!("wisp-clip-{}", std::process::id()));
        // A 2 x 2 bitmap of 32 bits, as programs copy it.
        let mut dib = Vec::new();
        for v in [40u32, 2, 2, 1 | 32 << 16, 0, 16, 0, 0, 0, 0] {
            dib.extend_from_slice(&v.to_le_bytes());
        }
        dib.extend_from_slice(&[200; 16]);
        let (what, thumb) = keep_picture(&d, &bmp(&dib).unwrap()).unwrap();
        let What::Picture { file, w, h } = &what else { panic!() };
        assert_eq!((*w, *h, thumb.0), (2, 2, THUMB));
        assert!(file.is_file());
        assert!(super::super::wic::to_dib(&std::fs::read(file).unwrap()).unwrap().len() >= 40 + 16);
        let mut c = Clips::default();
        c.add(what.clone(), String::new(), None, 1);
        let id = c.items[0].id;
        c.pin(id);
        save(&d, &c);
        assert_eq!(load(&d).items.len(), 1);
        c.pin(id);
        save(&d, &c);
        assert_eq!(load(&d).items.len(), 0);
        assert!(!file.exists());
        assert!(bmp(&[0; 10]).is_none());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
