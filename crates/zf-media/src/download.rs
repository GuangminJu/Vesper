use std::path::{Path, PathBuf};

use futures_util::StreamExt;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zf_core::{Error, Result};

use crate::safe_output_path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct Downloader {
    client: Client,
    max_bytes: u64,
}

impl Default for Downloader {
    fn default() -> Self {
        Self {
            client: Client::new(),
            max_bytes: 2 * 1024 * 1024 * 1024,
        }
    }
}

impl Downloader {
    pub fn new(max_bytes: u64) -> Self {
        Self {
            client: Client::new(),
            max_bytes,
        }
    }

    pub async fn download(
        &self,
        url: &str,
        output_dir: &Path,
        file_name: &str,
    ) -> Result<(PathBuf, String, u64)> {
        let parsed =
            url::Url::parse(url).map_err(|error| Error::InvalidRequest(error.to_string()))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(Error::InvalidRequest(
                "download URL must use http or https".into(),
            ));
        }
        let output = safe_output_path(output_dir, file_name)?;
        std::fs::create_dir_all(output_dir)?;
        let response = self
            .client
            .get(parsed)
            .send()
            .await
            .map_err(|error| Error::Tool(format!("download failed: {error}")))?;
        if !response.status().is_success() {
            return Err(Error::Tool(format!(
                "download returned HTTP {}",
                response.status()
            )));
        }
        let total = response.content_length();
        if total.is_some_and(|total| total > self.max_bytes) {
            return Err(Error::Tool("download exceeds size limit".into()));
        }
        let temp = output.with_extension("download");
        let mut file = tokio::fs::File::create(&temp).await?;
        let mut stream = response.bytes_stream();
        let mut downloaded = 0_u64;
        let mut hash = Sha256::new();
        while let Some(chunk) = stream.next().await {
            let chunk =
                chunk.map_err(|error| Error::Tool(format!("download stream failed: {error}")))?;
            downloaded += chunk.len() as u64;
            if downloaded > self.max_bytes {
                let _ = tokio::fs::remove_file(&temp).await;
                return Err(Error::Tool("download exceeds size limit".into()));
            }
            hash.update(&chunk);
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        drop(file);
        tokio::fs::rename(&temp, &output).await?;
        Ok((output, hex::encode(hash.finalize()), downloaded))
    }
}

use tokio::io::AsyncWriteExt;

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn downloads_are_hashed() {
        use tokio::io::AsyncReadExt;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = [0u8; 1024];
            let _ = socket.read(&mut buffer).await.unwrap();
            socket
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
                )
                .await
                .unwrap();
        });
        let directory = tempfile::tempdir().unwrap();
        let downloader = Downloader::new(1024);
        let (path, hash, size) = downloader
            .download(
                &format!("http://{address}/file"),
                directory.path(),
                "file.bin",
            )
            .await
            .unwrap();
        assert_eq!(size, 5);
        assert_eq!(std::fs::read(path).unwrap(), b"hello");
        assert_eq!(hash.len(), 64);
    }
}
