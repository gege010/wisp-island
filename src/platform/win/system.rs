//! System readings and actions: CPU, memory, battery, ping, lock, sleep,
//! screenshots, and whether a fullscreen or maximized window is in front.

use std::path::PathBuf;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Power::*;
use windows_sys::Win32::System::ProcessStatus::*;
use windows_sys::Win32::System::SystemInformation::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn ft(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

#[derive(Default)]
pub struct CpuMeter {
    last: Option<(u64, u64, u64)>,
}

impl CpuMeter {
    /// Percentage of CPU busy since the previous call.
    pub fn sample(&mut self) -> f32 {
        unsafe {
            let (mut i, mut k, mut u) = (std::mem::zeroed(), std::mem::zeroed(), std::mem::zeroed());
            if GetSystemTimes(&mut i, &mut k, &mut u) == 0 {
                return 0.0;
            }
            let now = (ft(i), ft(k), ft(u));
            let out = match self.last {
                Some((li, lk, lu)) => {
                    let idle = now.0.saturating_sub(li) as f64;
                    let total = (now.1.saturating_sub(lk) + now.2.saturating_sub(lu)) as f64;
                    if total > 0.0 { ((1.0 - idle / total) * 100.0).clamp(0.0, 100.0) as f32 } else { 0.0 }
                }
                None => 0.0,
            };
            self.last = Some(now);
            out
        }
    }
}

pub struct Memory {
    pub used_gb: f32,
    pub total_gb: f32,
    pub pct: f32,
}

pub fn memory() -> Memory {
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        GlobalMemoryStatusEx(&mut m);
        let total = m.ullTotalPhys as f32 / 1e9;
        let used = (m.ullTotalPhys - m.ullAvailPhys) as f32 / 1e9;
        Memory { used_gb: used, total_gb: total, pct: m.dwMemoryLoad as f32 }
    }
}

/// Private memory of this process in MB (what Task Manager calls "Memory").
/// Private bytes and working set of this process, in MB.
pub fn memory_counters() -> (f32, f32) {
    unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS, c.cb) != 0 {
            let mb = 1024.0 * 1024.0;
            (c.PrivateUsage as f32 / mb, c.WorkingSetSize as f32 / mb)
        } else {
            (0.0, 0.0)
        }
    }
}

pub fn own_mb() -> f32 {
    unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS, c.cb) != 0 {
            c.PrivateUsage as f32 / (1024.0 * 1024.0)
        } else {
            0.0
        }
    }
}

pub fn battery() -> Option<(u8, bool)> {
    unsafe {
        let mut s: SYSTEM_POWER_STATUS = std::mem::zeroed();
        if GetSystemPowerStatus(&mut s) == 0 || s.BatteryFlag == 128 || s.BatteryLifePercent > 100 {
            return None;
        }
        Some((s.BatteryLifePercent, s.ACLineStatus == 1))
    }
}

pub fn uptime_h() -> f32 {
    unsafe { GetTickCount64() as f32 / 3_600_000.0 }
}

/// Round-trip time to 1.1.1.1 in ms (ICMP, no DNS lookup).
pub fn ping() -> Option<u32> {
    use windows_sys::Win32::NetworkManagement::IpHelper::*;
    unsafe {
        let h = IcmpCreateFile();
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let data = *b"wisp-ping";
        let mut reply = vec![0u8; std::mem::size_of::<ICMP_ECHO_REPLY>() + data.len() + 16];
        let dest = u32::from_ne_bytes([1, 1, 1, 1]);
        let n = IcmpSendEcho(h, dest, data.as_ptr() as *const _, data.len() as u16, std::ptr::null(), reply.as_mut_ptr() as *mut _, reply.len() as u32, 2000);
        IcmpCloseHandle(h);
        if n == 0 {
            return None;
        }
        let r = &*(reply.as_ptr() as *const ICMP_ECHO_REPLY);
        (r.Status == 0).then_some(r.RoundTripTime)
    }
}

pub fn lock() {
    unsafe {
        windows_sys::Win32::System::Shutdown::LockWorkStation();
    }
}

pub fn sleep() {
    unsafe {
        SetSuspendState(false, false, false);
    }
}

