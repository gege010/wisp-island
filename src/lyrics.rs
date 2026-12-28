//! Synced lyrics: LRC parsing, LRCLIB lookups, per-song timing offsets, and
//! line translation. Everything fetched is cached on disk so a song is looked
//! up once.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub at: f64,
    pub text: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Candidate {
    pub source: String,
    pub track: String,
    pub artist: String,
    pub album: String,
    pub duration: f64,
    pub lrc: String,
    /// The person chose this version of the song.
    #[serde(default)]
    pub picked: bool,
    #[serde(skip)]
    pub score: f64,
}

/// Lyrics written for a recording this much longer or shorter (in seconds)
/// still belong to what is playing.
pub const SAME_LENGTH: f64 = 6.0;

impl Candidate {
    /// Whether its times can be right for a recording of this length. An
    /// album version runs away from a music video with a long intro.
    pub fn fits(&self, duration: f64) -> bool {
        self.picked || duration <= 0.0 || self.duration <= 0.0 || (self.duration - duration).abs() <= SAME_LENGTH
    }
}

/// Parses LRC text. Lines without timestamps are ignored; one text line may
/// carry several timestamps. An `[offset:ms]` tag shifts every line.
pub fn parse_lrc(src: &str) -> Vec<Line> {
    let mut out = Vec::new();
    let mut offset = 0.0;
    for raw in src.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            let tag = &stripped[..end];
            rest = stripped[end + 1..].trim_start();
            if let Some(v) = tag.strip_prefix("offset:") {
                offset = v.trim().parse::<f64>().unwrap_or(0.0) / 1000.0;
            } else if let Some(t) = parse_stamp(tag) {
                stamps.push(t);
            }
        }
        for t in stamps {
            out.push(Line { at: t, text: rest.to_string() });
        }
    }
    for l in &mut out {
        l.at = (l.at - offset).max(0.0);
    }
    out.sort_by(|a, b| a.at.total_cmp(&b.at));
    out
}

fn parse_stamp(tag: &str) -> Option<f64> {
    let (m, s) = tag.split_once(':')?;
    let m: f64 = m.trim().parse().ok()?;
    let s: f64 = s.trim().replace(',', ".").parse().ok()?;
    (m >= 0.0 && (0.0..60.0).contains(&s)).then_some(m * 60.0 + s)
}

/// Index of the line playing at `pos` seconds.
pub fn line_at(lines: &[Line], pos: f64) -> Option<usize> {
    if lines.is_empty() || pos < lines[0].at {
        return None;
    }
    Some(lines.partition_point(|l| l.at <= pos).saturating_sub(1))
}

pub fn is_instrumental(text: &str) -> bool {
    let t = text.trim();
    t.is_empty() || t.chars().all(|c| matches!(c, '♪' | '♫' | '♬' | '…' | '.' | '-' | '*' | ' '))
}

/// Words that say how a song was published, not what it is called.
const NOISE: [&str; 18] = ["official", "lyric", "lirik", "audio", "video", "klip", "visualizer", "visualiser", "mv", "m/v", "remaster", "live", "hd", "4k", "explicit", "terjemahan", "sub indo", "performance"];

