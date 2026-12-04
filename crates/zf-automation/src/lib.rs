mod clipboard;
mod input;
mod process;
mod screen;
mod windows;

pub use clipboard::Clipboard;
pub use input::{Hotkey, Input, Key};
pub use process::{launch, terminate};
pub use screen::capture_screen;
pub use windows::{close_window, focus_window, list_windows, WindowInfo};

use zf_core::Result;

pub fn platform_name() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else {
        "unsupported"
    }
}

pub fn ensure_supported() -> Result<()> {
    if cfg!(windows) {
        Ok(())
    } else {
        Err(zf_core::Error::Config(
            "desktop automation is currently implemented for Windows only".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names_are_parsed() {
        assert_eq!(Key::parse("ENTER").unwrap(), Key::Enter);
        assert_eq!(
            Key::parse("ctrl+shift+s").unwrap(),
            Key::Combo(vec![Key::Ctrl, Key::Shift, Key::Char('s')])
        );
        assert!(Key::parse("").is_err());
    }
}
