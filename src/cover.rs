//! Cover art from the iTunes Search API, for players that share a song's name
//! but no picture. Only the title and artist are sent, and it can be turned
//! off in Settings > Music.

use serde_json::Value;

use crate::lyrics::{clean_artist, clean_title, percent_encode, same_song};

/// The address of a 200 px cover for the first result that really is this song.
fn pick(v: &Value, title: &str, artist: &str) -> Option<String> {
    v.get("results")?.as_array()?.iter().find_map(|r| {
        let s = |k: &str| r.get(k).and_then(Value::as_str).unwrap_or("");
        let url = s("artworkUrl100");
        let ok = url.starts_with("https://") && same_song(s("trackName"), s("artistName"), title, artist);
        ok.then(|| url.replace("100x100", "200x200"))
    })
}

/// Downloads the encoded picture for a song, if there is one.
pub fn fetch(title: &str, artist: &str) -> Option<Vec<u8>> {
    let (t, a) = (clean_title(title), clean_artist(artist));
    if t.is_empty() || a.is_empty() {
        return None;
    }
    let url = format!("https://itunes.apple.com/search?media=music&entity=song&limit=8&term={}", percent_encode(&format!("{t} {a}")));
    let found = pick(&crate::net::get_json(&url).ok()?, title, artist)?;
    crate::net::get(&found, &[]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_same_song_counts() {
        let v = serde_json::json!({"results": [
            {"trackName": "Low Tide", "artistName": "Someone Else", "artworkUrl100": "https://x/100x100bb.jpg"},
            {"trackName": "Low Tide", "artistName": "Harbor Lights", "artworkUrl100": "https://y/100x100bb.jpg"}
        ]});
        assert_eq!(pick(&v, "Low Tide (Official Video)", "Harbor Lights - Topic").as_deref(), Some("https://y/200x200bb.jpg"));
        assert_eq!(pick(&v, "High Tide", "Harbor Lights"), None);
    }
}