/// Strips decorations that make lyric searches miss.
pub fn clean_title(title: &str) -> String {
    let mut t = title.to_string();
    for (open, close) in [('(', ')'), ('[', ']'), ('【', '】')] {
        let mut from = 0;
        while let Some(a) = t[from..].find(open).map(|i| i + from) {
            let Some(b) = t[a..].find(close).map(|i| i + a) else { break };
            let inner = t[a + open.len_utf8()..b].to_lowercase();
            if NOISE.iter().any(|n| inner.contains(n)) {
                t.replace_range(a..b + close.len_utf8(), "");
                from = a;
            } else {
                from = b + close.len_utf8();
            }
        }
    }
    // ASCII only, so that positions stay the same.
    for cut in [" | ", " feat.", " ft.", " (feat", " (ft"] {
        if let Some(i) = t.to_ascii_lowercase().find(cut) {
            t.truncate(i);
        }
    }
    // "Harbor - Low Tide Official Music Video" without brackets.
    for end in ["official music video", "official lyric video", "official lyrics video", "official video", "official audio", "official mv", "music video", "lyric video", "lyrics", "lirik"] {
        let lower = t.trim_end().to_ascii_lowercase();
        if let Some(rest) = lower.strip_suffix(end).filter(|r| r.trim_end_matches([' ', '-']).len() > 2 && r.ends_with([' ', '-'])) {
            t.truncate(rest.trim_end_matches([' ', '-']).len());
            break;
        }
    }
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What the song and its artist may be called, the most likely first. A video
/// is often named "Artist - Song", with the name of a channel as its artist.
pub fn names(title: &str, artist: &str) -> Vec<(String, String)> {
    let (t, a) = (clean_title(title), clean_artist(artist));
    let mut out = Vec::new();
    if let Some((l, r)) = [" - ", " – ", " — "].iter().find_map(|s| t.split_once(s)) {
        let (l, r) = (l.trim().to_string(), r.trim().to_string());
        let version = ["remaster", "version", "live", "acoustic", "edit", "mix", "from "].iter().any(|w| r.to_lowercase().contains(w));
        if !l.is_empty() && !r.is_empty() {
            if version {
                out.push((l, a.clone()));
            } else if alike(&norm(&r), &norm(&a)) {
                out.push((l, clean_artist(&r)));
            } else {
                out.push((r.clone(), clean_artist(&l)));
                out.push((l, clean_artist(&r)));
            }
        }
    }
    // The names as they came: right for music apps, a last try for videos.
    let plain = (t, a);
    if !plain.0.is_empty() && !out.contains(&plain) {
        let at = out.len().min(1);
        out.insert(at, plain);
    }
    out
}

/// One name holds the other.
fn alike(a: &str, b: &str) -> bool {
    !a.is_empty() && !b.is_empty() && (a.contains(b) || b.contains(a))
}

pub fn clean_artist(artist: &str) -> String {
    let a = artist.trim();
    let a = a.strip_suffix(" - Topic").unwrap_or(a);
    let a = a.strip_suffix("VEVO").unwrap_or(a);
    a.split([',', '&']).next().unwrap_or(a).trim().to_string()
}

fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Whether a search result is the song that is playing.
pub fn same_song(track: &str, by: &str, title: &str, artist: &str) -> bool {
    let (ct, wt) = (norm(&clean_title(track)), norm(&clean_title(title)));
    let (ca, wa) = (norm(by), norm(&clean_artist(artist)));
    !ct.is_empty() && !wt.is_empty() && !ca.is_empty() && !wa.is_empty() && (ct == wt || wt.contains(&ct) && ct.len() >= 4) && (ca.contains(&wa) || wa.contains(&ca))
}

/// Higher is better. Synced lyrics, matching names and a close duration win;
/// 0 means it is another song.
pub fn score(c: &Candidate, title: &str, artist: &str, duration: f64) -> f64 {
    let (ct, ca) = (norm(&clean_title(&c.track)), norm(&c.artist));
    let diff = if duration > 0.0 && c.duration > 0.0 { Some((c.duration - duration).abs()) } else { None };
    let named = names(title, artist)
        .iter()
        .filter_map(|(t, a)| {
            let (wt, wa) = (norm(t), norm(a));
            let song = if ct == wt { 30.0 } else if alike(&ct, &wt) { 15.0 } else { return None };
            let by = alike(&ca, &wa);
            // Without the artist only the same length tells it is this song.
            (by || wa.is_empty() || diff.is_some_and(|d| d <= 3.0)).then_some(song + if by { 20.0 } else { 0.0 })
        })
        .fold(0.0, f64::max);
    if named == 0.0 {
        return 0.0;
    }
    // Times of another version are worse than a less exact name.
    let length = diff.map_or(0.0, |d| (20.0 - d * 2.0).max(-60.0));
    100.0 + named + length + if c.lrc.contains('[') { 40.0 } else { 0.0 } + if c.picked { 1000.0 } else { 0.0 }
}

pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn candidates_from_json(v: &Value) -> Vec<Candidate> {
    let items: Vec<&Value> = match v {
        Value::Array(a) => a.iter().collect(),
        Value::Object(_) => vec![v],
        _ => vec![],
    };
    items
        .into_iter()
        .filter_map(|it| {
            let lrc = it.get("syncedLyrics").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)?;
            Some(Candidate {
                source: "LRCLIB".into(),
                track: it.get("trackName").and_then(Value::as_str).unwrap_or("").into(),
                artist: it.get("artistName").and_then(Value::as_str).unwrap_or("").into(),
                album: it.get("albumName").and_then(Value::as_str).unwrap_or("").into(),
                duration: it.get("duration").and_then(Value::as_f64).unwrap_or(0.0),
                lrc,
                ..Default::default()
            })
        })
        .take(20)
        .collect()
}

