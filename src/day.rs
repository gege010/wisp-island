//! The "Today" tab: sunrise and sunset, a world clock, weather, water and eye
//! breaks, and a small to-do list. Everything here is computed locally except
//! the weather.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub struct City {
    pub key: &'static str,
    pub name: &'static str,
    pub lat: f64,
    pub lon: f64,
    /// Windows time zone key, used for the real offset including daylight saving.
    pub tz: &'static str,
    /// Standard offset from UTC in minutes, used when Windows cannot tell.
    pub std_offset: i32,
}

const fn c(key: &'static str, name: &'static str, lat: f64, lon: f64, tz: &'static str, std_offset: i32) -> City {
    City { key, name, lat, lon, tz, std_offset }
}

pub const CITIES: [City; 24] = [
    c("jakarta", "Jakarta", -6.2088, 106.8456, "SE Asia Standard Time", 420),
    c("singapore", "Singapore", 1.3521, 103.8198, "Singapore Standard Time", 480),
    c("bangkok", "Bangkok", 13.7563, 100.5018, "SE Asia Standard Time", 420),
    c("manila", "Manila", 14.5995, 120.9842, "Singapore Standard Time", 480),
    c("tokyo", "Tokyo", 35.6762, 139.6503, "Tokyo Standard Time", 540),
    c("seoul", "Seoul", 37.5665, 126.9780, "Korea Standard Time", 540),
    c("shanghai", "Shanghai", 31.2304, 121.4737, "China Standard Time", 480),
    c("mumbai", "Mumbai", 19.0760, 72.8777, "India Standard Time", 330),
    c("dubai", "Dubai", 25.2048, 55.2708, "Arabian Standard Time", 240),
    c("istanbul", "Istanbul", 41.0082, 28.9784, "Turkey Standard Time", 180),
    c("nairobi", "Nairobi", -1.2921, 36.8219, "E. Africa Standard Time", 180),
    c("johannesburg", "Johannesburg", -26.2041, 28.0473, "South Africa Standard Time", 120),
    c("lagos", "Lagos", 6.5244, 3.3792, "W. Central Africa Standard Time", 60),
    c("berlin", "Berlin", 52.5200, 13.4050, "W. Europe Standard Time", 60),
    c("paris", "Paris", 48.8566, 2.3522, "Romance Standard Time", 60),
    c("london", "London", 51.5072, -0.1276, "GMT Standard Time", 0),
    c("sao_paulo", "São Paulo", -23.5505, -46.6333, "E. South America Standard Time", -180),
    c("mexico_city", "Mexico City", 19.4326, -99.1332, "Central Standard Time (Mexico)", -360),
    c("new_york", "New York", 40.7128, -74.0060, "Eastern Standard Time", -300),
    c("chicago", "Chicago", 41.8781, -87.6298, "Central Standard Time", -360),
    c("los_angeles", "Los Angeles", 34.0522, -118.2437, "Pacific Standard Time", -480),
    c("honolulu", "Honolulu", 21.3069, -157.8583, "Hawaiian Standard Time", -600),
    c("sydney", "Sydney", -33.8688, 151.2093, "AUS Eastern Standard Time", 600),
    c("auckland", "Auckland", -36.8485, 174.7633, "New Zealand Standard Time", 720),
];

pub fn city(key: &str) -> &'static City {
    CITIES.iter().find(|c| c.key == key).unwrap_or(&CITIES[0])
}

/// A place the person chose: any city, town or district in the world.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub key: String,
    pub name: String,
    /// "Kota Malang, Jawa Timur, Indonesia": tells places of one name apart.
    pub region: String,
    pub lat: f64,
    pub lon: f64,
    /// Windows time zone key.
    pub tz: String,
    pub std_offset: i32,
}

pub const MAX_PLACES: usize = 8;

impl City {
    pub fn place(&self) -> Place {
        Place { key: self.key.into(), name: self.name.into(), region: String::new(), lat: self.lat, lon: self.lon, tz: self.tz.into(), std_offset: self.std_offset }
    }
}

