use std::{path::Path, time::Duration};

use serde::Deserialize;
use zf_core::{Error, Result};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MediaInfo {
    pub format: String,
    pub duration_seconds: f64,
    pub size_bytes: u64,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

pub async fn probe_media(path: impl AsRef<Path>) -> Result<MediaInfo> {
    let path = path.as_ref();
    let output = tokio::time::timeout(
        Duration::from_secs(30),
        tokio::process::Command::new("ffprobe")
            .args([
                "-v",
                "error",
                "-show_format",
                "-show_streams",
                "-of",
                "json",
            ])
            .arg(path)
            .output(),
    )
    .await
    .map_err(|_| Error::Timeout)??;
    if !output.status.success() {
        return Err(Error::Tool(format!(
            "ffprobe failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    let parsed: Ffprobe = serde_json::from_slice(&output.stdout)
        .map_err(|error| Error::Tool(format!("invalid ffprobe JSON: {error}")))?;
    let video = parsed
        .streams
        .iter()
        .find(|stream| stream.codec_type == "video");
    let audio = parsed
        .streams
        .iter()
        .find(|stream| stream.codec_type == "audio");
    Ok(MediaInfo {
        format: parsed.format.format_name,
        duration_seconds: parsed.format.duration.parse().unwrap_or(0.0),
        size_bytes: parsed.format.size.parse().unwrap_or(0),
        video_codec: video.map(|stream| stream.codec_name.clone()),
        audio_codec: audio.map(|stream| stream.codec_name.clone()),
        width: video.and_then(|stream| stream.width),
        height: video.and_then(|stream| stream.height),
    })
}

pub async fn transcode(
    input: impl AsRef<Path>,
    output: impl AsRef<Path>,
    preset: &str,
) -> Result<()> {
    let output = tokio::time::timeout(
        Duration::from_secs(3600),
        tokio::process::Command::new("ffmpeg")
            .args(["-y", "-i"])
            .arg(input.as_ref())
            .args(["-preset", preset, "-c:a", "aac"])
            .arg(output.as_ref())
            .output(),
    )
    .await
    .map_err(|_| Error::Timeout)??;
    if !output.status.success() {
        return Err(Error::Tool(format!(
            "ffmpeg failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct Ffprobe {
    streams: Vec<Stream>,
    format: Format,
}

#[derive(Debug, Deserialize)]
struct Stream {
    codec_type: String,
    codec_name: String,
    width: Option<u32>,
    height: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct Format {
    format_name: String,
    duration: String,
    size: String,
}
