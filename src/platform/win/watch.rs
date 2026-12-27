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

/// Endings browsers give a file that is still coming in.
const PARTIAL: [&str; 7] = ["crdownload", "part", "partial", "download", "opdownload", "fdmdownload", "dltemp"];

/// What the Downloads folder told us.
#[derive(Default)]
pub struct Feed {
    pub live: Vec<Download>,
    /// Finished since the last look: the file and its size.
    pub done: Vec<(PathBuf, u64)>,
}

pub fn downloads_dir() -> Option<PathBuf> {
    super::util::known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Downloads)
}

/// One file on its way in.
struct Track {
    path: PathBuf,
    bytes: u64,
    /// When the speed was last measured, and the size then.
    from: (Instant, u64),
    speed: f64,
    grew: Instant,
    live: bool,
}

struct Folder {
    dir: PathBuf,
    tracks: Vec<Track>,
    /// Finished files already there, as hashes of their names.
    known: Vec<u64>,
    first: bool,
    /// A partial file went away: its final name may appear a moment later.
    gone: Option<Instant>,
}

fn name_hash(n: &std::ffi::OsStr) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    n.hash(&mut h);
    h.finish()
}

/// Browsers mark what came from the internet.
fn from_internet(p: &Path) -> bool {
    let mut s = p.as_os_str().to_os_string();
    s.push(":Zone.Identifier");
    std::fs::File::open(s).is_ok()
}

fn young(t: std::io::Result<std::time::SystemTime>, secs: u64) -> bool {
    t.ok().is_some_and(|t| t.elapsed().map_or(true, |a| a.as_secs() < secs))
}

impl Folder {
    fn new(dir: PathBuf) -> Self {
        Self { dir, tracks: Vec::new(), known: Vec::new(), first: true, gone: None }
    }

