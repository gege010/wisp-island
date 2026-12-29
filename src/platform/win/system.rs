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

/// Gives freed memory back to Windows, after something large was closed.
pub fn trim_heap() {
    use windows_sys::Win32::System::Memory::*;
    unsafe {
        // HEAP_OPTIMIZE_RESOURCES_INFORMATION: version 1, no flags.
        let info: [u32; 2] = [1, 0];
        HeapSetInformation(std::ptr::null_mut(), HeapOptimizeResources, &info as *const _ as *const _, std::mem::size_of_val(&info));
        HeapCompact(GetProcessHeap(), 0);
    }
}

/// Memory only this process uses, in MB: the number Task Manager shows.
pub fn own_mb() -> f32 {
    unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS_EX2 = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS, c.cb) != 0 && c.PrivateWorkingSetSize > 0 {
            return c.PrivateWorkingSetSize as f32 / (1024.0 * 1024.0);
        }
        // Older Windows 10 does not know that counter.
        memory_counters().0
    }
}

/// Whether `pid` is a running coding agent (process numbers get reused).
pub fn agent_alive(pid: u32) -> bool {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code = 0u32;
        let running = GetExitCodeProcess(h, &mut code) != 0 && code == 259;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let named = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n) != 0;
        CloseHandle(h);
        let path = String::from_utf16_lossy(&buf[..if named { n as usize } else { 0 }]).to_ascii_lowercase();
        running && ["claude", "node", "bun"].iter().any(|k| path.contains(k))
    }
}

/// The window an agent runs in: its own, or that of the terminal, editor or
/// app that started it. Without a process number any Codex will do.
pub fn agent_window(pid: u32) -> Option<HWND> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    let mut all: Vec<(u32, u32, String)> = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return None;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut e);
        while more != 0 {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            all.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..n]).to_ascii_lowercase()));
            more = Process32NextW(snap, &mut e);
        }
        windows_sys::Win32::Foundation::CloseHandle(snap);
    }
    let wins = main_windows();
    let starts: Vec<u32> = if pid != 0 { vec![pid] } else { all.iter().filter(|p| p.2.starts_with("codex")).map(|p| p.0).collect() };
    starts.into_iter().find_map(|mut at| {
        for _ in 0..10 {
            let (_, parent, name) = all.iter().find(|p| p.0 == at)?;
            // The desktop itself starts everything; it is nobody's window.
            if name == "explorer.exe" {
                return None;
            }
            if let Some((_, h)) = wins.iter().find(|w| w.0 == at) {
                return Some(*h);
            }
            at = *parent;
        }
        None
    })
}

/// Visible top windows with a title, front to back, and their processes.
fn main_windows() -> Vec<(u32, HWND)> {
    unsafe extern "system" fn each(h: HWND, data: LPARAM) -> windows_sys::core::BOOL {
        unsafe {
            let own = GetWindow(h, GW_OWNER).is_null() && GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0;
            if own && IsWindowVisible(h) != 0 && GetWindowTextLengthW(h) > 0 {
                let mut pid = 0;
                GetWindowThreadProcessId(h, &mut pid);
                (*(data as *mut Vec<(u32, HWND)>)).push((pid, h));
            }
        }
        1
    }
    let mut list: Vec<(u32, HWND)> = Vec::new();
    unsafe { EnumWindows(Some(each), &mut list as *mut _ as LPARAM) };
    list
}

pub fn bring_forward(h: HWND) {
    unsafe {
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h);
    }
}

/// Seconds since the last key press or mouse move.
pub fn idle_for() -> u32 {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    unsafe {
        let mut i = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if GetLastInputInfo(&mut i) == 0 { 0 } else { windows_sys::Win32::System::SystemInformation::GetTickCount().wrapping_sub(i.dwTime) / 1000 }
    }
}

/// Whether Windows apps are set to dark mode.
pub fn apps_dark() -> bool {
    use windows_sys::Win32::System::Registry::*;
    let key = super::util::wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = super::util::wide("AppsUseLightTheme");
    let (mut v, mut len) = (1u32, 4u32);
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut v as *mut u32 as *mut _, &mut len) };
    r == 0 && v == 0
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

/// What the built-in screen is set to in percent, on battery and on power.
/// None without such a screen, or when its driver does not say.
pub fn panel_brightness() -> Option<(u8, u8)> {
    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    const IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS: u32 = 0x0023_0498;
    unsafe {
        let h = CreateFileW(super::util::wide(r"\\.\LCD").as_ptr(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut());
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        // Which of the two counts, then the level on power and on battery.
        let (mut out, mut n) = ([0u8; 256], 0u32);
        let ok = windows_sys::Win32::System::IO::DeviceIoControl(h, IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS, std::ptr::null(), 0, out.as_mut_ptr().cast(), out.len() as u32, &mut n, std::ptr::null_mut());
        CloseHandle(h);
        (ok != 0 && n >= 3).then_some((out[2], out[1]))
    }
}

/// Free and whole size of the Windows disk, in GB.
pub fn disk() -> (f32, f32) {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let root = super::util::wide(&format!("{}\\", std::env::var("SystemDrive").unwrap_or("C:".into())));
    let (mut free, mut all) = (0u64, 0u64);
    unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut all, std::ptr::null_mut()) };
    (free as f32 / 1e9, all as f32 / 1e9)
}

/// Bytes received and sent by the network cards since Windows started.
pub fn traffic() -> (u64, u64) {
    use windows_sys::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
    unsafe {
        let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut t) != 0 || t.is_null() {
            return (0, 0);
        }
        let rows = std::slice::from_raw_parts((*t).Table.as_ptr(), (*t).NumEntries as usize);
        // Real cards only: the filters on top of them count the same bytes.
        let out = rows.iter().filter(|r| r.InterfaceAndOperStatusFlags._bitfield & 3 == 1).fold((0u64, 0u64), |s, r| (s.0 + r.InOctets, s.1 + r.OutOctets));
        FreeMibTable(t as *const _);
        out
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
        // A click-through overlay or a window nobody sees covers nothing.
        let mut cloaked = 0u32;
        windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute(fg, windows_sys::Win32::Graphics::Dwm::DWMWA_CLOAKED as u32, &mut cloaked as *mut _ as *mut _, 4);
        if cloaked != 0 || IsWindowVisible(fg) == 0 || GetWindowLongW(fg, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0 {
            return Front::Normal;
        }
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
