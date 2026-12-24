mod discovery;
mod model;
mod presets;
mod validate;
mod video;

pub use discovery::{
    DiscoveredDurationResolution, DiscoveredMediaModel, DiscoveredModelInfo, DiscoveredVoice,
    ModelDiscoverySummary, expand_duration_resolution_map, merge_discovered_model,
    merge_media_directory, parse_media_directory, preview_discovered_models,
};
pub use model::{
    AudioControl, EditSizeProfile, GenParams, ImageSizeProfile, ModelEntry, ModelModality,
    ModelSource, ReconcileIntent, TextModel, reconcile_params, validate_voice_id,
    validate_voice_selection,
};
pub use presets::{PROVIDER_PRESETS, ProviderPreset, apply_preset};
pub use validate::validate_profile;
pub use video::{VideoOptionSet, VideoProfile, validate_video_combination};

use crate::{Credential, Dimensions, HttpMapping, Result, Workflow};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    fmt, fs,
    io::Write,
    path::{Path, PathBuf},
};
use url::Url;

pub const MAX_PLUGIN_SOURCE_BYTES: usize = 128 * 1024;

/// In-memory JS plugin source pinned by SHA-256 hex digest.
/// Persisted only in local `generation.json`; never exposed via `Debug`,
/// summaries, snapshots, MCP, history, or logs.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginSource {
    pub source: String,
    pub sha256: String,
}

impl fmt::Debug for PluginSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PluginSource")
            .field("source", &"<redacted>")
            .field("source_len", &self.source.len())
            .field("sha256", &self.sha256)
            .finish()
    }
}

impl PluginSource {
    pub fn new(source: String) -> Result<Self> {
        let sha256 = crate::sha256_hex(source.as_bytes());
        let plugin = Self { source, sha256 };
        plugin.validate()?;
        Ok(plugin)
    }

