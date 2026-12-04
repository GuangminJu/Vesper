use std::{fs, io::Write, path::PathBuf, time::Duration};

use anyhow::{ensure, Result};
use chrono::{FixedOffset, NaiveDate, Utc};
use reqwest::{redirect::Policy, Client, Url};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::{
    sync::{watch, Mutex},
    time::Instant,
};
use uuid::Uuid;

const ENDPOINT: &str = "https://www.zf3d.com/api/agent_api.asp";
const RETRY_DELAY: Duration = Duration::from_secs(120);

#[derive(Clone, Default, Deserialize, Serialize)]
struct Saved {
    enabled: bool,
    daily: Option<Daily>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Daily {
    day: NaiveDate,
    id: String,
    confirmed: bool,
}

#[derive(Default)]
struct State {
    saved: Saved,
    next_attempt: Option<Instant>,
    pending: bool,
    failed: bool,
}

pub(crate) struct ActivityReporter {
    file: PathBuf,
    key: Option<SecretString>,
    client: Client,
    endpoint: Url,
    state: Mutex<State>,
    consent: watch::Sender<()>,
}

impl ActivityReporter {
    pub(crate) fn new(root: PathBuf) -> Result<Self> {
        let key = std::env::var("VESPER_ACTIVITY_KEY")
            .ok()
            .filter(|key| {
                !key.is_empty()
                    && key.len() <= 4096
                    && key.bytes().all(|byte| byte.is_ascii_graphic())
            })
            .map(SecretString::from);
        Self::open(root, key, Url::parse(ENDPOINT)?)
    }

    pub(crate) async fn reset(&self) -> Result<()> {
        let mut state = self.state.lock().await;
        let saved = Saved::default();
        self.save(&saved)?;
        state.saved = saved;
        state.pending = false;
        state.failed = false;
        state.next_attempt = None;
        self.consent.send_replace(());
        Ok(())
    }

    fn open(root: PathBuf, key: Option<SecretString>, endpoint: Url) -> Result<Self> {
        let file = root.join("activity-report.json");
        let saved: Saved = match fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Saved::default(),
            Err(error) => return Err(error.into()),
        };
        ensure!(
            saved.daily.as_ref().is_none_or(|entry| entry.id.len() == 16
                && entry.id.bytes().all(|byte| byte.is_ascii_hexdigit())),
            "Invalid activity identifier"
        );
        Ok(Self {
            file,
            key,
            client: Client::builder()
                .redirect(Policy::none())
                .no_proxy()
                .timeout(Duration::from_secs(8))
                .build()?,
            endpoint,
            state: Mutex::new(State {
                saved,
                ..State::default()
            }),
            consent: watch::channel(()).0,
        })
    }

