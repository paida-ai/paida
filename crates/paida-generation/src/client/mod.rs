mod errors;
mod receipt;

pub use errors::{
    ERROR_BODY_LIMIT, ErrorKind, GenError, classify_network_error, endpoint_hint,
    is_rejected_status, parse_retry_after, probe_hint, redact_error_body,
};
pub use receipt::{
    Receipt, ReceiptStatus, ReceiptStore, account_hash, idempotency_key, now_epoch_s,
    receipts_path, sha256_hex,
};

use crate::{
    Capability, Driver, Input, Observer, Profile, Progress, RequestExtras, Result, check_stop,
};
use reqwest::{
    Client, Method, RequestBuilder,
    header::{HeaderName, HeaderValue},
};
use serde_json::Value;
use std::{
    cell::RefCell,
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock, atomic::{AtomicBool, Ordering}},
    time::{Duration, Instant},
};
use tokio::{sync::Notify, time::{sleep, timeout}};
use url::Url;
use zeroize::Zeroizing;

pub(crate) const META_LIMIT: usize = 8 * 1024 * 1024;
const IMAGE_LIMIT: usize = 96 * 1024 * 1024;
const VIDEO_LIMIT: usize = 384 * 1024 * 1024;
const MAX_TRANSIENT_POLL_FAILURES: u32 = 3;

