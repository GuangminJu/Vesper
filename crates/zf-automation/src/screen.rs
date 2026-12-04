use std::path::Path;

use zf_core::{Error, Result};

use crate::ensure_supported;

pub fn capture_screen(path: impl AsRef<Path>) -> Result<()> {
    ensure_supported()?;
    #[cfg(windows)]
    unsafe {
        use windows::Win32::{
            Graphics::Gdi::{
                BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
                GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
                DIB_RGB_COLORS, SRCCOPY,
            },
            UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN},
        };
        let width = GetSystemMetrics(SM_CXSCREEN);
        let height = GetSystemMetrics(SM_CYSCREEN);
        if width <= 0 || height <= 0 {
            return Err(Error::Tool("invalid screen dimensions".into()));
        }
        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return Err(Error::Tool("GetDC failed".into()));
        }
        let memory_dc = CreateCompatibleDC(Some(screen_dc));
        let bitmap = CreateCompatibleBitmap(screen_dc, width, height);
        if memory_dc.is_invalid() || bitmap.is_invalid() {
            let _ = DeleteDC(memory_dc);
            let _ = ReleaseDC(None, screen_dc);
            return Err(Error::Tool("cannot create screen capture resources".into()));
        }
        let old = SelectObject(memory_dc, bitmap.into());
        let copied = BitBlt(
            memory_dc,
            0,
            0,
            width,
            height,
            Some(screen_dc),
            0,
            0,
            SRCCOPY,
        );
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0u8; (width * height * 4) as usize];
        let scanned = GetDIBits(
            memory_dc,
            bitmap,
            0,
            height as u32,
            Some(bgra.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = SelectObject(memory_dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory_dc);
        let _ = ReleaseDC(None, screen_dc);
        if copied.is_err() || scanned == 0 {
            return Err(Error::Tool("screen capture failed".into()));
        }
        let mut rgba = image::RgbaImage::new(width as u32, height as u32);
        for (src, dst) in bgra.chunks_exact(4).zip(rgba.pixels_mut()) {
            *dst = image::Rgba([src[2], src[1], src[0], 255]);
        }
        rgba.save(path.as_ref())
            .map_err(|error| Error::Tool(format!("cannot save screenshot: {error}")))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        ensure_supported()
    }
}
