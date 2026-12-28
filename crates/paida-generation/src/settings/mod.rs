mod catalogue;
mod device;
mod discovery;
mod model;
mod presets;
mod text;
pub use text::{TextAdvanced, TextField, text_recommendation};
mod validate;
mod video;

pub(crate) use catalogue::nonce;
pub use catalogue::{Catalogue, Settings, config_path};
pub(crate) use discovery::parse_catalog_media_entry;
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
pub(crate) use validate::validate_connection;
pub use validate::validate_profile;
pub use video::{VideoOptionSet, VideoProfile, validate_video_combination};

use crate::{Credential, Dimensions, HttpMapping, Result, Workflow};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fmt};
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
pub enum ProviderKind {
    Text,
    Media,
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
    /// All 11 non-chat media capabilities (image, video, independent audio).
    pub const MEDIA: [Self; 11] = [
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
            Self::ReferenceToVideo => "全能参考",
            _ => self.receipt_tag_v1(),
        }
    }

    /// Older imports used the capability's name as the workflow's default
    /// title. Preserve the stored title for fingerprinting and pending jobs.
    pub fn display_workflow_label(self, label: &str) -> &str {
        if self == Self::ReferenceToVideo && label == self.receipt_tag_v1() {
            self.label()
        } else {
            label
        }
    }

    /// Frozen v1 idempotency input. Never change these bytes when updating UI copy.
    pub(crate) fn receipt_tag_v1(self) -> &'static str {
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
    pub fn image(self) -> bool {
        matches!(
            self,
            Self::Image | Self::Edit | Self::Inpaint | Self::Panorama
        )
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
fn header() -> String {
    "Authorization".into()
}

#[derive(Clone)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub driver: Driver,
    pub kind: Option<ProviderKind>,
    pub base_url: String,
    pub model: String,
    pub models: Vec<ModelEntry>,
    pub preset_id: Option<String>,
    pub capabilities: Vec<Capability>,
    pub enabled: bool,
    pub credential: Option<Credential>,
    pub auth_header: String,
    pub http: Option<HttpMapping>,
    pub workflow: Option<Workflow>,
    pub workflows: Vec<crate::flow::WorkflowPreset>,
    pub options: BTreeMap<String, Value>,
    pub size: Option<Dimensions>,
    pub seconds: Option<u32>,
    pub max_references: Option<usize>,
    pub timeout_seconds: u64,
    pub poll_ms: u64,
    pub download_origins: Vec<String>,
    pub plugin: Option<PluginSource>,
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
            kind: None,
            model: String::new(),
            models: vec![],
            preset_id: None,
            capabilities: vec![Capability::Image],
            enabled: true,
            credential: None,
            auth_header: header(),
            http: None,
            workflow: None,
            workflows: vec![],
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

    pub fn effective_kind(&self) -> ProviderKind {
        if let Some(kind) = self.kind {
            return kind;
        }
        if self.driver != Driver::Openai {
            return ProviderKind::Media;
        }
        if !self.models.is_empty() {
            return if self
                .models
                .iter()
                .all(|m| m.modality == ModelModality::Text)
            {
                ProviderKind::Text
            } else {
                ProviderKind::Media
            };
        }
        if self.chat_protocol.is_some()
            || (!self.capabilities.is_empty()
                && self.capabilities.iter().all(|c| *c == Capability::Chat))
        {
            ProviderKind::Text
        } else {
            ProviderKind::Media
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
        if self.empty_connection() {
            return Vec::new();
        }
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
                    m.capabilities.retain(|&c| self.has_route(&m.id, c));
                    if let Some(proto) = override_proto
                        && let Some(tm) = m.text_model.as_mut()
                    {
                        tm.protocol = proto;
                    }
                    m
                })
                .filter(|m| self.workflows.is_empty() || !m.capabilities.is_empty())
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
            .filter(|c| c.picture() && self.has_route(&id, *c))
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
                tela: None,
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
                tela: None,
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
                tela: None,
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
                    || !self.has_route(id, cap)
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
                    || !self.has_route(default_id, cap)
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
    /// endpoints, mappings, raw graphs, or `plugin` source/digest.
    pub fn summary(&self) -> Value {
        // A model with inconsistent current output defaults must not
        // advertise that mode to CLI clients. Selection for old pinned jobs
        // continues to use the saved entry and its original constraints.
        let mut visible = if self.models.is_empty() && self.workflows.is_empty() {
            Vec::new()
        } else {
            self.effective_models()
        };
        if !self.workflows.is_empty() {
            for m in &mut visible {
                if self.has_model_routes(&m.id) {
                    m.capabilities
                        .retain(|&c| self.supports_model_route(&m.id, c));
                }
            }
            visible.retain(|m| !m.capabilities.is_empty());
        }
        let default_model = self.model.trim();
        let default_model_disabled = !default_model.is_empty()
            && (self
                .models
                .iter()
                .any(|m| m.id == default_model && !m.enabled)
                || self.has_model_routes(default_model)
                    && !self
                        .capabilities
                        .iter()
                        .any(|&c| self.supports_model_route(default_model, c)));
        let safe_capabilities: Vec<Capability> = self
            .capabilities
            .iter()
            .copied()
            .filter(|c| {
                self.supports(*c)
                    && (self.workflows.is_empty()
                        || visible
                            .iter()
                            .any(|m| m.enabled && m.capabilities.contains(c)))
            })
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
        if !self.models.is_empty() || !self.workflows.is_empty() {
            let safe_models: Vec<Value> = visible
                .iter()
                .filter(|m| m.enabled)
                .map(|m| {
                    let mut item = json!({
                        "id": m.id,
                        "label": m.display_name(),
                        "modality": m.modality,
                        "capabilities": m.capabilities,
                        "audio_control": m.audio_control,
                    });
                    if self.has_model_routes(&m.id) {
                        item["creation_specs"] =
                            Value::Array(self.creation_summaries(&m.id, &m.capabilities));
                    }
                    if let Some(meta) = &m.text_model {
                        let extra = meta.effective_advanced(m.source, &self.base_url, &m.id);
                        item["text_capabilities"] = json!({
                            "context_window":meta.context_window,
                            "max_output_tokens":meta.max_output_tokens,
                            "supports_tools":meta.supports_tools,
                            "supports_vision":meta.supports_vision,
                            "supports_video":extra.supports_video,
                            "supports_pdf":extra.supports_pdf,
                            "structured_output":extra.structured_output,
                            "native_search":extra.native_search,
                            "mid_system_message":extra.mid_system_message,
                            "reasoning_levels":extra.reasoning_levels,
                        });
                    }
                    item
                })
                .collect();
            obj["models"] = Value::Array(safe_models);
        }
        obj
    }

    /// An editor, the public parameters and the sender must agree about the
    /// chosen model. A sibling's limit is only relevant to the service summary.
    pub fn model_reference_limit(&self, model: &ModelEntry) -> usize {
        if self.driver == Driver::Tela {
            if let Some(mapping) = &model.tela {
                return mapping.limits(self, model)[0];
            }
            return model.max_input_images.or(self.max_references).unwrap_or(8);
        }
        model
            .max_input_images
            .unwrap_or_else(|| self.reference_limit())
    }

    pub fn reference_limit(&self) -> usize {
        if !self.workflows.is_empty() && self.max_references.is_none() {
            use crate::SlotKind::*;
            return self
                .workflows
                .iter()
                .filter(|wf| {
                    self.is_current_route(wf)
                        && self.viable_inputs(wf)
                        && (self.models.is_empty()
                            || self.models.iter().any(|m| m.id == wf.model_id && m.enabled))
                })
                .map(|wf| wf.slot_limit(Image) + wf.slot_limit(First) + wf.slot_limit(Last))
                .max()
                .unwrap_or(1)
                .max(1);
        }
        self.max_references.unwrap_or(match self.driver {
            Driver::Tela => self
                .models
                .iter()
                .filter(|m| m.enabled)
                .map(|m| self.model_reference_limit(m))
                .max()
                .unwrap_or(8)
                .max(1),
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
                    && self.has_route(self.model.trim(), c)
            } else {
                self.models.iter().any(|m| {
                    m.enabled
                        && m.capabilities.contains(&c)
                        && self.has_route(&m.id, c)
                        && discovery::modality_allows_capability(m.modality, c)
                })
            }
    }
}
