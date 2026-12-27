//! Background watchers that sleep until Windows tells them something changed:
//! the Downloads folder (live browser downloads) and the privacy store
//! (which apps are using the microphone or camera right now).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::*;

use super::util::{post, wide, wide_path};
use crate::island::model::Download;

const PARTIAL: [&str; 4] = ["crdownload", "part", "partial", "download"];

pub fn downloads_dir() -> Option<PathBuf> {
    super::util::known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Downloads)
}

fn scan(dir: &Path, sizes: &mut Vec<(String, u64, Instant)>) -> Vec<Download> {
    let mut out = Vec::new();
    let now = Instant::now();
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    let mut seen = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        let ext = p.extension().map(|x| x.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        if !PARTIAL.contains(&ext.as_str()) {
            continue;
        }
        let Ok(meta) = e.metadata() else { continue };
        // Ignore leftovers that stopped growing long ago.
        if meta.modified().ok().and_then(|m| m.elapsed().ok()).is_some_and(|age| age > Duration::from_secs(20)) {
            continue;
        }
        let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let bytes = meta.len();
        let speed = match sizes.iter().find(|(n, _, _)| *n == name) {
            Some((_, prev, at)) => {
                let dt = now.duration_since(*at).as_secs_f64();
                if dt > 0.05 { (bytes.saturating_sub(*prev)) as f64 / dt } else { 0.0 }
            }
            None => 0.0,
        };
        seen.push((name.clone(), bytes, now));
        out.push(Download { name, bytes, speed });
    }
    *sizes = seen;
    out
}

pub fn watch_downloads(hwnd: usize, msg: u32, out: Arc<Mutex<Vec<Download>>>) {
    let Some(dir) = downloads_dir() else { return };
    let _ = std::thread::Builder::new().name("wisp-downloads".into()).stack_size(128 * 1024).spawn(move || unsafe {
        let wdir = wide_path(&dir);
        let h = FindFirstChangeNotificationW(wdir.as_ptr(), 0, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_SIZE);
        if h == INVALID_HANDLE_VALUE {
            return;
        }
        let mut sizes = Vec::new();
        let mut last: Vec<Download> = Vec::new();
        loop {
            // While something downloads, refresh once a second for the speed.
            let wait = if last.is_empty() { INFINITE } else { 1000 };
            let r = WaitForSingleObject(h, wait);
            if r == WAIT_FAILED {
                break;
            }
            if r == WAIT_OBJECT_0 {
                FindNextChangeNotification(h);
            }
            let now = scan(&dir, &mut sizes);
            if now != last {
                if let Ok(mut o) = out.lock() {
                    *o = now.clone();
                }
                post(hwnd as HWND, msg, 0, 0);
                last = now;
            }
        }
        FindCloseChangeNotification(h);
    });
}

unsafe fn subkeys(root: HKEY) -> Vec<Vec<u16>> {
    let mut out = Vec::new();
    let mut i = 0;
    loop {
        let mut name = [0u16; 512];
        let mut len = name.len() as u32;
        let r = unsafe { RegEnumKeyExW(root, i, name.as_mut_ptr(), &mut len, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
        if r != 0 {
            break;
        }
        out.push(name[..len as usize].iter().copied().chain(std::iter::once(0)).collect());
        i += 1;
        if i > 400 {
            break;
        }
    }
    out
}

unsafe fn in_use(key: HKEY) -> bool {
    let start = wide("LastUsedTimeStart");
    let stop = wide("LastUsedTimeStop");
    let read = |name: &[u16]| -> Option<u64> {
        let mut v = 0u64;
        let mut len = 8u32;
        let r = unsafe { RegGetValueW(key, std::ptr::null(), name.as_ptr(), RRF_RT_QWORD, std::ptr::null_mut(), &mut v as *mut u64 as *mut _, &mut len) };
        (r == 0).then_some(v)
    };
    matches!((read(&start), read(&stop)), (Some(a), Some(0)) if a > 0)
}

/// True when any app is using `capability` ("microphone" or "webcam").
unsafe fn capability_in_use(store: HKEY, capability: &str) -> bool {
    let mut cap: HKEY = std::ptr::null_mut();
    let name = wide(capability);
    if unsafe { RegOpenKeyExW(store, name.as_ptr(), 0, KEY_READ, &mut cap) } != 0 {
        return false;
    }
    let mut found = false;
    for sub in unsafe { subkeys(cap) } {
        let mut k: HKEY = std::ptr::null_mut();
        if unsafe { RegOpenKeyExW(cap, sub.as_ptr(), 0, KEY_READ, &mut k) } != 0 {
            continue;
        }
        let label = String::from_utf16_lossy(&sub[..sub.len() - 1]);
        if label == "NonPackaged" {
            for app in unsafe { subkeys(k) } {
                let mut ak: HKEY = std::ptr::null_mut();
                if unsafe { RegOpenKeyExW(k, app.as_ptr(), 0, KEY_READ, &mut ak) } == 0 {
                    found |= unsafe { in_use(ak) };
                    unsafe { RegCloseKey(ak) };
                }
            }
        } else {
            found |= unsafe { in_use(k) };
        }
        unsafe { RegCloseKey(k) };
        if found {
            break;
        }
    }
    unsafe { RegCloseKey(cap) };
    found
}

pub fn watch_privacy(hwnd: usize, msg: u32, out: Arc<Mutex<(bool, bool)>>) {
    let _ = std::thread::Builder::new().name("wisp-privacy".into()).stack_size(128 * 1024).spawn(move || unsafe {
        let path = wide(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore");
        let mut store: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_READ | KEY_NOTIFY, &mut store) != 0 {
            return;
        }
        let event = CreateEventW(std::ptr::null(), 0, 0, std::ptr::null());
        let mut last = (false, false);
        loop {
            let now = (capability_in_use(store, "microphone"), capability_in_use(store, "webcam"));
            if now != last {
                if let Ok(mut o) = out.lock() {
                    *o = now;
                }
                post(hwnd as HWND, msg, 0, 0);
                last = now;
            }
            if RegNotifyChangeKeyValue(store, 1, REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME, event, 1) != 0 {
                break;
            }
            WaitForSingleObject(event, INFINITE);
            // Apps write several values in a row; settle before reading.
            std::thread::sleep(Duration::from_millis(150));
        }
    });
}