impl Place {
    /// `tz` is an IANA name here; the host turns it into the Windows key.
    pub fn new(name: String, region: String, lat: f64, lon: f64, tz: String) -> Place {
        // Good enough until the time zone is known.
        let std_offset = (lon / 15.0).round() as i32 * 60;
        Place { key: format!("{lat:.3},{lon:.3}"), name, region, lat, lon, tz, std_offset }
    }

    pub fn valid(&self) -> bool {
        (-90.0..=90.0).contains(&self.lat)
            && (-180.0..=180.0).contains(&self.lon)
            && !self.name.trim().is_empty()
            && self.name.chars().count() <= 80
            && self.region.chars().count() <= 200
            && !self.key.is_empty()
            && self.key.len() <= 40
            && self.std_offset.abs() <= 14 * 60
    }
}

pub fn search_url(query: &str, en: bool) -> String {
    format!("https://geocoding-api.open-meteo.com/v1/search?name={}&count=10&language={}&format=json", crate::lyrics::percent_encode(query.trim()), if en { "en" } else { "id" })
}

/// "Kota Malang" and "Kabupaten Malang" without the kind of place.
fn bare(s: &str) -> &str {
    ["Kabupaten ", "Kotamadya ", "Kota "].iter().find_map(|p| s.strip_prefix(p)).unwrap_or(s)
}

pub fn parse_places(v: &serde_json::Value) -> Vec<Place> {
    let mut out: Vec<Place> = Vec::new();
    for r in v.get("results").and_then(|r| r.as_array()).into_iter().flatten() {
        let s = |k: &str| r.get(k).and_then(|x| x.as_str()).unwrap_or("").trim();
        let n = |k: &str| r.get(k).and_then(|x| x.as_f64());
        let (Some(lat), Some(lon)) = (n("latitude"), n("longitude")) else { continue };
        // Towns, districts and islands; no mountains, airports or hotels.
        if !["PPL", "ADM", "ISL"].iter().any(|k| s("feature_code").starts_with(k)) {
            continue;
        }
        let near = s("admin2");
        // The list says "Kabupaten Malang" for the city of Malang; the region
        // next to it tells which one it is.
        let name = if [near, s("admin1")].iter().any(|a| bare(s("name")) == bare(a)) { bare(s("name")) } else { s("name") };
        let mut region: Vec<&str> = Vec::new();
        for part in [near, s("admin1"), s("country")] {
            if !part.is_empty() && part != name && !region.contains(&part) {
                region.push(part);
            }
        }
        let p = Place::new(name.into(), region.join(", "), lat, lon, s("timezone").into());
        if p.valid() && !out.iter().any(|o| o.name == p.name && o.region == p.region) {
            out.push(p);
        }
    }
    out
}

/// The name of a spot. Only a rounded position (about 1 km) leaves the PC.
pub fn reverse_url(lat: f64, lon: f64, en: bool) -> String {
    format!("https://api.bigdatacloud.net/data/reverse-geocode-client?latitude={lat:.2}&longitude={lon:.2}&localityLanguage={}", if en { "en" } else { "id" })
}

/// City and region of a spot.
pub fn parse_reverse(v: &serde_json::Value) -> Option<(String, String)> {
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    let (city, near, country) = (s("city"), s("locality"), s("countryName"));
    let name = if city.is_empty() { near.clone() } else { city };
    let region: Vec<String> = [near, country].into_iter().filter(|x| !x.is_empty() && *x != name).collect();
    (!name.is_empty()).then(|| (name, region.join(", ")))
}

