//! Portable, per-node creative choices. Service configuration, credentials,
//! the executable graph and local filesystem paths never belong in a shot.
//! These are editable drafts. Even after reload, a draft cannot authorize a job.
use super::{Id, Kind, VideoMode};
use crate::session::Result;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AlternateShot {
    pub prompt: String,
    /// One level only. Opening or copying this draft never binds its
    /// materials to the active shot.
    pub settings: Box<ShotSettings>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ShotSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed: Option<u32>,
    pub video_mode: VideoMode,
    /// An unset legacy selection follows links. Some([]) explicitly selects no pictures.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_reference_ids: Option<Vec<Id>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub video_reference_ids: Vec<Id>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub audio_reference_ids: Vec<Id>,
    /// Preserve vacant positions. A tail must never become a start on reopen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyframes: Option<(Option<Id>, Option<Id>)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub director_sources: Vec<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generate_audio: Option<bool>,
    pub count: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alternate: Option<AlternateShot>,
}

fn safe(value: &str, max: usize) -> bool {
    !value.trim().is_empty()
        && value.len() <= max
        && !value.chars().any(char::is_control)
        && !value.contains("://")
        && !value.starts_with(['/', '\\'])
        && !value.contains("..\\")
        && !value.contains("../")
        && !value.contains(":\\")
}

impl super::Origin {
    /// The first generated take on a new blank node may have been proposed
    /// through the director or an external client. Carry its explicit source
    /// choices back to the editor. Leave user edits and existing drafts alone.
    pub(super) fn initial_video_draft(&self) -> Option<Box<ShotSettings>> {
        let trace = self.workflow.as_ref()?;
        let wf = &trace.plan;
        let request = trace
            .requested
            .clone()
            .unwrap_or_else(|| super::ShotParameters {
                aspect_ratio: wf.aspect_ratio.clone(),
                resolution: wf.resolution.clone(),
                seconds: wf.seconds,
                generate_audio: wf.generate_audio,
                seed: wf.seed,
            });
        let anchored = matches!(
            self.capability,
            crate::generation::Capability::ImageToVideo
                | crate::generation::Capability::FirstLastFrame
        );
        let shot = ShotSettings {
            service_id: Some(self.service_id.clone()),
            model_id: self.model.clone(),
            seed: request.seed,
            video_mode: if anchored {
                VideoMode::FirstLastFrame
            } else {
                VideoMode::Reference
            },
            image_reference_ids: Some(if anchored {
                Vec::new()
            } else {
                self.references.clone()
            }),
            video_reference_ids: trace.video_reference_ids.clone(),
            audio_reference_ids: trace.audio_reference_ids.clone(),
            keyframes: anchored.then(|| {
                (
                    self.references.first().copied(),
                    self.references.get(1).copied(),
                )
            }),
            director_sources: self.text_reference_ids.clone(),
            aspect_ratio: request.aspect_ratio,
            resolution: request.resolution,
            seconds: request.seconds,
            generate_audio: request.generate_audio,
            ..Default::default()
        };
        shot.validate(Kind::Video).ok()?;
        Some(Box::new(shot))
    }
}

impl ShotSettings {
    /// Preserve broken or missing model bindings for repair on another machine.
    /// This is structural validation only. Generation resolves the live model,
    /// allowed parameters, current direct links and exact inputs independently.
    pub fn validate(&self, kind: Kind) -> Result<()> {
        if !matches!(kind, Kind::Image | Kind::Video) {
            return Err("镜头参数只能保存在图片或视频节点上".into());
        }
        if kind != Kind::Video
            && (self.seconds.is_some()
                || self.generate_audio.is_some()
                || self.video_mode != VideoMode::Reference
                || self.keyframes.is_some()
                || !self.video_reference_ids.is_empty()
                || !self.audio_reference_ids.is_empty())
        {
            return Err("图片节点不能保存视频选项".into());
        }
        if let Some(other) = &self.alternate {
            if kind != Kind::Video
                || other.prompt.len() > 32_768
                || other.settings.alternate.is_some()
                || other.settings.video_mode == self.video_mode
            {
                return Err("备用草稿必须是同一视频的另一种模式，请勿嵌套或重复".into());
            }
            other.settings.validate(Kind::Video)?;
        }
        if self.seconds.is_some_and(|s| !(1..=600).contains(&s)) || self.count > 16 {
            return Err("镜头时长或生成数量无效".into());
        }
        for (value, limit) in [
            (&self.service_id, 128),
            (&self.model_id, 512),
            (&self.aspect_ratio, 32),
            (&self.resolution, 64),
        ] {
            if value.as_deref().is_some_and(|v| !safe(v, limit)) {
                return Err("镜头的模型或规格名称无效".into());
            }
        }
        for (ids, limit) in [
            (self.image_reference_ids.as_deref().unwrap_or_default(), 16),
            (self.video_reference_ids.as_slice(), 3),
            (self.audio_reference_ids.as_slice(), 3),
            (self.director_sources.as_slice(), 32),
        ] {
            if ids.len() > limit
                || ids.contains(&0)
                || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
            {
                return Err("镜头素材编号无效、重复或超过数量限制".into());
            }
        }
        if let Some((first, last)) = self.keyframes
            && (first == Some(0) || last == Some(0) || first.is_some() && first == last)
        {
            return Err("请为首帧和尾帧分别选择有效图片".into());
        }
        Ok(())
    }
    pub(crate) fn remap(&mut self, map: &BTreeMap<Id, Id>) {
        if let Some(other) = &mut self.alternate {
            other.prompt = super::mentions::remap(&other.prompt, map);
            other.settings.remap(map);
        }
        let remap = |id: &mut Id| {
            if let Some(mapped) = map.get(id) {
                *id = *mapped;
            }
        };
        for id in self
            .image_reference_ids
            .iter_mut()
            .flatten()
            .chain(&mut self.video_reference_ids)
            .chain(&mut self.audio_reference_ids)
            .chain(&mut self.director_sources)
        {
            remap(id);
        }
        if let Some((first, last)) = &mut self.keyframes {
            for id in first.iter_mut().chain(last.iter_mut()) {
                remap(id);
            }
        }
    }
}