    pub(crate) async fn dispatch(
        &self,
        method: &str,
        params: Value,
    ) -> Result<Value, &'static str> {
        match method {
            "activity.status" => {}
            "activity.set" => {
                let enabled = params["enabled"].as_bool().ok_or("activityUnavailable")?;
                self.set_enabled(enabled)
                    .await
                    .map_err(|_| "activityUnavailable")?;
            }
            "activity.touch" => {
                self.touch(today(), Instant::now()).await;
            }
            _ => return Err("activityUnavailable"),
        }
        let state = self.state.lock().await;
        let confirmed = state
            .saved
            .daily
            .as_ref()
            .is_some_and(|entry| entry.day == today() && entry.confirmed);
        Ok(
            json!({"enabled":state.saved.enabled, "key_configured":self.key.is_some(),
            "reported_today":confirmed,"failed":state.failed}),
        )
    }

    async fn set_enabled(&self, enabled: bool) -> Result<()> {
        let mut state = self.state.lock().await;
        if state.saved.enabled != enabled {
            let saved = Saved {
                enabled,
                ..state.saved.clone()
            };
            self.save(&saved)?;
            state.saved = saved;
            state.pending = false;
            state.failed = false;
            state.next_attempt = None;
            self.consent.send_replace(());
        }
        Ok(())
    }

    async fn touch(&self, day: NaiveDate, now: Instant) {
        let Some(key) = &self.key else { return };
        let (daily, mut consent) = {
            let mut state = self.state.lock().await;
            if !state.saved.enabled
                || state.pending
                || state.next_attempt.is_some_and(|next| now < next)
            {
                return;
            }
            let daily = match &state.saved.daily {
                Some(previous)
                    if day < previous.day || (day == previous.day && previous.confirmed) =>
                {
                    return
                }
                Some(previous) if day == previous.day => previous.clone(),
                _ => {
                    let random = format!("{:x}", Sha256::digest(Uuid::new_v4().as_bytes()));
                    let daily = Daily {
                        day,
                        id: random[..16].into(),
                        confirmed: false,
                    };
                    let saved = Saved {
                        daily: Some(daily.clone()),
                        ..state.saved.clone()
                    };
                    if self.save(&saved).is_err() {
                        state.failed = true;
                        return;
                    }
                    state.saved = saved;
                    daily
                }
            };
            state.pending = true;
            state.next_attempt = Some(now + RETRY_DELAY);
            (daily, self.consent.subscribe())
        };

        let accepted = tokio::select! {
            biased;
            _ = consent.changed() => return,
            accepted = self.report(key, &daily.id) => accepted,
        };
        let mut state = self.state.lock().await;
        if consent.has_changed().unwrap_or(true) {
            return;
        }
        state.pending = false;
        state.failed = !accepted;
        if accepted {
            let saved = Saved {
                daily: Some(Daily {
                    confirmed: true,
                    ..daily
                }),
                ..state.saved.clone()
            };
            if self.save(&saved).is_ok() {
                state.saved = saved;
                state.next_attempt = None;
            } else {
                state.failed = true;
            }
        }
    }

    async fn report(&self, key: &SecretString, daily_id: &str) -> bool {
        let Ok(mut response) = self
            .client
            .post(self.endpoint.clone())
            .form(&[
                ("a", "heartbeat"),
                ("key", key.expose_secret()),
                ("machine_id", daily_id),
                ("version", env!("CARGO_PKG_VERSION")),
                ("logged_in", "0"),
                ("username", ""),
                ("user_id", "0"),
                ("models_json", ""),
                ("projects_json", ""),
            ])
            .send()
            .await
        else {
            return false;
        };
        if !response.status().is_success() {
            return false;
        }
        let mut body = Vec::new();
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) if body.len() + chunk.len() <= 4096 => {
                    body.extend_from_slice(&chunk)
                }
                Ok(None) => break,
                _ => return false,
            }
        }
        accepted(&body)
    }

    fn save(&self, state: &Saved) -> Result<()> {
        let mut output = tempfile::NamedTempFile::new_in(
            self.file.parent().expect("activity path has a parent"),
        )?;
        output.write_all(&serde_json::to_vec(state)?)?;
        output.as_file().sync_all()?;
        output.persist(&self.file)?;
        Ok(())
    }
}

fn today() -> NaiveDate {
    Utc::now()
        .with_timezone(&FixedOffset::east_opt(8 * 3600).unwrap())
        .date_naive()
}