    pub fn validate(&self) -> Result<()> {
        if self.source.is_empty() {
            return Err("插件源码不能为空".into());
        }
        if self.source.len() > MAX_PLUGIN_SOURCE_BYTES {
            return Err("插件源码超过 128 KiB 限制".into());
        }
        if self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("插件摘要需为 64 位小写十六进制 SHA-256".into());
        }
        let actual = crate::sha256_hex(self.source.as_bytes());
        if actual != self.sha256 {
            return Err("插件源码与 SHA-256 摘要不匹配".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Driver {
    Openai,
    Tela,
    Custom,
    Comfyui,
    Plugin,
}
impl Driver {
    pub fn label(self) -> &'static str {
        match self {
            Self::Openai => "OpenAI 兼容",
            Self::Tela => "Tela",
            Self::Custom => "自定义 HTTP",
            Self::Comfyui => "ComfyUI",
            Self::Plugin => "脚本插件",
        }
    }
}

#[derive(
    Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, Ord, PartialOrd, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    Chat,
    Speech,
    Music,
    SoundEffect,
    Image,
    Edit,
    Inpaint,
    Panorama,
    Video,
    ImageToVideo,
    FirstLastFrame,
    ReferenceToVideo,
}
impl Capability {
    /// Original 6 capabilities shipped in 0.1.x examples.
    pub const CORE: [Self; 6] = [
        Self::Image,
        Self::Edit,
        Self::Inpaint,
        Self::Panorama,
        Self::Video,
        Self::ImageToVideo,
    ];
    pub const ALL: [Self; 12] = [
        Self::Chat,
        Self::Speech,
        Self::Music,
        Self::SoundEffect,
        Self::Image,
        Self::Edit,
        Self::Inpaint,
        Self::Panorama,
        Self::Video,
        Self::ImageToVideo,
        Self::FirstLastFrame,
        Self::ReferenceToVideo,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Chat => "文本对话",
            Self::Speech => "语音合成",
            Self::Music => "音乐生成",
            Self::SoundEffect => "音效生成",
            Self::Image => "文生图",
            Self::Edit => "参考图编辑",
            Self::Inpaint => "局部重绘",
            Self::Panorama => "全景扩展",
            Self::Video => "文生视频",
            Self::ImageToVideo => "图生视频",
            Self::FirstLastFrame => "首尾帧视频",
            Self::ReferenceToVideo => "多图参考视频",
        }
    }
    pub fn video(self) -> bool {
        matches!(
            self,
            Self::Video | Self::ImageToVideo | Self::FirstLastFrame | Self::ReferenceToVideo
        )
    }
    /// Independent audio generation capabilities (not video `generate_audio`).
    pub fn audio(self) -> bool {
        matches!(self, Self::Speech | Self::Music | Self::SoundEffect)
    }
    /// Image, image-editing, and video capabilities (excludes chat and audio).
    pub fn picture(self) -> bool {
        matches!(
            self,
            Self::Image
                | Self::Edit
                | Self::Inpaint
                | Self::Panorama
                | Self::Video
                | Self::ImageToVideo
                | Self::FirstLastFrame
                | Self::ReferenceToVideo
        )
    }
    pub fn mask(self) -> bool {
        matches!(self, Self::Inpaint | Self::Panorama)
    }
    pub fn reference(self) -> bool {
        matches!(
            self,
            Self::Edit
                | Self::Inpaint
                | Self::Panorama
                | Self::ImageToVideo
                | Self::FirstLastFrame
                | Self::ReferenceToVideo
        )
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<ModelEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_id: Option<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<PluginSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_protocol: Option<crate::chat::ChatProtocol>,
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
            models: vec![],
            preset_id: None,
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
            plugin: None,
            chat_protocol: None,
        }
    }

    pub fn effective_chat_protocol(&self) -> crate::chat::ChatProtocol {
        if let Some(proto) = self.chat_protocol {
            return proto;
        }
        if let Some(proto) = self
            .models
            .iter()
            .find_map(|m| m.text_model.as_ref().map(|t| t.protocol))
        {
            return proto;
        }
        if self.auth_header.eq_ignore_ascii_case("x-api-key") {
            return crate::chat::ChatProtocol::AnthropicMessages;
        }
        crate::chat::ChatProtocol::ChatCompletions
    }

    pub fn set_chat_protocol(&mut self, proto: crate::chat::ChatProtocol) {
        self.chat_protocol = Some(proto);
        for model in &mut self.models {
            if let Some(tm) = model.text_model.as_mut() {
                tm.protocol = proto;
            }
        }
    }

    pub fn effective_models(&self) -> Vec<ModelEntry> {
        if !self.models.is_empty() {
            let override_proto = (self.driver == Driver::Openai)
                .then_some(self.chat_protocol)
                .flatten();
            return self
                .models
                .iter()
                .filter(|m| m.enabled)
                .cloned()
                .map(|mut m| {
                    if let Some(proto) = override_proto
                        && let Some(tm) = m.text_model.as_mut()
                    {
                        tm.protocol = proto;
                    }
                    m
                })
                .collect();
        }
        if self.model.trim().is_empty() && self.driver == Driver::Openai {
            return Vec::new();
        }
        let id = if !self.model.trim().is_empty() {
            self.model.trim().to_owned()
        } else {
            self.driver.label().to_owned()
        };
        let label = if id.chars().count() <= 80 {
            id.clone()
        } else {
            String::new()
        };
        let chat_caps: Vec<Capability> = self
            .capabilities
            .iter()
            .copied()
            .filter(|&c| c == Capability::Chat)
            .collect();
        let audio_caps: Vec<Capability> = self
            .capabilities
            .iter()
            .copied()
            .filter(|c| c.audio())
            .collect();
        let pic_caps: Vec<Capability> = self
            .capabilities
            .iter()
            .copied()
            .filter(|c| c.picture())
            .collect();
        let mut out = Vec::new();
        if !pic_caps.is_empty() {
            let modality = if pic_caps.iter().all(|c| c.video()) {
                ModelModality::Video
            } else {
                ModelModality::Image
            };
            out.push(ModelEntry {
                id: id.clone(),
                label: label.clone(),
                enabled: true,
                modality,
                source: ModelSource::Manual,
                capabilities: pic_caps,
                audio_control: AudioControl::Unknown,
                aspect_ratios: vec![],
                resolutions: vec![],
                image_profiles: vec![],
                edit_profiles: vec![],
                // A v1 service's `seconds` is only a request default. A closed
                // set of durations must come from the model's own metadata.
                durations: vec![],
                max_input_images: self.max_references,
                max_input_videos: None,
                unlisted: false,
                text_model: None,
                voices: vec![],
                video_profiles: vec![],
            });
        }
        if !chat_caps.is_empty() {
            out.push(ModelEntry {
                id: id.clone(),
                label: label.clone(),
                enabled: true,
                modality: ModelModality::Text,
                source: ModelSource::Manual,
                capabilities: chat_caps,
                audio_control: AudioControl::Unknown,
                aspect_ratios: vec![],
                resolutions: vec![],
                image_profiles: vec![],
                edit_profiles: vec![],
                durations: vec![],
                max_input_images: None,
                max_input_videos: None,
                unlisted: false,
                text_model: Some(TextModel {
                    protocol: self.effective_chat_protocol(),
                    ..TextModel::default()
                }),
                voices: vec![],
                video_profiles: vec![],
            });
        }
        if !audio_caps.is_empty() {
            out.push(ModelEntry {
                id,
                label,
                enabled: true,
                modality: ModelModality::Audio,
                source: ModelSource::Manual,
                capabilities: audio_caps,
                audio_control: AudioControl::Unknown,
                aspect_ratios: vec![],
                resolutions: vec![],
                image_profiles: vec![],
                edit_profiles: vec![],
                durations: vec![],
                max_input_images: None,
                max_input_videos: None,
                unlisted: false,
                text_model: None,
                voices: vec![],
                video_profiles: vec![],
            });
        }
        out
    }

    pub fn find_model(&self, id: &str) -> Option<ModelEntry> {
        self.effective_models().into_iter().find(|m| m.id == id)
    }

    pub fn find_model_for(&self, id: &str, cap: Capability) -> Option<ModelEntry> {
        self.effective_models().into_iter().find(|m| {
            m.id == id
                && m.capabilities.contains(&cap)
                && discovery::modality_allows_capability(m.modality, cap)
        })
    }

    /// Return all effective models that declare `cap` with a compatible modality.
    pub fn models_for(&self, cap: Capability) -> Vec<ModelEntry> {
        self.effective_models()
            .into_iter()
            .filter(|m| {
                m.capabilities.contains(&cap)
                    && discovery::modality_allows_capability(m.modality, cap)
            })
            .collect()
    }

    /// Strictly select a model for `cap` and optional `model_id`.
    /// Rejects disabled services, unsupported capabilities, modality mismatches,
    /// unknown IDs, or ambiguous defaults without silently substituting models.
    pub fn select_model(&self, cap: Capability, model_id: Option<&str>) -> Result<ModelEntry> {
        if !self.enabled {
            return Err(format!("此服务已停用，不支持{}", cap.label()));
        }
        if !self.capabilities.contains(&cap) {
            return Err(format!("此服务不支持{}", cap.label()));
        }
        let requested = model_id.map(str::trim).filter(|s| !s.is_empty());
        if !self.models.is_empty() {
            if let Some(id) = requested {
                let entry = self
                    .models
                    .iter()
                    .find(|m| m.id == id)
                    .ok_or_else(|| format!("所选模型 {id} 未在当前服务声明"))?;
                if !entry.enabled {
                    return Err(format!("所选模型 {id} 已停用"));
                }
                if !entry.capabilities.contains(&cap)
                    || !discovery::modality_allows_capability(entry.modality, cap)
                {
                    return Err(format!(
                        "所选模型 {id}（{}）不支持{}",
                        entry.modality.label(),
                        cap.label()
                    ));
                }
                return Ok(entry.clone());
            }
            let default_id = self.model.trim();
            if !default_id.is_empty() {
                let entry = self
                    .models
                    .iter()
                    .find(|m| m.id == default_id)
                    .ok_or_else(|| {
                        format!("默认模型 {default_id} 未在当前服务模型列表中声明，请显式选择模型")
                    })?;
                if !entry.enabled {
                    return Err(format!(
                        "默认模型 {default_id} 已停用，请启用或显式选择其他模型"
                    ));
                }
                if !entry.capabilities.contains(&cap)
                    || !discovery::modality_allows_capability(entry.modality, cap)
                {
                    return Err(format!(
                        "默认模型 {default_id}（{}）不支持{}，请显式选择模型",
                        entry.modality.label(),
                        cap.label()
                    ));
                }
                return Ok(entry.clone());
            }
            let candidates = self.models_for(cap);
            return match candidates.as_slice() {
                [] => Err(format!("当前服务没有支持{}的模型", cap.label())),
                [only] => Ok(only.clone()),
                _ => Err(format!(
                    "当前服务有多个支持{}的模型，请显式选择模型",
                    cap.label()
                )),
            };
        }
        if self.model.trim().is_empty() && self.driver == Driver::Openai {
            return Err(format!("当前服务尚未添加支持{}的模型", cap.label()));
        }
        if let Some(id) = requested
            && !self.model.trim().is_empty()
            && self.model.trim() != id
        {
            return Err(format!("所选模型 {id} 与当前服务配置不符"));
        }
        let mut entry = self
            .effective_models()
            .into_iter()
            .find(|m| {
                m.capabilities.contains(&cap)
                    && discovery::modality_allows_capability(m.modality, cap)
            })
            .ok_or_else(|| format!("此服务不支持{}", cap.label()))?;
        if let Some(id) = requested {
            entry.id = id.to_owned();
            if entry.label.trim().is_empty() && id.chars().count() <= 80 {
                entry.label = id.to_owned();
            }
        }
        Ok(entry)
    }

    /// Deduplicated union of capabilities across all effective models.
    pub fn capabilities_union(&self) -> Vec<Capability> {
        let mut out = Vec::new();
        for model in self.effective_models() {
            for cap in model.capabilities {
                if !out.contains(&cap) {
                    out.push(cap);
                }
            }
        }
        out
    }

    /// Update `self.capabilities` to the union of declared model capabilities
    /// when `self.models` is non-empty (retains capabilities of disabled models
    /// so re-enabling does not lose declarations or fail validation).
    pub fn sync_capabilities_from_models(&mut self) {
        if !self.models.is_empty() {
            let mut out = Vec::new();
            for model in &self.models {
                for &cap in &model.capabilities {
                    if !out.contains(&cap) {
                        out.push(cap);
                    }
                }
            }
            self.capabilities = out;
        }
    }

    /// Safe allowlisted summary for MCP/snapshots; never includes credentials,
    /// endpoints, mappings, workflows, or `plugin` source/digest.
    pub fn summary(&self) -> Value {
        let default_model = self.model.trim();
        let default_model_disabled = !self.models.is_empty()
            && !default_model.is_empty()
            && self
                .models
                .iter()
                .any(|m| m.id == default_model && !m.enabled);
        let safe_capabilities: Vec<Capability> = self
            .capabilities
            .iter()
            .copied()
            .filter(|c| self.supports(*c))
            .collect();
        let mut obj = json!({
            "service_id": self.id,
            "name": self.name,
            "driver": self.driver,
            "model": if default_model_disabled { "" } else { self.model.as_str() },
            "capabilities": safe_capabilities,
            "max_references": self.reference_limit(),
            "default_size": self.size,
            "default_seconds": self.seconds
        });
        if !self.models.is_empty() {
            let safe_models: Vec<Value> = self
                .models
                .iter()
                .filter(|m| m.enabled)
                .map(|m| {
                    json!({
                        "id": m.id,
                        "label": m.display_name(),
                        "modality": m.modality,
                        "capabilities": m.capabilities,
                        "audio_control": m.audio_control,
                    })
                })
                .collect();
            obj["models"] = Value::Array(safe_models);
        }
        obj
    }

    pub fn reference_limit(&self) -> usize {
        self.max_references.unwrap_or(match self.driver {
            Driver::Tela => 8,
            Driver::Openai
                if !self.capabilities.contains(&Capability::ImageToVideo)
                    || self.capabilities.contains(&Capability::ReferenceToVideo) =>
            {
                8
            }
            Driver::Openai if self.capabilities.contains(&Capability::FirstLastFrame) => 2,
            _ => 1,
        })
    }

    pub fn url(&self) -> Result<Url> {
        validate::endpoint(&self.base_url)
    }

    pub fn supports(&self, c: Capability) -> bool {
        self.enabled
            && self.capabilities.contains(&c)
            && if self.models.is_empty() {
                !(self.driver == Driver::Openai && self.model.trim().is_empty())
            } else {
                self.models.iter().any(|m| {
                    m.enabled
                        && m.capabilities.contains(&c)
                        && discovery::modality_allows_capability(m.modality, c)
                })
            }
    }
}

