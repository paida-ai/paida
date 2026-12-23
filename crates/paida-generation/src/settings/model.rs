//! Multi-model metadata and conservative parameter reconciliation.
//! Capabilities come strictly from explicit manual or catalog declarations;
//! never infer write/edit permissions from model name regexes.
use super::Capability;
use crate::{Dimensions, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ModelModality {
    #[default]
    Image,
    Video,
}
impl ModelModality {
    pub fn label(self) -> &'static str {
        match self {
            Self::Image => "图片",
            Self::Video => "视频",
        }
    }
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

/// Only `Toggle` may emit `generate_audio` in outbound requests.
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModelEntry {
    pub id: String,
    #[serde(default)]
    pub label: String,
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
}

impl ModelEntry {
    pub fn display_name(&self) -> &str {
        if self.label.trim().is_empty() {
            &self.id
        } else {
            &self.label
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

    pub fn dimensions_for(&self, ratio: &str, resolution: &str, is_edit: bool) -> Option<Dimensions> {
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
        if let (Some(first), Some(last)) = (self.resolutions.first(), self.resolutions.last()) {
            if first == last {
                tags.push(first.clone());
            } else {
                tags.push(format!("{first}~{last}"));
            }
        }
        if self.modality == ModelModality::Video && !self.durations.is_empty() {
            if let (Some(a), Some(b)) = (self.durations.first(), self.durations.last()) {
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
    if let (Some(r), Some(res)) = (next.aspect_ratio.as_deref(), next.resolution.as_deref())
        && let Some(dims) = meta.dimensions_for(r, res, next.capability == Capability::Edit)
    {
        next.dimensions = Some(dims);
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
    if meta.audio_control != AudioControl::Toggle {
        next.generate_audio = None;
    }
    next
}
