//! Hardened HTTP transport for chat streaming and operator model discovery.
//! Disables proxies/redirects/retries, supports immediate cancellation via
//! `stop`, and redacts URLs and secrets.
use super::sse::SseDecoder;
use super::types::ChatProtocol;
use crate::{
    ProviderEndpoint, check_stop,
    errors::{classify_network_error, probe_hint, redact_error_body},
};
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::time::{sleep, timeout};
use url::Url;
use zeroize::Zeroizing;

pub const ANTHROPIC_VERSION: &str = "2023-06-01";
pub const MAX_JSON_BODY_BYTES: usize = 8 * 1024 * 1024;
const ERROR_EXCERPT_LIMIT: usize = 4096;
const STOP_POLL_INTERVAL: Duration = Duration::from_millis(25);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum EndpointKind {
    Chat,
    Models,
}

pub(super) struct ChatTransport {
    client: Client,
    base_url: Url,
    auth: Option<(HeaderName, HeaderValue)>,
    secret: Option<Zeroizing<String>>,
    timeout: Duration,
    protocol: ChatProtocol,
}

impl ChatTransport {
    pub fn new(endpoint: &dyn ProviderEndpoint, protocol: ChatProtocol) -> Result<Self, String> {
        if !endpoint.enabled() {
            return Err("此服务已停用".into());
        }
        let timeout_seconds = endpoint.timeout_seconds();
        if !(1..=3600).contains(&timeout_seconds) {
            return Err("超时设置需在 1 至 3600 秒之间".into());
        }
        let base_url = validate_endpoint(endpoint.base_url())?;
        let secret = endpoint.read_secret()?;
        let auth = build_auth_header(
            &base_url,
            protocol,
            endpoint.auth_header(),
            secret.as_deref().map(String::as_str),
        )?;

        let timeout = Duration::from_secs(timeout_seconds);
        let connect_timeout = Duration::from_secs(timeout_seconds.min(15));
        let client = Client::builder()
            .user_agent(concat!("Paida/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(connect_timeout)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .no_proxy()
            .build()
            .map_err(|_| "网络客户端初始化失败".to_owned())?;

        Ok(Self {
            client,
            base_url,
            auth,
            secret,
            timeout,
            protocol,
        })
    }

    pub fn secret(&self) -> Option<&str> {
        self.secret.as_deref().map(|s| s.trim())
    }

    pub fn url(&self, kind: EndpointKind) -> Result<Url, String> {
        build_endpoint_url(&self.base_url, self.protocol, kind)
    }

    pub fn get(&self, url: Url) -> RequestBuilder {
        let mut headers = self.common_headers(EndpointKind::Models);
        if let Some((name, value)) = &self.auth {
            headers.insert(name.clone(), value.clone());
        }
        self.client.get(url).headers(headers)
    }

    pub fn post_json(&self, url: Url, body: Vec<u8>) -> RequestBuilder {
        let mut headers = self.common_headers(EndpointKind::Chat);
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        if let Some((name, value)) = &self.auth {
            headers.insert(name.clone(), value.clone());
        }
        self.client.post(url).headers(headers).body(body)
    }

    pub async fn send(&self, req: RequestBuilder, stop: &AtomicBool) -> Result<Response, String> {
        check_stop(stop)?;
        let resp = tokio::select! {
            biased;
            _ = wait_for_stop(stop) => {
                return Err("已停止接收结果，外部服务可能仍在执行".into());
            }
            res = timeout(self.timeout, req.send()) => {
                res.map_err(|_| "连接或响应超时，不会自动重复提交".to_owned())?
                    .map_err(|err| classify_network_error(&err.to_string()).1.to_owned())?
            }
        };
        if resp.status().is_redirection() {
            return Err("服务返回重定向响应，已拒绝跟随".into());
        }
        if !resp.status().is_success() {
            return Err(self.read_http_error(resp, stop).await);
        }
        Ok(resp)
    }

    pub async fn read_json(&self, mut resp: Response, stop: &AtomicBool) -> Result<Value, String> {
        if resp
            .content_length()
            .is_some_and(|n| n > MAX_JSON_BODY_BYTES as u64)
        {
            return Err("服务响应超出大小限制".into());
        }
        let mut buf = Vec::new();
        while let Some(chunk) = with_stop(stop, resp.chunk()).await? {
            if buf.len().saturating_add(chunk.len()) > MAX_JSON_BODY_BYTES {
                return Err("服务响应超出大小限制".into());
            }
            buf.extend_from_slice(&chunk);
        }
        if buf.is_empty() {
            return Err("服务返回空内容".into());
        }
        serde_json::from_slice(&buf).map_err(|_| "无法解析服务返回的 JSON".into())
    }

    pub async fn read_sse_or_json(
        &self,
        mut resp: Response,
        stop: &AtomicBool,
        decoder: &mut dyn super::StreamDecoder,
        emit: &mut dyn FnMut(super::ChatEvent),
    ) -> Result<(), String> {
        let content_type = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let force_json = content_type.contains("json");
        let force_sse = content_type.contains("event-stream");

        let mut mode = if force_json {
            BodyMode::Json
        } else if force_sse {
            BodyMode::Sse
        } else {
            BodyMode::Sniff
        };

        let mut json_buf = Vec::new();
        let mut sse = SseDecoder::default();
        let mut stop_early = false;

        while !stop_early {
            let Some(chunk) = with_stop(stop, resp.chunk()).await? else {
                break;
            };
            if chunk.is_empty() {
                continue;
            }
            if mode == BodyMode::Sniff {
                if let Some(first) = chunk.iter().copied().find(|b| !b.is_ascii_whitespace()) {
                    mode = if first == b'{' {
                        BodyMode::Json
                    } else {
                        BodyMode::Sse
                    };
                } else {
                    continue;
                }
            }
            match mode {
                BodyMode::Json => {
                    if json_buf.len().saturating_add(chunk.len()) > MAX_JSON_BODY_BYTES {
                        return Err("服务响应超出大小限制".into());
                    }
                    json_buf.extend_from_slice(&chunk);
                }
                BodyMode::Sse => {
                    for ev in sse.push(&chunk)? {
                        if decoder.on_sse(&ev.event, &ev.data, emit)? {
                            stop_early = true;
                            break;
                        }
                    }
                }
                BodyMode::Sniff => unreachable!(),
            }
        }
        check_stop(stop)?;
        match mode {
            BodyMode::Json => {
                if json_buf.is_empty() {
                    return Err("服务返回空内容".into());
                }
                let value: Value = serde_json::from_slice(&json_buf)
                    .map_err(|_| "无法解析服务返回的 JSON".to_owned())?;
                decoder.on_json(&value, emit)
            }
            BodyMode::Sse => {
                if !stop_early {
                    for ev in sse.finish()? {
                        if decoder.on_sse(&ev.event, &ev.data, emit)? {
                            break;
                        }
                    }
                }
                Ok(())
            }
            BodyMode::Sniff => Err("服务返回空内容".into()),
        }
    }

    pub fn deadline_error() -> String {
        "连接或响应超时，不会自动重复提交".into()
    }

    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    async fn read_http_error(&self, mut resp: Response, stop: &AtomicBool) -> String {
        let status: StatusCode = resp.status();
        let mut buf = Vec::new();
        while buf.len() < ERROR_EXCERPT_LIMIT {
            let chunk = tokio::select! {
                biased;
                _ = wait_for_stop(stop) => break,
                res = timeout(Duration::from_secs(3), resp.chunk()) => match res {
                    Ok(Ok(Some(c))) => c,
                    _ => break,
                },
            };
            let take = (ERROR_EXCERPT_LIMIT - buf.len()).min(chunk.len());
            buf.extend_from_slice(&chunk[..take]);
        }
        let (_, excerpt) = redact_error_body(&buf, self.secret());
        let hint = probe_hint(status.as_u16());
        if excerpt.trim().is_empty() {
            format!("HTTP {} · {hint}", status.as_u16())
        } else {
            format!("HTTP {} · {hint}（{excerpt}）", status.as_u16())
        }
    }

    fn common_headers(&self, kind: EndpointKind) -> HeaderMap {
        let mut headers = HeaderMap::new();
        let accept = match kind {
            EndpointKind::Chat => "text/event-stream, application/json",
            EndpointKind::Models => "application/json",
        };
        headers.insert(ACCEPT, HeaderValue::from_static(accept));
        if self.protocol == ChatProtocol::AnthropicMessages {
            headers.insert(
                HeaderName::from_static("anthropic-version"),
                HeaderValue::from_static(ANTHROPIC_VERSION),
            );
        }
        headers
    }
}

async fn with_stop<T>(
    stop: &AtomicBool,
    fut: impl std::future::Future<Output = reqwest::Result<T>>,
) -> Result<T, String> {
    check_stop(stop)?;
    tokio::select! {
        biased;
        _ = wait_for_stop(stop) => Err("已停止接收结果，外部服务可能仍在执行".into()),
        res = fut => res.map_err(|err| classify_network_error(&err.to_string()).1.to_owned()),
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum BodyMode {
    Sniff,
    Sse,
    Json,
}

pub(super) async fn wait_for_stop(stop: &AtomicBool) {
    while !stop.load(Ordering::Acquire) {
        sleep(STOP_POLL_INTERVAL).await;
    }
}

pub(super) fn event_loop() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "无法启动服务请求线程".into())
}

pub(super) fn validate_endpoint(raw: &str) -> Result<Url, String> {
    let url = Url::parse(raw).map_err(|_| "请填写完整的 HTTP 或 HTTPS 服务地址")?;
    if !matches!(url.scheme(), "https" | "http")
        || url.host_str().is_none()
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.cannot_be_a_base()
    {
        return Err("服务地址只能包含协议、主机、端口和路径，不可嵌入密钥、查询参数或片段".into());
    }
    let trimmed = url.path().trim_end_matches('/').to_ascii_lowercase();
    for suffix in ["/chat/completions", "/responses", "/messages", "/models"] {
        if trimmed.ends_with(suffix) {
            return Err("请只填写基础地址，不要包含具体操作路径".into());
        }
    }
    Ok(url)
}

fn is_loopback_host(url: &Url) -> bool {
    matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

fn build_auth_header(
    base_url: &Url,
    protocol: ChatProtocol,
    configured_header: &str,
    secret: Option<&str>,
) -> Result<Option<(HeaderName, HeaderValue)>, String> {
    let raw_header = configured_header.trim();
    let effective_header = if raw_header.is_empty() {
        match protocol {
            ChatProtocol::AnthropicMessages => "x-api-key",
            ChatProtocol::ChatCompletions | ChatProtocol::Responses => "Authorization",
        }
    } else {
        raw_header
    };
    let lower = effective_header.to_ascii_lowercase();
    if (!matches!(lower.as_str(), "authorization" | "api-key") && !lower.starts_with("x-"))
        || HeaderName::from_bytes(lower.as_bytes()).is_err()
    {
        return Err("凭据请求头仅支持 Authorization、api-key 或 X- 前缀".into());
    }

    let Some(raw_secret) = secret else {
        return Ok(None);
    };
    let key = raw_secret.trim();
    if key.is_empty() || raw_secret.len() > 16384 || key.contains(['\r', '\n']) {
        return Err("无效的服务凭据".into());
    }
    if base_url.scheme() == "http" && !is_loopback_host(base_url) {
        return Err("带密钥的服务须使用 HTTPS 或本机回环地址".into());
    }
    let name =
        HeaderName::from_bytes(lower.as_bytes()).map_err(|_| "无效的凭据请求头".to_owned())?;
    let wire = Zeroizing::new(if name == reqwest::header::AUTHORIZATION {
        format!("Bearer {key}")
    } else {
        key.to_owned()
    });
    let mut value = HeaderValue::from_str(&wire).map_err(|_| "密钥格式无效".to_owned())?;
    value.set_sensitive(true);
    Ok(Some((name, value)))
}

pub(super) fn build_endpoint_url(
    base: &Url,
    protocol: ChatProtocol,
    kind: EndpointKind,
) -> Result<Url, String> {
    let mut url = base.clone();
    let trimmed = base.path().trim_end_matches('/');
    let path = match protocol {
        ChatProtocol::ChatCompletions => {
            let root = if trimmed.is_empty() { "/v1" } else { trimmed };
            let leaf = match kind {
                EndpointKind::Chat => "/chat/completions",
                EndpointKind::Models => "/models",
            };
            format!("{root}{leaf}")
        }
        ChatProtocol::Responses => {
            let root = if trimmed.is_empty() { "/v1" } else { trimmed };
            let leaf = match kind {
                EndpointKind::Chat => "/responses",
                EndpointKind::Models => "/models",
            };
            format!("{root}{leaf}")
        }
        ChatProtocol::AnthropicMessages => {
            let root = trimmed.strip_suffix("/v1").unwrap_or(trimmed);
            let leaf = match kind {
                EndpointKind::Chat => "/v1/messages",
                EndpointKind::Models => "/v1/models",
            };
            format!("{root}{leaf}")
        }
    };
    url.set_path(&path);
    Ok(url)
}
