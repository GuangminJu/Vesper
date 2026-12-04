use std::net::SocketAddr;
use std::sync::Arc;

use axum::{
    extract::{DefaultBodyLimit, State},
    http::{header::AUTHORIZATION, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use secrecy::{ExposeSecret, SecretString};
use serde_json::json;
use subtle::ConstantTimeEq;
use tower_http::cors::{Any, CorsLayer};
use zf_core::{Config, Error, Result};

use crate::{Kernel, RpcRequest, RpcService};

#[derive(Clone)]
struct AppState {
    service: Arc<RpcService>,
    token: Option<SecretString>,
}

pub async fn serve(config: Config, kernel: Arc<Kernel>) -> Result<()> {
    serve_with_ready(config, kernel, |_| {}).await
}

pub async fn serve_with_ready(
    config: Config,
    kernel: Arc<Kernel>,
    on_ready: impl FnOnce(SocketAddr),
) -> Result<()> {
    let token = admin_token(&config)?;
    if token.is_none() {
        let token_name = config
            .server
            .admin_token_env
            .as_deref()
            .unwrap_or("ZF_ADMIN_TOKEN");
        return Err(Error::Config(format!(
            "{token_name} must be set before starting the HTTP service"
        )));
    }
    let state = AppState {
        service: Arc::new(RpcService::new(kernel)),
        token,
    };
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_headers([AUTHORIZATION, axum::http::header::CONTENT_TYPE])
        .allow_methods(Any);
    let app = Router::new()
        .route("/health", get(health))
        .route("/rpc", post(rpc))
        .layer(DefaultBodyLimit::max(4 * 1024 * 1024))
        .layer(cors)
        .merge(crate::web::routes())
        .with_state(state);
    let address = format!("{}:{}", config.server.host, config.server.port);
    let listener = tokio::net::TcpListener::bind(&address)
        .await
        .map_err(Error::Io)?;
    let local_address = listener.local_addr().map_err(Error::Io)?;
    tracing::info!(address = %local_address, "kernel HTTP server listening");
    on_ready(local_address);
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .map_err(|error| Error::Io(std::io::Error::other(error.to_string())))?;
    Ok(())
}

fn admin_token(config: &Config) -> Result<Option<SecretString>> {
    match config.server.admin_token_env.as_deref() {
        Some(name) => match std::env::var(name) {
            Ok(value) if !value.trim().is_empty() => Ok(Some(SecretString::from(value))),
            Ok(_) | Err(std::env::VarError::NotPresent) => Ok(None),
            Err(std::env::VarError::NotUnicode(_)) => Err(Error::Config(format!(
                "environment variable {name} is not valid UTF-8"
            ))),
        },
        None => Ok(None),
    }
}

async fn health() -> impl IntoResponse {
    Json(json!({"status": "ok"}))
}

async fn rpc(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<RpcRequest>,
) -> Response {
    if !authorized(&headers, state.token.as_ref()) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error": "unauthorized"})),
        )
            .into_response();
    }
    Json(state.service.handle(request).await).into_response()
}

fn authorized(headers: &HeaderMap, token: Option<&SecretString>) -> bool {
    let Some(token) = token else {
        return true;
    };
    let Some(value) = headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    let Some(given) = value.strip_prefix("Bearer ") else {
        return false;
    };
    given
        .as_bytes()
        .ct_eq(token.expose_secret().as_bytes())
        .into()
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("shutdown signal received");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bearer_tokens_are_compared_exactly() {
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, "Bearer secret".parse().unwrap());
        let token = SecretString::from("secret".to_string());
        assert!(authorized(&headers, Some(&token)));
        headers.insert(AUTHORIZATION, "Bearer wrong".parse().unwrap());
        assert!(!authorized(&headers, Some(&token)));
    }
}