/// Days since 2000-01-01 12:00 UTC, at 0:00 UTC of a civil date.
fn days_j2000(y: i32, m: u32, d: u32) -> f64 {
    let (y, m) = if m <= 2 { (y - 1, m + 12) } else { (y, m) };
    let a = (y as f64 / 100.0).floor();
    let b = 2.0 - a + (a / 4.0).floor();
    let jd = (365.25 * (y as f64 + 4716.0)).floor() + (30.6001 * (m as f64 + 1.0)).floor() + d as f64 + b - 1524.5;
    jd - 2451545.0
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Sun {
    /// Sunrise and sunset as minutes after local midnight.
    Day { rise: i32, set: i32 },
    /// The sun stays up all day (polar summer).
    AlwaysUp,
    /// The sun stays down all day (polar winter).
    #[default]
    AlwaysDown,
}

/// Sunrise and sunset for a city on a local date, with `offset` minutes from UTC.
pub fn sun_times(c: &Place, y: i32, m: u32, d: u32, offset: i32) -> Sun {
    let rad = std::f64::consts::PI / 180.0;
    let tz = offset as f64 / 60.0;
    let n = days_j2000(y, m, d) + (12.0 - tz) / 24.0;
    // Low-precision solar coordinates (good to about a minute).
    let g = (357.529 + 0.98560028 * n).rem_euclid(360.0) * rad;
    let q = (280.459 + 0.98564736 * n).rem_euclid(360.0);
    let lambda = (q + 1.915 * g.sin() + 0.020 * (2.0 * g).sin()) * rad;
    let eps = (23.439 - 0.00000036 * n) * rad;
    let decl = (eps.sin() * lambda.sin()).asin();
    let ra = (eps.cos() * lambda.sin()).atan2(lambda.cos()) / rad / 15.0;
    let eqt = (q / 15.0 - ra.rem_euclid(24.0) + 12.0).rem_euclid(24.0) - 12.0;
    let noon = 12.0 + tz - c.lon / 15.0 - eqt;
    let phi = c.lat * rad;
    // The sun's centre 0.833° below the horizon: refraction plus its radius.
    let v = ((-0.833 * rad).sin() - phi.sin() * decl.sin()) / (phi.cos() * decl.cos());
    if v <= -1.0 {
        return Sun::AlwaysUp;
    }
    if v >= 1.0 {
        return Sun::AlwaysDown;
    }
    let half = v.acos() / rad / 15.0;
    let min = |h: f64| ((h * 60.0).round() as i32).rem_euclid(1440);
    Sun::Day { rise: min(noon - half), set: min(noon + half) }
}

/// "+3h", "-12h 30m": how far a city's clock is from yours.
pub fn offset_label(diff_min: i32) -> String {
    let sign = if diff_min < 0 { "-" } else { "+" };
    let a = diff_min.abs();
    if a % 60 == 0 { format!("{sign}{}h", a / 60) } else { format!("{sign}{}h {}m", a / 60, a % 60) }
}

pub fn hhmm(min: i32) -> String {
    format!("{:02}:{:02}", min.rem_euclid(1440) / 60, min.rem_euclid(60))
}

/// "09:30" → minutes after midnight.
pub fn parse_hhmm(s: &str) -> Option<i32> {
    let (h, m) = s.trim().split_once([':', '.'])?;
    let (h, m): (i32, i32) = (h.parse().ok()?, m.parse().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m) && s.trim().len() <= 5).then_some(h * 60 + m)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Todo {
    pub id: u64,
    pub title: String,
    #[serde(default)]
    pub done: bool,
    /// Repeats every day: ticks clear at midnight.
    #[serde(default)]
    pub daily: bool,
    /// Reminder time, minutes after midnight.
    #[serde(default)]
    pub at: Option<i32>,
}

/// Something that rings at a time of the day.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Alarm {
    pub id: u64,
    /// Minutes after midnight.
    pub at: i32,
    #[serde(default)]
    pub label: String,
    /// The days it rings, Monday in the lowest bit. 0: only once.
    #[serde(default)]
    pub days: u8,
    pub on: bool,
}

pub const EVERY_DAY: u8 = 0x7f;
pub const WORKDAYS: u8 = 0x1f;

impl Alarm {
    /// Minutes count from 1 January 1601, a Monday.
    fn due(&self, minute: i64) -> bool {
        minute.rem_euclid(1440) == self.at as i64 && (self.days == 0 || self.days >> minute.div_euclid(1440).rem_euclid(7) & 1 == 1)
    }

