use serde::{Deserialize, Serialize};
use zf_core::{Error, Result};

use crate::ensure_supported;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowInfo {
    pub handle: isize,
    pub title: String,
    pub class_name: String,
    pub pid: u32,
    pub rect: Rect,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

pub fn list_windows() -> Result<Vec<WindowInfo>> {
    ensure_supported()?;
    #[cfg(windows)]
    unsafe {
        use windows::{
            core::BOOL,
            Win32::{
                Foundation::{HWND, LPARAM, RECT},
                UI::WindowsAndMessaging::{
                    EnumWindows, GetClassNameW, GetWindowRect, GetWindowTextW,
                    GetWindowThreadProcessId, IsWindowVisible,
                },
            },
        };
        unsafe extern "system" fn callback(window: HWND, param: LPARAM) -> BOOL {
            let output = &mut *(param.0 as *mut Vec<WindowInfo>);
            if IsWindowVisible(window) == true {
                let mut title = [0u16; 512];
                let title_len = GetWindowTextW(window, &mut title);
                let mut class_name = [0u16; 256];
                let class_len = GetClassNameW(window, &mut class_name);
                let mut pid = 0;
                GetWindowThreadProcessId(window, Some(&mut pid));
                let mut rect = RECT::default();
                let _ = GetWindowRect(window, &mut rect);
                output.push(WindowInfo {
                    handle: window.0 as isize,
                    title: String::from_utf16_lossy(&title[..title_len as usize]),
                    class_name: String::from_utf16_lossy(&class_name[..class_len as usize]),
                    pid,
                    rect: Rect {
                        left: rect.left,
                        top: rect.top,
                        right: rect.right,
                        bottom: rect.bottom,
                    },
                });
            }
            true.into()
        }
        let mut output = Vec::new();
        let _ = EnumWindows(Some(callback), LPARAM(&mut output as *mut _ as isize));
        Ok(output)
    }
    #[cfg(not(windows))]
    {
        ensure_supported()
    }
}

pub fn focus_window(handle: isize) -> Result<()> {
    ensure_supported()?;
    #[cfg(windows)]
    unsafe {
        use windows::Win32::{
            Foundation::HWND,
            UI::WindowsAndMessaging::{SetForegroundWindow, ShowWindow, SW_RESTORE},
        };
        let window = HWND(handle as *mut _);
        let _ = ShowWindow(window, SW_RESTORE);
        if SetForegroundWindow(window) == true {
            Ok(())
        } else {
            Err(Error::Tool("SetForegroundWindow failed".into()))
        }
    }
    #[cfg(not(windows))]
    {
        let _ = handle;
        ensure_supported()
    }
}

pub fn close_window(handle: isize) -> Result<()> {
    ensure_supported()?;
    #[cfg(windows)]
    unsafe {
        use windows::Win32::{
            Foundation::{HWND, LPARAM, WPARAM},
            UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE},
        };
        PostMessageW(Some(HWND(handle as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0))
            .map_err(|error| Error::Tool(format!("PostMessageW failed: {error}")))
    }
    #[cfg(not(windows))]
    {
        let _ = handle;
        ensure_supported()
    }
}
