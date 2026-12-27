//! WISP_SELFTEST=1: runs the real island through what a person does (start,
//! idle, music, open, tab changes, close, settings window) and prints frame
//! times and memory to stderr, then quits. Used on the Windows build machine.

pub struct SelfTest {
    pub started: f64,
    pub step: usize,
    pub step_at: f64,
    label: String,
    frames: Vec<(f64, f64, f64)>,
    last_present: f64,
}

impl SelfTest {
    pub fn from_env() -> Option<Self> {
        std::env::var_os("WISP_SELFTEST").map(|_| Self { started: -1.0, step: 0, step_at: 0.0, label: String::new(), frames: Vec::new(), last_present: 0.0 })
    }

    pub fn frame(&mut self, render_ms: f64, present_ms: f64, t: f64) {
        if self.label.is_empty() {
            return;
        }
        let gap = if self.last_present > 0.0 { (t - self.last_present) * 1000.0 } else { 0.0 };
        self.last_present = t;
        self.frames.push((render_ms, present_ms, gap));
    }

    /// Starts collecting frames under a new name.
    pub fn begin(&mut self, label: &str) {
        self.label = label.to_string();
        self.frames.clear();
        self.last_present = 0.0;
    }

    pub fn report(&mut self) {
        if self.label.is_empty() {
            return;
        }
        let stat = |mut v: Vec<f64>| -> (f64, f64, f64) {
            if v.is_empty() {
                return (0.0, 0.0, 0.0);
            }
            v.sort_by(|a, b| a.total_cmp(b));
            let n = v.len();
            (v.iter().sum::<f64>() / n as f64, v[((n as f64 * 0.95) as usize).min(n - 1)], v[n - 1])
        };
        let r = stat(self.frames.iter().map(|f| f.0).collect());
        let p = stat(self.frames.iter().map(|f| f.1).collect());
        let g = stat(self.frames.iter().skip(1).map(|f| f.2).collect());
        eprintln!(
            "frames {:<18} n={:<4} render avg {:.2} p95 {:.2} worst {:.2} ms | present avg {:.2} worst {:.2} ms | gap avg {:.2} p95 {:.2} worst {:.2} ms",
            self.label, self.frames.len(), r.0, r.1, r.2, p.0, p.2, g.0, g.1, g.2
        );
        let fb = super::PACE_FALLBACKS.swap(0, std::sync::atomic::Ordering::Relaxed);
        if fb > 0 {
            eprintln!("       {fb} frames paced by the timer because DwmFlush did not wait");
        }
        self.label.clear();
        self.frames.clear();
    }

    pub fn memory(&self, what: &str) {
        let (private, ws) = super::system::memory_counters();
        eprintln!("memory {what:<28} private {private:.2} MB  working set {ws:.2} MB");
    }
}