pub(crate) fn nonce() -> Result<String> {
    let mut buf = [0u8; 16];
    getrandom::fill(&mut buf).map_err(|_| "无法分配标识")?;
    Ok(buf.iter().map(|v| format!("{v:02x}")).collect())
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
    /// Resolve both service and model for `cap` with explicit mismatch errors.
    pub fn resolve_model(
        &self,
        cap: Capability,
        service_id: Option<&str>,
        model_id: Option<&str>,
    ) -> Result<(&Profile, ModelEntry)> {
        if self.issue.is_some() {
            return Err("生成服务配置无效，请在设备上检查".into());
        }
        let profile = if let Some(sid) = service_id.map(str::trim).filter(|s| !s.is_empty()) {
            let found = self
                .profiles()
                .iter()
                .find(|p| p.id == sid)
                .ok_or_else(|| format!("找不到服务 {sid}"))?;
            if !found.enabled {
                return Err(format!("服务 {sid} 已停用，不支持{}", cap.label()));
            }
            if !found.supports(cap) {
                return Err(format!("服务 {sid} 不支持{}", cap.label()));
            }
            found
        } else {
            self.resolve(cap, None)?
        };
        let model = profile.select_model(cap, model_id)?;
        Ok((profile, model))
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
        next.defaults.retain(|cap, v| {
            v != &profile.id || (profile.supports(*cap) && make_default != Some(false))
        });
        if make_default == Some(true) && profile.enabled {
            for cap in &profile.capabilities {
                if profile.supports(*cap) {
                    next.defaults.insert(*cap, profile.id.clone());
                }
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
