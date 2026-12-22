//! Opt-in private transport for a single project. Terminate TLS and perform
//! public identity checks at the deployment boundary, not inside the renderer.
use crate::{Endpoint, mcp::Tools};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Request, State},
    http::{StatusCode, header, uri::Authority},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use serde_json::{Value, json};
use std::{net::SocketAddr, sync::Arc};
use subtle::ConstantTimeEq;
use tokio_util::sync::CancellationToken;

const LIMIT: usize = 23 * 1024 * 1024;

struct Gate {
    token: Vec<u8>,
    hosts: Vec<String>,
    origins: Vec<String>,
}
impl Gate {
    fn load(address: SocketAddr) -> Result<Self, String> {
        let token = if let Some(path) = std::env::var_os("PAIDA_TOKEN_FILE") {
            std::fs::read_to_string(path).map_err(|_| "无法读取 PAIDA_TOKEN_FILE")?
        } else {
            std::env::var("PAIDA_ACCESS_TOKEN").unwrap_or_default()
        };
        let token = token.trim();
        if token.len() < 32 || !token.bytes().all(|x| x.is_ascii_graphic()) {
            return Err("HTTP 服务需要单独配置至少 32 字节的随机访问令牌".into());
        }
        let mut hosts = vec![
            "127.0.0.1".to_string(),
            "localhost".to_string(),
            "::1".to_string(),
        ];
        let allowed = std::env::var("PAIDA_ALLOWED_HOST")
            .ok()
            .filter(|s| !s.is_empty());
        if !address.ip().is_loopback() && allowed.is_none() {
            return Err("绑定非回环接口时须设置 PAIDA_ALLOWED_HOST".into());
        }
        if let Some(host) = allowed {
            let host = host
                .parse::<Authority>()
                .map_err(|_| "PAIDA_ALLOWED_HOST 格式无效")?;
            hosts.push(host.host().to_lowercase());
        }
        let origins = std::env::var("PAIDA_ORIGIN")
            .ok()
            .filter(|v| !v.is_empty())
            .into_iter()
            .collect();
        Ok(Self {
            token: format!("Bearer {token}").into_bytes(),
            hosts,
            origins,
        })
    }
}
async fn protect(State(gate): State<Arc<Gate>>, req: Request, next: Next) -> Response {
    let headers = req.headers();
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<Authority>().ok());
    if !host.is_some_and(|h| {
        gate.hosts
            .iter()
            .any(|name| name.eq_ignore_ascii_case(h.host().trim_matches(['[', ']'])))
    }) || headers
        .get_all(header::ORIGIN)
        .iter()
        .any(|v| !gate.origins.iter().any(|o| o.as_bytes() == v.as_bytes()))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let approved = headers
        .get(header::AUTHORIZATION)
        .is_some_and(|v| bool::from(gate.token.as_slice().ct_eq(v.as_bytes())));
    if !approved {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
        )
            .into_response();
    }
    next.run(req).await
}
async fn list(State(endpoint): State<Endpoint>) -> Json<Value> {
    Json(json!({"version":1,"operations":endpoint.tools.as_ref()}))
}
async fn invoke(
    State(endpoint): State<Endpoint>,
    Path(name): Path<String>,
    Json(params): Json<Value>,
) -> Response {
    match endpoint.call(&name, params).await {
        Ok(v) => Json(v).into_response(),
        Err(error) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"error":error})),
        )
            .into_response(),
    }
}
async fn stop() {
    #[cfg(unix)]
    if let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        tokio::select! {_ = term.recv()=>(), _=tokio::signal::ctrl_c()=>()}
        return;
    }
    let _ = tokio::signal::ctrl_c().await;
}

pub async fn serve(endpoint: Endpoint, address: SocketAddr) -> Result<(), String> {
    let gate = Arc::new(Gate::load(address)?);
    let shutdown = CancellationToken::new();
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .map_err(|e| e.to_string())?;
    eprintln!(
        "Paida HTTP {}",
        listener.local_addr().map_err(|e| e.to_string())?
    );
    let app = routes(endpoint, gate, shutdown.clone());
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            stop().await;
            shutdown.cancel()
        })
        .await
        .map_err(|e| e.to_string())
}

fn routes(endpoint: Endpoint, gate: Arc<Gate>, shutdown: CancellationToken) -> Router {
    let handler = Tools(endpoint.clone());
    let service: StreamableHttpService<Tools, LocalSessionManager> = StreamableHttpService::new(
        move || Ok(handler.clone()),
        Default::default(),
        StreamableHttpServerConfig::default()
            .with_allowed_hosts(gate.hosts.clone())
            .with_allowed_origins(gate.origins.clone())
            .enforce_origin_validation()
            .with_max_request_body_bytes(LIMIT)
            .with_json_response(true)
            .with_cancellation_token(shutdown.child_token()),
    );
    Router::new()
        .route_service("/mcp", service)
        .route("/v1/operations", get(list))
        .route("/v1/operations/{name}", post(invoke))
        .with_state(endpoint)
        .layer(DefaultBodyLimit::max(LIMIT))
        .layer(middleware::from_fn_with_state(gate, protect))
}

/// An opt-in, short-lived listener for the already open desktop project.
/// The capability is generated in memory, never serialized or logged.
pub struct LocalLink {
    pub url: String,
    secret: String,
    cancel: CancellationToken,
    thread: std::thread::JoinHandle<()>,
}
impl LocalLink {
    pub fn open(endpoint: Endpoint) -> Result<Self, String> {
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| "无法建立本机凭据")?;
        let secret = URL_SAFE_NO_PAD.encode(bytes);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let url = format!(
            "http://{}/mcp",
            listener.local_addr().map_err(|e| e.to_string())?
        );
        let gate = Arc::new(Gate {
            token: format!("Bearer {secret}").into_bytes(),
            hosts: vec!["localhost".into(), "127.0.0.1".into()],
            origins: vec![],
        });
        let cancel = CancellationToken::new();
        let stopping = cancel.clone();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let wake = endpoint.wake.clone();
        let thread=std::thread::Builder::new().name("paida-live".into()).spawn(move||{
            rt.block_on(async move{
                let Ok(socket)=tokio::net::TcpListener::from_std(listener)else{return};
                let app=routes(endpoint,gate,stopping.child_token());
                tokio::select! { _=stopping.cancelled()=>(), _=async move{let _=axum::serve(socket,app).await;}=>() }
            });
            if let Some(wake)=wake{wake();}
        }).map_err(|e|e.to_string())?;
        Ok(Self {
            url,
            secret,
            cancel,
            thread,
        })
    }
    pub fn token(&self) -> &str {
        &self.secret
    }
    pub fn active(&self) -> bool {
        !self.thread.is_finished()
    }
}
impl Drop for LocalLink {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}