pub(crate) enum Reply {
    Json(Value),
    Bytes(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogModel {
    pub id: String,
    pub owned_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogProbe {
    pub status: u16,
    pub message: String,
    pub models: Vec<CatalogModel>,
    pub hint: Option<String>,
}

pub(crate) struct Wire<'a> {
    pub p: &'a Profile,
    pub extras: Option<&'a RequestExtras>,
    client: Client,
    base: Url,
    auth: Option<(HeaderName, HeaderValue)>,
    secret_plain: Option<Zeroizing<String>>,
    id: RefCell<Option<String>>,
    idempotency: String,
    account: String,
    receipt_file: Option<PathBuf>,
    observer: &'a Observer<'a>,
    video: bool,
    model_name: String,
}

impl<'a> Wire<'a> {
    fn new(
        p: &'a Profile,
        video: bool,
        observer: &'a Observer<'a>,
        override_secret: Option<&str>,
        extras: Option<&'a RequestExtras>,
        idempotency: String,
        receipt_file: Option<PathBuf>,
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
            .map(|s| sha256_hex(s.trim().as_bytes()))
            .unwrap_or_else(|| "none".into());
        let account = account_hash(&p.base_url, &p.auth_header, &secret_tag);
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
        // Never replay paid POSTs. Redirects go through download()'s origin check.
        let client = Client::builder()
            .user_agent(concat!("Paida/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .no_proxy()
            .build()
            .map_err(|_| GenError::rejected("client_init", "网络客户端初始化失败"))?;
        let model_name = extras
            .and_then(|e| e.model_override.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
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
            observer,
            video,
            model_name,
        })
    }

    pub fn active_model(&self) -> &str {
        &self.model_name
    }

    pub fn note(&self, stage: &'static str, percent: Option<u8>) {
        (self.observer)(Progress {
            stage,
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
        self.note("服务已接收", Some(0));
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
        let mut store = ReceiptStore::load(path);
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
            attempts: existing.as_ref().map_or(1, |r| r.attempts.saturating_add(1)),
            consecutive_unknown,
            needs_reconciliation,
            created_epoch_s: existing.as_ref().map_or(now, |r| r.created_epoch_s),
            updated_epoch_s: now,
        };
        store.upsert(entry);
        let _ = store.save(path);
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

    fn request_url(&self, method: Method, url: Url) -> RequestBuilder {
        let same = self.base.origin() == url.origin();
        let is_post = method == Method::POST;
        let mut r = self.client.request(method, url);
        if same && let Some((k, v)) = &self.auth {
            r = r.header(k, v);
        }
        if is_post && !self.idempotency.is_empty() {
            r = r.header("Idempotency-Key", &self.idempotency);
        }
        r
    }

    pub fn post(&self, path: &str) -> Result<RequestBuilder> {
        Ok(self.request_url(Method::POST, self.route(path)?))
    }
    pub fn get(&self, path: &str) -> Result<RequestBuilder> {
        Ok(self.request_url(Method::GET, self.route(path)?))
    }
    pub fn delete(&self, path: &str) -> Result<RequestBuilder> {
        Ok(self.request_url(Method::DELETE, self.route(path)?))
    }
    pub fn media_limit(&self) -> usize {
        if self.video { VIDEO_LIMIT } else { IMAGE_LIMIT }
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
            return super::template::decode(raw, self.media_limit());
        }
        let mut root = self.base.clone();
        if !root.path().ends_with('/') {
            root.set_path(&format!("{}/", root.path()));
        }
        let url = root.join(raw).map_err(|_| "结果下载地址无效")?;
        self.permitted_url(&url)?;
        self.fetch(self.request_url(Method::GET, url)).await
    }

    pub async fn fetch(&self, mut request: RequestBuilder) -> Result<Vec<u8>> {
        self.note("取回素材", Some(95));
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
            return read(
                r,
                self.media_limit(),
                self.secret_plain.as_deref().map(String::as_str),
            )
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
        let data = read(
            r,
            META_LIMIT,
            self.secret_plain.as_deref().map(String::as_str),
        )
        .await?;
        serde_json::from_slice(&data)
            .map_err(|_| GenError::unknown("invalid_json", "无法解析服务返回的 JSON"))
    }

    pub async fn response_checked(
        &self,
        b: RequestBuilder,
    ) -> std::result::Result<Reply, GenError> {
        let r = b.send().await.map_err(|err| {
            let (code, msg) = classify_network_error(&err.to_string());
            GenError::unknown(code, format!("{msg}，提交状态不明，请先核对外部任务"))
        })?;
        let is_json = r
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|s| s.to_str().ok())
            .is_some_and(|s| s.contains("json"));
        let data = read(
            r,
            self.media_limit() * 4 / 3 + 4096,
            self.secret_plain.as_deref().map(String::as_str),
        )
        .await?;
        if is_json
            || matches!(
                data.iter().copied().find(|c| !c.is_ascii_whitespace()),
                Some(b'{' | b'[')
            )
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

    /// GET polling with bounded backoff (cap 60s) on transient 408/429/5xx.
    /// After 3 consecutive transient failures, marks receipt `needs_reconciliation`.
    pub async fn poll_get(&self, path: &str) -> std::result::Result<Reply, GenError> {
        let mut backoff = 1u64;
        for attempt in 1..=MAX_TRANSIENT_POLL_FAILURES {
            let req = self
                .get(path)
                .map_err(|m| GenError::rejected("invalid_path", m))?;
            match self.response_checked(req).await {
                Ok(reply) => {
                    if let Some(id) = self.id.borrow().clone() {
                        self.save_receipt(&id, ReceiptStatus::Polling, 0, false);
                    }
                    return Ok(reply);
                }
                Err(err) => {
                    let transient = err.kind == ErrorKind::Unknown
                        && (err.status.is_none_or(|s| matches!(s, 408 | 429 | 500..=599)));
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

    async fn cancel(&self) {
        let Some(id) = self.id.borrow().clone() else {
            return;
        };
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

fn event_loop() -> std::result::Result<tokio::runtime::Runtime, GenError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| GenError::rejected("runtime_init", "无法启动服务请求线程"))
}

/// Backward-compatible wrapper returning a plain message string.
pub fn generate(
    profile: &Profile,
    input: Input,
    stop: &AtomicBool,
    observer: &Observer<'_>,
) -> Result<Vec<u8>> {
    generate_with(profile, input, None, stop, observer).map_err(|e| e.message)
}

/// Full Phase-09 entrypoint returning structured `GenError` (`Rejected` vs `Unknown`).
pub fn generate_with(
    profile: &Profile,
    input: Input,
    extras: Option<&RequestExtras>,
    stop: &AtomicBool,
    observer: &Observer<'_>,
) -> std::result::Result<Vec<u8>, GenError> {
    check_stop(stop).map_err(|m| GenError::rejected("cancelled", m))?;
    super::validate_profile(profile).map_err(|m| GenError::rejected("invalid_profile", m))?;
    super::validate_inputs_with(
        profile,
        input.capability,
        &input.prompt,
        input.images.len(),
        input.dimensions,
        input.seconds,
        extras,
    )
    .map_err(|m| GenError::rejected("preflight_failed", m))?;
    if input.capability.mask() != input.mask.is_some() {
        return Err(GenError::rejected("invalid_mask", "蒙版与操作类型不符"));
    }
    if input.images.iter().map(Vec::len).sum::<usize>()
        + input.mask.as_ref().map_or(0, Vec::len)
        + extras.and_then(|e| e.last_frame.as_ref()).map_or(0, Vec::len)
        > 96 * 1024 * 1024
    {
        return Err(GenError::rejected("input_limit", "参考素材总大小超过 96 MiB"));
    }
    let model_id = extras
        .and_then(|e| e.model_override.as_deref())
        .unwrap_or(&profile.model);
    let idem = extras
        .and_then(|e| e.idempotency_key.clone())
        .unwrap_or_else(|| {
            idempotency_key(
                &profile.id,
                model_id,
                input.capability,
                &input.prompt,
                input.dimensions.or(profile.size),
                input.seconds.or(profile.seconds),
                input.seed,
                &input.images,
            )
        });
    let receipt_file = receipts_path().ok();
    event_loop()?.block_on(async {
        let wire = Wire::new(
            profile,
            input.capability.video(),
            observer,
            None,
            extras,
            idem,
            receipt_file,
        )?;
        check_stop(stop).map_err(|m| GenError::rejected("cancelled", m))?;
        wire.note("提交到生成服务", None);
        let run = async {
            match profile.driver {
                Driver::Comfyui => super::comfy::execute(&wire, &input).await,
                Driver::Custom => super::custom::execute(&wire, &input).await,
                Driver::Openai | Driver::Tela => super::compatible::execute(&wire, &input).await,
            }
        };
        let cancelled = async {
            while !stop.load(Ordering::Acquire) {
                sleep(Duration::from_millis(70)).await
            }
        };
        let result = tokio::select! {
            biased;
            _ = cancelled => {
                wire.cancel().await;
                return Err(GenError::unknown(
                    "cancelled_after_submit",
                    "停止等待，外部任务是否已取消请在对应服务核对",
                ));
            }
            value = timeout(Duration::from_secs(profile.timeout_seconds), run) => {
                value.map_err(|_| {
                    GenError::unknown(
                        "timeout",
                        "生成请求超时，请核对外部任务，避免重复计费",
                    )
                })?
            }
        }?;
        check_stop(stop).map_err(|m| GenError::unknown("cancelled_after_submit", m))?;
        wire.note(
            if input.capability == Capability::Panorama {
                "合成全景"
            } else {
                "核对生成结果"
            },
            Some(98),
        );
        Ok(result)
    })
}

/// Single read-only recovery GET for an existing persisted receipt.
/// Never sends a POST request and validates `account_hash`.
pub fn recover_receipt(
    profile: &Profile,
    receipt: &Receipt,
    stop: &AtomicBool,
) -> std::result::Result<Option<Vec<u8>>, GenError> {
    check_stop(stop).map_err(|m| GenError::rejected("cancelled", m))?;
    super::validate_profile(profile).map_err(|m| GenError::rejected("invalid_profile", m))?;
    let receipt_file = receipts_path().ok();
    event_loop()?.block_on(async {
        let wire = Wire::new(
            profile,
            true,
            &|_| {},
            None,
            None,
            receipt.idempotency_key.clone(),
            receipt_file,
        )?;
        if wire.account != receipt.account_hash {
            return Err(GenError::rejected(
                "account_mismatch",
                "凭据或服务地址已变更，跳过自动恢复查询",
            ));
        }
        wire.id.replace(Some(receipt.external_id.clone()));
        let path = match profile.driver {
            Driver::Openai | Driver::Tela => format!("/v1/videos/{}", receipt.external_id),
            Driver::Comfyui => format!("/history/{}", receipt.external_id),
            Driver::Custom => profile
                .http
                .as_ref()
                .and_then(|h| h.poll_path.as_ref())
                .map(|p| p.replace("{id}", &receipt.external_id))
                .ok_or_else(|| GenError::rejected("no_poll_path", "此自定义接口未配置轮询路径"))?,
        };
        let req = wire
            .get(&path)
            .map_err(|m| GenError::rejected("invalid_path", m))?;
        match wire.response_checked(req).await? {
            Reply::Bytes(b) => {
                wire.mark_succeeded();
                Ok(Some(b))
            }
            Reply::Json(state) => {
                let status = state["status"]
                    .as_str()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                match status.as_str() {
                    "completed" | "succeeded" | "success" | "done" => {
                        wire.mark_succeeded();
                        let content_req = wire
                            .get(&format!("/v1/videos/{}/content", receipt.external_id))
                            .map_err(|m| GenError::unknown("invalid_path", m))?;
                        let bytes = wire
                            .fetch(content_req)
                            .await
                            .map_err(|m| GenError::unknown("download_failed", m))?;
                        Ok(Some(bytes))
                    }
                    "failed" | "error" | "canceled" | "cancelled" | "expired" | "rejected" => {
                        wire.mark_failed();
                        Err(GenError::unknown("remote_failed", "外部任务已失败或取消"))
                    }
                    _ => Ok(None),
                }
            }
        }
    })
}

struct ProbeCache {
    inflight: HashMap<String, Arc<Notify>>,
    backoff: HashMap<String, (u32, Instant)>,
}

fn probe_cache() -> &'static Mutex<ProbeCache> {
    static CACHE: OnceLock<Mutex<ProbeCache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(ProbeCache {
            inflight: HashMap::new(),
            backoff: HashMap::new(),
        })
    })
}

fn probe_key(profile: &Profile) -> String {
    format!(
        "{}\0{}\0{:?}",
        profile.id,
        profile.base_url.trim_end_matches('/'),
        profile.driver
    )
}

/// Probe connectivity and list catalog models with in-flight deduplication and
/// exponential failure backoff (5s -> 10s -> 20s -> 40s -> 80s).
pub fn probe_catalog(
    profile: &Profile,
    temporary_key: Option<&str>,
) -> std::result::Result<CatalogProbe, GenError> {
    super::validate_profile(profile).map_err(|m| GenError::rejected("invalid_profile", m))?;
    let key = probe_key(profile);
    let waiter = {
        let mut cache = probe_cache().lock().unwrap();
        if let Some((_, until)) = cache.backoff.get(&key)
            && *until > Instant::now()
            && temporary_key.is_none()
        {
            let secs = until.saturating_duration_since(Instant::now()).as_secs().max(1);
            return Err(GenError::unknown(
                "probe_backoff",
                format!("上次探测失败，请等待 {secs} 秒后重试"),
            ));
        }
        if let Some(notify) = cache.inflight.get(&key) {
            Some(notify.clone())
        } else {
            cache.inflight.insert(key.clone(), Arc::new(Notify::new()));
            None
        }
    };
    if waiter.is_some() {
        return Err(GenError::unknown(
            "probe_inflight",
            "正在检查该服务连接，请稍候",
        ));
    }
    let result: std::result::Result<CatalogProbe, GenError> = event_loop()?.block_on(async {
        let wire = Wire::new(profile, false, &|_| {}, temporary_key, None, String::new(), None)?;
        let path = match profile.driver {
            Driver::Openai | Driver::Tela => "/v1/models",
            Driver::Comfyui => "/system_stats",
            Driver::Custom => {
                if let Some(check) = profile.http.as_ref().and_then(|s| s.check_path.as_deref()) {
                    check
                } else {
                    return Ok(CatalogProbe {
                        status: 0,
                        message: "映射未设置 check_path，配置检查通过，未发送网络请求".into(),
                        models: vec![],
                        hint: None,
                    });
                }
            }
        };
        let req = wire
            .get(path)
            .map_err(|m| GenError::rejected("invalid_path", m))?;
        let res = timeout(Duration::from_secs(12), wire.metadata_checked(req))
            .await
            .map_err(|_| GenError::unknown("timeout", "连接测试超时"))??;
        let mut models = Vec::new();
        if let Some(arr) = res.get("data").and_then(Value::as_array) {
            for item in arr {
                if let Some(id) = item["id"].as_str().filter(|s| !s.is_empty()) {
                    models.push(CatalogModel {
                        id: id.to_owned(),
                        owned_by: item["owned_by"].as_str().map(str::to_owned),
                    });
                }
            }
        }
        let message = if !models.is_empty() {
            let hit = models.iter().any(|m| m.id == profile.model);
            if hit {
                "已连接，找到指定模型".into()
            } else {
                format!("已连接，返回 {} 个模型", models.len())
            }
        } else {
            "已连接，未提交生成".into()
        };
        Ok(CatalogProbe {
            status: 200,
            message,
            models,
            hint: None,
        })
    });
    let mut cache = probe_cache().lock().unwrap();
    if let Some(notify) = cache.inflight.remove(&key) {
        notify.notify_waiters();
    }
    match &result {
        Ok(_) => {
            cache.backoff.remove(&key);
        }
        Err(err) if err.kind == ErrorKind::Unknown && err.status != Some(401) => {
            let step = cache.backoff.get(&key).map_or(0, |(n, _)| (*n + 1).min(4));
            let delay = (5u64 << step).min(80);
            cache
                .backoff
                .insert(key, (step, Instant::now() + Duration::from_secs(delay)));
        }
        _ => {}
    }
    result
}

pub fn probe(profile: &Profile, temporary_key: Option<&str>) -> Result<String> {
    probe_catalog(profile, temporary_key)
        .map(|p| p.message)
        .map_err(|e| e.message)
}
