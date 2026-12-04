use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Json, Router,
};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::Sha256;
use subtle::ConstantTimeEq;
use zf_core::{Error, Result};

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebhookRequest {
    pub source: String,
    pub payload: Value,
}

#[derive(Clone)]
pub struct WebhookState {
    pub secret: Vec<u8>,
    pub tolerance_secs: u64,
}

pub fn verify_signature(payload: &[u8], secret: &[u8], header: &str) -> Result<bool> {
    let (timestamp, signature) = header
        .split_once(',')
        .and_then(|(timestamp, signature)| {
            let signature = signature.strip_prefix("v1=")?;
            Some((timestamp, signature))
        })
        .ok_or_else(|| Error::InvalidRequest("invalid signature header".into()))?;
    let timestamp = timestamp
        .parse::<u64>()
        .map_err(|_| Error::InvalidRequest("invalid signature timestamp".into()))?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| Error::InvalidRequest(error.to_string()))?
        .as_secs();
    if now.abs_diff(timestamp) > 300 {
        return Ok(false);
    }
    let expected = create_signature(payload, secret, timestamp)?
        .split_once(',')
        .and_then(|(_, signature)| signature.strip_prefix("v1="))
        .unwrap_or_default()
        .to_string();
    Ok(expected.as_bytes().ct_eq(signature.as_bytes()).into())
}

pub fn create_signature(payload: &[u8], secret: &[u8], timestamp: u64) -> Result<String> {
    let mut mac = HmacSha256::new_from_slice(secret)
        .map_err(|_| Error::Config("invalid webhook secret".into()))?;
    mac.update(timestamp.to_string().as_bytes());
    mac.update(b".");
    mac.update(payload);
    Ok(format!(
        "{timestamp},v1={}",
        hex::encode(mac.finalize().into_bytes())
    ))
}

pub fn router() -> Router<WebhookState> {
    Router::new()
        .route("/webhook", axum::routing::post(handler))
        .route("/health", axum::routing::get(|| async { "ok" }))
}

async fn handler(
    State(state): State<WebhookState>,
    headers: HeaderMap,
    Json(request): Json<WebhookRequest>,
) -> std::result::Result<Json<Value>, StatusCode> {
    let signature = headers
        .get("x-zf-signature")
        .and_then(|value| value.to_str().ok())
        .ok_or(StatusCode::UNAUTHORIZED)?;
    let payload = serde_json::to_vec(&request).map_err(|_| StatusCode::BAD_REQUEST)?;
    let valid = verify_signature(&payload, &state.secret, signature)
        .map_err(|_| StatusCode::BAD_REQUEST)?;
    valid
        .then_some(Json(json!({"accepted": true})))
        .ok_or(StatusCode::UNAUTHORIZED)
}

use serde_json::json;
