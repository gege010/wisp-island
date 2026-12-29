//! Small Win32 helpers shared by the platform modules.

use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn wide_path(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

pub fn from_wide(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe {
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }
}

pub fn from_wide_buf(b: &[u16]) -> String {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf16_lossy(&b[..n])
}

/// Opens a file, folder or https URL with the default handler.
pub fn shell_open(target: &str) {
    let op = wide("open");
    let t = wide(target);
    unsafe {
        ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), t.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
    }
}

/// Moves a file to the Recycle Bin, where it can be restored.
pub fn recycle(path: &Path) -> bool {
    use windows_sys::Win32::UI::Shell::*;
    let mut from = wide_path(path);
    from.push(0); // the list of names ends with an empty one
    unsafe {
        let mut op: SHFILEOPSTRUCTW = std::mem::zeroed();
        op.wFunc = FO_DELETE;
        op.pFrom = from.as_ptr();
        op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16;
        SHFileOperationW(&mut op) == 0
    }
}

/// Shows a file selected in Explorer.
pub fn reveal(path: &Path) {
    let op = wide("open");
    let exe = wide("explorer.exe");
    let args = wide(&format!("/select,\"{}\"", path.display()));
    unsafe {
        ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), exe.as_ptr(), args.as_ptr(), std::ptr::null(), SW_SHOWNORMAL);
    }
}

pub fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    unsafe {
        let mut p: windows_sys::core::PWSTR = std::ptr::null_mut();
        let hr = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut p);
        let out = (hr >= 0 && !p.is_null()).then(|| PathBuf::from(from_wide(p)));
        windows_sys::Win32::System::Com::CoTaskMemFree(p as *const _);
        out
    }
}

pub fn exe_path() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("wisp.exe"))
}

pub fn post(hwnd: HWND, msg: u32, w: usize, l: isize) {
    if !hwnd.is_null() {
        unsafe {
            PostMessageW(hwnd, msg, w, l);
        }
    }
}

/// Seconds since an arbitrary start, monotonic.
pub fn clock() -> f64 {
    use std::sync::OnceLock;
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64()
}

pub fn local_time() -> windows_sys::Win32::Foundation::SYSTEMTIME {
    unsafe {
        let mut t = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
        t
    }
}

/// Minutes since 1601 for a SYSTEMTIME (whatever zone it is in).
pub fn st_minutes(t: &SYSTEMTIME) -> i64 {
    let mut ft = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    unsafe { windows_sys::Win32::System::Time::SystemTimeToFileTime(t, &mut ft) };
    ((ft.dwHighDateTime as i64) << 32 | ft.dwLowDateTime as i64) / 600_000_000
}

pub fn minutes_to_st(m: i64) -> SYSTEMTIME {
    let v = (m * 600_000_000) as u64;
    let ft = FILETIME { dwLowDateTime: v as u32, dwHighDateTime: (v >> 32) as u32 };
    unsafe {
        let mut t = std::mem::zeroed();
        windows_sys::Win32::System::Time::FileTimeToSystemTime(&ft, &mut t);
        t
    }
}

pub fn utc_minutes() -> i64 {
    unsafe {
        let mut t = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetSystemTime(&mut t);
        st_minutes(&t)
    }
}

/// This computer's offset from UTC in minutes, daylight saving included.
pub fn local_offset() -> i32 {
    (st_minutes(&local_time()) - utc_minutes()) as i32
}

