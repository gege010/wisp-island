//! Voice typing: record from the microphone, transcribe locally with
//! whisper.cpp in a separate process, then type the text into the app the
//! person was working in. The engine is downloaded once; audio never leaves
//! the PC and is not kept.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::{CloseHandle, HWND};
use windows_sys::Win32::Media::Audio::*;
use windows_sys::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, GetCurrentProcessId, OpenProcess, PROCESS_QUERY_INFORMATION};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId, IsWindow, SetForegroundWindow};

use super::util::post;
use crate::island::model::{Voice as State, l};

const ENGINE_URL: &str = "https://github.com/ggml-org/whisper.cpp/releases/download/v1.7.6/whisper-bin-x64.zip";
const RATE: u32 = 16_000;
/// Samples in one step of 100 ms.
const CHUNK: usize = 1600;
const MAX_SECONDS: usize = 120;

/// What to do with the next recording.
#[derive(Clone, Debug)]
pub struct Order {
    pub model: String,
    pub language: String,
    /// The window to type into; `None` only shows the text (the Try button).
    pub target: Option<usize>,
    /// Stop by itself after a pause.
    pub auto_stop: bool,
    pub en: bool,
}

pub struct Voice {
    pub state: Arc<Mutex<State>>,
    recording: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
    level: Arc<AtomicU32>,
    dir: PathBuf,
    hwnd: usize,
    msg: u32,
}

fn model_file(dir: &Path, model: &str) -> PathBuf {
    dir.join(format!("ggml-{model}-q5_1.bin"))
}

fn model_url(model: &str) -> String {
    format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-{model}-q5_1.bin")
}

