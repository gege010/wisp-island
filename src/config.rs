//! User settings, stored as JSON in the data folder.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    #[default]
    Pill,
    Notch,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub language: String,
    pub shape: Shape,
    /// "primary", "cursor", or a 1-based monitor number.
    pub monitor: String,
    pub hud: bool,
    pub hide_windows_osd: bool,
    pub lyrics: bool,
    pub translate: bool,
    pub translate_to: String,
    pub clock_date: bool,
    pub clock_24h: bool,
    pub downloads: bool,
    pub compact_when_maximized: bool,
    pub hide_in_fullscreen: bool,
    pub notifications: bool,
    pub autostart: bool,
    pub privacy_dots: bool,
    pub focus_minutes: u32,
    pub break_minutes: u32,
    /// The next part (focus or break) starts by itself.
    pub focus_auto: bool,
    /// A soft sound when a part is over.
    pub focus_sound: bool,
    /// The sound of the timer and the alarm, one of `sound::TONES`.
    pub tone: String,
    pub snooze_minutes: u32,
    /// Keep a history of what is copied.
    pub clipboard: bool,
    /// Confirm a copy with a small bubble beside the island.
    pub copy_bubble: bool,
    /// Show a working agent as a small bubble.
    pub agent_bubble: bool,
    /// Show the banners of other apps in the island.
    pub app_banners: bool,
    /// The mouse wheel over the closed island changes the volume.
    pub wheel_volume: bool,
    /// Colour of the island, one of `theme::INKS`.
    pub ink: String,
    /// Size of the island in percent.
    pub size: u32,
    pub air_quality: bool,
    pub voice: bool,
    pub voice_model: String,
    pub voice_language: String,
    /// Keys held with Space for voice typing: "alt-shift", "ctrl-alt" or "ctrl-shift".
    pub voice_keys: String,
    /// Voice typing ends by itself after a pause.
    pub voice_auto_stop: bool,
    pub transfer: bool,
    pub pulse_watch: Option<usize>,
    pub pulse_masked: bool,
    pub pulse_alert: u8,
    pub update_check: bool,
    pub tour_done: bool,
    pub reduce_motion: bool,
    /// The key of the chosen place in `places`.
    pub city: String,
    /// The person's own cities. Empty until one is chosen.
    pub places: Vec<crate::day::Place>,
    /// Cities of the world clock.
    pub clocks: Vec<crate::day::Place>,
    /// World clock keys of versions before 0.7, turned into `clocks`.
    pub world_clocks: Vec<String>,
    pub weather: bool,
    pub water_minutes: u32,
    pub eye_minutes: u32,
    pub water_goal: u8,
    pub sys_pill: bool,
    /// Follow Codex: its quota, its work and its "done" message.
    pub codex_auto: bool,
    /// Follow Claude Code in the same way.
    pub claude_auto: bool,
    /// Tell when an agent finishes its work.
    pub agent_done: bool,
    /// Look a cover up online when the player shares none.
    pub online_covers: bool,
    /// Settings window: "auto" (like Windows), "light" or "dark".
    pub theme: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "id".into(),
            shape: Shape::Pill,
            monitor: "primary".into(),
            hud: true,
            hide_windows_osd: true,
            lyrics: true,
            translate: false,
            translate_to: "id".into(),
            clock_date: false,
            clock_24h: true,
            downloads: true,
            compact_when_maximized: false,
            hide_in_fullscreen: true,
            notifications: true,
            autostart: false,
            privacy_dots: true,
            focus_minutes: 25,
            break_minutes: 5,
            focus_auto: false,
            focus_sound: true,
            tone: "chime".into(),
            snooze_minutes: 5,
            clipboard: true,
            copy_bubble: true,
            agent_bubble: true,
            app_banners: false,
            wheel_volume: true,
            ink: "obsidian".into(),
            size: 100,
            air_quality: true,
            voice: false,
            voice_model: "base".into(),
            voice_language: "auto".into(),
            voice_keys: "alt-shift".into(),
            voice_auto_stop: true,
            transfer: false,
            pulse_watch: None,
            pulse_masked: false,
            pulse_alert: 15,
            update_check: true,
            tour_done: false,
            reduce_motion: false,
            city: "jakarta".into(),
            places: Vec::new(),
            clocks: Vec::new(),
            world_clocks: vec!["london".into(), "new_york".into(), "tokyo".into()],
            weather: true,
            water_minutes: 0,
            eye_minutes: 0,
            water_goal: 8,
            sys_pill: false,
            codex_auto: true,
            claude_auto: true,
            agent_done: true,
            online_covers: true,
            theme: "auto".into(),
        }
    }
}

impl Settings {
    /// The chosen place, if there is one.
    pub fn place(&self) -> Option<&crate::day::Place> {
        self.places.iter().find(|p| p.key == self.city)
    }

    /// Adds a place and makes it the chosen one.
    pub fn add_place(&mut self, p: crate::day::Place) {
        self.city = p.key.clone();
        if !self.places.iter().any(|q| q.key == p.key) {
            // Full: the oldest one makes room.
            if self.places.len() >= crate::day::MAX_PLACES {
                self.places.remove(0);
            }
            self.places.push(p);
        }
    }

    pub fn remove_place(&mut self, key: &str) {
        self.places.retain(|p| p.key != key);
        if self.city == key {
            self.city = self.places.first().map_or("jakarta".into(), |p| p.key.clone());
        }
    }

    pub fn en(&self) -> bool {
        self.language == "en"
    }

    /// Whether Wisp shows this Agent Pulse source at all.
    pub fn follows(&self, slot: usize) -> bool {
        match slot {
            0 => self.codex_auto,
            1 => self.claude_auto,
            _ => true,
        }
    }