    /// The last time it was due from one minute to another, both included.
    pub fn rang(&self, from: i64, to: i64) -> Option<i64> {
        (0..8).map(|d| (to.div_euclid(1440) - d) * 1440 + self.at as i64).find(|m| *m <= to && self.due(*m)).filter(|m| *m >= from)
    }

    /// The next time it is due after a minute.
    pub fn next(&self, now: i64) -> i64 {
        (0..8).map(|d| (now.div_euclid(1440) + d) * 1440 + self.at as i64).find(|m| *m > now && self.due(*m)).unwrap_or(now + 1440)
    }
}

/// "Every day", "Mon–Fri", "Tue, Sat"; what is empty rings once.
pub fn days_text(days: u8, en: bool) -> String {
    let names = if en { ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] } else { ["Sen", "Sel", "Rab", "Kam", "Jum", "Sab", "Min"] };
    match days & EVERY_DAY {
        0 => if en { "Once" } else { "Sekali" }.into(),
        EVERY_DAY => if en { "Every day" } else { "Tiap hari" }.into(),
        WORKDAYS => format!("{}–{}", names[0], names[4]),
        0x60 => if en { "Weekend" } else { "Akhir pekan" }.into(),
        d => (0..7).filter(|i| d >> i & 1 == 1).map(|i| names[i]).collect::<Vec<_>>().join(", "),
    }
}

/// "7h 20m" for a number of minutes.
pub fn span(min: i64, en: bool) -> String {
    let (d, h, m) = (min / 1440, min / 60 % 24, min % 60);
    let (dd, hh, mm) = if en { ("d", "h", "m") } else { ("h", "j", "m") };
    match (d, h, m) {
        (0, 0, m) => format!("{m}{mm}"),
        (0, h, 0) => format!("{h}{hh}"),
        (0, h, m) => format!("{h}{hh} {m}{mm}"),
        (d, 0, _) => format!("{d}{dd}"),
        (d, h, _) => format!("{d}{dd} {h}{hh}"),
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DayStore {
    pub todos: Vec<Todo>,
    pub alarms: Vec<Alarm>,
    /// The day the water count and daily ticks belong to, as YYYY-MM-DD.
    pub date: String,
    pub water: u8,
    #[serde(skip)]
    path: PathBuf,
}

pub const MAX_TODOS: usize = 40;
pub const MAX_ALARMS: usize = 20;

impl DayStore {
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("today.json");
        let mut s: DayStore = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        s.todos.truncate(MAX_TODOS);
        for t in &mut s.todos {
            t.title = clean_title(&t.title);
        }
        s.alarms.truncate(MAX_ALARMS);
        for a in &mut s.alarms {
            a.at = a.at.rem_euclid(1440);
            a.days &= EVERY_DAY;
            a.label = clean_title(&a.label);
        }
        s.path = path;
        s
    }

    pub fn save(&self) {
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let _ = crate::config::write_atomic(&self.path, &b);
        }
    }

    /// Starts a new day: resets water and daily ticks, drops finished one-off items.
    pub fn roll(&mut self, today: &str) -> bool {
        if self.date == today {
            return false;
        }
        let first = self.date.is_empty();
        self.date = today.to_string();
        self.water = 0;
        if !first {
            self.todos.retain(|t| t.daily || !t.done);
            for t in &mut self.todos {
                t.done = false;
            }
        }
        true
    }

    pub fn add(&mut self, title: &str, daily: bool, at: Option<i32>) -> Option<u64> {
        let title = clean_title(title);
        if title.is_empty() || self.todos.len() >= MAX_TODOS {
            return None;
        }
        let id = self.todos.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        self.todos.push(Todo { id, title, done: false, daily, at });
        Some(id)
    }

    pub fn toggle(&mut self, id: u64) {
        if let Some(t) = self.todos.iter_mut().find(|t| t.id == id) {
            t.done = !t.done;
        }
    }

    pub fn remove(&mut self, id: u64) {
        self.todos.retain(|t| t.id != id);
    }

    /// Open items, timed ones first by time, then the rest in order.
    pub fn sorted(&self) -> Vec<Todo> {
        let mut v = self.todos.clone();
        v.sort_by_key(|t| (t.done, t.at.unwrap_or(i32::MAX)));
        v
    }
}

