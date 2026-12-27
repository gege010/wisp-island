//! Now playing, through Windows' System Media Transport Controls (the same
//! source the volume flyout uses). A worker thread owns the WinRT objects;
//! events from Windows only wake it, and it posts finished snapshots to the UI.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;
use windows_sys::Win32::Foundation::HWND;

use super::util::post;

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub available: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub app: String,
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    pub can_seek: bool,
    /// Set only when the track changed and a cover could be read.
    pub art: Option<(u32, u32, Vec<u8>)>,
    pub track_changed: bool,
}

pub enum Cmd {
    Refresh,
    PlayPause,
    Next,
    Prev,
    Seek(f64),
}

pub struct Media {
    pub tx: Sender<Cmd>,
    pub latest: Arc<Mutex<Option<Snapshot>>>,
}

const TICKS: f64 = 10_000_000.0;

fn unix_ticks_now() -> i64 {
    // FILETIME epoch (1601) in 100 ns ticks.
    let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as i64 / 100).unwrap_or(0);
    unix + 116_444_736_000_000_000
}

fn app_name(aumid: &str) -> String {
    let lower = aumid.to_ascii_lowercase();
    let known = [("spotify", "Spotify"), ("chrome", "Chrome"), ("msedge", "Edge"), ("firefox", "Firefox"), ("308046b0af4a39cb", "Firefox"), ("zunemusic", "Media Player"), ("applemusic", "Apple Music"), ("vlc", "VLC"), ("brave", "Brave"), ("opera", "Opera"), ("tidal", "TIDAL"), ("deezer", "Deezer"), ("youtube", "YouTube Music")];
    for (k, v) in known {
        if lower.contains(k) {
            return v.into();
        }
    }
    let base = aumid.rsplit(['\\', '!']).next().unwrap_or(aumid);
    base.trim_end_matches(".exe").chars().take(20).collect()
}

impl Media {
    pub fn start(hwnd: HWND, msg: u32) -> Self {
        let (tx, rx) = channel();
        let latest = Arc::new(Mutex::new(None));
        let (tx2, l2) = (tx.clone(), latest.clone());
        let hwnd_val = hwnd as usize;
        let _ = std::thread::Builder::new().name("wisp-media".into()).spawn(move || {
            worker(rx, tx2, l2, hwnd_val, msg);
        });
        let _ = tx.send(Cmd::Refresh);
        Self { tx, latest }
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    pub fn take(&self) -> Option<Snapshot> {
        self.latest.lock().ok()?.take()
    }
}

fn worker(rx: Receiver<Cmd>, tx: Sender<Cmd>, latest: Arc<Mutex<Option<Snapshot>>>, hwnd: usize, msg: u32) {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let Ok(manager) = Manager::RequestAsync().and_then(|op| op.get()) else { return };
    let wake = {
        let tx = tx.clone();
        move || {
            let _ = tx.send(Cmd::Refresh);
        }
    };
    {
        let w = wake.clone();
        let _ = manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            w();
            Ok(())
        }));
    }
    let mut watched: Option<Session> = None;
    let mut last_key = String::new();
    let mut tokens = Vec::new();
    while let Ok(cmd) = rx.recv() {
        let session = manager.GetCurrentSession().ok();
        let same = match (&session, &watched) {
            (Some(a), Some(b)) => a == b,
            (None, None) => true,
            _ => false,
        };
        if !same {
            if let Some(old) = watched.take() {
                for (kind, t) in tokens.drain(..) {
                    let _ = match kind {
                        0 => old.RemoveMediaPropertiesChanged(t),
                        1 => old.RemovePlaybackInfoChanged(t),
                        _ => old.RemoveTimelinePropertiesChanged(t),
                    };
                }
            }
            if let Some(s) = &session {
                let (a, b, c) = (wake.clone(), wake.clone(), wake.clone());
                if let Ok(t) = s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| { a(); Ok(()) })) {
                    tokens.push((0, t));
                }
                if let Ok(t) = s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| { b(); Ok(()) })) {
                    tokens.push((1, t));
                }
                if let Ok(t) = s.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| { c(); Ok(()) })) {
                    tokens.push((2, t));
                }
            }
            watched = session.clone();
        }
        if let Some(s) = &session {
            let _ = match cmd {
                Cmd::PlayPause => s.TryTogglePlayPauseAsync().map(|_| ()),
                Cmd::Next => s.TrySkipNextAsync().map(|_| ()),
                Cmd::Prev => s.TrySkipPreviousAsync().map(|_| ()),
                Cmd::Seek(p) => s.TryChangePlaybackPositionAsync((p * TICKS) as i64).map(|_| ()),
                Cmd::Refresh => Ok(()),
            };
        }
        // Coalesce bursts of events into one read.
        std::thread::sleep(std::time::Duration::from_millis(30));
        while let Ok(c) = rx.try_recv() {
            if !matches!(c, Cmd::Refresh) {
                let _ = tx.send(c);
                break;
            }
        }
        let snap = match &session {
            Some(s) => read(s, &mut last_key),
            None => {
                last_key.clear();
                Snapshot::default()
            }
        };
        if let Ok(mut l) = latest.lock() {
            *l = Some(snap);
        }
        post(hwnd as HWND, msg, 0, 0);
    }
}

