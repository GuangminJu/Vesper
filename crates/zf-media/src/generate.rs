use std::io::Cursor;
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD, Engine};
use image::{ImageFormat, ImageReader, Limits};
use reqwest::Client;
use secrecy::ExposeSecret;
use serde_json::{json, Value};
use zf_core::{Error, ProviderConfig, Result};

const MAX_BODY: usize = 24 * 1024 * 1024;

pub async fn generate_png(
    provider: &ProviderConfig,
    prompt: &str,
    size: &str,
    quality: Option<&str>,
    background: Option<&str>,
    key: Option<secrecy::SecretString>,
) -> Result<Vec<u8>> {
    let mut base = url::Url::parse(&provider.base_url)
        .map_err(|_| Error::Config("invalid image endpoint".into()))?;
    let path = base.path().trim_end_matches('/');
    let path = if path.ends_with("/images/generations") {
        path.to_owned()
    } else {
        format!("{path}/images/generations")
    };
    base.set_path(&path);
    let client = Client::builder()
        .timeout(Duration::from_secs(provider.timeout_secs.min(600)))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| Error::Provider("image client unavailable".into()))?;
    let mut payload = json!({"model":provider.model,"prompt":prompt,"size":size,"n":1});
    if let Some(quality) = quality {
        payload["quality"] = json!(quality);
    }
    if let Some(background) = background {
        payload["background"] = json!(background);
    }
    let model = provider.model.to_ascii_lowercase();
    if !model.starts_with("gpt-image") && !model.starts_with("chatgpt-image") {
        payload["response_format"] = json!("b64_json");
    }
    let mut request = client.post(base).json(&payload);
    if let Some(key) = key {
        request = request.bearer_auth(key.expose_secret());
    }
    let mut response = request
        .send()
        .await
        .map_err(|_| Error::Provider("image request failed or timed out".into()))?;
    if !response.status().is_success() {
        return Err(Error::Provider(format!(
            "image endpoint returned HTTP {}",
            response.status().as_u16()
        )));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| Error::Provider("image response interrupted".into()))?
    {
        if bytes.len() + chunk.len() > MAX_BODY {
            return Err(Error::Provider("image response is too large".into()));
        }
        bytes.extend_from_slice(&chunk);
    }
    let data: Value = serde_json::from_slice(&bytes)
        .map_err(|_| Error::Provider("image endpoint returned invalid JSON".into()))?;
    let encoded = data
        .pointer("/data/0/b64_json")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Provider("image endpoint did not return b64_json".into()))?;
    let image = STANDARD
        .decode(encoded)
        .map_err(|_| Error::Provider("invalid image payload".into()))?;
    tokio::task::spawn_blocking(move || png(&image))
        .await
        .map_err(|_| Error::Provider("image decoding interrupted".into()))?
}

fn png(image: &[u8]) -> Result<Vec<u8>> {
    encode_png(decode(image)?)
}

pub fn image_preview(image: &[u8]) -> Result<String> {
    let pixels = decode(image)?.thumbnail(768, 768);
    let png = encode_png(pixels)?;
    Ok(format!("data:image/png;base64,{}", STANDARD.encode(png)))
}

fn decode(image: &[u8]) -> Result<image::DynamicImage> {
    let invalid = |_| Error::Provider("unsupported or oversized image".into());
    let mut reader = ImageReader::new(Cursor::new(image))
        .with_guessed_format()
        .map_err(|_| Error::Provider("unrecognized image".into()))?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().map_err(invalid)
}

fn encode_png(image: image::DynamicImage) -> Result<Vec<u8>> {
    let mut png = Cursor::new(Vec::new());
    image
        .write_to(&mut png, ImageFormat::Png)
        .map_err(|_| Error::Provider("could not encode image".into()))?;
    Ok(png.into_inner())
}
