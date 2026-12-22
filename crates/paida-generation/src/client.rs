use super::{Capability, Driver, Input, Observer, Profile, Progress, Result, check_stop};
use reqwest::{
    Client, Method, RequestBuilder, StatusCode,
    header::{HeaderName, HeaderValue},
};
use serde_json::Value;
use std::{
    cell::RefCell,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::time::{sleep, timeout};
use url::Url;
use zeroize::Zeroizing;

pub(crate) const META_LIMIT: usize = 8 * 1024 * 1024;
const IMAGE_LIMIT: usize = 96 * 1024 * 1024;
const VIDEO_LIMIT: usize = 384 * 1024 * 1024;
pub(crate) enum Reply {
    Json(Value),
    Bytes(Vec<u8>),
}
pub(crate) struct Wire<'a> {
    pub p: &'a Profile,
    client: Client,
    base: Url,
    auth: Option<(HeaderName, HeaderValue)>,
    id: RefCell<Option<String>>,
    observer: &'a Observer<'a>,
    video: bool,
}

impl<'a> Wire<'a> {
    fn new(
        p: &'a Profile,
        video: bool,
        observer: &'a Observer<'a>,
        override_secret: Option<&str>,
    ) -> Result<Self> {
        let base = p.url()?;
        let secret = if let Some(s) = override_secret {
            Some(Zeroizing::new(s.to_owned()))
        } else {
            p.credential.as_ref().map(|r| r.read()).transpose()?
        };
        let auth = if let Some(s) = secret {
            if s.trim().is_empty() || s.len() > 16384 || s.trim().contains(['\r', '\n']) {
                return Err("无效的服务凭据".into());
            }
            if base.scheme() == "http"
                && !matches!(base.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
            {
                return Err("带密钥的服务须使用 HTTPS 或本机回环地址".into());
            }
            let header =
                HeaderName::from_bytes(p.auth_header.as_bytes()).map_err(|_| "无效的凭据请求头")?;
            let v = if header == reqwest::header::AUTHORIZATION {
                format!("Bearer {}", s.trim())
            } else {
                s.trim().to_owned()
            };
            let v = Zeroizing::new(v);
            let mut value = HeaderValue::from_str(&v).map_err(|_| "密钥格式无效")?;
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
            .map_err(|_| "网络客户端初始化失败")?;
        Ok(Self {
            p,
            base,
            client,
            auth,
            id: RefCell::new(None),
            observer,
            video,
        })
    }
    pub fn note(&self, stage: &'static str, percent: Option<u8>) {
        (self.observer)(Progress {
            stage,
            percent: percent.map(|n| n.min(100)),
            external_id: self.id.borrow().clone(),
        });
    }
    pub fn accepted(&self, id: String) -> Result<String> {
        let reflected_secret = self.auth.as_ref().is_some_and(|(_, value)| {
            value.to_str().is_ok_and(|raw| {
                let key = raw.strip_prefix("Bearer ").unwrap_or(raw);
                id == key || (key.len() >= 6 && id.contains(key))
            })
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
        self.note("服务已接收", Some(0));
        Ok(id)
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
        let mut r = self.client.request(method, url);
        if same && let Some((k, v)) = &self.auth {
            r = r.header(k, v);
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
            return read(r, self.media_limit()).await;
        }
        Err("下载重定向次数过多".into())
    }
    pub async fn metadata(&self, b: RequestBuilder) -> Result<Value> {
        let r = b
            .send()
            .await
            .map_err(|_| "查询服务失败，请检查连接。不会自动重复提交")?;
        let data = read(r, META_LIMIT).await?;
        serde_json::from_slice(&data).map_err(|_| "无法解析服务返回的 JSON".into())
    }
    pub async fn response(&self, b: RequestBuilder) -> Result<Reply> {
        let r = b
            .send()
            .await
            .map_err(|_| "服务连接中断，提交状态不明，请先核对外部任务")?;
        let is_json = r
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|s| s.to_str().ok())
            .is_some_and(|s| s.contains("json"));
        let data = read(r, self.media_limit() * 4 / 3 + 4096).await?;
        if is_json
            || matches!(
                data.iter().copied().find(|c| !c.is_ascii_whitespace()),
                Some(b'{' | b'[')
            )
        {
            return serde_json::from_slice(&data)
                .map(Reply::Json)
                .map_err(|_| "服务响应无法解析".into());
        }
        if data.len() > self.media_limit() {
            return Err("返回素材超出大小限制".into());
        }
        Ok(Reply::Bytes(data))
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
            // Tela's DELETE also removes completed content. Never delete a result that
            // might have completed between polling and a local stop.
            Driver::Tela | Driver::Openai => return,
        };
        if let Ok(r) = r {
            let _ = timeout(Duration::from_secs(3), r.send()).await;
        }
    }
}
async fn read(mut r: reqwest::Response, limit: usize) -> Result<Vec<u8>> {
    let status = r.status();
    if !status.is_success() {
        let detail = match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => "请检查生成服务的授权",
            StatusCode::TOO_MANY_REQUESTS => "服务繁忙或额度不足",
            StatusCode::NOT_FOUND => "请检查接口路径、模型或任务编号",
            StatusCode::PAYLOAD_TOO_LARGE => "请求的素材过大",
            _ => "服务未完成请求，请检查服务端状态与参数",
        };
        return Err(format!("HTTP {} · {}", status.as_u16(), detail));
    }
    if r.content_length().is_some_and(|n| n > limit as u64) {
        return Err("服务响应超出大小限制".into());
    }
    let mut bytes = Vec::new();
    while let Some(data) = r.chunk().await.map_err(|_| "读取外部服务结果失败")? {
        if bytes.len().saturating_add(data.len()) > limit {
            return Err("服务响应超出大小限制".into());
        }
        bytes.extend_from_slice(&data);
    }
    if bytes.is_empty() {
        return Err("生成服务返回空内容".into());
    }
    Ok(bytes)
}
fn event_loop() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "无法启动服务请求线程".into())
}

