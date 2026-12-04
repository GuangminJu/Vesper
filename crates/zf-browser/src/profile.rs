use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use zf_core::{Error, Result};

use crate::profile_path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserConfig {
    pub executable: Option<PathBuf>,
    pub debugging_port: u16,
    pub profile_root: PathBuf,
    pub headless: bool,
    pub extra_args: Vec<String>,
}

impl Default for BrowserConfig {
    fn default() -> Self {
        Self {
            executable: None,
            debugging_port: 9222,
            profile_root: PathBuf::from("data/browser-profiles"),
            headless: true,
            extra_args: Vec::new(),
        }
    }
}

impl BrowserConfig {
    pub fn validate(&self) -> Result<()> {
        if self.debugging_port == 0 {
            return Err(Error::Config("debugging_port cannot be zero".into()));
        }
        if self.profile_root.as_os_str().is_empty() {
            return Err(Error::Config("profile_root cannot be empty".into()));
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct BrowserProfile {
    pub name: String,
    pub user_data_dir: PathBuf,
    pub debugging_url: String,
}

impl BrowserProfile {
    pub fn create(config: &BrowserConfig, name: &str) -> Result<Self> {
        config.validate()?;
        let user_data_dir = profile_path(&config.profile_root, name)?;
        std::fs::create_dir_all(&user_data_dir)?;
        Ok(Self {
            name: name.to_string(),
            user_data_dir,
            debugging_url: format!("http://127.0.0.1:{}", config.debugging_port),
        })
    }

    pub fn launch_args(&self, config: &BrowserConfig) -> Vec<String> {
        let mut args = vec![
            format!("--remote-debugging-port={}", config.debugging_port),
            format!("--user-data-dir={}", self.user_data_dir.display()),
        ];
        if config.headless {
            args.push("--headless=new".into());
        }
        args.extend(config.extra_args.clone());
        args
    }
}