/// Looks up synced lyrics for a song and returns candidates, best first.
pub fn search(title: &str, artist: &str, album: &str, duration: f64) -> Vec<Candidate> {
    let guesses = names(title, artist);
    let Some((t, a)) = guesses.first().cloned() else { return Vec::new() };
    let mut all: Vec<Candidate> = Vec::new();
    let good = |all: &[Candidate]| all.iter().any(|c| c.fits(duration) && score(c, title, artist, duration) >= 100.0);
    let mut ask = |url: &str| {
        if let Ok(v) = crate::net::get_json(url) {
            all.extend(candidates_from_json(&v).into_iter().filter(|c| !parse_lrc(&c.lrc).is_empty()));
        }
        good(&all)
    };
    let mut found = false;
    for (t, a) in &guesses {
        let (t, a) = (percent_encode(t), percent_encode(a));
        if duration > 0.0 && !a.is_empty() {
            found |= ask(&format!("https://lrclib.net/api/get?track_name={t}&artist_name={a}&album_name={}&duration={}", percent_encode(album), duration.round() as u64));
        }
        found |= ask(&format!("https://lrclib.net/api/search?track_name={t}&artist_name={a}"));
        if found {
            break;
        }
    }
    if !found {
        found = ask(&format!("https://lrclib.net/api/search?q={}", percent_encode(&format!("{t} {a}"))));
    }
    if !found {
        all.extend(netease(&t, &a));
    }
    rank(all, title, artist, duration)
}

/// Second source for songs LRCLIB does not have, using NetEase Cloud Music's
/// public web endpoints. At most three lyric requests per song.
fn netease(title: &str, artist: &str) -> Vec<Candidate> {
    let url = format!("https://music.163.com/api/search/get?s={}&type=1&limit=6", percent_encode(&format!("{title} {artist}")));
    let Ok(v) = crate::net::get_json(&url) else { return Vec::new() };
    let mut out = Vec::new();
    for (id, mut cand) in netease_songs(&v).into_iter().take(3) {
        let url = format!("https://music.163.com/api/song/lyric?id={id}&lv=1");
        if let Some(lrc) = crate::net::get_json(&url).ok().and_then(|l| l.pointer("/lrc/lyric").and_then(|x| x.as_str()).map(str::to_string)) {
            if !parse_lrc(&lrc).is_empty() {
                cand.lrc = lrc;
                out.push(cand);
            }
        }
    }
    out
}