/// The current offset of a Windows time zone (by its key, such as
/// "Tokyo Standard Time"), daylight saving included.
pub fn zone_offset(key: &str) -> Option<i32> {
    use windows_sys::Win32::System::Time::*;
    let want: Vec<u16> = key.encode_utf16().collect();
    unsafe {
        let mut utc = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetSystemTime(&mut utc);
        for i in 0..512 {
            let mut z: DYNAMIC_TIME_ZONE_INFORMATION = std::mem::zeroed();
            if EnumDynamicTimeZoneInformation(i, &mut z) != 0 {
                return None;
            }
            let len = z.TimeZoneKeyName.iter().position(|&c| c == 0).unwrap_or(z.TimeZoneKeyName.len());
            if z.TimeZoneKeyName[..len] == want[..] {
                let mut local = std::mem::zeroed();
                if SystemTimeToTzSpecificLocalTimeEx(&z, &utc, &mut local) == 0 {
                    return None;
                }
                return Some((st_minutes(&local) - st_minutes(&utc)) as i32);
            }
        }
    }
    None
}

/// "Asia/Jakarta" -> "SE Asia Standard Time", asked of Windows' own ICU,
/// which is loaded only for this moment.
pub fn windows_zone(iana: &str) -> Option<String> {
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    type Get = unsafe extern "C" fn(*const u16, i32, *mut u16, i32, *mut i32) -> i32;
    let id: Vec<u16> = iana.encode_utf16().collect();
    let mut out = [0u16; 128];
    unsafe {
        let lib = LoadLibraryExW(wide("icu.dll").as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if lib.is_null() {
            return None;
        }
        let n = GetProcAddress(lib, c"ucal_getWindowsTimeZoneID".as_ptr() as *const u8).map(|f| {
            let get: Get = std::mem::transmute(f);
            let mut err = 0;
            let n = get(id.as_ptr(), id.len() as i32, out.as_mut_ptr(), out.len() as i32, &mut err);
            if err <= 0 { n } else { 0 }
        });
        FreeLibrary(lib);
        let n = n.unwrap_or(0).clamp(0, out.len() as i32) as usize;
        (n > 0).then(|| String::from_utf16_lossy(&out[..n]))
    }
}

/// The time zone this PC is set to.
pub fn local_zone() -> String {
    use windows_sys::Win32::System::Time::*;
    unsafe {
        let mut z: DYNAMIC_TIME_ZONE_INFORMATION = std::mem::zeroed();
        GetDynamicTimeZoneInformation(&mut z);
        let n = z.TimeZoneKeyName.iter().position(|&c| c == 0).unwrap_or(z.TimeZoneKeyName.len());
        String::from_utf16_lossy(&z.TimeZoneKeyName[..n])
    }
}

/// The first day of the week in this Windows, 0 for Sunday.
pub fn week_start() -> u32 {
    use windows_sys::Win32::Globalization::*;
    let mut v = 6u32;
    unsafe { GetLocaleInfoEx(std::ptr::null(), LOCALE_IFIRSTDAYOFWEEK | LOCALE_RETURN_NUMBER, &mut v as *mut u32 as *mut u16, 2) };
    (v + 1) % 7
}

pub fn set_clipboard_text(hwnd: HWND, text: &str) -> bool {
    use windows_sys::Win32::System::DataExchange::*;
    use windows_sys::Win32::System::Memory::*;
    let w = wide(text);
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return false;
        }
        EmptyClipboard();
        let bytes = w.len() * 2;
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes);
        let mut ok = false;
        if !h.is_null() {
            let p = GlobalLock(h) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                GlobalUnlock(h);
                ok = !SetClipboardData(13 /* CF_UNICODETEXT */, h as HANDLE).is_null();
            }
        }
        CloseClipboard();
        ok
    }
}

pub fn clipboard_text(hwnd: HWND) -> Option<String> {
    use windows_sys::Win32::System::DataExchange::*;
    use windows_sys::Win32::System::Memory::*;
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return None;
        }
        let h = GetClipboardData(13 /* CF_UNICODETEXT */);
        let mut out = None;
        if !h.is_null() {
            let p = GlobalLock(h) as *const u16;
            if !p.is_null() {
                let max = GlobalSize(h) / 2;
                out = Some(from_wide_buf(std::slice::from_raw_parts(p, max.min(2000))));
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        out
    }
}