/// Called on a worker. No busy polling on the view or project owner.
pub fn generate(
    profile: &Profile,
    input: Input,
    stop: &AtomicBool,
    observer: &Observer<'_>,
) -> Result<Vec<u8>> {
    check_stop(stop)?;
    super::validate_profile(profile)?;
    super::validate_inputs(
        profile,
        input.capability,
        &input.prompt,
        input.images.len(),
        input.dimensions,
        input.seconds,
    )?;
    if input.capability.mask() != input.mask.is_some() {
        return Err("蒙版与操作类型不符".into());
    }
    if input.images.iter().map(Vec::len).sum::<usize>() + input.mask.as_ref().map_or(0, Vec::len)
        > 96 * 1024 * 1024
    {
        return Err("参考素材总大小超过 96 MiB".into());
    }
    event_loop()?.block_on(async{
        let wire=Wire::new(profile,input.capability.video(),observer,None)?;
        check_stop(stop)?;
        wire.note("提交到生成服务",None);
        let run=async{
            match profile.driver{
                Driver::Comfyui=>super::comfy::execute(&wire,&input).await,
                Driver::Custom=>super::custom::execute(&wire,&input).await,
                Driver::Openai|Driver::Tela=>super::compatible::execute(&wire,&input).await
            }
        };
        let cancelled=async{while !stop.load(Ordering::Acquire){sleep(Duration::from_millis(70)).await}};
        let result=tokio::select!{
            biased;
            _=cancelled=>{wire.cancel().await;return Err("停止等待，外部任务是否已取消请在对应服务核对".into())},
            value=timeout(Duration::from_secs(profile.timeout_seconds),run)=>value.map_err(|_|"生成请求超时，请核对外部任务，避免重复计费")?,
        }?;
        check_stop(stop)?;
        wire.note(if input.capability==Capability::Panorama{"合成全景"}else{"核对生成结果"},Some(98));
        Ok(result)
    })
}

pub fn probe(profile: &Profile, temporary_key: Option<&str>) -> Result<String> {
    super::validate_profile(profile)?;
    event_loop()?.block_on(async {
        let wire = Wire::new(profile, false, &|_| {}, temporary_key)?;
        let path = match profile.driver {
            Driver::Openai | Driver::Tela => "/v1/models",
            Driver::Comfyui => "/system_stats",
            Driver::Custom => profile
                .http
                .as_ref()
                .and_then(|s| s.check_path.as_deref())
                .ok_or("映射未设置 check_path，配置检查通过，未发送网络请求")?,
        };
        let res = timeout(Duration::from_secs(12), wire.metadata(wire.get(path)?))
            .await
            .map_err(|_| "连接测试超时")??;
        if let Some(models) = res.get("data").and_then(Value::as_array) {
            let hit = models.iter().any(|v| v["id"] == profile.model);
            return Ok(if hit {
                "已连接，找到指定模型".into()
            } else {
                format!("已连接，返回 {} 个模型", models.len())
            });
        }
        Ok("已连接，未提交生成".into())
    })
}