fn find_cli(dir: &Path) -> Option<PathBuf> {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).ok()?.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if let Some(n) = p.file_name().and_then(|n| n.to_str()) {
                if n.eq_ignore_ascii_case("whisper-cli.exe") {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// Decides from the loudness of each 100 ms step whether someone speaks.
/// The room's own noise is learned, so a quiet or a noisy microphone both work.
struct Ear {
    floor: f32,
    loud: u32,
    /// Steps since the last speech.
    quiet: u32,
    steps: u32,
}

#[derive(Debug, PartialEq)]
enum Heard {
    GoOn,
    /// Speech, then a pause.
    Finished,
    /// Nobody spoke at all.
    Nothing,
}

impl Ear {
    fn new() -> Self {
        Self { floor: 0.02, loud: 0, quiet: 0, steps: 0 }
    }

    fn spoke(&self) -> bool {
        self.loud >= 2
    }

    fn step(&mut self, rms: f32, auto_stop: bool) -> Heard {
        self.steps += 1;
        // Bluetooth headsets send plain zeros while they start; that says
        // nothing about the room.
        if rms > 0.00002 {
            self.floor = if rms < self.floor { rms } else { self.floor + (rms - self.floor).min(0.02) * 0.0005 };
        }
        if rms > (self.floor * 3.0).max(0.0035) {
            self.loud += 1;
            self.quiet = 0;
        } else {
            self.quiet += 1;
        }
        if self.spoke() {
            if auto_stop && self.quiet >= 25 { Heard::Finished } else { Heard::GoOn }
        } else if self.steps >= 100 {
            Heard::Nothing
        } else {
            Heard::GoOn
        }
    }
}

fn rms(chunk: &[i16]) -> f32 {
    if chunk.is_empty() {
        return 0.0;
    }
    let n = chunk.len() as f32;
    let mean = chunk.iter().map(|&s| s as f32).sum::<f32>() / n;
    (chunk.iter().map(|&s| (s as f32 - mean).powi(2)).sum::<f32>() / n).sqrt() / 32768.0
}

/// Brings a quiet microphone up to a level the model hears well.
fn amplify(samples: &mut [i16]) {
    let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0) as f32;
    let gain = (29_000.0 / peak.max(1.0)).min(12.0);
    if gain > 1.1 {
        for s in samples {
            *s = (*s as f32 * gain) as i16;
        }
    }
}

/// The model writes sounds as "[Music]" or "(coughs)"; those are not words.
fn clean(raw: &str) -> String {
    let mut out = String::new();
    let mut depth = 0u32;
    for ch in raw.replace(['\r', '\n'], " ").chars() {
        match ch {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = depth.saturating_sub(1),
            '♪' | '*' => {}
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    let text = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().any(char::is_alphanumeric) { text } else { String::new() }
}

impl Voice {
    pub fn new(data: &Path, hwnd: usize, msg: u32) -> Self {
        Self {
            state: Arc::new(Mutex::new(State::Idle)),
            recording: Arc::new(AtomicBool::new(false)),
            cancelled: Arc::new(AtomicBool::new(false)),
            level: Arc::new(AtomicU32::new(0)),
            dir: data.join("voice"),
            hwnd,
            msg,
        }
    }

    pub fn ready(&self, model: &str) -> bool {
        find_cli(&self.dir.join("engine")).is_some() && model_file(&self.dir, model).is_file()
    }

    pub fn level(&self) -> f32 {
        self.level.load(Ordering::Relaxed) as f32 / 1000.0
    }

    pub fn busy(&self) -> bool {
        !matches!(*self.state.lock().unwrap_or_else(|e| e.into_inner()), State::Idle)
    }

    /// Ends the recording and writes what was said.
    pub fn finish(&self) {
        self.recording.store(false, Ordering::Relaxed);
    }

    /// Ends the recording and throws it away.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
        self.recording.store(false, Ordering::Relaxed);
    }

    /// Runs `work` on its own thread; the island follows along through `state`.
    fn spawn(&self, first: State, work: impl FnOnce(&dyn Fn(State)) -> State + Send + 'static) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = first;
        let (state, hwnd, msg) = (self.state.clone(), self.hwnd, self.msg);
        let _ = std::thread::Builder::new().name("wisp-voice".into()).spawn(move || {
            let set = |s: State| {
                if let Ok(mut st) = state.lock() {
                    *st = s;
                }
                post(hwnd as HWND, msg, 0, 0);
            };
            let end = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&set))).unwrap_or_else(|_| State::Failed("Voice typing stopped unexpectedly. Try again.".into()));
            set(end);
        });
    }

    /// Downloads the engine and the model. Recording waits for the next
    /// press, so the microphone never opens by surprise minutes later.
    pub fn download(&self, model: &str, en: bool) {
        if self.busy() {
            return;
        }
        let (dir, model) = (self.dir.clone(), model.to_string());
        self.spawn(State::Preparing(0), move |set| match prepare(&dir, &model, en, &|p| set(State::Preparing(p))) {
            Ok(()) => State::Ready,
            Err(e) => State::Failed(e),
        });
    }

    pub fn start(&self, order: Order, now: f64) {
        if self.busy() {
            return;
        }
        self.recording.store(true, Ordering::Relaxed);
        self.cancelled.store(false, Ordering::Relaxed);
        self.level.store(0, Ordering::Relaxed);
        let (recording, cancelled, level) = (self.recording.clone(), self.cancelled.clone(), self.level.clone());
        let (dir, hwnd, msg) = (self.dir.clone(), self.hwnd, self.msg);
        self.spawn(State::Listening { level: 0.0, since: now }, move |set| {
            let en = order.en;
            let heard = record(&recording, &level, order.auto_stop, en, &|| post(hwnd as HWND, msg, 0, 0));
            recording.store(false, Ordering::Relaxed);
            if cancelled.load(Ordering::Relaxed) {
                return State::Idle;
            }
            let mut samples = match heard {
                Ok(s) => s,
                Err(e) => return State::Failed(e),
            };
            set(State::Transcribing);
            amplify(&mut samples);
            let text = match transcribe(&dir, &order.model, &order.language, &samples, en) {
                Ok(t) if t.is_empty() => return State::Failed(l(en, "No words were recognised. Speak a little closer to the microphone.", "Tidak ada kata yang dikenali. Bicara sedikit lebih dekat ke mikrofon.").into()),
                Ok(t) => t,
                Err(e) => return State::Failed(e),
            };
            let typed = order.target.is_none_or(|t| type_text(t, &text));
            State::Done { text, typed }
        });
    }
}