/// What the foreground app is doing, for hiding or slimming the island.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Front {
    Normal,
    Maximized,
    Fullscreen,
}

pub fn front_state(own: &[HWND], monitor: &RECT) -> Front {
    unsafe {
        let mut q: QUERY_USER_NOTIFICATION_STATE = 0;
        if SHQueryUserNotificationState(&mut q) >= 0 && (q == QUNS_RUNNING_D3D_FULL_SCREEN || q == QUNS_PRESENTATION_MODE) {
            return Front::Fullscreen;
        }
        let fg = GetForegroundWindow();
        if fg.is_null() || own.contains(&fg) || fg == GetDesktopWindow() || fg == GetShellWindow() {
            return Front::Normal;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(fg, class.as_mut_ptr(), 64);
        let cls = String::from_utf16_lossy(&class[..n.max(0) as usize]);
        if cls == "WorkerW" || cls == "Progman" || cls == "Shell_TrayWnd" {
            return Front::Normal;
        }
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(fg, &mut r);
        let covers = r.left <= monitor.left && r.top <= monitor.top && r.right >= monitor.right && r.bottom >= monitor.bottom;
        if covers && GetWindowLongW(fg, GWL_STYLE) as u32 & WS_CAPTION != WS_CAPTION {
            return Front::Fullscreen;
        }
        let same_monitor = r.left < monitor.right && r.right > monitor.left && r.top < monitor.bottom && r.bottom > monitor.top;
        if same_monitor && IsZoomed(fg) != 0 {
            return Front::Maximized;
        }
        Front::Normal
    }
}

/// Captures the screen the island is on, saves a PNG in Pictures\Wisp and
/// puts the picture on the clipboard.
pub fn screenshot(monitor: &RECT, hwnd: HWND) -> Result<PathBuf, String> {
    let (w, h) = (monitor.right - monitor.left, monitor.bottom - monitor.top);
    if w <= 0 || h <= 0 {
        return Err("No screen".into());
    }
    unsafe {
        let screen = GetDC(std::ptr::null_mut());
        let mem = CreateCompatibleDC(screen);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        let old = SelectObject(mem, bmp as HGDIOBJ);
        BitBlt(mem, 0, 0, w, h, screen, monitor.left, monitor.top, SRCCOPY | CAPTUREBLT);
        let bgra = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
        SelectObject(mem, old);
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(mem);
        ReleaseDC(std::ptr::null_mut(), screen);
        let mut rgba = Vec::with_capacity(bgra.len());
        for p in bgra.chunks_exact(4) {
            rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
        let dir = super::util::known_folder(&FOLDERID_Pictures).unwrap_or_else(std::env::temp_dir).join("Wisp");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let t = super::util::local_time();
        let path = dir.join(format!("Wisp {:04}-{:02}-{:02} {:02}.{:02}.{:02}.png", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond));
        std::fs::write(&path, crate::png::encode_rgba(w as u32, h as u32, &rgba)).map_err(|e| e.to_string())?;
        copy_dib(hwnd, w, h, &bgra);
        Ok(path)
    }
}

unsafe fn copy_dib(hwnd: HWND, w: i32, h: i32, bgra: &[u8]) {
    use windows_sys::Win32::System::DataExchange::*;
    use windows_sys::Win32::System::Memory::*;
    let header = std::mem::size_of::<BITMAPINFOHEADER>();
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, header + bgra.len());
        if mem.is_null() {
            return;
        }
        let p = GlobalLock(mem) as *mut u8;
        if p.is_null() {
            return;
        }
        let mut bh: BITMAPINFOHEADER = std::mem::zeroed();
        bh.biSize = header as u32;
        bh.biWidth = w;
        bh.biHeight = -h;
        bh.biPlanes = 1;
        bh.biBitCount = 32;
        bh.biCompression = BI_RGB;
        std::ptr::copy_nonoverlapping(&bh as *const _ as *const u8, p, header);
        std::ptr::copy_nonoverlapping(bgra.as_ptr(), p.add(header), bgra.len());
        GlobalUnlock(mem);
        if OpenClipboard(hwnd) != 0 {
            EmptyClipboard();
            SetClipboardData(8 /* CF_DIB */, mem as HANDLE);
            CloseClipboard();
        }
    }
}