/// Parses "09:00 call mum" into a reminder time and the title.
pub fn split_time(input: &str) -> (Option<i32>, String) {
    let s = input.trim();
    if let Some((first, rest)) = s.split_once(' ') {
        if let Some(t) = parse_hhmm(first) {
            return (Some(t), rest.trim().to_string());
        }
    }
    (None, s.to_string())
}

fn clean_title(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(120).collect::<String>().trim().to_string()
}

/// One hour of the forecast.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hour {
    pub hour: u8,
    pub temp: f32,
    pub code: u16,
    /// Chance of rain in percent.
    pub rain: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Weather {
    pub temp: f32,
    pub rain_mm: f32,
    pub code: u16,
    pub feels: f32,
    pub humidity: u8,
    /// Wind in km/h.
    pub wind: f32,
    pub high: f32,
    pub low: f32,
    /// The next hours, the current one first; `ahead` of them are filled.
    pub hours: [Hour; 8],
    pub ahead: usize,
    /// US air quality index and fine dust in µg/m³.
    pub air: Option<(u16, f32)>,
}

/// A word for a US air quality index, and how bad it is (0 to 4).
pub fn air_word(aqi: u16, en: bool) -> (&'static str, usize) {
    let (i, e, d) = match aqi {
        0..=50 => (0, "Good", "Baik"),
        51..=100 => (1, "Moderate", "Sedang"),
        101..=150 => (2, "Bad if sensitive", "Kurang baik"),
        151..=200 => (3, "Unhealthy", "Tidak sehat"),
        _ => (4, "Very unhealthy", "Sangat tidak sehat"),
    };
    (if en { e } else { d }, i)
}

pub fn air_url(c: &Place) -> String {
    format!("https://air-quality-api.open-meteo.com/v1/air-quality?latitude={:.1}&longitude={:.1}&current=us_aqi,pm2_5", c.lat, c.lon)
}

pub fn parse_air(v: &serde_json::Value) -> Option<(u16, f32)> {
    let cur = v.get("current")?;
    let aqi = cur.get("us_aqi")?.as_f64()?;
    let dust = cur.get("pm2_5").and_then(|x| x.as_f64()).unwrap_or(0.0);
    (0.0..2000.0).contains(&aqi).then_some((aqi as u16, dust.clamp(0.0, 5000.0) as f32))
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Day of the week, 0 for Sunday.
pub fn weekday(y: i32, m: u32, d: u32) -> u32 {
    // 1 January 2000 was a Saturday; the count starts half a day later.
    ((days_j2000(y, m, d) + 0.5).round() as i64 + 6).rem_euclid(7) as u32
}

/// `month` months away from a month.
pub fn month_after(y: i32, m: u32, by: i32) -> (i32, u32) {
    let n = y * 12 + m as i32 - 1 + by;
    (n.div_euclid(12), n.rem_euclid(12) as u32 + 1)
}

/// The moon's age as a part of its month: 0 new, 0.5 full.
pub fn moon(y: i32, m: u32, d: u32) -> f32 {
    // New moon on 6 January 2000, 18:14 UTC; seen at noon.
    ((days_j2000(y, m, d) + 0.5 - 5.26) / 29.530_588).rem_euclid(1.0) as f32
}

pub fn moon_word(age: f32, en: bool) -> &'static str {
    let names = [
        ("New moon", "Bulan baru"),
        ("Waxing crescent", "Sabit muda"),
        ("First quarter", "Paruh awal"),
        ("Waxing gibbous", "Cembung awal"),
        ("Full moon", "Purnama"),
        ("Waning gibbous", "Cembung akhir"),
        ("Last quarter", "Paruh akhir"),
        ("Waning crescent", "Sabit tua"),
    ];
    let (e, i) = names[((age * 8.0 + 0.5) as usize) % 8];
    if en { e } else { i }
}

pub fn month_name(m: u32, en: bool) -> &'static str {
    let en_ = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let id = ["Januari", "Februari", "Maret", "April", "Mei", "Juni", "Juli", "Agustus", "September", "Oktober", "November", "Desember"];
    let i = (m.clamp(1, 12) - 1) as usize;
    if en { en_[i] } else { id[i] }
}

