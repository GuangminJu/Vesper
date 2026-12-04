use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    extract::State,
    http::{header, StatusCode, Uri},
    routing::get,
    Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use reqwest::{Client, Response, Url};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle};
use uuid::Uuid;

type Result<T> = std::result::Result<T, &'static str>;
const DURATION: Duration = Duration::from_secs(180);
const CALLBACK: &str = "/oauth/callback";

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Registrations {
    community: Option<Registration>,
    github: Option<Registration>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Registration {
    client_id: String,
    authorization_path: String,
    token_path: String,
    #[serde(default)]
    scope: String,
}

impl Registrations {
    pub(crate) fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|value| toml::from_str(&value).ok())
            .unwrap_or_default()
    }

    pub(crate) fn enabled(&self, provider: &str, site: &Url) -> bool {
        self.endpoints(provider, site).is_ok()
    }

    fn endpoints(&self, provider: &str, site: &Url) -> Result<(&Registration, Url, Url)> {
        let registration = match provider {
            "community" => &self.community,
            "github" => &self.github,
            _ => return Err("communityOAuthUnavailable"),
        }
        .as_ref()
        .ok_or("communityOAuthUnavailable")?;
        let endpoint = |path: &str| {
            let url = site.join(path).map_err(|_| "communityOAuthUnavailable")?;
            if !path.starts_with('/')
                || url.origin() != site.origin()
                || url.query().is_some()
                || url.fragment().is_some()
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return Err("communityOAuthUnavailable");
            }
            Ok(url)
        };
        if registration.client_id.trim().is_empty()
            || registration.client_id.len() > 256
            || registration.scope.len() > 512
        {
            return Err("communityOAuthUnavailable");
        }
        Ok((
            registration,
            endpoint(&registration.authorization_path)?,
            endpoint(&registration.token_path)?,
        ))
    }

    pub(crate) async fn begin(
        &self,
        provider: &str,
        site: &Url,
        browser: impl FnOnce(&Url) -> Result<()>,
    ) -> Result<Attempt> {
        let (registration, mut authorize, token) = self.endpoints(provider, site)?;
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|_| "communityOAuthBrowser")?;
        let port = listener
            .local_addr()
            .map_err(|_| "communityOAuthBrowser")?
            .port();
        let redirect = format!("http://127.0.0.1:{port}{CALLBACK}");
        let state = Uuid::new_v4().simple().to_string();
        let verifier = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        authorize.query_pairs_mut().extend_pairs([
            ("response_type", "code"),
            ("client_id", &registration.client_id),
            ("redirect_uri", &redirect),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ]);
        if !registration.scope.is_empty() {
            authorize
                .query_pairs_mut()
                .append_pair("scope", &registration.scope);
        }
        let (sender, receiver) = oneshot::channel();
        let callback = Arc::new(Callback {
            state,
            sender: Mutex::new(Some(sender)),
        });
        let app = Router::new()
            .route(CALLBACK, get(receive))
            .with_state(callback);
        let listener = tokio::spawn(async move {
            let _ =
                tokio::time::timeout(DURATION, async { axum::serve(listener, app).await }).await;
        });
        let attempt = Attempt {
            id: Uuid::new_v4().to_string(),
            redirect,
            verifier,
            token,
            receiver,
            listener,
            client_id: registration.client_id.clone(),
            expires: Instant::now() + DURATION,
        };
        browser(&authorize)?;
        Ok(attempt)
    }
}

struct Callback {
    state: String,
    sender: Mutex<Option<oneshot::Sender<Result<String>>>>,
}

fn response_code(uri: &Uri, state: &str) -> Option<Result<String>> {
    let mut matched = false;
    let mut code = None;
    let mut denied = false;
    let mut seen = std::collections::HashSet::new();
    for (name, value) in reqwest::Url::parse(&format!("http://localhost{uri}"))
        .ok()?
        .query_pairs()
    {
        if !seen.insert(name.clone().into_owned()) {
            return None;
        }
        match name.as_ref() {
            "state" => matched = value == state,
            "code" if !value.is_empty() && value.len() <= 4096 => code = Some(value.into_owned()),
            "error" => denied = true,
            _ => {}
        }
    }
    if !matched {
        return None;
    }
    match (denied, code) {
        (true, None) => Some(Err("communityOAuthDenied")),
        (false, Some(code)) => Some(Ok(code)),
        _ => None,
    }
}

async fn receive(
    State(callback): State<Arc<Callback>>,
    uri: Uri,
) -> impl axum::response::IntoResponse {
    let valid = response_code(&uri, &callback.state).and_then(|result| {
        let accepted = result.is_ok();
        callback.sender.lock().ok()?.take()?.send(result).ok()?;
        Some(accepted)
    });
    let (status, body) = match valid {
        Some(true) => (
            StatusCode::OK,
            "Authorization received. Return to the Zhufeng app.",
        ),
        Some(false) => (
            StatusCode::OK,
            "Authorization declined. Return to the Zhufeng app.",
        ),
        None => (StatusCode::BAD_REQUEST, "Invalid or expired callback."),
    };
    (
        status,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::CONTENT_SECURITY_POLICY, "default-src 'none'"),
        ],
        body,
    )
}

pub(crate) struct Attempt {
    pub(crate) id: String,
    redirect: String,
    verifier: String,
    token: Url,
    client_id: String,
    expires: Instant,
    receiver: oneshot::Receiver<Result<String>>,
    listener: JoinHandle<()>,
}

impl Attempt {
    pub(crate) fn code(&mut self) -> Result<Option<String>> {
        match self.receiver.try_recv() {
            Ok(result) => result.map(Some),
            Err(oneshot::error::TryRecvError::Empty) if Instant::now() < self.expires => Ok(None),
            Err(_) => Err("communityOAuthTimeout"),
        }
    }

    pub(crate) async fn exchange(&self, client: &Client, code: &str) -> Result<Response> {
        let response = client
            .post(self.token.clone())
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", &self.redirect),
                ("code_verifier", &self.verifier),
                ("client_id", &self.client_id),
            ])
            .send()
            .await
            .map_err(|_| "communityNetwork")?;
        if !response.status().is_success() {
            return Err("communityOAuthExchange");
        }
        Ok(response)
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        self.listener.abort();
    }
}

pub(crate) fn open_browser(url: &Url) -> Result<()> {
    use windows::{
        core::{w, PCWSTR},
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    };
    let encoded: Vec<u16> = url.as_str().encode_utf16().chain([0]).collect();
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(encoded.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        return Err("communityOAuthBrowser");
    }
    Ok(())
}
