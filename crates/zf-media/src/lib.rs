mod content;
mod download;
mod generate;
mod image_ops;
mod probe;
mod tts;

pub use content::{ContentItem, ContentSource, HttpContentSource, LocalContentSource};
pub use download::{DownloadProgress, Downloader};
pub use generate::{generate_png, image_preview};
pub use image_ops::{convert_image, resize_image};
pub use probe::{probe_media, transcode, MediaInfo};
pub use tts::{HttpTtsProvider, NullTtsProvider, TtsProvider, TtsRequest, TtsResponse};

use std::path::{Path, PathBuf};
use zf_core::{Error, Result};

pub fn safe_output_path(root: &Path, name: &str) -> Result<PathBuf> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name == "." || name == ".." {
        return Err(Error::InvalidRequest(
            "output name must be a single safe file name".into(),
        ));
    }
    Ok(root.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_paths_cannot_escape() {
        let root = Path::new("data");
        assert!(safe_output_path(root, "ok.png").is_ok());
        assert!(safe_output_path(root, "../secret").is_err());
    }
}
