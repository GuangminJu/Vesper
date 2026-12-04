use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::{
    net::TcpStream,
    sync::{broadcast, oneshot},
};
use tokio_tungstenite::{connect_async, tungstenite::Message, MaybeTlsStream, WebSocketStream};
use zf_core::{Error, Result};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
type PendingMap = Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>>;

#[derive(Clone)]
pub struct CdpClient {
    sink: Arc<tokio::sync::Mutex<Option<futures_util::stream::SplitSink<Socket, Message>>>>,
    pending: PendingMap,
    next_id: Arc<AtomicU64>,
    events: broadcast::Sender<Value>,
}

impl std::fmt::Debug for CdpClient {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("CdpClient").finish_non_exhaustive()
    }
}
impl CdpClient {
    pub async fn connect(url: &str) -> Result<Self> {
        let (socket, _) = connect_async(url)
            .await
            .map_err(|error| Error::Provider(format!("CDP connect failed: {error}")))?;
        let (sink, mut stream) = socket.split();
        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let (events, _) = broadcast::channel(256);
        let reader_pending = Arc::clone(&pending);
        let reader_events = events.clone();
        tokio::spawn(async move {
            while let Some(Ok(message)) = stream.next().await {
                let text = match message {
                    Message::Text(text) => text,
                    Message::Ping(_) | Message::Pong(_) | Message::Binary(_) => continue,
                    Message::Close(_) => break,
                    _ => continue,
                };
                let Ok(value) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                if let Some(id) = value.get("id").and_then(Value::as_u64) {
                    if let Some(sender) = reader_pending.lock().unwrap().remove(&id) {
                        let _ = sender.send(value);
                    }
                } else {
                    let _ = reader_events.send(value);
                }
            }
            reader_pending.lock().unwrap().clear();
        });
        Ok(Self {
            sink: Arc::new(tokio::sync::Mutex::new(Some(sink))),
            pending,
            next_id: Arc::new(AtomicU64::new(1)),
            events,
        })
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Value> {
        self.events.subscribe()
    }

    pub async fn send(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, sender);
        let message = json!({"id": id, "method": method, "params": params});
        let mut sink_guard = self.sink.lock().await;
        let Some(sink) = sink_guard.as_mut() else {
            return Err(Error::Provider("CDP connection is closed".into()));
        };
        sink.send(Message::Text(message.to_string()))
            .await
            .map_err(|error| Error::Provider(format!("CDP send failed: {error}")))?;
        drop(sink_guard);
        receiver
            .await
            .map_err(|_| Error::Provider("CDP response channel closed".into()))?
            .get("result")
            .cloned()
            .ok_or_else(|| Error::Provider("CDP response has no result".into()))
    }

    pub async fn navigate(&self, url: &str) -> Result<Value> {
        url::Url::parse(url)
            .map_err(|error| Error::InvalidRequest(format!("invalid URL: {error}")))?;
        self.send("Page.navigate", json!({"url": url})).await
    }

    pub async fn evaluate(&self, expression: &str) -> Result<Value> {
        self.send(
            "Runtime.evaluate",
            json!({"expression": expression, "returnByValue": true, "awaitPromise": true}),
        )
        .await
    }

    pub async fn screenshot(&self, full_page: bool) -> Result<Vec<u8>> {
        let result = self
            .send(
                "Page.captureScreenshot",
                json!({"format": "png", "captureBeyondViewport": full_page}),
            )
            .await?;
        let data = result
            .get("data")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::Provider("CDP screenshot has no data".into()))?;
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, data)
            .map_err(|error| Error::Provider(format!("invalid screenshot base64: {error}")))
    }
}
