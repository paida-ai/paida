//! HTTP transport wrapper shared by generation, audio, probe, and plugin hosts.
//! Handles credential scoping, prefix-bounded routing, secret redaction,
//! receipt persistence, bounded GET polling, and best-effort cancellation.
use super::{
    ERROR_BODY_LIMIT, ErrorKind, GenError, Receipt, ReceiptStatus, ReceiptStore, account_hash,
    classify_network_error, is_rejected_status, now_epoch_s, parse_retry_after, probe_hint,
    redact_error_body,
};
use crate::{
    Driver, Observer, Profile, Progress, RequestExtras, Result,
    provider_js::{self, HttpMethod, RequestPlan},
};
use reqwest::{
    Client, Method, RequestBuilder,
    header::{HeaderName, HeaderValue},
};
use serde_json::Value;
use std::{cell::RefCell, path::PathBuf, time::Duration};
use tokio::time::{sleep, timeout};
use url::Url;
use zeroize::Zeroizing;

pub(crate) const META_LIMIT: usize = 8 * 1024 * 1024;
pub(crate) const AUDIO_LIMIT: usize = 64 * 1024 * 1024;
const IMAGE_LIMIT: usize = 96 * 1024 * 1024;
const VIDEO_LIMIT: usize = 384 * 1024 * 1024;
const MAX_TRANSIENT_POLL_FAILURES: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MediaKind {
    Image,
    Video,
    Audio,
}

impl MediaKind {
    pub(crate) fn limit(self) -> usize {
        match self {
            Self::Image => IMAGE_LIMIT,
            Self::Video => VIDEO_LIMIT,
            Self::Audio => AUDIO_LIMIT,
        }
    }
}

pub(crate) enum Reply {
    Json(Value),
    Bytes(Vec<u8>),
}

/// Returns true when `path` equals `base_path` (trimmed) or sits beneath it as a
/// path segment (preventing `/v1` from matching `/v10`).
pub(crate) fn has_path_prefix(path: &str, base_path: &str) -> bool {
    let trimmed = base_path.trim_end_matches('/');
    if trimmed.is_empty() {
        return path.starts_with('/');
    }
    path == trimmed
        || path
            .strip_prefix(trimmed)
            .is_some_and(|rest| rest.starts_with('/'))
}

pub(crate) fn text_contains_secret(text: &str, secret: Option<&str>) -> bool {
    secret
        .map(str::trim)
        .filter(|s| s.len() >= 6)
        .is_some_and(|key| text.contains(key))
}

pub(crate) fn json_echoes_secret(value: &Value, secret: Option<&str>) -> bool {
    let Some(key) = secret.map(str::trim).filter(|s| s.len() >= 6) else {
        return false;
    };
    let mut stack = vec![value];
    while let Some(node) = stack.pop() {
        match node {
            Value::String(s) => {
                if s.contains(key) {
                    return true;
                }
            }
            Value::Array(items) => {
                for item in items {
                    stack.push(item);
                }
            }
            Value::Object(map) => {
                for (k, v) in map {
                    if k.contains(key) {
                        return true;
                    }
                    stack.push(v);
                }
            }
            _ => {}
        }
    }
    false
}

pub(crate) struct Wire<'a> {
    pub p: &'a Profile,
    pub extras: Option<&'a RequestExtras>,
    client: Client,
    base: Url,
    auth: Option<(HeaderName, HeaderValue)>,
    secret_plain: Option<Zeroizing<String>>,
    pub(super) id: RefCell<Option<String>>,
    idempotency: String,
    pub(super) account: String,
    receipt_file: Option<PathBuf>,
    pub(super) before_receipt: Option<&'a (dyn Fn(&Receipt) + Send + Sync)>,
    observer: &'a Observer<'a>,
    media: MediaKind,
    model_name: String,
}

