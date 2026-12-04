use async_trait::async_trait;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use zf_core::{Error, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtsRequest {
    pub text: String,
    pub voice: String,
    pub format: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TtsResponse {
    pub mime_type: String,
    pub audio: Vec<u8>,
}

#[async_trait]
pub trait TtsProvider: Send + Sync {
    async fn synthesize(&self, request: TtsRequest) -> Result<TtsResponse>;
}

#[derive(Debug, Clone)]
pub struct NullTtsProvider;

#[async_trait]
impl TtsProvider for NullTtsProvider {
    async fn synthesize(&self, _request: TtsRequest) -> Result<TtsResponse> {
        Ok(TtsResponse {
            mime_type: "audio/wav".into(),
            audio: Vec::new(),
        })
    }
}

#[derive(Debug, Clone)]
pub struct HttpTtsProvider {
    endpoint: String,
    client: Client,
    api_key: Option<String>,
}

impl HttpTtsProvider {
    pub fn new(endpoint: String, api_key: Option<String>) -> Self {
        Self {
            endpoint,
            client: Client::new(),
            api_key,
        }
    }
}

#[async_trait]
impl TtsProvider for HttpTtsProvider {
    async fn synthesize(&self, request: TtsRequest) -> Result<TtsResponse> {
        let mut builder = self.client.post(&self.endpoint).json(&request);
        if let Some(api_key) = &self.api_key {
            builder = builder.bearer_auth(api_key);
        }
        let response = builder
            .send()
            .await
            .map_err(|error| Error::Provider(format!("TTS request failed: {error}")))?;
        if !response.status().is_success() {
            return Err(Error::Provider(format!(
                "TTS returned HTTP {}",
                response.status()
            )));
        }
        let mime_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("audio/wav")
            .to_string();
        let audio = response
            .bytes()
            .await
            .map_err(|error| Error::Provider(format!("TTS response failed: {error}")))?
            .to_vec();
        Ok(TtsResponse { mime_type, audio })
    }
}