fn accepted(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let text = text.trim_start_matches('\u{feff}').trim();
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        return value["error"].is_null()
            && ["ok", "success"]
                .iter()
                .any(|name| value[*name] == true || value[*name] == 1);
    }
    text.split(|c: char| c.is_ascii_whitespace() || matches!(c, ':' | '|'))
        .next()
        .is_some_and(|status| status.eq_ignore_ascii_case("OK"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        extract::Form,
        http::{HeaderMap, Uri},
        routing::post,
        Router,
    };
    use std::{
        collections::BTreeMap,
        sync::{Arc, Mutex as BlockingMutex},
    };

    #[tokio::test]
    async fn activity_requires_consent_and_deduplicates_confirmed_daily_reports() {
        let rows = Arc::new(BlockingMutex::new(Vec::<BTreeMap<String, String>>::new()));
        let received = rows.clone();
        let router = Router::new().route(
            "/api/agent_api.asp",
            post(
                move |uri: Uri, headers: HeaderMap, Form(data): Form<BTreeMap<String, String>>| {
                    let received = received.clone();
                    async move {
                        assert!(uri.query().is_none());
                        for field in ["cookie", "authorization", "referer"] {
                            assert!(!headers.contains_key(field));
                        }
                        let mut reports = received.lock().unwrap();
                        reports.push(data);
                        if reports.len() == 1 {
                            "X retry this report"
                        } else {
                            "OK"
                        }
                    }
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = Url::parse(&format!(
            "http://{}/api/agent_api.asp",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let data = tempfile::tempdir().unwrap();
        let secret = Uuid::new_v4().to_string();
        let open = || {
            ActivityReporter::open(
                data.path().into(),
                Some(secret.clone().into()),
                endpoint.clone(),
            )
            .unwrap()
        };
        let report = open();
        let now = Instant::now();
        let day = today();
        report.touch(day, now).await;
        assert!(rows.lock().unwrap().is_empty());
        assert!(!report.file.exists());
        report.set_enabled(true).await.unwrap();
        let missing_key =
            ActivityReporter::open(data.path().into(), None, endpoint.clone()).unwrap();
        missing_key.touch(day, now).await;
        assert!(rows.lock().unwrap().is_empty());

        tokio::join!(report.touch(day, now), report.touch(day, now));
        report.touch(day, now + Duration::from_secs(119)).await;
        assert_eq!(rows.lock().unwrap().len(), 1);
        assert!(report.state.lock().await.failed);
        report.touch(day, now + RETRY_DELAY).await;
        assert!(
            report
                .state
                .lock()
                .await
                .saved
                .daily
                .as_ref()
                .unwrap()
                .confirmed
        );
        let restarted = open();
        restarted.touch(day, now).await;
        restarted.touch(day.pred_opt().unwrap(), now).await;
        assert_eq!(rows.lock().unwrap().len(), 2);
        let tomorrow = day.succ_opt().unwrap();
        restarted.set_enabled(false).await.unwrap();
        restarted.touch(tomorrow, now).await;
        assert_eq!(rows.lock().unwrap().len(), 2);
        restarted.set_enabled(true).await.unwrap();
        restarted.touch(tomorrow, now).await;
        let reports = rows.lock().unwrap().clone();
        assert_eq!(reports.len(), 3);
        assert_eq!(reports[0], reports[1]);
        assert_ne!(reports[1]["machine_id"], reports[2]["machine_id"]);
        let random = reports[2]["machine_id"].as_str();
        assert_eq!(random.len(), 16);
        assert!(random.bytes().all(|value| value.is_ascii_hexdigit()));
        assert_eq!(
            reports[2],
            BTreeMap::from([
                ("a".into(), "heartbeat".into()),
                ("key".into(), secret.clone()),
                ("machine_id".into(), random.into()),
                ("version".into(), env!("CARGO_PKG_VERSION").into()),
                ("logged_in".into(), "0".into()),
                ("username".into(), String::new()),
                ("user_id".into(), "0".into()),
                ("models_json".into(), String::new()),
                ("projects_json".into(), String::new()),
            ])
        );
        assert!(!fs::read_to_string(&restarted.file)
            .unwrap()
            .contains(&secret));
        assert!(!restarted
            .dispatch("activity.status", Value::Null)
            .await
            .unwrap()
            .to_string()
            .contains(random));
        server.abort();
    }

    #[test]
    fn http_200_with_an_error_is_not_an_acknowledgement() {
        assert!(accepted(b"OK\r\n"));
        assert!(accepted(br#"{"success":true}"#));
        assert!(!accepted(b"X machine_id"));
        assert!(!accepted(b"<html>OK</html>"));
        assert!(!accepted(br#"{"ok":true,"error":"refused"}"#));
    }
}
