//! Getting tiny-skia pixmaps onto the screen.

use tiny_skia::Pixmap;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// A reusable 32-bit DIB for per-pixel-alpha layered windows.
pub struct Layered {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    w: i32,
    h: i32,
}

impl Layered {
    pub fn new() -> Self {
        Self { dc: std::ptr::null_mut(), bmp: std::ptr::null_mut(), old: std::ptr::null_mut(), bits: std::ptr::null_mut(), w: 0, h: 0 }
    }

    fn ensure(&mut self, w: i32, h: i32, shrink: bool) -> bool {
        let fits = w <= self.w && h <= self.h && !self.bits.is_null();
        // Give memory back once the island is small again.
        let oversized = shrink && (self.w as i64 * self.h as i64) > 3 * (((w + 63) & !63) as i64 * ((h + 31) & !31) as i64);
        if fits && !oversized {
            return true;
        }
        self.release();
        // Grow in steps so the morph animation does not reallocate every frame.
        let (w, h) = ((w + 63) & !63, (h + 31) & !31);
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            self.dc = CreateCompatibleDC(screen);
            ReleaseDC(std::ptr::null_mut(), screen);
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            self.bmp = CreateDIBSection(self.dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if self.bmp.is_null() || bits.is_null() {
                return false;
            }
            self.old = SelectObject(self.dc, self.bmp as HGDIOBJ);
            self.bits = bits as *mut u8;
        }
        self.w = w;
        self.h = h;
        true
    }

    fn release(&mut self) {
        unsafe {
            if !self.dc.is_null() {
                SelectObject(self.dc, self.old);
                DeleteObject(self.bmp as HGDIOBJ);
                DeleteDC(self.dc);
            }
        }
        self.dc = std::ptr::null_mut();
        self.bits = std::ptr::null_mut();
        self.w = 0;
        self.h = 0;
    }

    pub fn present(&mut self, hwnd: HWND, pm: &Pixmap, x: i32, y: i32, shrink: bool) {
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        if !self.ensure(w, h, shrink) {
            return;
        }
        unsafe {
            let src = pm.data();
            let stride = self.w as usize * 4;
            for row in 0..h as usize {
                let d = self.bits.add(row * stride);
                let s = &src[row * w as usize * 4..(row + 1) * w as usize * 4];
                for (i, px) in s.chunks_exact(4).enumerate() {
                    *d.add(i * 4) = px[2];
                    *d.add(i * 4 + 1) = px[1];
                    *d.add(i * 4 + 2) = px[0];
                    *d.add(i * 4 + 3) = px[3];
                }
                // Clear any stale columns to the right of this frame.
                std::ptr::write_bytes(d.add(w as usize * 4), 0, stride - w as usize * 4);
            }
            for row in h as usize..self.h as usize {
                std::ptr::write_bytes(self.bits.add(row * stride), 0, stride);
            }
            let dst = POINT { x, y };
            let size = SIZE { cx: w, cy: h };
            let origin = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(hwnd, std::ptr::null_mut(), &dst, &size, self.dc, &origin, 0, &blend, ULW_ALPHA);
        }
    }
}

impl Drop for Layered {
    fn drop(&mut self) {
        self.release();
    }
}

/// Paints an opaque pixmap into a normal window's client area.
pub fn blit(hdc: HDC, mut pm: Pixmap) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    // Swap to BGRA in place instead of copying the whole window.
    for px in pm.data_mut().chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let bgra = pm.data();
    unsafe {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        SetDIBitsToDevice(hdc, 0, 0, w as u32, h as u32, 0, 0, 0, h as u32, bgra.as_ptr() as *const _, &bi, DIB_RGB_COLORS);
    }
}

pub fn monitor_rects() -> Vec<(RECT, RECT, bool)> {
    unsafe extern "system" fn cb(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> windows_sys::core::BOOL {
        let list = unsafe { &mut *(data as *mut Vec<(RECT, RECT, bool)>) };
        let mut mi: MONITORINFO = unsafe { std::mem::zeroed() };
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if unsafe { GetMonitorInfoW(m, &mut mi) } != 0 {
            list.push((mi.rcMonitor, mi.rcWork, mi.dwFlags & MONITORINFOF_PRIMARY != 0));
        }
        1
    }
    let mut list: Vec<(RECT, RECT, bool)> = Vec::new();
    unsafe {
        EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(cb), &mut list as *mut _ as LPARAM);
    }
    // Stable order: primary first, then left to right.
    list.sort_by_key(|(r, _, p)| (!*p, r.left, r.top));
    list
}

pub fn cursor_monitor() -> RECT {
    unsafe {
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        let m = MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(m, &mut mi);
        mi.rcMonitor
    }
}

pub fn dpi_for_rect(r: &RECT) -> f32 {
    use windows_sys::Win32::UI::HiDpi::*;
    unsafe {
        let m = MonitorFromPoint(POINT { x: r.left + 1, y: r.top + 1 }, MONITOR_DEFAULTTOPRIMARY);
        let (mut x, mut y) = (96u32, 96u32);
        if GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y) >= 0 { x as f32 / 96.0 } else { 1.0 }
    }
}
