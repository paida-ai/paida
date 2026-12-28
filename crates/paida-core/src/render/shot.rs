//! Portable, per-node creative choices. Service configuration, credentials,
//! the executable graph and local filesystem paths never belong in a shot.
//! These are editable drafts. Even after reload, a draft cannot authorize a job.
use super::{Id, Kind, VideoMode};
use crate::{
    continuity::MAX_SAFE_ID,
    generation::{
        AnchorStrength, LipSyncWindow, MotionGuidance, PerformanceMode, validate_lip_sync_window,
        validate_negative_prompt,
    },
    session::Result,
};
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
    /// Project-wide continuity lock pack ID. Preserved across canvas copies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continuity_pack_id: Option<Id>,
    /// Start/end anchor adherence strength (`strict` / `balanced` / `loose`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor_strength: Option<AnchorStrength>,
    /// Motion video guidance mode (`balanced` / `semantic_only` / `full`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion_guidance: Option<MotionGuidance>,
    /// Shot-level negative prompt (<= 2048 UTF-8 bytes).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub negative_prompt: Option<String>,
    /// Anti-onscreen-text hygiene toggle (`None` inherits pack or off).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_onscreen_text: Option<bool>,
    /// Shot framing / scale tag (e.g. `近景`, `中景`, `全景`, `特写`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shot_scale: Option<String>,
    /// Dialogue performance & lip-sync mode (ADR 0016, video only).
    #[serde(skip_serializing_if = "crate::dialogue::is_default_performance_mode")]
    pub performance_mode: Option<PerformanceMode>,
    /// Optional local lip-sync window in milliseconds (video + `lip_sync` only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lip_sync_window: Option<LipSyncWindow>,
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
                ..Default::default()
            });
        let anchored = matches!(
            self.capability,
            crate::generation::Capability::ImageToVideo
                | crate::generation::Capability::FirstLastFrame
        );
        let cont = self.continuity.as_deref();
        let pack_set: BTreeSet<Id> = cont
            .map(|c| c.pack_asset_ids.iter().copied().collect())
            .unwrap_or_default();
        let ref_first = (!anchored)
            .then(|| cont.and_then(|c| c.first_frame_id))
            .flatten();
        let ref_last = (!anchored)
            .then(|| cont.and_then(|c| c.last_frame_id))
            .flatten();
        let image_refs = if anchored {
            Vec::new()
        } else {
            self.references
                .iter()
                .copied()
                .filter(|id| {
                    !pack_set.contains(id) && Some(*id) != ref_first && Some(*id) != ref_last
                })
                .collect()
        };
        let keyframes = if anchored {
            Some((
                self.references.first().copied(),
                self.references.get(1).copied(),
            ))
        } else {
            ref_first.map(|f| (Some(f), ref_last))
        };
        let shot = ShotSettings {
            service_id: Some(self.service_id.clone()),
            model_id: self.model.clone(),
            seed: request.seed,
            video_mode: if anchored {
                VideoMode::FirstLastFrame
            } else {
                VideoMode::Reference
            },
            image_reference_ids: Some(image_refs),
            video_reference_ids: trace.video_reference_ids.clone(),
            audio_reference_ids: trace.audio_reference_ids.clone(),
            keyframes,
            director_sources: self.text_reference_ids.clone(),
            aspect_ratio: request.aspect_ratio,
            resolution: request.resolution,
            seconds: request.seconds,
            generate_audio: request.generate_audio,
            continuity_pack_id: cont.and_then(|c| c.pack_id),
            anchor_strength: cont.and_then(|c| c.anchor_strength).or(request.anchor_strength),
            motion_guidance: cont.and_then(|c| c.motion_guidance).or(request.motion_guidance),
            negative_prompt: cont
                .and_then(|c| c.negative_prompt.clone())
                .or(request.negative_prompt),
            no_onscreen_text: cont
                .and_then(|c| c.no_onscreen_text.then_some(true))
                .or(request.no_onscreen_text),
            shot_scale: cont
                .and_then(|c| c.shot_scale.clone())
                .or(request.shot_scale),
            performance_mode: cont
                .and_then(|c| c.performance_mode)
                .or(request.performance_mode),
            lip_sync_window: cont
                .and_then(|c| c.lip_sync_window)
                .or(request.lip_sync_window),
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
                || self.anchor_strength.is_some()
                || self.motion_guidance.is_some()
                || self.performance_mode.is_some()
                || self.lip_sync_window.is_some()
                || !self.video_reference_ids.is_empty()
                || !self.audio_reference_ids.is_empty())
        {
            return Err("图片节点不能保存视频选项".into());
        }
        if let Some(win) = self.lip_sync_window {
            if self.performance_mode != Some(PerformanceMode::LipSync) {
                return Err("局部口型同步区间仅在「口型同步」模式下有效".into());
            }
            validate_lip_sync_window(win)?;
        }
        if let Some(pid) = self.continuity_pack_id
            && (pid == 0 || pid > MAX_SAFE_ID)
        {
            return Err("一致性锁定包编号无效".into());
        }
        validate_negative_prompt(self.negative_prompt.as_deref())?;
        if self.shot_scale.as_deref().is_some_and(|v| !safe(v, 32)) {
            return Err("镜头的景别格式无效".into());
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