    fn scan(&mut self, now: Instant) -> Feed {
        let mut feed = Feed::default();
        let Ok(rd) = std::fs::read_dir(&self.dir) else { return feed };
        let mut seen: Vec<PathBuf> = Vec::new();
        let mut known = Vec::with_capacity(self.known.len());
        let mut fresh = Vec::new();
        for e in rd.flatten() {
            if e.file_type().map_or(true, |t| t.is_dir()) {
                continue;
            }
            let p = e.path();
            let ext = p.extension().map(|x| x.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if !PARTIAL.contains(&ext.as_str()) {
                // Firefox puts an empty file with the final name first.
                let len = e.metadata().map_or(0, |m| m.len());
                if len > 0 && ext != "wisp-part" && ext != "tmp" {
                    let h = name_hash(&e.file_name());
                    known.push(h);
                    if !self.first && !self.known.contains(&h) {
                        fresh.push((p, len));
                    }
                }
                continue;
            }
            // The folder listing keeps the size and time from when a file was
            // opened; only asking the file itself tells how it grows.
            let Ok(meta) = std::fs::metadata(&p) else { continue };
            let bytes = meta.len();
            seen.push(p.clone());
            match self.tracks.iter_mut().find(|t| t.path == p) {
                Some(t) => {
                    if bytes != t.bytes {
                        t.bytes = bytes;
                        t.grew = now;
                        t.live = true;
                    }
                    let dt = now.duration_since(t.from.0).as_secs_f64();
                    if dt >= 0.8 {
                        let v = bytes.saturating_sub(t.from.1) as f64 / dt;
                        t.speed = if t.speed > 0.0 && v > 0.0 { t.speed * 0.4 + v * 0.6 } else { v };
                        t.from = (now, bytes);
                    }
                    // Paused for a minute: out of the way until it goes on.
                    if now.duration_since(t.grew) > Duration::from_secs(60) {
                        t.live = false;
                    }
                }
                // What lies there from an earlier day waits until it grows.
                None => {
                    let live = !self.first || young(meta.created(), 20) || young(meta.modified(), 5);
                    self.tracks.push(Track { path: p, bytes, from: (now, bytes), speed: 0.0, grew: now, live });
                }
            }
        }
        let before = self.tracks.len();
        let mut stems = Vec::new();
        self.tracks.retain(|t| {
            let here = seen.contains(&t.path);
            if !here {
                stems.push(t.path.file_stem().map(|s| s.to_os_string()).unwrap_or_default());
            }
            here
        });
        if self.tracks.len() < before {
            self.gone = Some(now);
        } else if self.gone.is_some_and(|g| now.duration_since(g) > Duration::from_secs(3)) {
            self.gone = None;
        }
        for (p, len) in fresh {
            let ours = p.file_name().is_some_and(|n| stems.iter().any(|s| s == n));
            if ours || from_internet(&p) && (self.gone.is_some() || young(std::fs::metadata(&p).and_then(|m| m.created()), 30)) {
                feed.done.push((p, len));
            }
        }
        self.known = known;
        self.first = false;
        feed.live = self
            .tracks
            .iter()
            .filter(|t| t.live)
            .map(|t| {
                let stem = t.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                // Chrome has no name for a file it is still checking.
                let name = if stem.starts_with("Unconfirmed ") { String::new() } else { stem };
                Download { name, bytes: t.bytes, speed: t.speed, paused: now.duration_since(t.grew) > Duration::from_secs(5) }
            })
            .collect();
        feed
    }

    /// How long to sleep when Windows says nothing.
    fn wait(&self) -> u32 {
        if self.gone.is_some() || self.tracks.iter().any(|t| t.live) {
            1000
        } else if self.tracks.is_empty() {
            INFINITE
        } else {
            15_000
        }
    }
}

pub fn watch_downloads(hwnd: usize, msg: u32, out: Arc<Mutex<Feed>>) {
    let Some(dir) = downloads_dir() else { return };
    let _ = std::thread::Builder::new().name("wisp-downloads".into()).stack_size(128 * 1024).spawn(move || unsafe {
        let wdir = wide_path(&dir);
        let h = FindFirstChangeNotificationW(wdir.as_ptr(), 0, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_SIZE);
        if h == INVALID_HANDLE_VALUE {
            return;
        }
        let mut folder = Folder::new(dir);
        let mut last: Vec<Download> = Vec::new();
        loop {
            let feed = folder.scan(Instant::now());
            if feed.live != last || !feed.done.is_empty() {
                last = feed.live.clone();
                if let Ok(mut o) = out.lock() {
                    o.live = feed.live;
                    o.done.extend(feed.done);
                }
                post(hwnd as HWND, msg, 0, 0);
            }
            match WaitForSingleObject(h, folder.wait()) {
                WAIT_FAILED => break,
                WAIT_OBJECT_0 => {
                    // Several changes come at once; look at them together.
                    std::thread::sleep(Duration::from_millis(120));
                    FindNextChangeNotification(h);
                }
                _ => {}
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn follows_a_download_to_its_end() {
        let dir = std::env::temp_dir().join(format!("wisp-dl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("old.txt"), b"x").unwrap();
        let mut f = Folder::new(dir.clone());
        let t = Instant::now();
        let sec = |s: u64| t + Duration::from_secs(s);
        assert!(f.scan(t).live.is_empty());
        assert_eq!(f.wait(), INFINITE);
        let part = dir.join("film.zip.crdownload");
        // Held open and growing, as a browser does.
        let mut w = std::fs::File::create(&part).unwrap();
        f.scan(sec(1));
        w.write_all(&vec![0; 1_000_000]).unwrap();
        let live = f.scan(sec(2)).live;
        assert_eq!((live[0].name.as_str(), live[0].bytes, live[0].speed, live[0].paused), ("film.zip", 1_000_000, 1_000_000.0, false));
        assert!(f.scan(sec(10)).live[0].paused);
        assert!(f.scan(sec(70)).live.is_empty());
        w.write_all(&[0; 10]).unwrap();
        assert_eq!(f.scan(sec(71)).live.len(), 1);
        drop(w);
        std::fs::rename(&part, dir.join("film.zip")).unwrap();
        let feed = f.scan(sec(72));
        assert!(feed.live.is_empty());
        assert_eq!(feed.done, vec![(dir.join("film.zip"), 1_000_010)]);
        // A file the person puts there is no download, and neither is a
        // download that was given up.
        std::fs::write(dir.join("mine.txt"), b"y").unwrap();
        std::fs::write(&part, b"z").unwrap();
        assert!(f.scan(sec(90)).done.is_empty());
        std::fs::remove_file(&part).unwrap();
        assert!(f.scan(sec(91)).done.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
