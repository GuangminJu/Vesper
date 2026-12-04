use std::time::Duration;

use async_trait::async_trait;
use reqwest::Client;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde_json::json;
use zf_core::{Error, Result};

use crate::BotMessage;

#[async_trait]
pub trait BotAdapter: Send + Sync {
    fn name(&self) -> &str;
    async fn poll(&self, timeout_secs: u64) -> Result<Vec<BotMessage>>;
    async fn send(&self, channel: &str, text: &str) -> Result<()>;
}

#[derive(Debug, Clone)]
pub struct TelegramAdapter {
    token: SecretString,
    client: Client,
}

impl TelegramAdapter {
    pub fn new(token: String) -> Self {
        Self {
            token: SecretString::from(token),
            client: Client::builder()
                .timeout(Duration::from_secs(40))
                .build()
                .unwrap_or_default(),
        }
    }

    fn method_url(&self, method: &str) -> String {
        format!(
            "https://api.telegram.org/bot{}/{}",
            self.token.expose_secret(),
            method
        )
    }
}

#[async_trait]
impl BotAdapter for TelegramAdapter {
    fn name(&self) -> &str {
        "telegram"
    }

    async fn poll(&self, timeout_secs: u64) -> Result<Vec<BotMessage>> {
        let response = self
            .client
            .post(self.method_url("getUpdates"))
            .json(&json!({"timeout": timeout_secs, "allowed_updates": ["message"]}))
            .send()
            .await
            .map_err(|error| Error::Provider(format!("Telegram poll failed: {error}")))?;
        if !response.status().is_success() {
            return Err(Error::Provider(format!(
                "Telegram returned HTTP {}",
                response.status()
            )));
        }
        let parsed: TelegramResponse = response
            .json()
            .await
            .map_err(|error| Error::Provider(format!("invalid Telegram response: {error}")))?;
        Ok(parsed
            .result
            .into_iter()
            .filter_map(|update| {
                let message = update.message?;
                Some(BotMessage {
                    channel: message.chat.id.to_string(),
                    user_id: message.from.id.to_string(),
                    text: message.text?,
                    message_id: message.message_id.to_string(),
                })
            })
            .collect())
    }

    async fn send(&self, channel: &str, text: &str) -> Result<()> {
        let chat_id = channel
            .parse::<i64>()
            .map_err(|_| Error::InvalidRequest("Telegram channel must be a chat id".into()))?;
        let response = self
            .client
            .post(self.method_url("sendMessage"))
            .json(&json!({"chat_id": chat_id, "text": text}))
            .send()
            .await
            .map_err(|error| Error::Provider(format!("Telegram send failed: {error}")))?;
        if !response.status().is_success() {
            return Err(Error::Provider(format!(
                "Telegram returned HTTP {}",
                response.status()
            )));
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
struct TelegramResponse {
    #[serde(default)]
    result: Vec<TelegramUpdate>,
}

#[derive(Debug, Deserialize)]
struct TelegramUpdate {
    message: Option<TelegramMessage>,
}

#[derive(Debug, Deserialize)]
struct TelegramMessage {
    message_id: i64,
    from: TelegramUser,
    chat: TelegramChat,
    text: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TelegramUser {
    id: i64,
}

#[derive(Debug, Deserialize)]
struct TelegramChat {
    id: i64,
}
