//! Now playing, through Windows' System Media Transport Controls (the same
//! source the volume flyout uses). A worker thread owns the WinRT objects;
//! events from Windows only wake it, and it posts finished snapshots to the UI.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
    /// How fast it plays; 1 is normal.
    pub rate: f64,
    pub track_changed: bool,
    /// Players Windows knows of.
    pub players: usize,
}

/// What happened to the cover. Kept apart from the snapshot, because players
/// often publish the picture a moment after the title.
#[derive(Debug)]
pub enum Cover {
    /// A new picture: width, height, straight RGBA.
    Set(u32, u32, Vec<u8>),
    /// The player has no picture for this song (after waiting for one).
    Missing,
}

pub enum Cmd {
    Refresh,
    /// Song details changed, maybe only the cover.
    Props,
    /// Players came or went; event hooks must be made again.
    Sessions,
    /// Show another player.
    Player,
    PlayPause,
    Next,
    Prev,
    Seek(f64),
}

pub struct Media {
    pub tx: Sender<Cmd>,
    out: Arc<Mutex<Outbox>>,
}

#[derive(Default)]
struct Outbox {
    snap: Option<Snapshot>,
    cover: Option<Cover>,
}

/// Cover size in pixels: enough for the open player at 200% scaling.
pub const COVER_PX: u32 = 168;
/// When to look again for a cover that was not ready, in ms after the change.
const COVER_RETRY: [u64; 6] = [150, 400, 900, 1800, 3500, 7000];
/// From this many tries on, the song counts as having no picture for now.
const COVER_GIVE_UP: usize = 3;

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
    let base = base.trim_end_matches(".exe");
    // "com.maker.player" is an id, not a name: keep its last part.
    let base = if base.matches('.').count() >= 2 { base.rsplit('.').next().unwrap_or(base) } else { base };
    // Browsers built on Chromium add a code for the account: "Helium.HDHKEWI5AQCNW".
    let base = match base.split_once('.') {
        Some((name, code)) if code.len() >= 10 && code.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) => name,
        _ => base,
    };
    let mut c = base.chars();
    c.next().map(|f| f.to_uppercase().chain(c.take(19)).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn app_ids_become_names() {
        for (id, name) in [("Spotify.exe", "Spotify"), ("com.hkamori.liner", "Liner"), ("Helium.HDHKEWI5AQCNW", "Helium"), ("foobar2000.exe", "Foobar2000"), ("Maker.App_x1!Player", "Player")] {
            assert_eq!(super::app_name(id), name);
        }
    }

    #[test]
    fn a_pause_does_not_count() {
        let s = |sec: f64| (sec * super::TICKS) as i64;
        let mut a = super::Ahead::default();
        assert_eq!(a.seconds(s(10.0), s(14.0), true, 1.5), 6.0, "faster playing goes further");
        assert_eq!(a.seconds(s(15.0), s(16.0), false, 1.0), 0.0);
        // Plays again after a minute, still with the old report.
        assert_eq!(a.seconds(s(15.0), s(75.0), true, 1.0), 0.0);
        assert_eq!(a.seconds(s(15.0), s(77.0), true, 1.0), 2.0);
        // A new report counts from its own time.
        assert_eq!(a.seconds(s(78.0), s(79.0), true, 1.0), 1.0);
    }
}