fn read(s: &Session, last_key: &mut String) -> Snapshot {
    let mut out = Snapshot { available: true, ..Default::default() };
    out.app = s.SourceAppUserModelId().map(|h| app_name(&h.to_string_lossy())).unwrap_or_default();
    let props = s.TryGetMediaPropertiesAsync().and_then(|op| op.get()).ok();
    if let Some(p) = &props {
        out.title = p.Title().map(|h| h.to_string_lossy()).unwrap_or_default();
        out.artist = p.Artist().map(|h| h.to_string_lossy()).unwrap_or_default();
        out.album = p.AlbumTitle().map(|h| h.to_string_lossy()).unwrap_or_default();
    }
    if let Ok(info) = s.GetPlaybackInfo() {
        out.playing = info.PlaybackStatus().map(|st| st == Status::Playing).unwrap_or(false);
        out.can_seek = info.Controls().and_then(|c| c.IsPlaybackPositionEnabled()).unwrap_or(false);
    }
    if let Ok(t) = s.GetTimelineProperties() {
        let pos = t.Position().map(|d| d.Duration as f64 / TICKS).unwrap_or(0.0);
        let end = t.EndTime().map(|d| d.Duration as f64 / TICKS).unwrap_or(0.0);
        let start = t.StartTime().map(|d| d.Duration as f64 / TICKS).unwrap_or(0.0);
        out.duration = (end - start).max(0.0);
        out.position = (pos - start).max(0.0);
        // Players update the timeline only now and then; move it forward to now.
        if out.playing {
            if let Ok(updated) = t.LastUpdatedTime() {
                let age = (unix_ticks_now() - updated.UniversalTime) as f64 / TICKS;
                if (0.0..3600.0).contains(&age) {
                    out.position += age;
                }
            }
        }
        if out.duration > 0.0 {
            out.position = out.position.min(out.duration);
        }
    }
    let key = format!("{}\u{1}{}\u{1}{}", out.title, out.artist, out.app);
    if key != *last_key {
        out.track_changed = true;
        *last_key = key;
        out.art = props.as_ref().and_then(|p| thumbnail(p));
    }
    out
}

fn thumbnail(p: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties) -> Option<(u32, u32, Vec<u8>)> {
    let reference = p.Thumbnail().ok()?;
    let stream = reference.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 8 * 1024 * 1024 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    reader.LoadAsync(size as u32).ok()?.get().ok()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf).ok()?;
    super::wic::decode_square(&buf, 96)
}
