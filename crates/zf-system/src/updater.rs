use std::path::Path;

use reqwest::Client;
use zf_core::{Error, Result};

use crate::ReleaseSigner;

#[derive(Debug, Clone)]
pub struct Updater {
    client: Client,
}

impl Default for Updater {
    fn default() -> Self {
        Self {
            client: Client::new(),
        }
    }
}

impl Updater {
    pub async fn download_and_verify(
        &self,
        url: &str,
        destination: &Path,
        public_key_hex: &str,
        signature_hex: &str,
    ) -> Result<()> {
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|error| Error::Tool(format!("update download failed: {error}")))?;
        if !response.status().is_success() {
            return Err(Error::Tool(format!(
                "update returned HTTP {}",
                response.status()
            )));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|error| Error::Tool(format!("update download failed: {error}")))?;
        if let Some(parent) = destination
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(destination, &bytes)?;
        ReleaseSigner::verify_file(destination, public_key_hex, signature_hex)?;
        Ok(())
    }
}