impl Media {
    pub fn start(hwnd: HWND, msg: u32) -> Self {
        let (tx, rx) = channel();
        let out = Arc::new(Mutex::new(Outbox::default()));
        let (tx2, out2) = (tx.clone(), out.clone());
        let hwnd_val = hwnd as usize;
        let _ = std::thread::Builder::new().name("wisp-media".into()).stack_size(256 * 1024).spawn(move || {
            worker(rx, tx2, out2, hwnd_val, msg);
        });
        let _ = tx.send(Cmd::Refresh);
        Self { tx, out }
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    pub fn take(&self) -> (Option<Snapshot>, Option<Cover>) {
        self.out.lock().map(|mut o| (o.snap.take(), o.cover.take())).unwrap_or_default()
    }
}

fn sessions(manager: &Manager) -> Vec<Session> {
    manager.GetSessions().map(|l| (0..l.Size().unwrap_or(0)).filter_map(|i| l.GetAt(i).ok()).collect()).unwrap_or_default()
}

fn id_of(s: &Session) -> String {
    s.SourceAppUserModelId().map(|h| h.to_string_lossy()).unwrap_or_default()
}

/// The session to show: the one the person chose, or the current one unless
/// it is paused while another app is playing.
fn pick(manager: &Manager, chosen: &Option<(String, Instant)>) -> Option<Session> {
    let playing = |s: &Session| s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).map(|st| st == Status::Playing).unwrap_or(false);
    let all = sessions(manager);
    if let Some((id, at)) = chosen {
        // A choice holds while it plays, and for a minute when it does not.
        if let Some(s) = all.iter().find(|s| id_of(s) == *id).filter(|s| playing(s) || at.elapsed() < Duration::from_secs(60)) {
            return Some(s.clone());
        }
    }
    let current = manager.GetCurrentSession().ok();
    if current.as_ref().is_some_and(playing) {
        return current;
    }
    all.into_iter().find(playing).or(current)
}

fn hash(bytes: &[u8]) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    h.write(bytes);
    h.finish()
}

/// The search for the current song's cover.
#[derive(Default)]
struct CoverHunt {
    /// Hash of the picture on screen, to spot a stale one from the last song.
    shown: u64,
    /// The picture on screen belongs to the current song.
    settled: bool,
    tries: usize,
    since: Option<Instant>,
}

impl CoverHunt {
    fn restart(&mut self) {
        self.settled = false;
        self.tries = 0;
        self.since = Some(Instant::now());
    }

    /// Time until the next look, or None when there is nothing to wait for.
    fn wait(&self) -> Option<Duration> {
        let due = Duration::from_millis(*COVER_RETRY.get(self.tries)?);
        Some((self.since? + due).saturating_duration_since(Instant::now()))
    }

    /// Reads the picture once. A picture identical to the last song's may just
    /// be late, so it is kept on screen but checked again.
    fn look(&mut self, s: &Session, first: bool) -> Option<Cover> {
        let bytes = s.TryGetMediaPropertiesAsync().and_then(|op| op.get()).ok().and_then(|p| thumbnail(&p));
        let found = bytes.as_ref().map(|b| hash(b));
        if !first {
            self.tries += 1;
        }
        if let (Some(b), Some(h)) = (&bytes, found) {
            if h == self.shown {
                self.settled |= self.tries >= COVER_GIVE_UP;
                if self.settled {
                    self.since = None;
                }
                return None;
            }
            if let Some((w, hh, px)) = super::wic::decode_square(b, COVER_PX) {
                self.shown = h;
                self.settled = true;
                self.since = None;
                return Some(Cover::Set(w, hh, px));
            }
        }
        if self.tries == COVER_GIVE_UP && !self.settled {
            self.shown = 0;
            return Some(Cover::Missing);
        }
        None
    }
}

