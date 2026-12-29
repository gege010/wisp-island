//! Tray icon, file dialogs, autostart, single instance and system fonts.

use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::util::{from_wide_buf, wide};

pub const TRAY_ID: u32 = 1;

pub fn tray_add(hwnd: HWND, msg: u32, tip: &str) {
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = TRAY_ID;
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = msg;
        nid.hIcon = LoadIconW(GetModuleHandleW(std::ptr::null()), 1 as _);
        if nid.hIcon.is_null() {
            nid.hIcon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
        }
        let t = wide(tip);
        let n = t.len().min(nid.szTip.len());
        nid.szTip[..n].copy_from_slice(&t[..n]);
        Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

fn tray_change(hwnd: HWND, change: impl FnOnce(&mut NOTIFYICONDATAW)) {
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = TRAY_ID;
        change(&mut nid);
        Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

/// Copies text into a fixed field and always leaves its closing zero.
fn put(field: &mut [u16], text: &str) {
    let room = field.len() - 1;
    for (to, c) in field[..room].iter_mut().zip(text.encode_utf16()) {
        *to = c;
    }
}

pub fn tray_tip(hwnd: HWND, tip: &str) {
    tray_change(hwnd, |n| {
        n.uFlags = NIF_TIP;
        put(&mut n.szTip, tip);
    });
}

pub fn tray_balloon(hwnd: HWND, title: &str, text: &str) {
    tray_change(hwnd, |n| {
        n.uFlags = NIF_INFO;
        n.dwInfoFlags = NIIF_USER | NIIF_NOSOUND;
        put(&mut n.szInfoTitle, title);
        put(&mut n.szInfo, text);
    });
}

pub fn tray_remove(hwnd: HWND) {
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = TRAY_ID;
        Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

/// Shows a popup menu at the cursor and returns the chosen id (0 if none).
pub fn popup(hwnd: HWND, items: &[(u32, &str, bool)]) -> u32 {
    unsafe {
        let menu = CreatePopupMenu();
        for (id, label, checked) in items {
            if *id == 0 {
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            } else {
                let w = wide(label);
                AppendMenuW(menu, MF_STRING | if *checked { MF_CHECKED } else { 0 }, *id as usize, w.as_ptr());
            }
        }
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, p.x, p.y, 0, hwnd, std::ptr::null()) as u32;
        DestroyMenu(menu);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        id
    }
}

fn filter(spec: &[(&str, &str)]) -> Vec<u16> {
    let mut v = Vec::new();
    for (name, pattern) in spec {
        v.extend(name.encode_utf16());
        v.push(0);
        v.extend(pattern.encode_utf16());
        v.push(0);
    }
    v.push(0);
    v
}

pub fn open_file(hwnd: HWND, title: &str, spec: &[(&str, &str)]) -> Option<PathBuf> {
    let mut buf = vec![0u16; 1024];
    let f = filter(spec);
    let t = wide(title);
    unsafe {
        let mut ofn: OPENFILENAMEW = std::mem::zeroed();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = hwnd;
        ofn.lpstrFilter = f.as_ptr();
        ofn.lpstrFile = buf.as_mut_ptr();
        ofn.nMaxFile = buf.len() as u32;
        ofn.lpstrTitle = t.as_ptr();
        ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER;
        (GetOpenFileNameW(&mut ofn) != 0).then(|| PathBuf::from(from_wide_buf(&buf)))
    }
}

pub fn save_file(hwnd: HWND, title: &str, default_name: &str, spec: &[(&str, &str)]) -> Option<PathBuf> {
    let mut buf = vec![0u16; 1024];
    let d = wide(default_name);
    buf[..d.len()].copy_from_slice(&d);
    let f = filter(spec);
    let t = wide(title);
    unsafe {
        let mut ofn: OPENFILENAMEW = std::mem::zeroed();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = hwnd;
        ofn.lpstrFilter = f.as_ptr();
        ofn.lpstrFile = buf.as_mut_ptr();
        ofn.nMaxFile = buf.len() as u32;
        ofn.lpstrTitle = t.as_ptr();
        ofn.Flags = OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER;
        (GetSaveFileNameW(&mut ofn) != 0).then(|| PathBuf::from(from_wide_buf(&buf)))
    }
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn set_autostart(on: bool, exe: &Path) -> bool {
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        let path = wide(RUN_KEY);
        // The Run key can be missing on a fresh account; create it then.
        if RegCreateKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, std::ptr::null(), 0, KEY_SET_VALUE, std::ptr::null(), &mut key, std::ptr::null_mut()) != 0 {
            return false;
        }
        let name = wide("Wisp");
        let ok = if on {
            let cmd = wide(&format!("\"{}\" --background", exe.display()));
            RegSetValueExW(key, name.as_ptr(), 0, REG_SZ, cmd.as_ptr() as *const u8, (cmd.len() * 2) as u32) == 0
        } else {
            let r = RegDeleteValueW(key, name.as_ptr());
            r == 0 || r == ERROR_FILE_NOT_FOUND
        };
        RegCloseKey(key);
        ok
    }
}

pub fn autostart_enabled() -> bool {
    unsafe {
        let path = wide(RUN_KEY);
        let name = wide("Wisp");
        let mut len = 0u32;
        RegGetValueW(HKEY_CURRENT_USER, path.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut len) == 0
    }
}

pub struct Instance(HANDLE);

impl Instance {
    /// Returns None when another Wisp already runs in this session.
    pub fn claim() -> Option<Self> {
        use windows_sys::Win32::System::Threading::CreateMutexW;
        let name = wide(&format!("Local\\WispIsland.Instance{}", super::instance_suffix()));
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
            if h.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
                if !h.is_null() {
                    CloseHandle(h);
                }
                return None;
            }
            Some(Self(h))
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

/// Maps a font file read-only into memory for the life of the process.
/// Mapped pages are shared with Windows' own font cache and are not counted
/// as Wisp's private memory.
fn map_font(path: &Path) -> Option<&'static [u8]> {
    use windows_sys::Win32::Storage::FileSystem::*;
    use windows_sys::Win32::System::Memory::*;
    let w = super::util::wide_path(path);
    unsafe {
        let f = CreateFileW(w.as_ptr(), GENERIC_READ, FILE_SHARE_READ, std::ptr::null(), OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, std::ptr::null_mut());
        if f == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut size: i64 = 0;
        GetFileSizeEx(f, &mut size);
        let m = CreateFileMappingW(f, std::ptr::null(), PAGE_READONLY, 0, 0, std::ptr::null());
        CloseHandle(f);
        if m.is_null() || size <= 0 {
            return None;
        }
        let view = MapViewOfFile(m, FILE_MAP_READ, 0, 0, 0);
        CloseHandle(m);
        if view.Value.is_null() {
            return None;
        }
        Some(std::slice::from_raw_parts(view.Value as *const u8, size as usize))
    }
}

/// Fallback faces for scripts Inter lacks, in order of preference.
pub fn fallback_fonts() -> Vec<ab_glyph::FontRef<'static>> {
    let dir = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("Fonts");
    let mut out = Vec::new();
    for (file, index) in [("msyh.ttc", 0), ("YuGothM.ttc", 0), ("malgun.ttf", 0), ("Nirmala.ttf", 0), ("LeelawUI.ttf", 0), ("seguisym.ttf", 0), ("segoeui.ttf", 0)] {
        if let Some(bytes) = map_font(&dir.join(file)) {
            if let Ok(f) = ab_glyph::FontRef::try_from_slice_and_index(bytes, index) {
                out.push(f);
            }
        }
    }
    out
}
