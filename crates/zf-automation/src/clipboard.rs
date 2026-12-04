use zf_core::{Error, Result};

use crate::ensure_supported;

#[derive(Debug, Clone, Default)]
pub struct Clipboard;

impl Clipboard {
    pub fn new() -> Self {
        Self
    }

    pub fn get_text(&self) -> Result<String> {
        ensure_supported()?;
        #[cfg(windows)]
        unsafe {
            use windows::Win32::{
                Foundation::HGLOBAL,
                System::{
                    DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard},
                    Memory::{GlobalLock, GlobalUnlock},
                },
            };
            const CF_UNICODETEXT: u32 = 13;
            if OpenClipboard(None).is_err() {
                return Err(Error::Tool("cannot open clipboard".into()));
            }
            let handle = GetClipboardData(CF_UNICODETEXT);
            if handle.is_err() || handle.as_ref().unwrap().0.is_null() {
                let _ = CloseClipboard();
                return Ok(String::new());
            }
            let handle = handle.unwrap();
            let pointer = GlobalLock(HGLOBAL(handle.0)) as *const u16;
            if pointer.is_null() {
                let _ = GlobalUnlock(HGLOBAL(handle.0));
                let _ = CloseClipboard();
                return Err(Error::Tool("cannot lock clipboard data".into()));
            }
            let mut len = 0;
            while *pointer.add(len) != 0 {
                len += 1;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(pointer, len));
            let _ = GlobalUnlock(HGLOBAL(handle.0));
            let _ = CloseClipboard();
            Ok(text)
        }
        #[cfg(not(windows))]
        {
            ensure_supported()
        }
    }

    pub fn set_text(&self, text: &str) -> Result<()> {
        ensure_supported()?;
        #[cfg(windows)]
        unsafe {
            use windows::Win32::{
                Foundation::{GlobalFree, HANDLE},
                System::{
                    DataExchange::{
                        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
                    },
                    Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
                },
            };
            const CF_UNICODETEXT: u32 = 13;
            let wide = text.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
            let bytes = wide.len() * std::mem::size_of::<u16>();
            if OpenClipboard(None).is_err() {
                return Err(Error::Tool("cannot open clipboard".into()));
            }
            let handle = GlobalAlloc(GMEM_MOVEABLE, bytes);
            if handle.is_err() || handle.as_ref().unwrap().0.is_null() {
                let _ = CloseClipboard();
                return Err(Error::Tool("cannot allocate clipboard data".into()));
            }
            let handle = handle.unwrap();
            let target = GlobalLock(handle) as *mut u16;
            if target.is_null() {
                let _ = GlobalFree(Some(handle));
                let _ = CloseClipboard();
                return Err(Error::Tool("cannot lock clipboard data".into()));
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), target, wide.len());
            let _ = GlobalUnlock(handle);
            let _ = EmptyClipboard();
            if SetClipboardData(CF_UNICODETEXT, Some(HANDLE(handle.0))).is_err() {
                let _ = GlobalFree(Some(handle));
                let _ = CloseClipboard();
                return Err(Error::Tool("cannot set clipboard data".into()));
            }
            let _ = CloseClipboard();
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = text;
            ensure_supported()
        }
    }
}
