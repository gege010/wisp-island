//! Decoding cover art with the Windows Imaging Component, so no image
//! decoder is compiled into Wisp.

use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};

/// Decodes PNG, JPEG, BMP, GIF or WebP bytes, crops the centre square and
/// scales it to `size` pixels. Returns straight RGBA.
pub fn decode_square(bytes: &[u8], size: u32) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 {
            return None;
        }
        let side = w.min(h);
        let rect = WICRect { X: ((w - side) / 2) as i32, Y: ((h - side) / 2) as i32, Width: side as i32, Height: side as i32 };
        let clipper = factory.CreateBitmapClipper().ok()?;
        clipper.Initialize(&frame, &rect).ok()?;
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler.Initialize(&clipper, size, size, WICBitmapInterpolationModeFant).ok()?;
        let conv = factory.CreateFormatConverter().ok()?;
        conv.Initialize(&scaler, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut buf = vec![0u8; (size * size * 4) as usize];
        conv.CopyPixels(std::ptr::null(), size * 4, &mut buf).ok()?;
        Some((size, size, buf))
    }
}

unsafe fn open(factory: &IWICImagingFactory, bytes: &[u8]) -> Option<IWICBitmapFrameDecode> {
    unsafe {
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?.GetFrame(0).ok()
    }
}

/// Saves any picture as PNG. Rows go straight from the decoder to the file,
/// so a large screenshot is never held twice. Returns its size.
pub fn save_png(bytes: &[u8], to: &std::path::Path) -> Option<(u32, u32)> {
    use windows::Win32::Foundation::GENERIC_WRITE;
    let name = windows::core::HSTRING::from(to.as_os_str());
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let frame = open(&factory, bytes)?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).ok()?;
        let out = factory.CreateStream().ok()?;
        out.InitializeFromFilename(&name, GENERIC_WRITE.0).ok()?;
        let enc = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()).ok()?;
        enc.Initialize(&out, WICBitmapEncoderNoCache).ok()?;
        let mut page = None;
        enc.CreateNewFrame(&mut page, std::ptr::null_mut()).ok()?;
        let page = page?;
        page.Initialize(None).ok()?;
        page.SetSize(w, h).ok()?;
        page.WriteSource(&frame, std::ptr::null()).ok()?;
        page.Commit().ok()?;
        enc.Commit().ok()?;
        Some((w, h))
    }
}

/// A picture as a bottom-up 32 bit DIB, the form every program can paste.
pub fn to_dib(bytes: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let frame = open(&factory, bytes)?;
        let flip = factory.CreateBitmapFlipRotator().ok()?;
        flip.Initialize(&frame, WICBitmapTransformFlipVertical).ok()?;
        let conv = factory.CreateFormatConverter().ok()?;
        conv.Initialize(&flip, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        conv.GetSize(&mut w, &mut h).ok()?;
        let n = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
        if n == 0 || n > 400 << 20 {
            return None;
        }
        let mut out = vec![0u8; 40 + n];
        for (i, v) in [40u32, w, h, 1 | 32 << 16, 0, n as u32].into_iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        conv.CopyPixels(std::ptr::null(), w * 4, &mut out[40..]).ok()?;
        Some(out)
    }
}
