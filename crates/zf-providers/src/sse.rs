use reqwest::{header::CONTENT_TYPE, Response};
use serde_json::Value;
use zf_core::{Error, Result};

pub const STREAM_ACCEPT: &str = "text/event-stream, application/json";
const MAX_STREAM_BYTES: usize = 64 * 1024 * 1024;

fn is_event_stream(response: &Response) -> bool {
    response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/event-stream"))
}

pub struct CompletionBody {
    response: Response,
    prefix: Vec<u8>,
    is_stream: bool,
}

impl CompletionBody {
    pub async fn open(
        mut response: Response,
        requested_stream: bool,
        network_error: &str,
    ) -> Result<Self> {
        let mut is_stream = is_event_stream(&response);
        let mut prefix = Vec::new();
        if requested_stream && !is_stream {
            // Some relays deliver valid SSE under a generic Content-Type.
            while prefix.len() < 4096 {
                let Some(chunk) = response
                    .chunk()
                    .await
                    .map_err(|_| Error::Provider(network_error.into()))?
                else {
                    break;
                };
                prefix.extend_from_slice(&chunk);
                if let Some(stream) = sniff_stream(&prefix) {
                    is_stream = stream;
                    break;
                }
            }
        }
        Ok(Self {
            response,
            prefix,
            is_stream,
        })
    }

    pub fn is_stream(&self) -> bool {
        self.is_stream
    }

    pub async fn text(mut self, limit: usize, network_error: &str) -> Result<String> {
        if self.prefix.len() > limit {
            return Err(Error::Provider(
                "Model response exceeds the read limit".into(),
            ));
        }
        while let Some(chunk) = self
            .response
            .chunk()
            .await
            .map_err(|_| Error::Provider(network_error.into()))?
        {
            if self.prefix.len().saturating_add(chunk.len()) > limit {
                return Err(Error::Provider(
                    "Model response exceeds the read limit".into(),
                ));
            }
            self.prefix.extend_from_slice(&chunk);
        }
        if self.prefix.starts_with("\u{feff}".as_bytes()) {
            self.prefix.drain(..3);
        }
        String::from_utf8(self.prefix)
            .map_err(|_| Error::Provider("Model response is not UTF-8".into()))
    }
}

fn sniff_stream(bytes: &[u8]) -> Option<bool> {
    let bom = "\u{feff}".as_bytes();
    if bytes.len() < bom.len() && bom.starts_with(bytes) {
        return None;
    }
    let prefix = bytes.strip_prefix(bom).unwrap_or(bytes).trim_ascii_start();
    let fields = [b"data:".as_slice(), b"event:", b"id:", b"retry:", b":"];
    if fields.iter().any(|field| prefix.starts_with(field)) {
        Some(true)
    } else if fields.iter().any(|field| field.starts_with(prefix)) {
        None
    } else {
        Some(false)
    }
}

pub(crate) fn provider_error(label: &str, event: &Value) -> Error {
    let object = event.get("error").unwrap_or(event);
    let detail = object
        .as_str()
        .or_else(|| {
            object
                .get("message")
                .or_else(|| object.get("code"))
                .and_then(Value::as_str)
        })
        .unwrap_or("upstream reported a stream error");
    Error::Provider(format!(
        "{label}: {}",
        detail.chars().take(600).collect::<String>()
    ))
}

pub(crate) async fn read(
    body: CompletionBody,
    transport_error: &str,
    mut on_event: impl FnMut(&str, &str) -> Result<bool> + Send,
) -> Result<()> {
    let mut decoder = Decoder::default();
    let CompletionBody {
        mut response,
        prefix,
        ..
    } = body;
    let mut bytes = prefix.len();
    if bytes > MAX_STREAM_BYTES {
        return Err(Error::Provider("SSE response exceeds 64 MiB".into()));
    }
    if decoder.push(&prefix, &mut on_event)? {
        return Ok(());
    }
    drop(prefix);
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| Error::Provider(transport_error.into()))?
    {
        bytes += chunk.len();
        if bytes > MAX_STREAM_BYTES {
            return Err(Error::Provider("SSE response exceeds 64 MiB".into()));
        }
        if decoder.push(&chunk, &mut on_event)? {
            return Ok(());
        }
    }
    Ok(())
}

#[derive(Default)]
struct Decoder {
    line: Vec<u8>,
    data: String,
    event: String,
    skip_lf: bool,
    saw_line: bool,
}

impl Decoder {
    fn push(
        &mut self,
        bytes: &[u8],
        on_event: &mut impl FnMut(&str, &str) -> Result<bool>,
    ) -> Result<bool> {
        for &byte in bytes {
            if self.skip_lf {
                self.skip_lf = false;
                if byte == b'\n' {
                    continue;
                }
            }
            if byte != b'\n' && byte != b'\r' {
                self.line.push(byte);
                continue;
            }
            self.skip_lf = byte == b'\r';
            let mut line = std::str::from_utf8(&self.line)
                .map_err(|_| Error::Provider("SSE response is not UTF-8".into()))?;
            if !self.saw_line {
                line = line.strip_prefix('\u{feff}').unwrap_or(line);
                self.saw_line = true;
            }
            if line.is_empty() {
                if !self.data.is_empty() {
                    self.data.pop();
                    let stop = on_event(&self.event, &self.data)?;
                    self.data.clear();
                    if stop {
                        return Ok(true);
                    }
                }
                self.event.clear();
            } else if line == "data" {
                self.data.push('\n');
            } else if let Some(data) = line.strip_prefix("data:") {
                self.data.push_str(data.strip_prefix(' ').unwrap_or(data));
                self.data.push('\n');
            } else if let Some(event) = line.strip_prefix("event:") {
                self.event.clear();
                self.event
                    .push_str(event.strip_prefix(' ').unwrap_or(event));
            }
            self.line.clear();
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assembles_utf8_and_multiline_events_across_transport_chunks() {
        let mut decoder = Decoder::default();
        let mut events = Vec::new();
        for byte in
            "\u{feff}: note\r\nevent: chunk\rdata: 非线性\r\ndata: ～\r\n\r\ndata: unfinished"
                .bytes()
        {
            decoder
                .push(&[byte], &mut |kind, event| {
                    events.push((kind.to_owned(), event.to_owned()));
                    Ok(false)
                })
                .unwrap();
        }
        assert_eq!(events, [("chunk".to_owned(), "非线性\n～".to_owned())]);
    }

    #[test]
    fn identifies_a_fragmented_sse_prefix_without_waiting_for_json_eof() {
        assert_eq!(sniff_stream(b"\xef\xbb"), None);
        assert_eq!(sniff_stream(b"\xef\xbb\xbf\r\nda"), None);
        assert_eq!(sniff_stream(b"\xef\xbb\xbf\r\ndata: "), Some(true));
        assert_eq!(sniff_stream(b"event: response.created"), Some(true));
        assert_eq!(sniff_stream(b"{\"choices\":["), Some(false));
    }
}