pub fn weather_url(c: &Place) -> String {
    format!("https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}&current=temperature_2m,precipitation,weather_code,apparent_temperature,relative_humidity_2m,wind_speed_10m&hourly=temperature_2m,weather_code,precipitation_probability&daily=temperature_2m_max,temperature_2m_min&forecast_days=2&timezone=auto", c.lat, c.lon)
}

pub fn parse_weather(v: &serde_json::Value) -> Option<Weather> {
    let cur = v.get("current")?;
    let temp = cur.get("temperature_2m")?.as_f64()?;
    let num = |x: Option<&serde_json::Value>| x.and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
    let first = |k: &str| num(v.get("daily").and_then(|d| d.get(k)).and_then(|a| a.get(0)));
    let mut hours = [Hour::default(); 8];
    let mut ahead = 0;
    // Hours come as "2026-12-27T13:00" in the city's own time.
    if let (Some(now), Some(h)) = (cur.get("time").and_then(|t| t.as_str()), v.get("hourly")) {
        let times = h.get("time").and_then(|t| t.as_array()).map(Vec::as_slice).unwrap_or_default();
        let now = now.get(..13).unwrap_or(now);
        let at = |k: &str, i: usize| num(h.get(k).and_then(|a| a.get(i)));
        for (i, t) in times.iter().enumerate().filter(|(_, t)| t.as_str().is_some_and(|t| t >= now)).take(8) {
            let hour = t.as_str().and_then(|t| t.get(11..13)).and_then(|t| t.parse().ok()).unwrap_or(0);
            hours[ahead] = Hour { hour, temp: at("temperature_2m", i), code: at("weather_code", i) as u16, rain: at("precipitation_probability", i) as u8 };
            ahead += 1;
        }
    }
    (-80.0..70.0).contains(&temp).then(|| Weather {
        temp: temp as f32,
        feels: cur.get("apparent_temperature").and_then(|x| x.as_f64()).unwrap_or(temp) as f32,
        humidity: num(cur.get("relative_humidity_2m")) as u8,
        wind: num(cur.get("wind_speed_10m")),
        high: first("temperature_2m_max"),
        low: first("temperature_2m_min"),
        hours,
        ahead,
        air: None,
        rain_mm: cur.get("precipitation").and_then(|x| x.as_f64()).unwrap_or(0.0).clamp(0.0, 500.0) as f32,
        code: cur.get("weather_code").and_then(|x| x.as_u64()).unwrap_or(0).min(99) as u16,
    })
}

