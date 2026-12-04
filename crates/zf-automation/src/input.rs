use zf_core::{Error, Result};

use crate::ensure_supported;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Escape,
    Tab,
    Backspace,
    Delete,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Home,
    End,
    PageUp,
    PageDown,
    Ctrl,
    Alt,
    Shift,
    Win,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    Combo(Vec<Key>),
}

impl Key {
    pub fn parse(value: &str) -> Result<Self> {
        let value = value.trim();
        if value.is_empty() {
            return Err(Error::InvalidRequest("key cannot be empty".into()));
        }
        if value.contains('+') {
            let keys = value
                .split('+')
                .map(|part| Self::parse_single(part.trim()))
                .collect::<Result<Vec<_>>>()?;
            if keys.len() < 2 {
                return Err(Error::InvalidRequest(
                    "combo needs at least two keys".into(),
                ));
            }
            return Ok(Self::Combo(keys));
        }
        Self::parse_single(value)
    }

    fn parse_single(value: &str) -> Result<Self> {
        let lower = value.to_ascii_lowercase();
        let key = match lower.as_str() {
            "enter" | "return" => Self::Enter,
            "escape" | "esc" => Self::Escape,
            "tab" => Self::Tab,
            "backspace" => Self::Backspace,
            "delete" | "del" => Self::Delete,
            "up" => Self::ArrowUp,
            "down" => Self::ArrowDown,
            "left" => Self::ArrowLeft,
            "right" => Self::ArrowRight,
            "home" => Self::Home,
            "end" => Self::End,
            "pageup" => Self::PageUp,
            "pagedown" => Self::PageDown,
            "ctrl" | "control" => Self::Ctrl,
            "alt" => Self::Alt,
            "shift" => Self::Shift,
            "win" | "meta" => Self::Win,
            "f1" => Self::F1,
            "f2" => Self::F2,
            "f3" => Self::F3,
            "f4" => Self::F4,
            "f5" => Self::F5,
            "f6" => Self::F6,
            "f7" => Self::F7,
            "f8" => Self::F8,
            "f9" => Self::F9,
            "f10" => Self::F10,
            "f11" => Self::F11,
            "f12" => Self::F12,
            _ if lower.chars().count() == 1 => Self::Char(lower.chars().next().unwrap()),
            _ => return Err(Error::InvalidRequest(format!("unknown key: {value}"))),
        };
        Ok(key)
    }
}

#[derive(Debug, Clone)]
pub struct Hotkey {
    pub keys: Vec<Key>,
}

impl Hotkey {
    pub fn parse(value: &str) -> Result<Self> {
        match Key::parse(value)? {
            Key::Combo(keys) => Ok(Self { keys }),
            key => Ok(Self { keys: vec![key] }),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Input;

impl Input {
    pub fn new() -> Self {
        Self
    }

    pub fn press(&self, key: Key) -> Result<()> {
        ensure_supported()?;
        match key {
            Key::Combo(keys) => {
                for key in &keys {
                    self.send(key.clone(), false)?;
                }
                for key in keys.iter().rev() {
                    self.send(key.clone(), true)?;
                }
                Ok(())
            }
            key => {
                self.send(key.clone(), false)?;
                self.send(key, true)
            }
        }
    }

    #[cfg(windows)]
    fn send(&self, key: Key, up: bool) -> Result<()> {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            keybd_event, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
        };
        let vk = virtual_key(&key)
            .ok_or_else(|| Error::InvalidRequest("key has no virtual code".into()))?;
        let flags = if up {
            KEYEVENTF_KEYUP
        } else {
            KEYBD_EVENT_FLAGS(0)
        };
        unsafe { keybd_event(vk, 0, flags, 0) };
        Ok(())
    }

    #[cfg(not(windows))]
    fn send(&self, _key: Key, _up: bool) -> Result<()> {
        ensure_supported()
    }
}

#[cfg(windows)]
fn virtual_key(key: &Key) -> Option<u8> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F10, VK_F11, VK_F12, VK_F2,
        VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR,
        VK_RETURN, VK_RIGHT, VK_SHIFT, VK_TAB, VK_UP,
    };
    Some(match *key {
        Key::Char(ch) => ch.to_ascii_uppercase() as u16,
        Key::Enter => VK_RETURN.0,
        Key::Escape => VK_ESCAPE.0,
        Key::Tab => VK_TAB.0,
        Key::Backspace => VK_BACK.0,
        Key::Delete => VK_DELETE.0,
        Key::ArrowUp => VK_UP.0,
        Key::ArrowDown => VK_DOWN.0,
        Key::ArrowLeft => VK_LEFT.0,
        Key::ArrowRight => VK_RIGHT.0,
        Key::Home => VK_HOME.0,
        Key::End => VK_END.0,
        Key::PageUp => VK_PRIOR.0,
        Key::PageDown => VK_NEXT.0,
        Key::Shift => VK_SHIFT.0,
        Key::F1 => VK_F1.0,
        Key::F2 => VK_F2.0,
        Key::F3 => VK_F3.0,
        Key::F4 => VK_F4.0,
        Key::F5 => VK_F5.0,
        Key::F6 => VK_F6.0,
        Key::F7 => VK_F7.0,
        Key::F8 => VK_F8.0,
        Key::F9 => VK_F9.0,
        Key::F10 => VK_F10.0,
        Key::F11 => VK_F11.0,
        Key::F12 => VK_F12.0,
        _ => return None,
    } as u8)
}

#[cfg(not(windows))]
fn virtual_key(_key: &Key) -> Option<u8> {
    None
}