fn worker(rx: Receiver<Cmd>, tx: Sender<Cmd>, out: Arc<Mutex<Outbox>>, hwnd: usize, msg: u32) {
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
    let (w1, tx1, tx2) = (wake.clone(), tx.clone(), tx.clone());
    let _ = manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
        w1();
        Ok(())
    }));
    let _ = manager.SessionsChanged(&TypedEventHandler::new(move |_, _| {
        let _ = tx1.send(Cmd::Sessions);
        Ok(())
    }));
    let mut watched: Option<(Session, String)> = None;
    let mut last_key = String::new();
    let mut ahead = Ahead::default();
    let mut tokens = Vec::new();
    let mut hunt = CoverHunt::default();
    let mut chosen: Option<(String, Instant)> = None;
    loop {
        // Sleep until Windows reports something, or until a missing cover is
        // worth another look.
        let (mut cmd, retry) = match hunt.wait() {
            Some(d) => match rx.recv_timeout(d) {
                Ok(c) => (c, false),
                Err(RecvTimeoutError::Timeout) => (Cmd::Refresh, true),
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match rx.recv() {
                Ok(c) => (c, false),
                Err(_) => return,
            },
        };
        if retry {
            if let Some((s, _)) = &watched {
                let cover = hunt.look(s, false);
                if cover.is_some() {
                    if let Ok(mut o) = out.lock() {
                        o.cover = cover;
                    }
                    post(hwnd as HWND, msg, 0, 0);
                }
            }
            continue;
        }
        // Events come in bursts: wait a moment and read once for all of them.
        let (mut props, mut rehook) = (false, false);
        loop {
            match cmd {
                Cmd::Props => props = true,
                Cmd::Sessions => rehook = true,
                Cmd::Refresh => {}
                _ => break,
            }
            cmd = Cmd::Refresh;
            match rx.recv_timeout(Duration::from_millis(25)) {
                Ok(c) => cmd = c,
                Err(_) => break,
            }
        }
        if let Cmd::Player = cmd {
            let ids: Vec<String> = sessions(&manager).iter().map(id_of).collect();
            let at = watched.as_ref().and_then(|(_, id)| ids.iter().position(|i| i == id)).unwrap_or(0);
            chosen = ids.get((at + 1) % ids.len().max(1)).map(|id| (id.clone(), Instant::now()));
        }
        let session = pick(&manager, &chosen);
        let id = session.as_ref().and_then(|s| s.SourceAppUserModelId().ok()).map(|h| h.to_string_lossy()).unwrap_or_default();
        let same = match (&session, &watched) {
            (Some(_), Some((_, old))) => *old == id && !rehook,
            (None, None) => true,
            _ => false,
        };
        // Windows hands out a new object for the same player on every call, so
        // players are told apart by app id; events are hooked up once.
        if !same {
            if let Some((old, _)) = watched.take() {
                for (kind, t) in tokens.drain(..) {
                    let _ = match kind {
                        0 => old.RemoveMediaPropertiesChanged(t),
                        1 => old.RemovePlaybackInfoChanged(t),
                        _ => old.RemoveTimelinePropertiesChanged(t),
                    };
                }
            }
            if let Some(s) = &session {
                let (a, b, c) = (tx2.clone(), wake.clone(), wake.clone());
                if let Ok(t) = s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| { let _ = a.send(Cmd::Props); Ok(()) })) {
                    tokens.push((0, t));
                }
                if let Ok(t) = s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| { b(); Ok(()) })) {
                    tokens.push((1, t));
                }
                if let Ok(t) = s.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| { c(); Ok(()) })) {
                    tokens.push((2, t));
                }
            }
            watched = session.clone().map(|s| (s, id));
            ahead = Ahead::default();
        }
        if let Some(s) = &session {
            let _ = match cmd {
                Cmd::PlayPause => s.TryTogglePlayPauseAsync().map(|_| ()),
                Cmd::Next => s.TrySkipNextAsync().map(|_| ()),
                Cmd::Prev => s.TrySkipPreviousAsync().map(|_| ()),
                Cmd::Seek(p) => s.TryChangePlaybackPositionAsync((p * TICKS) as i64).map(|_| ()),
                _ => Ok(()),
            };
        }
        let mut snap = match &session {
            Some(s) => read(s, &mut last_key, &mut ahead),
            None => {
                last_key.clear();
                Snapshot { track_changed: true, ..Default::default() }
            }
        };
        snap.players = manager.GetSessions().and_then(|l| l.Size()).unwrap_or(0) as usize;
        let mut cover = None;
        match &session {
            Some(s) => {
                if snap.track_changed {
                    hunt.restart();
                }
                if props || !hunt.settled {
                    cover = hunt.look(s, true);
                }
            }
            None => {
                hunt = CoverHunt::default();
                cover = Some(Cover::Missing);
            }
        }
        if let Ok(mut o) = out.lock() {
            // A song change must not get lost when the UI is still busy.
            let missed = o.snap.as_ref().is_some_and(|p| p.track_changed);
            let mut snap = snap;
            snap.track_changed |= missed;
            o.snap = Some(snap);
            if cover.is_some() {
                o.cover = cover;
            }
        }
        post(hwnd as HWND, msg, 0, 0);
    }
}