/// A short word for a WMO weather code.
/// "Sunday 27 December", or "Minggu 27 Desember".
pub fn long_date(weekday: usize, day: u32, month: u32, en: bool) -> String {
    let (days, months) = if en {
        (["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"], ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"])
    } else {
        (["Minggu", "Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu"], ["Januari", "Februari", "Maret", "April", "Mei", "Juni", "Juli", "Agustus", "September", "Oktober", "November", "Desember"])
    };
    format!("{} {day} {}", days[weekday.min(6)], months[(month as usize).clamp(1, 12) - 1])
}

pub fn weather_word(code: u16, en: bool) -> &'static str {
    let (e, i) = match code {
        0 => ("Clear", "Cerah"),
        1 | 2 => ("Partly cloudy", "Cerah berawan"),
        3 => ("Cloudy", "Berawan"),
        45 | 48 => ("Fog", "Berkabut"),
        51..=57 => ("Drizzle", "Gerimis"),
        61..=67 | 80..=82 => ("Rain", "Hujan"),
        71..=77 | 85 | 86 => ("Snow", "Salju"),
        95..=99 => ("Storm", "Badai petir"),
        _ => ("Weather", "Cuaca"),
    };
    if en { e } else { i }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alarms_know_their_day() {
        let a = |at, days| Alarm { id: 1, at, days, on: true, ..Default::default() };
        // Day 7 is a Monday; 10:00 on it.
        let mon = 7 * 1440 + 600;
        assert_eq!(a(420, 0).next(mon), 8 * 1440 + 420, "once: tomorrow at 7");
        assert_eq!(a(700, 0).next(mon), 7 * 1440 + 700, "once: later today");
        assert_eq!(a(600, 0).next(mon), 8 * 1440 + 600, "not the minute that runs now");
        assert_eq!(a(420, 0b100).next(mon), 9 * 1440 + 420, "Wednesday");
        assert_eq!(a(420, 1).next(mon), 14 * 1440 + 420, "next Monday");
        assert_eq!(a(600, WORKDAYS).rang(mon - 5, mon), Some(mon));
        assert_eq!(a(600, 0x60).rang(mon - 1000, mon), None);
        assert_eq!(a(1439, 0).rang(7 * 1440 - 3, 7 * 1440 + 2), Some(7 * 1440 - 1), "over midnight");
        assert_eq!((days_text(0, true), days_text(WORKDAYS, false), days_text(0b10_0010, true)), ("Once".into(), "Sen–Jum".into(), "Tue, Sat".into()));
        assert_eq!((span(440, true), span(60, false), span(1500, true)), ("7h 20m".into(), "1j".into(), "1d 1h".into()));
    }

    #[test]
    fn calendar_and_moon() {
        assert_eq!(weekday(2026, 12, 27), 0);
        assert_eq!(weekday(2024, 2, 29), 4);
        assert_eq!(weekday(2000, 1, 1), 6);
        assert_eq!((days_in_month(2024, 2), days_in_month(2100, 2), days_in_month(2026, 11)), (29, 28, 30));
        assert_eq!(month_after(2026, 12, 1), (2027, 1));
        assert_eq!(month_after(2026, 1, -13), (2024, 12));
        assert_eq!(moon_word(moon(2026, 12, 24), true), "Full moon");
        assert_eq!(moon_word(moon(2026, 8, 12), true), "New moon");
    }

    #[test]
    fn forecast_starts_now() {
        let times: Vec<String> = (0..48).map(|h| format!("2026-12-{}T{:02}:00", 27 + h / 24, h % 24)).collect();
        let v = serde_json::json!({
            "current": {"time": "2026-12-27T22:15", "temperature_2m": 28.4, "weather_code": 61, "relative_humidity_2m": 80, "wind_speed_10m": 9.5, "apparent_temperature": 33.0},
            "hourly": {"time": times, "temperature_2m": (0..48).collect::<Vec<_>>(), "weather_code": vec![3; 48], "precipitation_probability": vec![40; 48]},
            "daily": {"temperature_2m_max": [32.0], "temperature_2m_min": [24.5]}
        });
        let w = parse_weather(&v).unwrap();
        assert_eq!((w.ahead, w.hours[0].hour, w.hours[2].hour, w.hours[2].temp), (8, 22, 0, 24.0));
        assert_eq!((w.humidity, w.high, w.low, w.feels), (80, 32.0, 24.5, 33.0));
        assert_eq!(parse_air(&serde_json::json!({"current": {"us_aqi": 162, "pm2_5": 71.2}})), Some((162, 71.2)));
    }

    #[test]
    fn places_from_the_search() {
        let v = serde_json::json!({"results": [
            {"name": "Kabupaten Malang", "latitude": -7.9797, "longitude": 112.6304, "feature_code": "PPL", "country_code": "ID", "timezone": "Asia/Jakarta", "country": "Indonesia", "admin1": "Jawa Timur", "admin2": "Kotamadya Malang"},
            {"name": "Malang", "latitude": -6.47889, "longitude": 106.64167, "feature_code": "PPL", "country_code": "ID", "timezone": "Asia/Jakarta", "country": "Indonesia", "admin1": "Jawa Barat", "admin2": "Kabupaten Bogor"},
            {"name": "Kota Kinabalu", "latitude": 5.97, "longitude": 116.07, "feature_code": "PPLA", "country_code": "MY", "timezone": "Asia/Kuching", "country": "Malaysia", "admin1": "Sabah"},
            {"name": "Batu", "latitude": 6.9, "longitude": 39.7, "feature_code": "MT", "country_code": "ET"}, {"name": "no place"}]});
        let p = parse_places(&v);
        assert_eq!(p.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Malang", "Malang", "Kota Kinabalu"]);
        assert_eq!(p[0].region, "Kotamadya Malang, Jawa Timur, Indonesia");
        assert!(p[0].key != p[1].key && p.iter().all(Place::valid));
        // Open-Meteo gives 05:13 and 17:49 for Malang on this day; the same
        // evening ends 20 minutes later in Jakarta.
        let Sun::Day { rise, set } = sun_times(&p[0], 2026, 12, 29, 420) else { panic!() };
        assert!((rise - (5 * 60 + 13)).abs() <= 2 && (set - (17 * 60 + 49)).abs() <= 2, "{} {}", hhmm(rise), hhmm(set));
        let ny = serde_json::json!({"results": [{"name": "Kota New York", "latitude": 40.7, "longitude": -74.0, "feature_code": "PPL", "country": "AS", "admin1": "New York"}]});
        assert_eq!((parse_places(&ny)[0].name.as_str(), parse_places(&ny)[0].region.as_str()), ("New York", "AS"));
        assert!(parse_places(&serde_json::json!({})).is_empty());
        let r = serde_json::json!({"city": "Malang", "locality": "Klojen", "countryName": "Indonesia"});
        assert_eq!(parse_reverse(&r), Some(("Malang".into(), "Klojen, Indonesia".into())));
        assert_eq!(parse_reverse(&serde_json::json!({})), None);
    }

    #[test]
    fn sunrise_and_sunset() {
        // Reference values from the NOAA solar formulas, computed separately.
        let Sun::Day { rise, set } = sun_times(&city("jakarta").place(), 2026, 12, 27, 420) else { panic!() };
        assert!((rise - (5 * 60 + 39)).abs() <= 2 && (set - (18 * 60 + 8)).abs() <= 2, "{} {}", hhmm(rise), hhmm(set));
        // London on midsummer, British Summer Time: about 04:43 and 21:21.
        let Sun::Day { rise, set } = sun_times(&city("london").place(), 2026, 6, 21, 60) else { panic!() };
        assert!((rise - (4 * 60 + 43)).abs() <= 3 && (set - (21 * 60 + 21)).abs() <= 3, "{} {}", hhmm(rise), hhmm(set));
        let polar = City { key: "x", name: "x", lat: 78.2, lon: 15.6, tz: "", std_offset: 60 }.place();
        assert_eq!(sun_times(&polar, 2026, 12, 21, 60), Sun::AlwaysDown);
        assert_eq!(sun_times(&polar, 2026, 6, 21, 120), Sun::AlwaysUp);
        assert_eq!((offset_label(-420), offset_label(330)), ("-7h".to_string(), "+5h 30m".to_string()));
    }

    #[test]
    fn todo_store() {
        let mut s = DayStore::default();
        s.roll("2026-12-27");
        let a = s.add("  water plants ", true, None).unwrap();
        let b = s.add("call", false, Some(540)).unwrap();
        s.add("", false, None);
        assert_eq!(s.todos.len(), 2);
        assert_eq!(s.sorted()[0].id, b);
        s.toggle(a);
        s.toggle(b);
        s.water = 3;
        assert!(s.roll("2026-12-28"));
        assert_eq!((s.todos.len(), s.todos[0].done, s.water), (1, false, 0));
        assert_eq!(split_time("09:30 standup"), (Some(570), "standup".into()));
        assert_eq!(split_time("buy milk"), (None, "buy milk".into()));
        assert_eq!(parse_hhmm("24:00"), None);
    }

    #[test]
    fn weather_parsing() {
        let v: serde_json::Value = serde_json::from_str(r#"{"current":{"temperature_2m":29.4,"precipitation":0.3,"weather_code":61}}"#).unwrap();
        let w = parse_weather(&v).unwrap();
        assert_eq!((w.code, weather_word(w.code, false)), (61, "Hujan"));
    }
}