impl<'a> Wire<'a> {
    pub(crate) fn new(
        p: &'a Profile,
        video: bool,
        observer: &'a Observer<'a>,
        override_secret: Option<&str>,
        extras: Option<&'a RequestExtras>,
        idempotency: String,
        receipt_file: Option<PathBuf>,
        resolved_model: Option<&str>,
    ) -> std::result::Result<Self, GenError> {
        let media = if video {
            MediaKind::Video
        } else {
            MediaKind::Image
        };
        Self::new_media(
            p,
            media,
            observer,
            override_secret,
            extras,
            idempotency,
            receipt_file,
            resolved_model,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new_media(
        p: &'a Profile,
        media: MediaKind,
        observer: &'a Observer<'a>,
        override_secret: Option<&str>,
        extras: Option<&'a RequestExtras>,
        idempotency: String,
        receipt_file: Option<PathBuf>,
        resolved_model: Option<&str>,
    ) -> std::result::Result<Self, GenError> {
        let base = p.url().map_err(|m| GenError::rejected("invalid_url", m))?;
        let secret = if let Some(s) = override_secret {
            Some(Zeroizing::new(s.to_owned()))
        } else {
            p.credential
                .as_ref()
                .map(|r| r.read())
                .transpose()
                .map_err(|m| GenError::rejected("credential_unavailable", m))?
        };
        let secret_tag = secret
            .as_deref()
            .map(|s| super::sha256_hex(s.trim().as_bytes()))
            .unwrap_or_else(|| "none".into());
        let account = if p.driver == Driver::Plugin
            && let Some(ref plugin) = p.plugin
        {
            account_hash(
                &p.base_url,
                &p.auth_header,
                &format!("{secret_tag}\0plugin:{}", plugin.sha256),
            )
        } else {
            account_hash(&p.base_url, &p.auth_header, &secret_tag)
        };
        let auth = if let Some(ref s) = secret {
            if s.trim().is_empty() || s.len() > 16384 || s.trim().contains(['\r', '\n']) {
                return Err(GenError::rejected("invalid_credential", "无效的服务凭据"));
            }
            if base.scheme() == "http"
                && !matches!(base.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
            {
                return Err(GenError::rejected(
                    "insecure_endpoint",
                    "带密钥的服务须使用 HTTPS 或本机回环地址",
                ));
            }
            let header = HeaderName::from_bytes(p.auth_header.as_bytes())
                .map_err(|_| GenError::rejected("invalid_header", "无效的凭据请求头"))?;
            let v = if header == reqwest::header::AUTHORIZATION {
                format!("Bearer {}", s.trim())
            } else {
                s.trim().to_owned()
            };
            let v = Zeroizing::new(v);
            let mut value = HeaderValue::from_str(&v)
                .map_err(|_| GenError::rejected("invalid_credential", "密钥格式无效"))?;
            value.set_sensitive(true);
            Some((header, value))
        } else {
            None
        };
        // Never replay paid POSTs. Redirects are disabled at the HTTP layer.
        let client = Client::builder()
            .user_agent(concat!("Paida/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .no_proxy()
            .build()
            .map_err(|_| GenError::rejected("client_init", "网络客户端初始化失败"))?;
        let model_name = resolved_model
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                extras
                    .and_then(|e| e.model_override.as_deref())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or(&p.model)
            .to_owned();
        Ok(Self {
            p,
            extras,
            base,
            client,
            auth,
            secret_plain: secret,
            id: RefCell::new(None),
            idempotency,
            account,
            receipt_file,
            before_receipt: None,
            observer,
            media,
            model_name,
        })
    }

    pub fn active_model(&self) -> &str {
        &self.model_name
    }

    pub(crate) fn secret(&self) -> Option<&str> {
        self.secret_plain.as_deref().map(String::as_str)
    }

    pub(crate) fn receipt_path(&self) -> Option<&std::path::Path> {
        self.receipt_file.as_deref()
    }

    pub fn note(&self, stage: impl Into<String>, percent: Option<u8>) {
        (self.observer)(Progress {
            stage: stage.into(),
            percent: percent.map(|n| n.min(100)),
            external_id: self.id.borrow().clone(),
        });
    }

    /// Persist receipt to disk with mode 0600 BEFORE polling begins.
    pub fn accepted(&self, id: String) -> Result<String> {
        let reflected_secret = self.secret_plain.as_deref().is_some_and(|raw| {
            let key = raw.trim();
            id == key || (key.len() >= 6 && id.contains(key))
        });
        if id.is_empty()
            || reflected_secret
            || id.len() > 240
            || matches!(id.as_str(), "." | "..")
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-_:".contains(&c))
        {
            return Err("服务未返回有效任务编号，提交状态不明，请先核对".into());
        }
        self.id.replace(Some(id.clone()));
        self.save_receipt(&id, ReceiptStatus::Submitted, 0, false);
        self.note(
            "服务已接收",
            (self.p.driver != Driver::Comfyui).then_some(0),
        );
        Ok(id)
    }

    pub fn mark_succeeded(&self) {
        if let Some(id) = self.id.borrow().clone() {
            self.save_receipt(&id, ReceiptStatus::Succeeded, 0, false);
        }
    }

    pub fn mark_failed(&self) {
        if let Some(id) = self.id.borrow().clone() {
            self.save_receipt(&id, ReceiptStatus::Failed, 0, false);
        }
    }

    pub fn save_receipt(
        &self,
        id: &str,
        status: ReceiptStatus,
        consecutive_unknown: u32,
        needs_reconciliation: bool,
    ) {
        let Some(path) = self.receipt_file.as_deref() else {
            return;
        };
        let _ = ReceiptStore::update(path, |store| {
            let now = now_epoch_s();
            let existing = store.get(&self.p.id, id).cloned();
            let entry = Receipt {
                external_id: id.to_owned(),
                service_id: self.p.id.clone(),
                model: self.model_name.clone(),
                driver: self.p.driver,
                account_hash: self.account.clone(),
                idempotency_key: self.idempotency.clone(),
                status,
                attempts: existing
                    .as_ref()
                    .map_or(1, |r| r.attempts.saturating_add(1)),
                consecutive_unknown,
                needs_reconciliation,
                created_epoch_s: existing.as_ref().map_or(now, |r| r.created_epoch_s),
                updated_epoch_s: now,
            };
            if status == ReceiptStatus::Submitted
                && let Some(bind) = self.before_receipt
            {
                bind(&entry);
            }
            store.upsert(entry);
            true
        });
    }

    fn route(&self, path: &str) -> Result<Url> {
        if path.is_empty()
            || path.starts_with("//")
            || path.contains(['?', '#', '\\'])
            || path.contains("://")
            || path.split('/').any(|s| s == ".." || s == ".")
        {
            return Err("服务路径需要是相对路径，不能包含域名、查询参数或父目录".into());
        }
        let mut url = self.base.clone();
        let base = self.base.path().trim_end_matches('/');
        let mut relative = path.trim_start_matches('/');
        if matches!(self.p.driver, Driver::Openai | Driver::Tela)
            && base.ends_with("/v1")
            && relative.starts_with("v1/")
        {
            relative = &relative[3..];
        }
        if self.p.driver == Driver::Comfyui
            && base.ends_with("/api")
            && relative.starts_with("api/")
        {
            relative = &relative[4..];
        }
        url.set_path(&format!("{base}/{relative}"));
        Ok(url)
    }

    pub(crate) fn plugin_request(&self, plan: &RequestPlan) -> Result<RequestBuilder> {
        provider_js::validate_relative_path(&plan.path)?;
        let mut url = self.base.clone();
        let base_path = self.base.path().trim_end_matches('/');
        url.set_path(&format!("{base_path}/{}", plan.path));
        if !plan.query.is_empty() {
            let mut pairs = url.query_pairs_mut();
            for (k, v) in &plan.query {
                pairs.append_pair(k, v);
            }
        }
        if url.origin() != self.base.origin()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || !has_path_prefix(url.path(), self.base.path())
        {
            return Err("插件请求路径越界，已拒绝执行".into());
        }
        let method = match plan.method {
            HttpMethod::Get => Method::GET,
            HttpMethod::Post => Method::POST,
            HttpMethod::Delete => Method::DELETE,
        };
        Ok(self.request_url(method, url))
    }

    fn request_url(&self, method: Method, url: Url) -> RequestBuilder {
        let same = self.base.origin() == url.origin();
        let allow_auth = same
            && (self.p.driver != Driver::Plugin || has_path_prefix(url.path(), self.base.path()));
        let is_post = method == Method::POST;
        let mut r = self.client.request(method, url);
        if allow_auth && let Some((k, v)) = &self.auth {
            r = r.header(k, v);
        }
        if same && is_post && !self.idempotency.is_empty() {
            r = r.header("Idempotency-Key", &self.idempotency);
        }
        r
    }

    pub fn post(&self, path: &str) -> Result<RequestBuilder> {
        Ok(self.request_url(Method::POST, self.route(path)?))
    }
    /// File uploads and the final generation request are distinct operations.
    /// Never reuse a single job key for all of its multipart submissions.
    pub(crate) fn comfy_upload(&self, id: &str) -> Result<RequestBuilder> {
        let mut r = self.client.post(self.route("/upload/image")?);
        if let Some((k, v)) = &self.auth {
            r = r.header(k, v);
        }
        Ok(r.header("Idempotency-Key", super::sha256_hex(id.as_bytes())))
    }
    pub fn get(&self, path: &str) -> Result<RequestBuilder> {
        Ok(self.request_url(Method::GET, self.route(path)?))
    }
    pub fn delete(&self, path: &str) -> Result<RequestBuilder> {
        Ok(self.request_url(Method::DELETE, self.route(path)?))
    }
    pub fn media_limit(&self) -> usize {
        self.media.limit()
    }
    pub async fn pause(&self) {
        sleep(Duration::from_millis(self.p.poll_ms)).await
    }

    fn permitted_url(&self, url: &Url) -> Result<()> {
        if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
            return Err("下载网址包含无效的凭据信息".into());
        }
        if url.origin() == self.base.origin()
            || url.scheme() == "https"
                && self
                    .p
                    .download_origins
                    .iter()
                    .filter_map(|s| Url::parse(s).ok())
                    .any(|allowed| allowed.origin() == url.origin())
        {
            return Ok(());
        }
        Err("结果下载地址未获授权，请在服务设置中添加可信的 HTTPS 下载来源".into())
    }

    pub async fn download(&self, raw: &str) -> Result<Vec<u8>> {
        if raw.starts_with("data:") {
            return crate::template::decode(raw, self.media_limit());
        }
        let mut root = self.base.clone();
        if !root.path().ends_with('/') {
            root.set_path(&format!("{}/", root.path()));
        }
        let url = root.join(raw).map_err(|_| "结果下载地址无效")?;
        self.permitted_url(&url)?;
        self.fetch(self.request_url(Method::GET, url)).await
    }

    pub(crate) async fn plugin_download(&self, raw: &str, limit: usize) -> Result<Vec<u8>> {
        if text_contains_secret(raw, self.secret()) {
            return Err("结果下载地址异常，已拒绝下载".into());
        }
        if raw.contains('\\') || raw.bytes().any(|b| b <= 0x20 || b == 0x7f) {
            return Err("结果下载地址包含非法字符".into());
        }
        let url = Url::parse(raw).map_err(|_| "结果下载地址无效")?;
        if !matches!(url.scheme(), "https" | "http") {
            return Err("结果下载地址仅支持 HTTP 或 HTTPS".into());
        }
        self.permitted_url(&url)?;
        if url.origin() == self.base.origin() {
            let before_query = raw.split('?').next().unwrap_or(raw);
            let lower = before_query.to_ascii_lowercase();
            if lower.contains("%2e") || lower.contains("%2f") || lower.contains("%5c") {
                return Err("同源下载地址不得包含编码路径分隔符或跳转".into());
            }
            if let Some(after_scheme) = before_query.split_once("://").map(|(_, rest)| rest)
                && let Some((_, raw_path)) = after_scheme.split_once('/')
                && raw_path.split('/').any(|s| s == ".." || s == ".")
            {
                return Err("同源下载地址不得包含目录跳转".into());
            }
        }
        self.note("取回素材", Some(95));
        let r = self
            .request_url(Method::GET, url)
            .send()
            .await
            .map_err(|_| "下载中断，未重复提交")?;
        if r.status().is_redirection() {
            return Err("插件结果下载不允许重定向".into());
        }
        read(r, limit, self.secret()).await.map_err(|e| e.message)
    }

    pub async fn fetch(&self, mut request: RequestBuilder) -> Result<Vec<u8>> {
        self.note("取回素材", (self.p.driver != Driver::Comfyui).then_some(95));
        for _ in 0..5 {
            let r = request.send().await.map_err(|_| "下载中断，未重复提交")?;
            if r.status().is_redirection() {
                let loc = r
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|x| x.to_str().ok())
                    .ok_or("下载重定向缺少地址")?;
                let next = r.url().join(loc).map_err(|_| "无效重定向")?;
                self.permitted_url(&next)?;
                request = self.request_url(Method::GET, next);
                continue;
            }
            return read(r, self.media_limit(), self.secret())
                .await
                .map_err(|e| e.message);
        }
        Err("下载重定向次数过多".into())
    }

    pub async fn metadata(&self, b: RequestBuilder) -> Result<Value> {
        self.metadata_checked(b).await.map_err(|e| e.message)
    }

    pub async fn metadata_checked(
        &self,
        b: RequestBuilder,
    ) -> std::result::Result<Value, GenError> {
        let r = b.send().await.map_err(|err| {
            let (code, msg) = classify_network_error(&err.to_string());
            GenError::unknown(code, msg)
        })?;
        if self.p.driver == Driver::Plugin && r.status().is_redirection() {
            return Err(GenError::unknown(
                "redirect_rejected",
                "插件请求不允许重定向",
            ));
        }
        let data = read(r, META_LIMIT, self.secret()).await?;
        let val: Value = serde_json::from_slice(&data)
            .map_err(|_| GenError::unknown("invalid_json", "无法解析服务返回的 JSON"))?;
        if self.p.driver == Driver::Plugin && json_echoes_secret(&val, self.secret()) {
            return Err(GenError::unknown(
                "secret_echoed",
                "服务端响应异常，已拦截疑似凭据回显",
            ));
        }
        Ok(val)
    }

    pub async fn response_checked(
        &self,
        b: RequestBuilder,
    ) -> std::result::Result<Reply, GenError> {
        let r = b.send().await.map_err(|err| {
            let (code, msg) = classify_network_error(&err.to_string());
            GenError::unknown(code, format!("{msg}，提交状态不明，请先核对外部任务"))
        })?;
        if self.p.driver == Driver::Plugin && r.status().is_redirection() {
            return Err(GenError::unknown(
                "redirect_rejected",
                "插件请求不允许重定向",
            ));
        }
        let content_type = r
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|s| s.to_str().ok())
            .map(|s| s.to_ascii_lowercase());
        let is_json = content_type.as_deref().is_some_and(|s| s.contains("json"));
        let is_explicit_binary = content_type.as_deref().is_some_and(|s| {
            s.starts_with("image/")
                || s.starts_with("video/")
                || s.starts_with("audio/")
                || s.starts_with("application/octet-stream")
        });
        let read_limit = if self.p.driver == Driver::Plugin && is_json {
            META_LIMIT
        } else {
            self.media_limit() * 4 / 3 + 4096
        };
        let data = read(r, read_limit, self.secret()).await?;
        if is_json
            || (!is_explicit_binary
                && matches!(
                    data.iter().copied().find(|c| !c.is_ascii_whitespace()),
                    Some(b'{' | b'[')
                ))
        {
            return serde_json::from_slice(&data)
                .map(Reply::Json)
                .map_err(|_| GenError::unknown("invalid_json", "服务响应无法解析"));
        }
        if data.len() > self.media_limit() {
            return Err(GenError::unknown("payload_limit", "返回素材超出大小限制"));
        }
        Ok(Reply::Bytes(data))
    }

    async fn poll_with_builder<F>(&self, build: F) -> std::result::Result<Reply, GenError>
    where
        F: Fn() -> Result<RequestBuilder>,
    {
        let mut backoff = 1u64;
        for attempt in 1..=MAX_TRANSIENT_POLL_FAILURES {
            let req = build().map_err(|m| GenError::rejected("invalid_path", m))?;
            match self.response_checked(req).await {
                Ok(reply) => {
                    if let Some(id) = self.id.borrow().clone() {
                        self.save_receipt(&id, ReceiptStatus::Polling, 0, false);
                    }
                    return Ok(reply);
                }
                Err(err) => {
                    let transient = err.kind == ErrorKind::Unknown
                        && err.code != "redirect_rejected"
                        && err
                            .status
                            .is_none_or(|s| matches!(s, 408 | 429 | 500..=599));
                    if !transient {
                        return Err(err);
                    }
                    let wait = err.retry_after_secs.unwrap_or(backoff).min(60);
                    if let Some(id) = self.id.borrow().clone() {
                        let need_rec = attempt >= MAX_TRANSIENT_POLL_FAILURES;
                        let st = if need_rec {
                            ReceiptStatus::NeedsReconciliation
                        } else {
                            ReceiptStatus::Polling
                        };
                        self.save_receipt(&id, st, attempt, need_rec);
                    }
                    if attempt >= MAX_TRANSIENT_POLL_FAILURES {
                        return Err(GenError::unknown(
                            "needs_reconciliation",
                            "轮询连续失败，已记录任务编号并停止重发，请稍后核对外部任务",
                        ));
                    }
                    sleep(Duration::from_secs(wait)).await;
                    backoff = (backoff * 2).min(60);
                }
            }
        }
        unreachable!()
    }

    /// GET polling with bounded backoff (cap 60s) on transient 408/429/5xx.
    /// After 3 consecutive transient failures, marks receipt `needs_reconciliation`.
    pub async fn poll_get(&self, path: &str) -> std::result::Result<Reply, GenError> {
        self.poll_with_builder(|| {
            let request = self.get(path)?;
            // An unresponsive history GET must not hold a completed
            // WebSocket job until the (often 20-minute) generation deadline.
            // Keep the usual GET-only retry and Retry-After handling.
            Ok(if self.p.driver == Driver::Comfyui {
                let seconds = (self.p.timeout_seconds / 4).clamp(1, 10);
                request.timeout(Duration::from_secs(seconds))
            } else {
                request
            })
        })
        .await
    }

    pub(crate) async fn poll_plugin_get(
        &self,
        plan: &RequestPlan,
    ) -> std::result::Result<Reply, GenError> {
        if plan.method != HttpMethod::Get {
            return Err(GenError::rejected("invalid_method", "轮询只允许 GET 请求"));
        }
        self.poll_with_builder(|| self.plugin_request(plan)).await
    }

    pub(crate) async fn cancel(&self) {
        let Some(id) = self.id.borrow().clone() else {
            return;
        };
        self.save_receipt(&id, ReceiptStatus::NeedsReconciliation, 0, true);
        let r = match self.p.driver {
            Driver::Comfyui => self.post(&format!("/api/jobs/{id}/cancel")),
            Driver::Custom => {
                let Some(spec) = &self.p.http else { return };
                let Some(path) = &spec.cancel_path else {
                    return;
                };
                let path = path.replace("{id}", &id);
                if spec.cancel_delete {
                    self.delete(&path)
                } else {
                    self.post(&path)
                }
            }
            Driver::Plugin => {
                let Some(plan) = crate::plugin::cancel_plan(self.p, &id) else {
                    return;
                };
                self.plugin_request(&plan)
            }
            Driver::Tela | Driver::Openai => return,
        };
        if let Ok(r) = r {
            let _ = timeout(Duration::from_secs(3), r.send()).await;
        }
    }
}

async fn read(
    mut r: reqwest::Response,
    limit: usize,
    explicit_secret: Option<&str>,
) -> std::result::Result<Vec<u8>, GenError> {
    let status = r.status();
    if !status.is_success() {
        let retry_after = r
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| parse_retry_after(Some(s)));
        let mut err_buf = Vec::new();
        while err_buf.len() < ERROR_BODY_LIMIT {
            match r.chunk().await {
                Ok(Some(chunk)) => {
                    let take = (ERROR_BODY_LIMIT - err_buf.len()).min(chunk.len());
                    err_buf.extend_from_slice(&chunk[..take]);
                    if err_buf.len() >= ERROR_BODY_LIMIT {
                        break;
                    }
                }
                _ => break,
            }
        }
        let (code, excerpt) = redact_error_body(&err_buf, explicit_secret);
        let base_hint = probe_hint(status.as_u16());
        let message = if excerpt.trim().is_empty() {
            format!("HTTP {} · {base_hint}", status.as_u16())
        } else {
            format!("HTTP {} · {base_hint}（{excerpt}）", status.as_u16())
        };
        let kind = if is_rejected_status(status) {
            ErrorKind::Rejected
        } else {
            ErrorKind::Unknown
        };
        return Err(GenError {
            kind,
            code: code.unwrap_or_else(|| format!("http_{}", status.as_u16())),
            status: Some(status.as_u16()),
            message,
            retry_after_secs: retry_after,
        });
    }
    if r.content_length().is_some_and(|n| n > limit as u64) {
        return Err(GenError::unknown("payload_limit", "服务响应超出大小限制"));
    }
    let mut bytes = Vec::new();
    while let Some(data) = r
        .chunk()
        .await
        .map_err(|_| GenError::unknown("read_failed", "读取外部服务结果失败"))?
    {
        if bytes.len().saturating_add(data.len()) > limit {
            return Err(GenError::unknown("payload_limit", "服务响应超出大小限制"));
        }
        bytes.extend_from_slice(&data);
    }
    if bytes.is_empty() {
        return Err(GenError::unknown("empty_response", "生成服务返回空内容"));
    }
    Ok(bytes)
}