/// How far a player has come since it last said where it is.
///
/// Players say so only now and then. One that was paused may start again
/// without a new report: then only the time since the start counts, not the
/// pause.
#[derive(Default)]
struct Ahead {
    /// The report that was current while paused.
    paused: Option<i64>,
    resumed: i64,
}

impl Ahead {
    /// All times in ticks; returns seconds of the song.
    fn seconds(&mut self, updated: i64, now: i64, playing: bool, rate: f64) -> f64 {
        if !playing {
            self.paused = Some(updated);
            self.resumed = 0;
            return 0.0;
        }
        let mut from = updated;
        if self.paused == Some(updated) {
            if self.resumed == 0 {
                self.resumed = now;
            }
            from = self.resumed;
        } else {
            self.paused = None;
        }
        let age = (now - from) as f64 / TICKS;
        if (0.0..3600.0).contains(&age) { age * rate } else { 0.0 }
    }
}

fn read(s: &Session, last_key: &mut String, ahead: &mut Ahead) -> Snapshot {
    let mut out = Snapshot { available: true, rate: 1.0, ..Default::default() };
    out.app = s.SourceAppUserModelId().map(|h| app_name(&h.to_string_lossy())).unwrap_or_default();
    let props = s.TryGetMediaPropertiesAsync().and_then(|op| op.get()).ok();
    if let Some(p) = &props {
        out.title = p.Title().map(|h| h.to_string_lossy()).unwrap_or_default();
        out.artist = p.Artist().map(|h| h.to_string_lossy()).unwrap_or_default();
        out.album = p.AlbumTitle().map(|h| h.to_string_lossy()).unwrap_or_default();
    }
    if let Ok(info) = s.GetPlaybackInfo() {
        out.playing = info.PlaybackStatus().map(|st| st == Status::Playing).unwrap_or(false);
        // Some players leave it empty or at 0 while they play.
        out.rate = info.PlaybackRate().and_then(|r| r.Value()).ok().filter(|r| (0.1..=8.0).contains(r)).unwrap_or(1.0);
        out.can_seek = info.Controls().and_then(|c| c.IsPlaybackPositionEnabled()).unwrap_or(false);
    }
    if let Ok(t) = s.GetTimelineProperties() {
        let pos = t.Position().map(|d| d.Duration as f64 / TICKS).unwrap_or(0.0);
        let end = t.EndTime().map(|d| d.Duration as f64 / TICKS).unwrap_or(0.0);
        let start = t.StartTime().map(|d| d.Duration as f64 / TICKS).unwrap_or(0.0);
        out.duration = (end - start).max(0.0);
        out.position = (pos - start).max(0.0);
        // Players update the timeline only now and then; move it forward to now.
        if let Ok(updated) = t.LastUpdatedTime() {
            out.position += ahead.seconds(updated.UniversalTime, unix_ticks_now(), out.playing, out.rate);
        }
        if out.duration > 0.0 {
            out.position = out.position.min(out.duration);
        }
    }
    let key = format!("{}\u{1}{}\u{1}{}", out.title, out.artist, out.app);
    if key != *last_key {
        out.track_changed = true;
        *last_key = key;
    }
    out
}

/// The encoded picture the player shares, or None when it has none yet.
fn thumbnail(p: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties) -> Option<Vec<u8>> {
    const MAX: usize = 8 * 1024 * 1024;
    let stream = p.Thumbnail().ok()?.OpenReadAsync().ok()?.get().ok()?;
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    // Some players report a size of 0 or hand the picture over in pieces, so
    // read until the stream ends instead of trusting the size.
    let mut all = Vec::new();
    loop {
        let n = reader.LoadAsync(64 * 1024).ok()?.get().ok()? as usize;
        if n == 0 {
            break;
        }
        let at = all.len();
        if at + n > MAX {
            return None;
        }
        all.resize(at + n, 0u8);
        reader.ReadBytes(&mut all[at..]).ok()?;
    }
    (!all.is_empty()).then_some(all)
}
