//! The sounds of the timer and the alarm. They are computed when they are
//! needed and thrown away afterwards, so they take no space at rest.

const RATE: usize = 22_050;

/// The tones a person can choose from.
pub const TONES: [(&str, &str, &str); 3] = [("chime", "Chime", "Lonceng"), ("marimba", "Marimba", "Marimba"), ("harp", "Harp", "Harpa")];

/// One partial of a tone: times the base pitch, loudness, seconds until it
/// has faded to a third.
type Partial = (f32, f32, f32);

fn partials(tone: &str) -> [Partial; 4] {
    match tone {
        "marimba" => [(1.0, 1.0, 0.42), (2.0, 0.10, 0.30), (3.93, 0.24, 0.10), (9.2, 0.05, 0.03)],
        "harp" => [(1.0, 1.0, 0.85), (2.0, 0.42, 0.50), (3.0, 0.18, 0.30), (4.0, 0.08, 0.18)],
        _ => [(1.0, 1.0, 1.30), (2.0, 0.22, 0.80), (2.76, 0.28, 0.55), (5.40, 0.10, 0.22)],
    }
}

/// Start in seconds, semitones above A4, loudness.
type Note = (f32, f32, f32);

/// A friendly climb in A major that comes to rest: about seven seconds.
const DONE: [Note; 9] = [
    (0.00, 0.0, 0.75),
    (0.24, 4.0, 0.80),
    (0.48, 7.0, 0.85),
    (0.72, 12.0, 1.00),
    (1.90, 9.0, 0.70),
    (2.14, 7.0, 0.70),
    (2.38, 12.0, 0.85),
    (3.60, 4.0, 0.50),
    (3.60, 12.0, 0.60),
];

/// One call of the alarm, two seconds and a half.
const CALL: [Note; 6] = [(0.0, 7.0, 0.8), (0.2, 12.0, 0.9), (0.4, 16.0, 1.0), (0.9, 7.0, 0.8), (1.1, 12.0, 0.9), (1.3, 16.0, 1.0)];

fn strike(out: &mut [f32], tone: &str, (at, step, loud): Note) {
    let pitch = 440.0 * 2f32.powf(step / 12.0);
    let from = (at * RATE as f32) as usize;
    for (times, amp, fade) in partials(tone) {
        let w = std::f32::consts::TAU * pitch * times / RATE as f32;
        if w > 2.8 {
            continue;
        }
        // A ringing filter gives a fading sine without a sine per sample.
        let r = (-1.0 / (fade * RATE as f32)).exp();
        let (a, b) = (2.0 * r * w.cos(), r * r);
        let (mut y1, mut y2) = (0.0f32, -w.sin() / r * amp * loud);
        let last = (fade * 6.0 * RATE as f32) as usize;
        for (i, s) in out.iter_mut().skip(from).take(last).enumerate() {
            let y = a * y1 - b * y2;
            (y2, y1) = (y1, y);
            // A soft start, or every note would click.
            *s += y * (i as f32 / 90.0).min(1.0);
        }
    }
}

fn wav(mut s: Vec<f32>, loud: f32) -> Vec<u8> {
    // A quiet echo gives the notes some room.
    let gap = (0.19 * RATE as f32) as usize;
    for i in gap..s.len() {
        s[i] += s[i - gap] * 0.22;
    }
    let peak = s.iter().fold(0.001f32, |m, x| m.max(x.abs()));
    let tail = (0.25 * RATE as f32) as usize;
    let n = s.len();
    let data = n * 2;
    let mut out = Vec::with_capacity(44 + data);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    for v in [1u16, 1] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&(RATE as u32).to_le_bytes());
    out.extend_from_slice(&(RATE as u32 * 2).to_le_bytes());
    for v in [2u16, 16] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data as u32).to_le_bytes());
    for (i, x) in s.into_iter().enumerate() {
        let end = ((n - i) as f32 / tail as f32).min(1.0);
        out.extend_from_slice(&((x / peak * loud * end * 32_000.0) as i16).to_le_bytes());
    }
    out
}

/// The end of a timer part, as a WAV file in memory.
pub fn done(tone: &str) -> Vec<u8> {
    let mut s = vec![0.0; (7.0 * RATE as f32) as usize];
    for n in DONE {
        strike(&mut s, tone, n);
    }
    wav(s, 0.55)
}

/// The alarm: three calls that grow louder and a breath, made to be repeated.
pub fn alarm(tone: &str) -> Vec<u8> {
    let mut s = vec![0.0; (9.0 * RATE as f32) as usize];
    for (i, grow) in [0.5, 0.75, 1.0].into_iter().enumerate() {
        for (at, step, loud) in CALL {
            strike(&mut s, tone, (at + i as f32 * 2.5, step, loud * grow));
        }
    }
    wav(s, 0.85)
}

/// Length of such a WAV file in seconds.
#[cfg(any(windows, test))]
pub fn seconds(wav: &[u8]) -> f64 {
    wav.len().saturating_sub(44) as f64 / (RATE * 2) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_long_soft_and_clean() {
        for (tone, _, _) in TONES {
            for (w, len) in [(done(tone), 7.0), (alarm(tone), 9.0)] {
                assert_eq!(&w[..4], b"RIFF");
                assert!((seconds(&w) - len).abs() < 0.01);
                let s: Vec<i32> = w[44..].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as i32).collect();
                let peak = s.iter().map(|x| x.abs()).max().unwrap();
                assert!((15_000..29_000).contains(&peak), "{tone} peak {peak}");
                assert!(s[0].abs() < 300 && s[s.len() - 1].abs() < 300, "no click at the ends");
                assert!(s.windows(2).all(|p| (p[1] - p[0]).abs() < 16_000), "{tone} jumps");
                // Still heard after several seconds.
                assert!(s[RATE * 4..RATE * 5].iter().any(|x| x.abs() > 900), "{tone} ends too soon");
            }
        }
    }
}
