//! Getting tiny-skia pixmaps onto the screen.

use tiny_skia::{Pixmap, PixmapMut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// The bitmap behind a per-pixel-alpha layered window. Frames are drawn right
/// into its pixels, so there is no second buffer and nothing to copy.
pub struct Layered {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    w: i32,
    h: i32,
    /// The last frame did not reach the screen.
    pub failed: std::cell::Cell<bool>,
}

impl Layered {
    pub fn new() -> Self {
        Self { dc: std::ptr::null_mut(), bmp: std::ptr::null_mut(), old: std::ptr::null_mut(), bits: std::ptr::null_mut(), w: 0, h: 0, failed: Default::default() }
    }

    /// An empty frame of exactly this size. The bitmap is replaced only when
    /// the size changes, so a small island never keeps a large one.
    pub fn frame(&mut self, w: u32, h: u32) -> Option<PixmapMut<'_>> {
        if (w as i32, h as i32) != (self.w, self.h) || self.bits.is_null() {
            self.release();
            if !self.create(w as i32, h as i32) {
                self.release();
                self.failed.set(true);
                return None;
            }
        }
        let data = unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, w as usize * h as usize * 4)
        };
        data.fill(0);
        PixmapMut::from_bytes(data, w, h)
    }

    fn create(&mut self, w: i32, h: i32) -> bool {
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
                if !self.bmp.is_null() {
                    SelectObject(self.dc, self.old);
                    DeleteObject(self.bmp as HGDIOBJ);
                }
                DeleteDC(self.dc);
            }
        }
        self.dc = std::ptr::null_mut();
        self.bmp = std::ptr::null_mut();
        self.bits = std::ptr::null_mut();
        self.w = 0;
        self.h = 0;
    }

    /// Shows the frame drawn last.
    pub fn present(&self, hwnd: HWND, x: i32, y: i32) {
        if self.bits.is_null() {
            return;
        }
        unsafe {
            let dst = POINT { x, y };
            let size = SIZE { cx: self.w, cy: self.h };
            let origin = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let ok = UpdateLayeredWindow(hwnd, std::ptr::null_mut(), &dst, &size, self.dc, &origin, 0, &blend, ULW_ALPHA);
            self.failed.set(ok == 0);
        }
    }
}

impl Drop for Layered {
    fn drop(&mut self) {
        self.release();
    }
}

/// Paints an opaque pixmap into a normal window's client area.
pub fn blit(hdc: HDC, pm: &Pixmap) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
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
