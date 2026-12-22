use super::{Credential, Dimensions, HttpMapping, Result, Workflow};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Driver {
    Openai,
    Tela,
    Custom,
    Comfyui,
}
impl Driver {
    pub fn label(self) -> &'static str {
        match self {
            Self::Openai => "OpenAI 兼容",
            Self::Tela => "Tela",
            Self::Custom => "自定义 HTTP",
            Self::Comfyui => "ComfyUI",
        }
    }
}
#[derive(
    Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, Ord, PartialOrd, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    Image,
    Edit,
    Inpaint,
    Panorama,
    Video,
    ImageToVideo,
}
impl Capability {
    pub const ALL: [Self; 6] = [
        Self::Image,
        Self::Edit,
        Self::Inpaint,
        Self::Panorama,
        Self::Video,
        Self::ImageToVideo,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Image => "文生图",
            Self::Edit => "参考图编辑",
            Self::Inpaint => "局部重绘",
            Self::Panorama => "全景扩展",
            Self::Video => "文生视频",
            Self::ImageToVideo => "图生视频",
        }
    }
    pub fn video(self) -> bool {
        matches!(self, Self::Video | Self::ImageToVideo)
    }
    pub fn mask(self) -> bool {
        matches!(self, Self::Inpaint | Self::Panorama)
    }
    pub fn reference(self) -> bool {
        !matches!(self, Self::Video | Self::Image)
    }
}
fn yes() -> bool {
    true
}
fn timeout() -> u64 {
    1200
}
fn poll() -> u64 {
    1500
}
fn version() -> u32 {
    1
}
fn header() -> String {
    "Authorization".into()
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub driver: Driver,
    pub base_url: String,
    #[serde(default)]
    pub model: String,
    pub capabilities: Vec<Capability>,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<Credential>,
    #[serde(default = "header")]
    pub auth_header: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub http: Option<HttpMapping>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<Workflow>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Dimensions>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_references: Option<usize>,
    #[serde(default = "timeout")]
    pub timeout_seconds: u64,
    #[serde(default = "poll")]
    pub poll_ms: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub download_origins: Vec<String>,
}
impl Profile {
    pub fn new(driver: Driver, id: String) -> Self {
        Self {
            id,
            name: String::new(),
            base_url: match driver {
                Driver::Comfyui => "http://127.0.0.1:8188/api",
                Driver::Tela => "http://127.0.0.1:8765",
                _ => "",
            }
            .into(),
            driver,
            model: String::new(),
            capabilities: vec![Capability::Image],
            enabled: true,
            credential: None,
            auth_header: header(),
            http: None,
            workflow: None,
            options: BTreeMap::new(),
            size: None,
            seconds: None,
            max_references: None,
            timeout_seconds: timeout(),
            poll_ms: poll(),
            download_origins: vec![],
        }
    }
    pub fn summary(&self) -> Value {
        json!({"service_id":self.id,"name":self.name,"driver":self.driver,"model":self.model,
            "capabilities":self.capabilities,"max_references":self.reference_limit(),
            "default_size":self.size,"default_seconds":self.seconds})
    }
    pub fn reference_limit(&self) -> usize {
        self.max_references.unwrap_or(match self.driver {
            Driver::Tela => 8,
            Driver::Openai if !self.capabilities.contains(&Capability::ImageToVideo) => 8,
            _ => 1,
        })
    }
    pub fn url(&self) -> Result<Url> {
        endpoint(&self.base_url)
    }
    pub fn supports(&self, c: Capability) -> bool {
        self.enabled && self.capabilities.contains(&c)
    }
}

