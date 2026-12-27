//! Voice typing: record from the microphone, transcribe locally with
//! whisper.cpp in a separate process, then type the text into the app in
//! front. The engine is downloaded on first use; audio never leaves the PC.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Media::Audio::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

use super::util::post;
use crate::island::model::Voice as State;

const ENGINE_URL: &str = "https://github.com/ggml-org/whisper.cpp/releases/download/v1.7.6/whisper-bin-x64.zip";
const RATE: u32 = 16_000;
const MAX_SECONDS: usize = 90;

pub struct Voice {
    pub state: Arc<Mutex<State>>,
    recording: Arc<AtomicBool>,
    level: Arc<AtomicU32>,
    dir: PathBuf,
    hwnd: usize,
    msg: u32,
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

impl Voice {
    pub fn new(data: &Path, hwnd: usize, msg: u32) -> Self {
        Self {
            state: Arc::new(Mutex::new(State::Idle)),
            recording: Arc::new(AtomicBool::new(false)),
            level: Arc::new(AtomicU32::new(0)),
            dir: data.join("voice"),
            hwnd,
            msg,
        }
    }

    pub fn ready(&self, model: &str) -> bool {
        find_cli(&self.dir.join("engine")).is_some() && self.dir.join(format!("ggml-{model}-q5_1.bin")).is_file()
    }

    pub fn level(&self) -> f32 {
        self.level.load(Ordering::Relaxed) as f32 / 1000.0
    }

    /// First press: prepare and start listening. Second press: stop and type.
    pub fn toggle(&self, model: &str, language: &str, now: f64) {
        if self.recording.load(Ordering::Relaxed) {
            self.recording.store(false, Ordering::Relaxed);
            return;
        }
        let busy = matches!(*self.state.lock().unwrap(), State::Preparing(_) | State::Transcribing);
        if busy {
            return;
        }
        let (state, recording, level) = (self.state.clone(), self.recording.clone(), self.level.clone());
        let (dir, model, language, hwnd, msg) = (self.dir.clone(), model.to_string(), language.to_string(), self.hwnd, self.msg);
        let target = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() } as usize;
        let ready = self.ready(&model);
        recording.store(true, Ordering::Relaxed);
        let _ = std::thread::Builder::new().name("wisp-voice".into()).spawn(move || {
            let set = |s: State| {
                if let Ok(mut st) = state.lock() {
                    *st = s;
                }
                post(hwnd as HWND, msg, 0, 0);
            };
            if !ready {
                if let Err(e) = prepare(&dir, &model, &|p| set(State::Preparing(p))) {
                    recording.store(false, Ordering::Relaxed);
                    set(State::Failed(e));
                    return;
                }
            }
            set(State::Listening { level: 0.0, since: now });
            let samples = record(&recording, &level, hwnd, msg);
            if samples.len() < RATE as usize / 3 {
                set(State::Idle);
                return;
            }
            set(State::Transcribing);
            match transcribe(&dir, &model, &language, &samples) {
                Ok(text) if !text.is_empty() => {
                    type_text(target, &text);
                    set(State::Done(text));
                }
                Ok(_) => set(State::Idle),
                Err(e) => set(State::Failed(e)),
            }
        });
    }
}

fn prepare(dir: &Path, model: &str, progress: &dyn Fn(u8)) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let engine = dir.join("engine");
    if find_cli(&engine).is_none() {
        let zip = dir.join("whisper-bin-x64.zip");
        crate::net::download_to(ENGINE_URL, &zip, &|p| progress(p / 4))?;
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
            return Err("Could not unpack the voice engine".into());
        }
    }
    let m = dir.join(format!("ggml-{model}-q5_1.bin"));
    if !m.is_file() {
        crate::net::download_to(&model_url(model), &m, &|p| progress(25 + p * 3 / 4))?;
    }
    Ok(())
}

/// Records 16 kHz mono PCM until `recording` turns false or the limit hits.
fn record(recording: &AtomicBool, level: &AtomicU32, hwnd: usize, msg: u32) -> Vec<i16> {
    const CHUNK: usize = 1600; // 100 ms
    let mut out: Vec<i16> = Vec::new();
    unsafe {
        let fmt = WAVEFORMATEX { wFormatTag: 1, nChannels: 1, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 2, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
        let mut h: HWAVEIN = std::ptr::null_mut();
        if waveInOpen(&mut h, WAVE_MAPPER, &fmt, 0, 0, CALLBACK_NULL) != 0 {
            recording.store(false, Ordering::Relaxed);
            return out;
        }
        let mut bufs: Vec<Vec<i16>> = (0..4).map(|_| vec![0i16; CHUNK]).collect();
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
        let mut tick = 0u32;
        while recording.load(Ordering::Relaxed) && out.len() < RATE as usize * MAX_SECONDS {
            std::thread::sleep(std::time::Duration::from_millis(25));
            for (i, hd) in hdrs.iter_mut().enumerate() {
                if hd.dwFlags & WHDR_DONE != 0 {
                    let n = (hd.dwBytesRecorded / 2) as usize;
                    let chunk = &bufs[i][..n];
                    out.extend_from_slice(chunk);
                    let peak = chunk.iter().map(|s| s.unsigned_abs() as u32).max().unwrap_or(0);
                    level.store((peak * 1000 / 32768).min(1000), Ordering::Relaxed);
                    hd.dwFlags &= !WHDR_DONE;
                    waveInAddBuffer(h, hd, size);
                }
            }
            tick += 1;
            if tick % 4 == 0 {
                post(hwnd as HWND, msg, 0, 0);
            }
        }
        recording.store(false, Ordering::Relaxed);
        waveInStop(h);
        waveInReset(h);
        for hd in hdrs.iter_mut() {
            waveInUnprepareHeader(h, hd, size);
        }
        waveInClose(h);
    }
    out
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

fn transcribe(dir: &Path, model: &str, language: &str, samples: &[i16]) -> Result<String, String> {
    let cli = find_cli(&dir.join("engine")).ok_or("Voice engine missing")?;
    let file = std::env::temp_dir().join(format!("wisp-voice-{}.wav", std::process::id()));
    std::fs::write(&file, wav(samples)).map_err(|e| e.to_string())?;
    let threads = std::thread::available_parallelism().map(|n| n.get().min(8)).unwrap_or(4);
    let mut cmd = std::process::Command::new(&cli);
    cmd.arg("-m").arg(dir.join(format!("ggml-{model}-q5_1.bin")))
        .arg("-f").arg(&file)
        .arg("-l").arg(if language == "auto" { "auto" } else { language })
        .arg("-t").arg(threads.to_string())
        .args(["-nt", "-np"]);
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000);
    let out = cmd.output().map_err(|_| "Voice engine could not start".to_string());
    let _ = std::fs::remove_file(&file);
    let out = out?;
    if !out.status.success() {
        return Err("Voice engine failed".into());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let joined = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('[')).collect::<Vec<_>>().join(" ");
    Ok(joined.trim().to_string())
}

fn type_text(target: usize, text: &str) {
    unsafe {
        if target != 0 {
            windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(target as HWND);
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        let mut inputs = Vec::new();
        for unit in text.encode_utf16() {
            for up in [false, true] {
                let mut i: INPUT = std::mem::zeroed();
                i.r#type = INPUT_KEYBOARD;
                i.Anonymous.ki = KEYBDINPUT { wVk: 0, wScan: unit, dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 };
                inputs.push(i);
            }
        }
        for chunk in inputs.chunks(200) {
            SendInput(chunk.len() as u32, chunk.as_ptr(), std::mem::size_of::<INPUT>() as i32);
        }
    }
}