fn prepare(dir: &Path, model: &str, en: bool, progress: &dyn Fn(u8)) -> Result<(), String> {
    let offline = |e: String| format!("{} ({e})", l(en, "The download stopped. Check the internet and try again.", "Unduhan berhenti. Cek internet lalu coba lagi."));
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let engine = dir.join("engine");
    if find_cli(&engine).is_none() {
        let zip = dir.join("whisper-bin-x64.zip");
        crate::net::download_to(ENGINE_URL, &zip, &|p| progress(p / 10)).map_err(offline)?;
        std::fs::create_dir_all(&engine).map_err(|e| e.to_string())?;
        // tar.exe ships with Windows 10 1803 and later and reads zip files.
        let tar = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("System32").join("tar.exe");
        let mut cmd = std::process::Command::new(tar);
        cmd.arg("-xf").arg(&zip).arg("-C").arg(&engine);
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
        let ok = cmd.status().map(|s| s.success()).unwrap_or(false);
        let _ = std::fs::remove_file(&zip);
        if !ok || find_cli(&engine).is_none() {
            return Err(l(en, "The voice engine could not be unpacked.", "Mesin suara gagal dibuka dari arsipnya.").into());
        }
    }
    let m = model_file(dir, model);
    if !m.is_file() {
        crate::net::download_to(&model_url(model), &m, &|p| progress(10 + (p as u32 * 9 / 10) as u8)).map_err(offline)?;
    }
    Ok(())
}

/// Records 16 kHz mono until `recording` turns false, the speaker pauses or
/// the limit hits. The error says what went wrong in plain words.
fn record(recording: &AtomicBool, level: &AtomicU32, auto_stop: bool, en: bool, redraw: &dyn Fn()) -> Result<Vec<i16>, String> {
    let mut out: Vec<i16> = Vec::new();
    let mut ear = Ear::new();
    let mut heard = |out: &mut Vec<i16>, chunk: &[i16]| {
        out.extend_from_slice(chunk);
        let r = rms(chunk);
        // Loudness as the ear feels it, so normal speech fills the meter.
        level.store(((r * 6.0).sqrt().min(1.0) * 1000.0) as u32, Ordering::Relaxed);
        redraw();
        ear.step(r, auto_stop)
    };
    let mut end = Heard::GoOn;
    // The build's own test speaks through a file, not through a microphone.
    if let Some(f) = std::env::var_os("WISP_VOICE_WAV") {
        let bytes = std::fs::read(f).map_err(|e| e.to_string())?;
        let pcm: Vec<i16> = bytes.get(44..).unwrap_or(&[]).chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        for chunk in pcm.chunks(CHUNK).chain(std::iter::repeat_n(&[3i16; CHUNK][..], 120)) {
            if end != Heard::GoOn || !recording.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            end = heard(&mut out, chunk);
        }
    } else {
        unsafe {
            if waveInGetNumDevs() == 0 {
                return Err(l(en, "No microphone found. Plug one in and try again.", "Mikrofon tidak ditemukan. Pasang dulu lalu coba lagi.").into());
            }
            let fmt = WAVEFORMATEX { wFormatTag: 1, nChannels: 1, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 2, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
            let mut h: HWAVEIN = std::ptr::null_mut();
            let code = waveInOpen(&mut h, WAVE_MAPPER, &fmt, 0, 0, CALLBACK_NULL);
            if code != 0 {
                return Err(format!("{} ({code})", l(en, "Windows did not open the microphone. Allow it in Settings > Privacy > Microphone.", "Windows tidak membuka mikrofon. Izinkan di Pengaturan > Privasi > Mikrofon.")));
            }
            let mut bufs: Vec<Vec<i16>> = (0..6).map(|_| vec![0i16; CHUNK]).collect();
            let mut hdrs: Vec<WAVEHDR> = bufs
                .iter_mut()
                .map(|b| WAVEHDR { lpData: b.as_mut_ptr() as *mut u8, dwBufferLength: (CHUNK * 2) as u32, ..std::mem::zeroed() })
                .collect();
            let size = std::mem::size_of::<WAVEHDR>() as u32;
            for hd in hdrs.iter_mut() {
                waveInPrepareHeader(h, hd, size);
                waveInAddBuffer(h, hd, size);
            }
            waveInStart(h);
            // Buffers come back in the order they were handed out.
            let mut next = 0;
            let mut idle = 0;
            let mut last_words = 6;
            while out.len() < RATE as usize * MAX_SECONDS && end == Heard::GoOn {
                let hd: &mut WAVEHDR = &mut hdrs[next];
                if std::ptr::read_volatile(hd).dwFlags & WHDR_DONE == 0 {
                    if !recording.load(Ordering::Relaxed) {
                        // Let the step being recorded come in, so the last
                        // word is not cut off.
                        last_words -= 1;
                        if last_words == 0 {
                            break;
                        }
                    }
                    idle += 1;
                    if idle > 200 {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    continue;
                }
                idle = 0;
                let n = (hd.dwBytesRecorded / 2) as usize;
                end = heard(&mut out, &bufs[next][..n.min(CHUNK)]);
                hd.dwFlags &= !WHDR_DONE;
                waveInAddBuffer(h, hd, size);
                next = (next + 1) % bufs.len();
                if !recording.load(Ordering::Relaxed) {
                    break;
                }
            }
            waveInReset(h);
            for hd in hdrs.iter_mut() {
                waveInUnprepareHeader(h, hd, size);
            }
            waveInClose(h);
        }
    }
    let peak = out.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    if peak < 4 {
        return Err(l(en, "The microphone sends no sound. Check that it is not muted and that Windows allows apps to use it.", "Mikrofon tidak mengirim suara. Pastikan tidak dibisukan dan diizinkan di pengaturan privasi Windows.").into());
    }
    if !ear.spoke() {
        return Err(l(en, "I heard no speech. Press again and talk after the red dot appears.", "Tidak terdengar ucapan. Tekan lagi, lalu bicara setelah titik merah muncul.").into());
    }
    Ok(out)
}

fn wav(samples: &[i16]) -> Vec<u8> {
    let data = samples.len() * 2;
    let mut v = Vec::with_capacity(44 + data);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&((36 + data) as u32).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&RATE.to_le_bytes());
    v.extend_from_slice(&(RATE * 2).to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&(data as u32).to_le_bytes());
    for s in samples {
        v.extend_from_slice(&s.to_le_bytes());
    }
    v
}

fn transcribe(dir: &Path, model: &str, language: &str, samples: &[i16], en: bool) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    let broken = || l(en, "The voice engine did not run. Download it again in Settings > Voice typing.", "Mesin suara tidak jalan. Unduh ulang di Pengaturan > Ketik suara.").to_string();
    let cli = find_cli(&dir.join("engine")).ok_or_else(broken)?;
    let file = std::env::temp_dir().join(format!("wisp-voice-{}.wav", std::process::id()));
    std::fs::write(&file, wav(samples)).map_err(|e| e.to_string())?;
    // One thread per real core is fastest; the low priority keeps the PC smooth.
    let threads = std::thread::available_parallelism().map(|n| (n.get() / 2).clamp(2, 8)).unwrap_or(4);
    let out = std::process::Command::new(&cli)
        .arg("-m").arg(model_file(dir, model))
        .arg("-f").arg(&file)
        .args(["-l", language, "-t", &threads.to_string(), "-nt", "-np", "-sns"])
        .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
        .output();
    let _ = std::fs::remove_file(&file);
    let out = out.map_err(|_| broken())?;
    if !out.status.success() {
        return Err(broken());
    }
    Ok(clean(&String::from_utf8_lossy(&out.stdout)))
}