pub(crate) fn nonce() -> Result<String> {
    let mut buf = [0u8; 16];
    getrandom::fill(&mut buf).map_err(|_| "无法分配标识")?;
    Ok(buf.iter().map(|v| format!("{v:02x}")).collect())
}
fn endpoint(raw: &str) -> Result<Url> {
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
    Ok(url)
}
/// Only device configuration controls routing. Even result downloads must
/// stay on the same origin or an explicitly approved HTTPS origin.
pub fn validate_profile(p: &Profile) -> Result<()> {
    if p.id.is_empty()
        || p.id.len() > 64
        || !p
            .id
            .bytes()
            .all(|v| v.is_ascii_alphanumeric() || b"._-".contains(&v))
    {
        return Err("服务编号需为 1 至 64 位字母、数字、点、下划线或横线".into());
    }
    if p.name.trim().is_empty()
        || p.name.chars().count() > 64
        || p.model.len() > 256
        || p.name.contains(['\n', '\r'])
        || p.model.contains(['\n', '\r'])
    {
        return Err("请填写有效的服务名称和模型标识".into());
    }
    let url = p.url()?;
    if let Some(ref credential) = p.credential {
        credential.validate()?;
        if url.scheme() == "http"
            && !matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
        {
            return Err("带密钥的服务须使用 HTTPS 或本机回环地址".into());
        }
    }
    let h = p.auth_header.to_ascii_lowercase();
    if !matches!(h.as_str(), "authorization" | "api-key") && !h.starts_with("x-")
        || reqwest::header::HeaderName::from_bytes(h.as_bytes()).is_err()
    {
        return Err("凭据请求头仅支持 Authorization、api-key 或 X- 前缀".into());
    }
    if !(1..=3600).contains(&p.timeout_seconds)
        || !(50..=60000).contains(&p.poll_ms)
        || !(1..=16).contains(&p.reference_limit())
    {
        return Err("请检查超时、轮询间隔和参考图数量上限".into());
    }
    if let Some(v) = p.size {
        v.checked()?;
    }
    if p.seconds.is_some_and(|v| !(1..=600).contains(&v)) {
        return Err("视频时长超出允许范围".into());
    }
    if p.capabilities.is_empty()
        || p.capabilities.iter().collect::<HashSet<_>>().len() != p.capabilities.len()
    {
        return Err("至少选择一项能力，且不能重复".into());
    }
    if p.capabilities.contains(&Capability::Panorama)
        && let Some(size) = p.size
        && (!(256..=8192).contains(&size.width) || size.width != size.height * 2)
    {
        return Err("全景服务需要 2∶1 画幅，宽度 256 到 8192 像素".into());
    }
    if p.options.keys().any(|v| {
        matches!(
            v.to_ascii_lowercase().as_str(),
            "prompt"
                | "model"
                | "image"
                | "mask"
                | "inpaint_mask"
                | "image[]"
                | "ref"
                | "input_reference"
                | "refs"
                | "n"
                | "api_key"
                | "token"
                | "authorization"
                | "password"
                | "stream"
        )
    }) {
        return Err("扩展参数不能覆盖提示词、模型、输入素材、鉴权或输出数量".into());
    }
    for origin in &p.download_origins {
        let u = endpoint(origin)?;
        if u.scheme() != "https" || u.path() != "/" {
            return Err("附加下载来源只能填完整的 HTTPS 来源，不含路径".into());
        }
    }
    match p.driver {
        Driver::Openai if p.model.trim().is_empty() => return Err("请填写模型标识".into()),
        Driver::Openai
            if p.capabilities.contains(&Capability::ImageToVideo) && p.reference_limit() != 1 =>
        {
            return Err("OpenAI 兼容视频一次只能发送一张首帧".into());
        }
        Driver::Comfyui => p
            .workflow
            .as_ref()
            .ok_or("请导入 ComfyUI API 格式工作流")?
            .validate(p)?,
        Driver::Custom => p
            .http
            .as_ref()
            .ok_or("请为自定义接口设置请求映射")?
            .validate(p)?,
        _ => {}
    }
    Ok(())
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    #[serde(default = "version")]
    pub version: u32,
    #[serde(default)]
    pub services: Vec<Profile>,
    #[serde(default)]
    pub defaults: BTreeMap<Capability, String>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            services: vec![],
            defaults: BTreeMap::new(),
        }
    }
}
impl Settings {
    pub fn validate(&self) -> Result<()> {
        if self.version != 1 || self.services.len() > 128 {
            return Err("配置版本不兼容或超过 128 个服务".into());
        }
        let mut ids = HashSet::new();
        for p in &self.services {
            validate_profile(p).map_err(|e| format!("服务 {} · {e}", p.id))?;
            if !ids.insert(&p.id) {
                return Err("服务编号重复".into());
            }
        }
        for (cap, id) in &self.defaults {
            if !self
                .services
                .iter()
                .any(|p| p.id == *id && p.supports(*cap))
            {
                return Err(format!("{}的默认服务无效", cap.label()));
            }
        }
        Ok(())
    }
}
pub fn config_path() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("PAIDA_GENERATION_CONFIG") {
        let p = PathBuf::from(path);
        return p
            .is_absolute()
            .then_some(p)
            .ok_or_else(|| "PAIDA_GENERATION_CONFIG 需要绝对路径".into());
    }
    #[cfg(target_os = "windows")]
    let dir = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let dir =
        std::env::var_os("HOME").map(|s| PathBuf::from(s).join("Library/Application Support"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|s| PathBuf::from(s).join(".config")));
    Ok(dir
        .ok_or("找不到系统配置目录")?
        .join("Paida")
        .join("generation.json"))
}
#[derive(Clone, Default)]
pub struct Catalogue {
    settings: Settings,
    pub issue: Option<String>,
    pub managed: bool,
}
impl Catalogue {
    pub fn read() -> Self {
        let managed = std::env::var_os("PAIDA_GENERATION_CONFIG").is_some();
        let load = || {
            let p = config_path()?;
            if !p.exists() && !managed {
                return Ok(Self::default());
            }
            Self::from_path(&p, managed)
        };
        load().unwrap_or_else(|message| Self {
            managed,
            issue: Some(message),
            ..Default::default()
        })
    }
    pub fn from_path(file: &Path, managed: bool) -> Result<Self> {
        let md = fs::metadata(file).map_err(|_| "服务设置文件不可读")?;
        if !md.is_file() || md.len() > 8 * 1024 * 1024 {
            return Err("服务配置不是普通文件或超过 8 MiB".into());
        }
        let bytes = fs::read(file).map_err(|_| "读取服务设置失败")?;
        let settings = serde_json::from_slice(&bytes).map_err(|e| {
            format!(
                "服务配置无效，请检查第 {} 行和第 {} 列",
                e.line(),
                e.column()
            )
        })?;
        let mut c = Self::new(settings)?;
        c.managed = managed;
        Ok(c)
    }
    pub fn new(settings: Settings) -> Result<Self> {
        settings.validate()?;
        Ok(Self {
            settings,
            ..Default::default()
        })
    }
    pub fn profiles(&self) -> &[Profile] {
        &self.settings.services
    }
    pub fn resolve(&self, cap: Capability, id: Option<&str>) -> Result<&Profile> {
        if self.issue.is_some() {
            return Err("生成服务配置无效，请在设备上检查".into());
        }
        let wanted = id.or_else(|| self.settings.defaults.get(&cap).map(String::as_str));
        self.profiles()
            .iter()
            .find(|p| p.supports(cap) && wanted.is_none_or(|v| p.id == v))
            .ok_or_else(|| {
                format!(
                    "没有可用的{}服务，请检查服务配置或切换生成方式",
                    cap.label()
                )
            })
    }
    pub fn summaries(&self) -> Vec<Value> {
        self.profiles()
            .iter()
            .filter(|v| v.enabled)
            .map(Profile::summary)
            .collect()
    }
    pub fn default_ids(&self) -> BTreeMap<Capability, String> {
        Capability::ALL
            .into_iter()
            .filter_map(|cap| Some((cap, self.resolve(cap, None).ok()?.id.clone())))
            .collect()
    }
    fn writable(&self) -> Result<()> {
        if self.managed {
            return Err("服务由部署配置管理，无法在桌面修改".into());
        }
        if self.issue.is_some() {
            return Err("请先修复服务设置文件，再保存修改".into());
        }
        Ok(())
    }
    pub fn save(
        &mut self,
        mut profile: Profile,
        new_key: Option<&str>,
        make_default: Option<bool>,
    ) -> Result<()> {
        self.writable()?;
        let mut next = self.settings.clone();
        let index = next.services.iter().position(|p| p.id == profile.id);
        let old = index.and_then(|i| next.services[i].credential.clone());
        if let Some(i) = index
            && next.services[i].base_url != profile.base_url
            && old.is_some()
            && old == profile.credential
            && new_key.is_none()
        {
            return Err("更改服务地址后请重新指定凭据".into());
        }
        if let Some(key) = new_key {
            profile.credential = Some(Credential::create(key)?);
        }
        let updated = profile.credential.clone();
        // Editing a name or credential must not downgrade a provider that
        // is explicitly preferred for just a subset of its capabilities.
        next.defaults.retain(|cap, v| {
            v != &profile.id || (profile.supports(*cap) && make_default != Some(false))
        });
        if make_default == Some(true) && profile.enabled {
            for cap in &profile.capabilities {
                next.defaults.insert(*cap, profile.id.clone());
            }
        }
        if let Some(i) = index {
            next.services[i] = profile;
        } else {
            next.services.push(profile);
        }
        if let Err(err) = self.commit(next) {
            if new_key.is_some()
                && let Some(cred) = updated
            {
                let _ = cred.remove();
            }
            return Err(err);
        }
        self.remove_unused(old)
    }
    pub fn remove(&mut self, id: &str) -> Result<()> {
        self.writable()?;
        let mut next = self.settings.clone();
        let i = next
            .services
            .iter()
            .position(|p| p.id == id)
            .ok_or("找不到服务")?;
        let old = next.services.remove(i).credential;
        next.defaults.retain(|_, v| v != id);
        self.commit(next)?;
        self.remove_unused(old)
    }
    fn remove_unused(&self, old: Option<Credential>) -> Result<()> {
        if let Some(cred) = old
            && !self
                .profiles()
                .iter()
                .any(|p| p.credential.as_ref() == Some(&cred))
        {
            cred.remove()?;
        }
        Ok(())
    }
    fn commit(&mut self, next: Settings) -> Result<()> {
        next.validate()?;
        let path = config_path()?;
        let dir = path.parent().ok_or("配置路径无效")?;
        fs::create_dir_all(dir).map_err(|_| "无法创建服务设置目录")?;
        let temp = dir.join(format!("generation-{}.tmp", nonce()?));
        let raw = serde_json::to_vec_pretty(&next).map_err(|_| "服务设置无法序列化")?;
        if raw.len() > 8 * 1024 * 1024 {
            return Err("服务设置总大小超过 8 MiB".into());
        }
        let mut builder = fs::OpenOptions::new();
        builder.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            builder.mode(0o600);
        }
        let result = builder
            .open(&temp)
            .and_then(|mut file| {
                file.write_all(&raw)?;
                file.sync_all()
            })
            .and_then(|_| fs::rename(&temp, &path));
        if result.is_err() {
            let _ = fs::remove_file(temp);
            return Err("无法写入服务设置，原配置保留".into());
        }
        self.settings = next;
        Ok(())
    }
}