fn netease_songs(v: &serde_json::Value) -> Vec<(u64, Candidate)> {
    let Some(songs) = v.pointer("/result/songs").and_then(|s| s.as_array()) else { return Vec::new() };
    songs
        .iter()
        .filter_map(|s| {
            let id = s.get("id")?.as_u64()?;
            let name = s.get("name")?.as_str()?.to_string();
            let artist = s.get("artists").and_then(|a| a.as_array()).map(|a| a.iter().filter_map(|x| x.get("name")?.as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
            let album = s.pointer("/album/name").and_then(|x| x.as_str()).unwrap_or_default().to_string();
            let duration = s.get("duration").and_then(|d| d.as_f64()).unwrap_or(0.0) / 1000.0;
            Some((id, Candidate { source: "NetEase".into(), track: name, artist, album, duration, ..Default::default() }))
        })
        .collect()
}

pub fn rank(mut all: Vec<Candidate>, title: &str, artist: &str, duration: f64) -> Vec<Candidate> {
    for c in &mut all {
        c.score = score(c, title, artist, duration);
    }
    all.retain(|c| c.score > 0.0);
    all.sort_by(|a, b| b.score.total_cmp(&a.score));
    all.dedup_by(|a, b| a.lrc == b.lrc);
    all.truncate(6);
    all
}

fn key(title: &str, artist: &str) -> String {
    format!("{}|{}", norm(title), norm(artist))
}

fn hash(s: &str) -> u64 {
    // FNV-1a, stable across runs for cache file names.
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Disk caches for lyrics, offsets and translations.
pub struct Store {
    dir: PathBuf,
    offsets: HashMap<String, f64>,
}

impl Store {
    pub fn new(data: &Path) -> Self {
        let dir = data.join("lyrics");
        let offsets = std::fs::read(dir.join("offsets.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self { dir, offsets }
    }

    pub fn offset(&self, title: &str, artist: &str) -> f64 {
        self.offsets.get(&key(title, artist)).copied().unwrap_or(0.0)
    }

    pub fn set_offset(&mut self, title: &str, artist: &str, seconds: f64) {
        let k = key(title, artist);
        if seconds.abs() < 0.01 {
            self.offsets.remove(&k);
        } else {
            self.offsets.insert(k, (seconds * 10.0).round() / 10.0);
        }
        if let Ok(b) = serde_json::to_vec(&self.offsets) {
            let _ = crate::config::write_atomic(&self.dir.join("offsets.json"), &b);
        }
    }

    pub fn cached(&self, title: &str, artist: &str) -> Option<Vec<Candidate>> {
        let path = self.dir.join(format!("{:016x}.json", hash(&key(title, artist))));
        let list: Vec<Candidate> = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
        // "Nothing found" may only mean that the internet was away.
        let old = || std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok()).is_none_or(|a| a.as_secs() > 6 * 3600);
        if list.is_empty() && old() { None } else { Some(list) }
    }

    pub fn save(&self, title: &str, artist: &str, cands: &[Candidate]) {
        if let Ok(b) = serde_json::to_vec(cands) {
            let _ = crate::config::write_atomic(&self.dir.join(format!("{:016x}.json", hash(&key(title, artist)))), &b);
        }
    }

    pub fn translation(&self, lrc: &str, lang: &str) -> Option<Vec<String>> {
        let b = std::fs::read(self.dir.join(format!("tr-{lang}-{:016x}.json", hash(lrc)))).ok()?;
        serde_json::from_slice(&b).ok()
    }

    pub fn save_translation(&self, lrc: &str, lang: &str, lines: &[String]) {
        if let Ok(b) = serde_json::to_vec(lines) {
            let _ = crate::config::write_atomic(&self.dir.join(format!("tr-{lang}-{:016x}.json", hash(lrc))), &b);
        }
    }
}

/// Translates lyric lines in batches. Instrumental lines stay empty. Lines
/// already in the target language come back unchanged and are blanked so the
/// island does not repeat them.
pub fn translate(lines: &[Line], lang: &str) -> Result<Vec<String>, String> {
    let mut out = vec![String::new(); lines.len()];
    let idx: Vec<usize> = (0..lines.len()).filter(|&i| !is_instrumental(&lines[i].text)).collect();
    for chunk in idx.chunks(40) {
        let joined = chunk.iter().map(|&i| lines[i].text.replace('\n', " ")).collect::<Vec<_>>().join("\n");
        let url = format!(
            "https://translate.googleapis.com/translate_a/single?client=gtx&sl=auto&tl={}&dt=t&q={}",
            percent_encode(lang),
            percent_encode(&joined)
        );
        let v = crate::net::get_json(&url)?;
        let mut text = String::new();
        if let Some(parts) = v.get(0).and_then(Value::as_array) {
            for p in parts {
                if let Some(s) = p.get(0).and_then(Value::as_str) {
                    text.push_str(s);
                }
            }
        }
        let detected = v.get(2).and_then(Value::as_str).unwrap_or("");
        let pieces: Vec<&str> = text.split('\n').collect();
        if pieces.len() == chunk.len() && !detected.eq_ignore_ascii_case(lang) {
            for (k, &i) in chunk.iter().enumerate() {
                let t = pieces[k].trim();
                if !t.eq_ignore_ascii_case(lines[i].text.trim()) {
                    out[i] = t.to_string();
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_parsing() {
        let l = parse_lrc("[ar:Someone]\n[00:01.50]First\n[00:10.00][00:20.00]Twice\nplain\n[01:02,25]Comma\n[offset:500]");
        assert_eq!(l.len(), 4);
        assert!((l[0].at - 1.0).abs() < 1e-9);
        assert_eq!(l[1].text, "Twice");
        assert!((l[3].at - 61.75).abs() < 1e-9);
        assert_eq!(line_at(&l, 0.5), None);
        assert_eq!(line_at(&l, 9.4), Some(0));
        assert_eq!(line_at(&l, 25.0), Some(2));
        assert_eq!(line_at(&l, 999.0), Some(3));
        assert!(is_instrumental(" ♪ "));
        assert!(!is_instrumental("hi"));
    }

    #[test]
    fn cleaning_and_ranking() {
        assert_eq!(clean_title("Low Tide (Official Video) [HD]"), "Low Tide");
        assert_eq!(clean_title("Harbor Song feat. Someone"), "Harbor Song");
        assert_eq!(clean_title("Song (Acoustic)"), "Song (Acoustic)");
        assert_eq!(clean_artist("Wisp Band - Topic"), "Wisp Band");
        assert_eq!(clean_artist("A, B & C"), "A");
        let good = Candidate { track: "Low Tide".into(), artist: "Wisp Band".into(), duration: 200.0, lrc: "[00:01.00]x".into(), ..Default::default() };
        let far = Candidate { track: "Low Tide".into(), artist: "Other".into(), duration: 260.0, lrc: "[00:01.00]y".into(), ..Default::default() };
        let r = rank(vec![far, good.clone()], "Low Tide (Official Video)", "Wisp Band - Topic", 201.0);
        assert_eq!(r[0].lrc, good.lrc);
        assert_eq!(percent_encode("a b&ç"), "a%20b%26%C3%A7");
        assert_eq!(clean_title("Low Tide (Acoustic) (Official Video)"), "Low Tide (Acoustic)");
        assert_eq!(clean_title("Harbor - Low Tide Official Music Video"), "Harbor - Low Tide");
        assert_eq!(clean_title("【MV】東京 (Live)"), "東京");
        assert_eq!(clean_title("Lyrics"), "Lyrics");
    }

    #[test]
    fn video_titles_are_understood() {
        let first = |t: &str, a: &str| names(t, a).remove(0);
        let own = |t: &str, a: &str| (t.to_string(), a.to_string());
        assert_eq!(first("Harbor Lights - Low Tide (Official Video)", "Shore Records"), own("Low Tide", "Harbor Lights"));
        assert_eq!(first("Low Tide - Harbor Lights", "Harbor Lights"), own("Low Tide", "Harbor Lights"));
        assert_eq!(first("Low Tide - Remastered 2011", "Harbor Lights"), own("Low Tide", "Harbor Lights"));
        assert_eq!(first("Low Tide", "Harbor Lights - Topic"), own("Low Tide", "Harbor Lights"));
        assert!(names("", "x").is_empty());
    }

    /// The version with the length of the video wins, and one that cannot be
    /// in time says so.
    #[test]
    fn length_decides() {
        let c = |duration, lrc: &str, artist: &str| Candidate { track: "Low Tide".into(), artist: artist.into(), duration, lrc: lrc.into(), ..Default::default() };
        let all = vec![c(200.0, "[00:01.00]album", "Harbor Lights"), c(231.0, "[00:32.00]video", "Harbor Lights"), c(231.0, "[00:01.00]other", "Someone")];
        let r = rank(all.clone(), "Harbor Lights - Low Tide (Official Video)", "Shore Records", 230.0);
        assert!(r[0].lrc.ends_with("video") && r[0].fits(230.0));
        let r = rank(all.clone(), "Low Tide", "Harbor Lights", 200.0);
        assert!(r[0].lrc.ends_with("album"));
        assert_eq!(r.len(), 2, "another artist with another length is another song");
        assert!(!r[0].fits(230.0) && r[0].fits(0.0));
        let mut all = all;
        all[0].picked = true;
        let r = rank(all, "Low Tide", "Harbor Lights", 230.0);
        assert!(r[0].picked && r[0].fits(230.0), "the person's choice stays");
    }

    #[test]
    fn offsets_persist() {
        let d = std::env::temp_dir().join(format!("wisp-lyr-{}", std::process::id()));
        let mut s = Store::new(&d);
        s.set_offset("Song", "Band", 0.44);
        assert!((Store::new(&d).offset("song", "BAND") - 0.4).abs() < 1e-9);
        s.set_offset("Song", "Band", 0.0);
        assert_eq!(Store::new(&d).offset("Song", "Band"), 0.0);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn netease_search_parsing() {
        let v: serde_json::Value = serde_json::from_str(r#"{"result":{"songs":[{"id":7,"name":"Low Tide","artists":[{"name":"Harbor"},{"name":"Lights"}],"album":{"name":"Shore"},"duration":201000}]}}"#).unwrap();
        let s = netease_songs(&v);
        assert_eq!((s[0].0, s[0].1.artist.as_str(), s[0].1.duration), (7, "Harbor, Lights", 201.0));
    }

    /// Asks the real servers: `cargo test real_videos -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs the internet"]
    fn real_videos() {
        for (title, by, len) in [
            ("Coldplay - Yellow (Official Video)", "Coldplay", 272.0),
            ("Queen – Bohemian Rhapsody (Official Video Remastered)", "Queen Official", 359.0),
            ("a-ha - Take On Me (Official Video) [4K]", "a-ha", 243.0),
            ("Tulus - Hati-Hati di Jalan (Official Lyric Video)", "Musik Tulus", 243.0),
            ("Rick Astley - Never Gonna Give You Up (Official Video) (4K Remaster)", "Rick Astley", 213.0),
            ("Yellow", "Coldplay - Topic", 267.0),
            ("Michael Jackson - Thriller (Official 4K Video)", "michaeljacksonVEVO", 822.0),
        ] {
            let r = search(title, by, "", len);
            let c = r.first().cloned().unwrap_or_default();
            println!("{title} | {len} -> {} - {} | {} {} fits {} of {}", c.artist, c.track, c.duration, c.source, r.first().is_some_and(|c| c.fits(len)), r.len());
        }
    }
}