/// The window someone works in right now, or 0 for Wisp itself, the desktop
/// and the taskbar, which take no text.
pub fn front_window() -> usize {
    unsafe {
        let h = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        if h.is_null() || pid == GetCurrentProcessId() {
            return 0;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(h, class.as_mut_ptr(), 64).max(0) as usize;
        match String::from_utf16_lossy(&class[..n]).as_str() {
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" => 0,
            _ => h as usize,
        }
    }
}

fn key(vk: u16, scan: u16, flags: u32) -> INPUT {
    let mut i: INPUT = unsafe { std::mem::zeroed() };
    i.r#type = INPUT_KEYBOARD;
    i.Anonymous.ki = KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 };
    i
}

fn send(keys: &[INPUT]) -> bool {
    unsafe { SendInput(keys.len() as u32, keys.as_ptr(), std::mem::size_of::<INPUT>() as i32) == keys.len() as u32 }
}

/// Presses an unused key while Alt is down, so letting go of Alt after the
/// shortcut does not open the app's menu bar.
pub fn mask_alt() {
    send(&[key(0xE8, 0, 0), key(0xE8, 0, KEYEVENTF_KEYUP)]);
}

/// Types into the window in front, or into `target` when Wisp itself is in
/// front. False when no window can take the text.
fn type_text(target: usize, text: &str) -> bool {
    let Some(real) = reach(target) else { return false };
    if !real {
        return true;
    }
    let mut keys = Vec::with_capacity(text.len() * 2 + 2);
    for unit in text.encode_utf16().chain([' ' as u16]) {
        keys.push(key(0, unit, KEYEVENTF_UNICODE));
        keys.push(key(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
    }
    // Small portions: some apps lose keys when hundreds arrive at once.
    keys.chunks(40).all(|c| {
        let ok = send(c);
        std::thread::sleep(std::time::Duration::from_millis(6));
        ok
    })
}

/// Presses Ctrl+V in `target`, which was in front before Wisp.
pub fn paste_into(target: usize) -> bool {
    match reach(target) {
        Some(true) => {
            let v = VK_V;
            send(&[key(VK_CONTROL, 0, 0), key(v, 0, 0), key(v, 0, KEYEVENTF_KEYUP), key(VK_CONTROL, 0, KEYEVENTF_KEYUP)])
        }
        Some(false) => true,
        None => false,
    }
}

/// Brings `target` to the front if Wisp is there now, and waits until keys can
/// be sent. None when no window can take them; Some(false) in the build's test,
/// which never types into someone's window.
fn reach(target: usize) -> Option<bool> {
    let nap = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
    unsafe {
        let mut to = front_window();
        if to == 0 {
            if target == 0 || IsWindow(target as HWND) == 0 {
                return None;
            }
            SetForegroundWindow(target as HWND);
            for _ in 0..10 {
                nap(30);
                to = front_window();
                if to == target {
                    break;
                }
            }
            if to != target {
                return None;
            }
        }
        // The build's own test never types into someone's window.
        if std::env::var_os("WISP_VOICE_WAV").is_some() && to != target {
            return Some(false);
        }
        // Windows drops keys sent to a program run as administrator without
        // saying so; such a program does not let itself be opened either.
        let mut pid = 0;
        GetWindowThreadProcessId(to as HWND, &mut pid);
        let p = OpenProcess(PROCESS_QUERY_INFORMATION, 0, pid);
        if p.is_null() {
            return None;
        }
        CloseHandle(p);
        // A shortcut key still held down would turn letters into commands.
        let mods = [VK_MENU, VK_SHIFT, VK_CONTROL, VK_LWIN, VK_RWIN];
        for _ in 0..60 {
            if mods.iter().all(|&m| GetAsyncKeyState(m as i32) >= 0) {
                break;
            }
            nap(25);
        }
        Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(ear: &mut Ear, r: f32, n: usize, auto: bool) -> Heard {
        for _ in 0..n {
            let h = ear.step(r, auto);
            if h != Heard::GoOn {
                return h;
            }
        }
        Heard::GoOn
    }

    #[test]
    fn ear_stops_after_a_pause() {
        for (room, voice) in [(0.0004, 0.006), (0.006, 0.05)] {
            let mut e = Ear::new();
            assert_eq!(run(&mut e, room, 10, true), Heard::GoOn);
            assert_eq!(run(&mut e, voice, 300, true), Heard::GoOn);
            assert_eq!(run(&mut e, room, 24, true), Heard::GoOn);
            assert_eq!(run(&mut e, room, 1, true), Heard::Finished);
        }
        // Without auto stop only the person ends it.
        let mut e = Ear::new();
        run(&mut e, 0.001, 5, false);
        run(&mut e, 0.05, 10, false);
        assert_eq!(run(&mut e, 0.001, 500, false), Heard::GoOn);
    }

    #[test]
    fn ear_gives_up_on_silence() {
        for room in [0.0, 0.0004, 0.01] {
            let mut e = Ear::new();
            assert_eq!(run(&mut e, room, 200, true), Heard::Nothing);
            assert_eq!(e.steps, 100);
        }
    }

    #[test]
    fn sounds_are_not_words() {
        assert_eq!(clean(" [Music]\n (batuk) ♪ "), "");
        assert_eq!(clean(" ...\n"), "");
        assert_eq!(clean(" Halo,\n apa kabar? [tawa]\n"), "Halo, apa kabar?");
    }

    #[test]
    fn quiet_speech_is_raised() {
        let mut s = vec![0, 1000, -1000];
        amplify(&mut s);
        assert_eq!(s[1], 12_000);
        let mut s = vec![30_000, -100];
        amplify(&mut s);
        assert_eq!(s[1], -100);
    }
}
