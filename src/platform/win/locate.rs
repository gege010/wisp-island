//! Where this PC is, asked of Windows only when the person presses the button.

use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
use windows::Foundation::TimeSpan;

use crate::day::Place;

#[derive(Debug)]
pub enum Fault {
    /// Location is turned off in Windows.
    Denied,
    Unknown,
}

fn spot() -> Result<(f64, f64), Fault> {
    let access = || Geolocator::RequestAccessAsync()?.get();
    if access().map_err(|_| Fault::Unknown)? != GeolocationAccessStatus::Allowed {
        return Err(Fault::Denied);
    }
    let read = || -> windows::core::Result<(f64, f64)> {
        let second = 10_000_000;
        // A position of the last ten minutes will do; wait at most 15 s.
        let p = Geolocator::new()?.GetGeopositionAsyncWithAgeAndTimeout(TimeSpan { Duration: 600 * second }, TimeSpan { Duration: 15 * second })?.get()?;
        let p = p.Coordinate()?.Point()?.Position()?;
        Ok((p.Latitude, p.Longitude))
    };
    read().map_err(|_| Fault::Unknown)
}

pub fn here(en: bool) -> Result<Place, Fault> {
    let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
    let (lat, lon) = spot()?;
    // About 1 km is plenty for weather, and all that is kept or sent.
    let round = |x: f64| (x * 100.0).round() / 100.0;
    let (lat, lon) = (round(lat), round(lon));
    let named = crate::net::get_json(&crate::day::reverse_url(lat, lon, en)).ok().and_then(|v| crate::day::parse_reverse(&v));
    let (name, region) = named.unwrap_or_else(|| (crate::island::model::l(en, "My location", "Lokasiku").into(), String::new()));
    let mut p = Place::new(name, region, lat, lon, super::util::local_zone());
    p.std_offset = super::util::local_offset();
    p.valid().then_some(p).ok_or(Fault::Unknown)
}

/// The search gives "Asia/Jakarta"; Windows needs its own name for it.
pub fn set_zone(p: &mut Place) {
    p.tz = super::util::windows_zone(&p.tz).unwrap_or_default();
    if let Some(o) = super::util::zone_offset(&p.tz) {
        p.std_offset = o;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_of_found_places() {
        for (iana, key, offset) in [("Asia/Jakarta", "SE Asia Standard Time", 420), ("Asia/Makassar", "Singapore Standard Time", 480), ("Asia/Jayapura", "Tokyo Standard Time", 540), ("Asia/Kolkata", "India Standard Time", 330)] {
            let mut p = Place::new("x".into(), String::new(), 0.0, 0.0, iana.into());
            set_zone(&mut p);
            assert_eq!((p.tz.as_str(), p.std_offset), (key, offset));
        }
    }

    /// Asks the real services; run by hand.
    #[test]
    #[ignore]
    fn real_search() {
        for q in ["Malang", "Lowokwaru", "Batu", "Sleman", "New York", "zzqqxx"] {
            let mut list = crate::day::parse_places(&crate::net::get_json(&crate::day::search_url(q, false)).unwrap());
            list.iter_mut().for_each(set_zone);
            println!("{q}:");
            for p in list.iter().take(3) {
                println!("   {} | {} | {} {}", p.name, p.region, p.tz, p.std_offset);
            }
        }
        println!("{:?}", crate::day::parse_reverse(&crate::net::get_json(&crate::day::reverse_url(-7.98, 112.63, false)).unwrap()));
    }
}
