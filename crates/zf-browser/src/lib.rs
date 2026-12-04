mod client;
mod profile;

pub use client::CdpClient;
pub use profile::{BrowserConfig, BrowserProfile};

use std::path::{Path, PathBuf};
use zf_core::{Error, Result};

pub fn normalize_browser_url(input: &str) -> Result<String> {
    let trimmed = input.trim().trim_end_matches('/');
    if trimmed.starts_with("ws://") || trimmed.starts_with("wss://") {
        return Ok(trimmed.to_string());
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        if let Some(rest) = trimmed.strip_prefix("https://") {
            return Ok(format!("wss://{rest}"));
        }
        return Ok(format!(
            "ws://{}",
            trimmed.strip_prefix("http://").unwrap_or(trimmed)
        ));
    }
    Err(Error::InvalidRequest(
        "browser URL must use http, ws, or wss".into(),
    ))
}

pub fn safe_profile_name(name: &str) -> Result<&str> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name
            .chars()
            .any(|ch| !(ch.is_ascii_alphanumeric() || ch == '-' || ch == '_'))
    {
        return Err(Error::InvalidRequest(
            "profile name may contain only ASCII letters, digits, '-' and '_'".into(),
        ));
    }
    Ok(name)
}

pub fn profile_path(root: &Path, name: &str) -> Result<PathBuf> {
    Ok(root.join(safe_profile_name(name)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_urls_are_normalized() {
        assert_eq!(
            normalize_browser_url("http://localhost:9222").unwrap(),
            "ws://localhost:9222"
        );
        assert_eq!(
            normalize_browser_url("https://example.test").unwrap(),
            "wss://example.test"
        );
        assert!(normalize_browser_url("file:///tmp/browser").is_err());
    }

    #[test]
    fn profile_names_cannot_escape() {
        assert!(safe_profile_name("work-01").is_ok());
        assert!(safe_profile_name("../private").is_err());
    }
}
