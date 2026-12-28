//! Multi-model metadata and conservative parameter reconciliation.
//! Capabilities come strictly from explicit manual or catalog declarations;
//! never infer write/edit permissions from model name regexes.
use super::{
    Capability, VideoProfile, discovery::modality_allows_capability, video::ratios_for_profiles,
};
use crate::{Dimensions, Result, chat::ChatProtocol};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ModelModality {
    Text,
    Audio,
    #[default]
    Image,
    Video,
}
impl ModelModality {
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "文本",
            Self::Audio => "音频",
            Self::Image => "图片",
            Self::Video => "视频",
        }
    }
    pub fn is_picture(self) -> bool {
        matches!(self, Self::Image | Self::Video)
    }
}

fn default_chat_protocol() -> ChatProtocol {
    ChatProtocol::ChatCompletions
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextModel {
    #[serde(default = "default_chat_protocol")]
    pub protocol: ChatProtocol,
    #[serde(default)]
    pub supports_vision: bool,
    #[serde(default)]
    pub supports_tools: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub advanced: Option<super::TextAdvanced>,
}

impl Default for TextModel {
    fn default() -> Self {
        Self {
            protocol: ChatProtocol::ChatCompletions,
            supports_vision: false,
            supports_tools: false,
            context_window: None,
            max_output_tokens: None,
            advanced: None,
        }
    }
}

impl TextModel {
    pub fn validate(&self) -> Result<()> {
        if self.context_window == Some(0) {
            return Err("上下文窗口大小需大于 0".into());
        }
        if self.max_output_tokens == Some(0) {
            return Err("最大输出 token 数需大于 0".into());
        }
        if let (Some(ctx), Some(max_out)) = (self.context_window, self.max_output_tokens)
            && u64::from(max_out) > ctx
        {
            return Err("最大输出 token 数不能超过上下文窗口".into());
        }
        if let Some(extra) = &self.advanced {
            extra.resolve(self.protocol, None)?;
        }
        Ok(())
    }
}

/// Validate a voice identifier used by independent audio models.
pub fn validate_voice_id(voice: &str) -> Result<()> {
    let trimmed = voice.trim();
    if trimmed.is_empty()
        || trimmed != voice
        || voice.len() > 128
        || voice.chars().any(char::is_control)
        || voice.contains("..")
        || voice.contains("://")
    {
        return Err("音色编号无效，需为 1 至 128 字节且不含控制字符或路径跳转".into());
    }
    Ok(())
}

/// Validate an optional voice selection against a specific audio model.
/// Rejects video/image/text models so independent audio stays separate from
/// video `generate_audio`.
pub fn validate_voice_selection(model: &ModelEntry, voice: Option<&str>) -> Result<()> {
    if !model.capabilities.iter().any(|c| c.audio()) {
        return Err("仅独立音频模型支持选择音色".into());
    }
    if let Some(id) = voice {
        validate_voice_id(id)?;
        if !model.voices.is_empty() && !model.voices.iter().any(|known| known == id) {
            return Err(format!("所选模型不支持音色 {id}"));
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ModelSource {
    #[default]
    Manual,
    Catalog,
}
impl ModelSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => "手动声明",
            Self::Catalog => "目录拉取",
        }
    }
}

/// Only `Toggle` may emit `generate_audio` in outbound video requests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AudioControl {
    Toggle,
    AlwaysOn,
    Unsupported,
    #[default]
    Unknown,
}
impl AudioControl {
    pub fn label(self) -> &'static str {
        match self {
            Self::Toggle => "可切换音频",
            Self::AlwaysOn => "始终带音频",
            Self::Unsupported => "不支持音频",
            Self::Unknown => "未知",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImageSizeProfile {
    pub ratio: String,
    pub resolution: String,
    pub dimensions: Dimensions,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditSizeProfile {
    pub ratio: String,
    pub resolution: String,
    pub dimensions: Dimensions,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_inputs: Option<usize>,
}

fn default_enabled() -> bool {
    true
}

fn is_enabled(v: &bool) -> bool {
    *v
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelEntry {
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_enabled", skip_serializing_if = "is_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub modality: ModelModality,
    #[serde(default)]
    pub source: ModelSource,
    #[serde(default)]
    pub capabilities: Vec<Capability>,
    #[serde(default)]
    pub audio_control: AudioControl,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aspect_ratios: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resolutions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub image_profiles: Vec<ImageSizeProfile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edit_profiles: Vec<EditSizeProfile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub durations: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_input_images: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_input_videos: Option<usize>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unlisted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_model: Option<TextModel>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub voices: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub video_profiles: Vec<VideoProfile>,
    /// Optional per-model HTTP translation policy, local to a Tela provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tela: Option<crate::TelaModel>,
}

impl ModelEntry {
    /// Construct a minimal valid model with the strictest default capability
    /// for its modality and no false-positive extra permissions.
    pub fn new(id: String, modality: ModelModality) -> Self {
        let (capabilities, text_model) = match modality {
            ModelModality::Text => (vec![Capability::Chat], Some(TextModel::default())),
            ModelModality::Audio => (vec![Capability::Speech], None),
            ModelModality::Image => (vec![Capability::Image], None),
            ModelModality::Video => (vec![Capability::Video], None),
        };
        Self {
            id,
            label: String::new(),
            enabled: true,
            modality,
            source: ModelSource::Manual,
            capabilities,
            audio_control: AudioControl::Unknown,
            aspect_ratios: vec![],
            resolutions: vec![],
            image_profiles: vec![],
            edit_profiles: vec![],
            durations: vec![],
            max_input_images: None,
            max_input_videos: None,
            unlisted: false,
            text_model,
            voices: vec![],
            video_profiles: vec![],
            tela: None,
        }
    }

    pub fn display_name(&self) -> &str {
        if self.label.trim().is_empty() {
            &self.id
        } else {
            &self.label
        }
    }

    pub fn supports_image(&self) -> bool {
        self.modality.is_picture() && self.capabilities.iter().any(|c| c.image())
    }

    pub fn supports_video(&self) -> bool {
        self.modality.is_picture() && self.capabilities.iter().any(|c| c.video())
    }

    /// Media modality pill labels derived from declared capabilities
    /// (e.g. `["图片", "视频"]` for unified image+video models).
    pub fn media_modality_labels(&self) -> Vec<&'static str> {
        match self.modality {
            ModelModality::Text => Vec::new(),
            ModelModality::Audio => vec!["音频"],
            ModelModality::Image | ModelModality::Video => {
                let mut out = Vec::with_capacity(2);
                if self.capabilities.iter().any(|c| c.image()) {
                    out.push("图片");
                }
                if self.capabilities.iter().any(|c| c.video()) {
                    out.push("视频");
                }
                if out.is_empty() {
                    out.push(self.modality.label());
                }
                out
            }
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self.id.trim().is_empty()
            || self.id.len() > 256
            || self.id.contains(['\n', '\r'])
            || self.label.chars().count() > 80
            || self.label.contains(['\n', '\r'])
        {
            return Err("模型编号或名称无效".into());
        }
        if self.capabilities.is_empty()
            || self.capabilities.iter().collect::<HashSet<_>>().len() != self.capabilities.len()
        {
            return Err(format!("模型 {} 需至少声明一项不重复的能力", self.id));
        }
        for &cap in &self.capabilities {
            if !modality_allows_capability(self.modality, cap) {
                return Err(format!(
                    "模型 {}（{}）不能声明{}能力",
                    self.id,
                    self.modality.label(),
                    cap.label()
                ));
            }
        }
        if let Some(tela) = &self.tela {
            tela.validate(self)?;
        }
        let has_image = self.capabilities.iter().any(|c| c.image());
        let has_video = self.capabilities.iter().any(|c| c.video());
        if let Some(ref tm) = self.text_model {
            if self.modality != ModelModality::Text {
                return Err(format!("模型 {} 非文本模型，不能配置文本协议参数", self.id));
            }
            tm.validate()?;
        }
        if !self.voices.is_empty() {
            if self.modality != ModelModality::Audio {
                return Err(format!("模型 {} 非独立音频模型，不能配置音色列表", self.id));
            }
            let mut seen_voices = HashSet::new();
            for voice in &self.voices {
                validate_voice_id(voice)?;
                if !seen_voices.insert(voice.as_str()) {
                    return Err(format!("模型 {} 音色编号 {voice} 重复", self.id));
                }
            }
        }
        if !self.video_profiles.is_empty() {
            if !has_video {
                return Err(format!(
                    "模型 {} 未声明视频能力，不能配置视频规格表",
                    self.id
                ));
            }
            for vp in &self.video_profiles {
                vp.validate()?;
            }
        }
        let allows_audio_durations = self.modality == ModelModality::Audio
            && self
                .capabilities
                .iter()
                .any(|c| matches!(c, Capability::SoundEffect | Capability::Music));
        if self.modality == ModelModality::Text || self.modality == ModelModality::Audio {
            if !self.image_profiles.is_empty()
                || !self.edit_profiles.is_empty()
                || (!self.durations.is_empty() && !allows_audio_durations)
                || self.audio_control == AudioControl::Toggle
            {
                return Err(format!(
                    "模型 {}（{}）不能配置画面规格、不适用的时长或视频音频开关",
                    self.id,
                    self.modality.label()
                ));
            }
            if !self.aspect_ratios.is_empty() || !self.resolutions.is_empty() {
                return Err(format!(
                    "模型 {}（{}）不能配置画面比例或分辨率列表",
                    self.id,
                    self.modality.label()
                ));
            }
        } else if !has_image && (!self.image_profiles.is_empty() || !self.edit_profiles.is_empty())
        {
            return Err(format!(
                "模型 {} 未声明图片能力，不能配置图片尺寸规格表",
                self.id
            ));
        } else if !has_video && self.audio_control == AudioControl::Toggle {
            return Err(format!("非视频模型 {} 不能启用视频音频开关", self.id));
        }
        for p in &self.image_profiles {
            p.dimensions.checked()?;
        }
        for p in &self.edit_profiles {
            p.dimensions.checked()?;
            if p.max_inputs.is_some_and(|n| n > 16) {
                return Err("模型编辑输入上限不可超过 16".into());
            }
        }
        if self.durations.iter().any(|&s| !(1..=600).contains(&s)) {
            return Err("模型支持时长需在 1 到 600 秒之间".into());
        }
        if self.max_input_images.is_some_and(|n| n > 16)
            || self.max_input_videos.is_some_and(|n| n > 8)
        {
            return Err("模型输入素材上限超出允许范围".into());
        }
        Ok(())
    }

    pub fn dimensions_for(
        &self,
        ratio: &str,
        resolution: &str,
        is_edit: bool,
    ) -> Option<Dimensions> {
        if is_edit
            && let Some(hit) = self
                .edit_profiles
                .iter()
                .find(|p| p.ratio == ratio && p.resolution == resolution)
        {
            return Some(hit.dimensions);
        }
        self.image_profiles
            .iter()
            .find(|p| p.ratio == ratio && p.resolution == resolution)
            .map(|p| p.dimensions)
            .or_else(|| {
                self.edit_profiles
                    .iter()
                    .find(|p| p.ratio == ratio && p.resolution == resolution)
                    .map(|p| p.dimensions)
            })
    }

    /// Build a compact chip summary for the model picker UI.
    pub fn chip_tags(&self) -> Vec<String> {
        let mut tags = Vec::new();
        match self.modality {
            ModelModality::Text => {
                if let Some(ref tm) = self.text_model {
                    if tm.supports_vision {
                        tags.push("视觉".into());
                    }
                    if tm.supports_tools {
                        tags.push("工具".into());
                    }
                    if let Some(extra) = &tm.advanced {
                        for (value, tag) in [
                            (extra.supports_video, "视频输入"),
                            (extra.supports_pdf, "PDF"),
                            (extra.structured_output, "结构化输出"),
                            (extra.native_search, "原生联网搜索"),
                            (extra.mid_system_message, "对话中系统消息"),
                        ] {
                            if value {
                                tags.push(tag.into());
                            }
                        }
                        if !extra.reasoning_levels.is_empty() {
                            tags.push(format!("{} 档推理", extra.reasoning_levels.len()));
                        }
                    }
                }
            }
            ModelModality::Audio => {
                if !self.voices.is_empty() {
                    tags.push(format!("{} 音色", self.voices.len()));
                }
            }
            ModelModality::Image | ModelModality::Video => {
                let res_list = if !self.video_profiles.is_empty() && self.resolutions.is_empty() {
                    self.legal_video_resolutions(None)
                } else {
                    self.resolutions.clone()
                };
                if let (Some(first), Some(last)) = (res_list.first(), res_list.last()) {
                    tags.push(if first == last {
                        first.clone()
                    } else {
                        format!("{first}~{last}")
                    });
                }
                if self.supports_video() {
                    let dur_list = self.legal_video_durations();
                    if let (Some(a), Some(b)) = (dur_list.first(), dur_list.last()) {
                        tags.push(if a == b {
                            format!("{a}s")
                        } else {
                            format!("{a}~{b}s")
                        });
                    }
                }
                if self.audio_control == AudioControl::Toggle {
                    tags.push("音频开关".into());
                } else if self.audio_control == AudioControl::AlwaysOn {
                    tags.push("含音频".into());
                }
            }
        }
        if self.unlisted {
            tags.push("不在目录".into());
        }
        tags
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReconcileIntent {
    Select,
    Restore,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenParams {
    pub capability: Capability,
    pub aspect_ratio: Option<String>,
    pub resolution: Option<String>,
    pub dimensions: Option<Dimensions>,
    pub seconds: Option<u32>,
    pub generate_audio: Option<bool>,
    pub count: u32,
}

impl GenParams {
    pub fn image_default() -> Self {
        Self {
            capability: Capability::Image,
            aspect_ratio: Some("1:1".into()),
            resolution: None,
            dimensions: None,
            seconds: None,
            generate_audio: None,
            count: 1,
        }
    }
    pub fn video_default() -> Self {
        Self {
            capability: Capability::Video,
            aspect_ratio: Some("16:9".into()),
            resolution: None,
            dimensions: None,
            seconds: Some(5),
            generate_audio: None,
            count: 1,
        }
    }
}

/// Converge parameters only on explicit model selection. Restoring historical
/// entries or canvas nodes preserves the original parameters verbatim.
pub fn reconcile_params(
    current: &GenParams,
    meta: &ModelEntry,
    intent: ReconcileIntent,
) -> GenParams {
    if intent == ReconcileIntent::Restore {
        return current.clone();
    }
    let mut next = current.clone();
    next.count = next.count.clamp(1, 8);
    if !meta.capabilities.is_empty() && !meta.capabilities.contains(&next.capability) {
        next.capability = meta.capabilities[0];
    }
    if !next.capability.picture() {
        next.aspect_ratio = None;
        next.resolution = None;
        next.dimensions = None;
        next.seconds = None;
        next.generate_audio = None;
        return next;
    }
    if next.capability.video() && !meta.video_profiles.is_empty() {
        let durations = meta.legal_video_durations();
        if !next.seconds.is_some_and(|s| durations.contains(&s)) {
            next.seconds = durations.first().copied();
        }
        let resolutions = meta.legal_video_resolutions(next.seconds);
        if !next
            .resolution
            .as_deref()
            .is_some_and(|r| resolutions.iter().any(|x| x == r))
        {
            next.resolution = resolutions.first().cloned();
        }
        let (ratios, matched, unconstrained) =
            ratios_for_profiles(meta, next.seconds, next.resolution.as_deref());
        if matched
            && !unconstrained
            && !ratios.is_empty()
            && !next
                .aspect_ratio
                .as_deref()
                .is_some_and(|r| ratios.iter().any(|x| x == r))
        {
            next.aspect_ratio = ratios.first().cloned();
        }
    } else {
        if !meta.aspect_ratios.is_empty() {
            let keep = next
                .aspect_ratio
                .as_deref()
                .is_some_and(|r| meta.aspect_ratios.iter().any(|x| x == r));
            if !keep {
                next.aspect_ratio = Some(meta.aspect_ratios[0].clone());
            }
        }
        if !meta.resolutions.is_empty() {
            let keep = next
                .resolution
                .as_deref()
                .is_some_and(|r| meta.resolutions.iter().any(|x| x == r));
            if !keep {
                next.resolution = Some(meta.resolutions[0].clone());
            }
        }
        if next.capability.video() {
            if !meta.durations.is_empty() {
                let keep = next.seconds.is_some_and(|s| meta.durations.contains(&s));
                if !keep {
                    next.seconds = Some(meta.durations[0]);
                }
            }
        } else {
            next.seconds = None;
        }
    }
    if let (Some(r), Some(res)) = (next.aspect_ratio.as_deref(), next.resolution.as_deref())
        && let Some(dims) = meta.dimensions_for(r, res, next.capability == Capability::Edit)
    {
        next.dimensions = Some(dims);
    }
    if !next.capability.video() || meta.audio_control != AudioControl::Toggle {
        next.generate_audio = None;
    }
    next
}
