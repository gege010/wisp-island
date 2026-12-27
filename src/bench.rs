//! `--bench-render [SCALE]`: times the island renderer through the motions a
//! person sees (open, tab changes, close, music playing) with a fixed 60 Hz
//! clock, and prints average, 95th percentile and worst frame times.

use std::time::Instant;

use crate::config::Settings;
use crate::island::model::*;
use crate::island::render;
use crate::text::Text;

struct Stats(Vec<f64>);

impl Stats {
    fn line(&mut self, name: &str) -> String {
        let v = &mut self.0;
        v.sort_by(|a, b| a.total_cmp(b));
        let n = v.len().max(1);
        let avg = v.iter().sum::<f64>() / n as f64;
        let p95 = v[((n as f64 * 0.95) as usize).min(n - 1)];
        let max = v.last().copied().unwrap_or(0.0);
        format!("{name:<22} frames {:>4}  avg {avg:>6.2} ms  p95 {p95:>6.2} ms  worst {max:>6.2} ms", v.len())
    }
}

fn run_until_settled(m: &mut Island, text: &mut Text, scale: f32, t: &mut f64, max_frames: usize) -> Stats {
    let mut s = Stats(Vec::new());
    for _ in 0..max_frames {
        *t += 1.0 / 60.0;
        m.tick(*t);
        let start = Instant::now();
        let f = render::render(m, text, scale);
        std::hint::black_box(&f);
        s.0.push(start.elapsed().as_secs_f64() * 1000.0);
        if !m.animating() {
            break;
        }
    }
    s
}

pub fn run(scale: f32) {
    let mut text = Text::new();
    let mut m = Island::new(Settings { language: "en".into(), tour_done: true, ..Settings::default() });
    let mut t = 1000.0;
    m.tick(t);
    m.clock = "13:40".into();
    m.media.available = true;
    m.media.playing = true;
    m.media.title = "Low Tide".into();
    m.media.artist = "Harbor Lights".into();
    m.media.duration = 214.0;
    m.media.position = 64.0;
    m.media.read_at = t;
    println!("scale {scale}");
    // Warm the glyph cache the way a running island would have it.
    run_until_settled(&mut m, &mut text, scale, &mut t, 30);
    let mut s = Stats(Vec::new());
    for _ in 0..120 {
        t += 1.0 / 60.0;
        m.tick(t);
        let start = Instant::now();
        std::hint::black_box(render::render(&m, &mut text, scale));
        s.0.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    println!("{}", s.line("compact music, 2 s"));
    m.handle(Action::Expand);
    m.tab = Tab::Music;
    println!("{}", run_until_settled(&mut m, &mut text, scale, &mut t, 120).line("open"));
    for tab in [Tab::Today, Tab::Agent, Tab::Controls, Tab::Music] {
        m.handle(Action::Tab(tab));
        println!("{}", run_until_settled(&mut m, &mut text, scale, &mut t, 120).line(&format!("tab {tab:?}")));
    }
    m.handle(Action::Collapse);
    println!("{}", run_until_settled(&mut m, &mut text, scale, &mut t, 120).line("close"));
    let mut cold = Text::new();
    m.handle(Action::Expand);
    let start = Instant::now();
    t += 1.0 / 60.0;
    m.tick(t);
    std::hint::black_box(render::render(&m, &mut cold, scale));
    println!("first frame, cold glyph cache: {:.2} ms", start.elapsed().as_secs_f64() * 1000.0);
}