    /// The voice typing shortcut as people write it.
    pub fn voice_shortcut(&self) -> &'static str {
        match self.voice_keys.as_str() {
            "ctrl-alt" => "Ctrl+Alt+Space",
            "ctrl-shift" => "Ctrl+Shift+Space",
            _ => "Alt+Shift+Space",
        }
    }

    /// Keeps values inside the ranges the UI offers.
    pub fn sanitize(&mut self) {
        let known = |k: &str| crate::day::CITIES.iter().find(|c| c.key == k).map(|c| c.place());
        // Before 0.7 one of a few big cities was chosen. The first of them
        // was only the default, so it does not count as a choice.
        if self.places.is_empty() && self.city != "jakarta" {
            self.places.extend(known(&self.city));
        }
        for k in std::mem::take(&mut self.world_clocks) {
            self.clocks.extend(known(&k));
        }
        for (list, max) in [(&mut self.places, crate::day::MAX_PLACES), (&mut self.clocks, 3)] {
            let mut seen = Vec::new();
            list.retain(|p| p.valid() && !seen.contains(&p.key) && {
                seen.push(p.key.clone());
                true
            });
            list.truncate(max);
        }
        if !self.places.iter().any(|p| p.key == self.city) {
            self.city = self.places.first().map_or("jakarta".into(), |p| p.key.clone());
        }
        if !matches!(self.water_minutes, 0 | 30 | 45 | 60 | 90) {
            self.water_minutes = 0;
        }
        if !matches!(self.eye_minutes, 0 | 20 | 30 | 45) {
            self.eye_minutes = 0;
        }
        self.water_goal = self.water_goal.clamp(4, 12);
        self.snooze_minutes = self.snooze_minutes.clamp(1, 60);
        if !crate::sound::TONES.iter().any(|t| t.0 == self.tone) {
            self.tone = "chime".into();
        }
        if !matches!(self.language.as_str(), "id" | "en") {
            self.language = "id".into();
        }
        if !matches!(self.focus_minutes, 1..=180) {
            self.focus_minutes = 25;
        }
        if !matches!(self.break_minutes, 1..=60) {
            self.break_minutes = 5;
        }
        if !crate::theme::INKS.iter().any(|i| i.key == self.ink) {
            self.ink = "obsidian".into();
        }
        if !matches!(self.size, 80..=150) {
            self.size = 100;
        }
        if !matches!(self.voice_model.as_str(), "base" | "small") {
            self.voice_model = "base".into();
        }
        if !matches!(self.voice_language.as_str(), "auto" | "id" | "en") {
            self.voice_language = "auto".into();
        }
        if !matches!(self.voice_keys.as_str(), "alt-shift" | "ctrl-alt" | "ctrl-shift") {
            self.voice_keys = "alt-shift".into();
        }
        if self.monitor != "primary" && self.monitor != "cursor" && self.monitor.parse::<u8>().is_err() {
            self.monitor = "primary".into();
        }
        if !matches!(self.theme.as_str(), "auto" | "light" | "dark") {
            self.theme = "auto".into();
        }
        self.pulse_alert = self.pulse_alert.clamp(5, 50);
        if self.translate_to.len() > 8 || !self.translate_to.chars().all(|c| c.is_ascii_alphabetic() || c == '-') {
            self.translate_to = "id".into();
        }
        if self.pulse_watch.is_some_and(|w| w > 2) {
            self.pulse_watch = None;
        }
    }

    pub fn path(dir: &Path) -> PathBuf {
        dir.join("settings.json")
    }

    pub fn load(dir: &Path) -> Self {
        let mut s: Settings = std::fs::read(Self::path(dir))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        s.sanitize();
        s
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        write_atomic(&Self::path(dir), &serde_json::to_vec_pretty(self)?)
    }

    /// Writes these settings to a file the user picked (export).
    pub fn save_to(&self, file: &Path) -> std::io::Result<()> {
        let body = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(file, body)
    }

    pub fn import(file: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
        if bytes.len() > 64 * 1024 {
            return Err("File too large".into());
        }
        let mut s: Settings = serde_json::from_slice(&bytes).map_err(|_| "Not a Wisp settings file".to_string())?;
        s.sanitize();
        Ok(s)
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

pub fn data_dir(custom: Option<PathBuf>) -> PathBuf {
    custom.unwrap_or_else(|| {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir())
            .join("Wisp")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_sanitize() {
        let dir = std::env::temp_dir().join(format!("wisp-cfg-{}", std::process::id()));
        let mut s = Settings { language: "en".into(), focus_minutes: 45, ..Settings::default() };
        s.save(&dir).unwrap();
        let read = Settings::load(&dir);
        s.sanitize();
        assert_eq!(read, s);
        assert_eq!(read.clocks.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(), ["london", "new_york", "tokyo"]);
        // A city chosen before 0.7 stays; an empty world clock stays empty.
        std::fs::write(Settings::path(&dir), br#"{"city":"tokyo","world_clocks":[]}"#).unwrap();
        let old = Settings::load(&dir);
        assert_eq!((old.place().unwrap().name.as_str(), old.clocks.len()), ("Tokyo", 0));
        old.save(&dir).unwrap();
        assert_eq!(Settings::load(&dir), old);
        std::fs::write(Settings::path(&dir), br#"{"language":"xx","focus_minutes":999,"monitor":"evil","pulse_watch":9}"#).unwrap();
        let t = Settings::load(&dir);
        assert_eq!(t.language, "id");
        assert_eq!(t.focus_minutes, 25);
        assert_eq!(t.monitor, "primary");
        assert_eq!(t.pulse_watch, None);
        s.language = "id".into();
        let _ = std::fs::remove_dir_all(dir);
    }
}
