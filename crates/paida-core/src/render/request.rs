//! Fixed boundary between creative surfaces and generation adapters.
//! Creation surfaces choose an installed model and supply semantic fields.
//! Adapter keys, graph IDs and arbitrary JSON are never accepted as inputs.
use super::{
    Capability, Dimensions, Input, Profile, RequestExtras, Result, generation, normalize_param,
};
use crate::generation::{
    AnchorStrength, LipSyncWindow, MotionGuidance, PerformanceMode, RefImageRole,
    validate_lip_sync_window, validate_negative_prompt,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Standard choices explicitly supplied for this shot. An empty set
/// means "follow the selected model" even when its defaults later change.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShotParameters {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generate_audio: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_strength: Option<AnchorStrength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion_guidance: Option<MotionGuidance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub negative_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_onscreen_text: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shot_scale: Option<String>,
    #[serde(default, skip_serializing_if = "crate::dialogue::is_default_performance_mode")]
    pub performance_mode: Option<PerformanceMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lip_sync_window: Option<LipSyncWindow>,
}

impl From<&super::Options> for ShotParameters {
    fn from(input: &super::Options) -> Self {
        Self {
            aspect_ratio: input.aspect_ratio.clone(),
            resolution: input.resolution.clone(),
            seconds: input.seconds,
            generate_audio: input.generate_audio,
            seed: input.seed,
            anchor_strength: input.anchor_strength,
            motion_guidance: input.motion_guidance,
            negative_prompt: input.negative_prompt.clone(),
            no_onscreen_text: input.no_onscreen_text,
            shot_scale: input.shot_scale.clone(),
            performance_mode: input.performance_mode,
            lip_sync_window: input.lip_sync_window,
        }
    }
}

/// Shared after resolving project IDs (canvas, assistant, MCP) or picking
/// local media (standalone). The connection is supplied separately and
/// cannot be overridden by user-controlled prompt text or media bytes.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreationRequest {
    pub capability: Capability,
    pub prompt: String,
    pub model: Option<String>,
    pub aspect_ratio: Option<String>,
    pub resolution: Option<String>,
    pub generate_audio: Option<bool>,
    pub size: Option<Dimensions>,
    pub seconds: Option<u32>,
    pub seed: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub negative_prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_strength: Option<AnchorStrength>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion_guidance: Option<MotionGuidance>,
    #[serde(default, skip_serializing_if = "crate::dialogue::is_default_performance_mode")]
    pub performance_mode: Option<PerformanceMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lip_sync_window: Option<LipSyncWindow>,
}

/// The ordered stills (including the start in anchor mode) are provided by
/// the caller at dispatch. Never send paths, the source project, or the sound
/// track of a moving reference in place of its explicitly selected audio.
#[derive(Default)]
pub struct CreationMedia {
    pub first_frame: Option<Vec<u8>>,
    pub last_frame: Option<Vec<u8>>,
    pub videos: Vec<Vec<u8>>,
    pub audios: Vec<Vec<u8>>,
    pub image_roles: Vec<RefImageRole>,
}

/// Internal snapshot only. Deliberately has no deserializer or MCP schema.
pub struct PreparedCreation {
    pub request: CreationRequest,
    pub extras: RequestExtras,
    pub workflow: Option<generation::WorkflowPlan>,
}

impl CreationRequest {
    /// Resolve routing, model defaults and fixed values before confirming
    /// charges. This is a local operation and does not contact the service.
    pub fn prepare(
        mut self,
        profile: &Profile,
        image_count: usize,
        media: CreationMedia,
    ) -> Result<PreparedCreation> {
        self.aspect_ratio = normalize_param(self.aspect_ratio.as_deref(), "画幅比例", 32)?;
        self.resolution = normalize_param(self.resolution.as_deref(), "分辨率档位", 64)?;
        self.negative_prompt =
            validate_negative_prompt(self.negative_prompt.as_deref())?.map(str::to_owned);
        if let Some(win) = self.lip_sync_window {
            if self.performance_mode != Some(PerformanceMode::LipSync) {
                return Err("局部口型同步区间仅在「口型同步」模式下有效".into());
            }
            validate_lip_sync_window(win)?;
        }
        // #16 memo: models that support motion guidance (e.g. Tela H3) default
        // reference videos to `Balanced` (0.23mp) so 3D white-model pre-vis
        // never pollutes textures unless the creator explicitly chooses `Full`.
        if self.motion_guidance.is_none() && !media.videos.is_empty() {
            let total_images = image_count
                + usize::from(media.first_frame.is_some())
                + usize::from(media.last_frame.is_some());
            if let Ok(model) = profile.select_model(self.capability, self.model.as_deref())
                && let Ok(Some(spec)) = profile.creation_spec_for_inputs(
                    &model.id,
                    self.capability,
                    total_images,
                    media.videos.len(),
                    media.audios.len(),
                )
                && spec.supports_motion_guidance
            {
                self.motion_guidance = Some(MotionGuidance::Balanced);
            }
        }
        let mut extras = RequestExtras {
            model_override: self.model.clone(),
            aspect_ratio: self.aspect_ratio.clone(),
            resolution: self.resolution.clone(),
            generate_audio: self.generate_audio,
            first_frame: media.first_frame,
            last_frame: media.last_frame,
            videos: media.videos,
            audios: media.audios,
            negative_prompt: self.negative_prompt.clone(),
            anchor_strength: self.anchor_strength,
            motion_guidance: self.motion_guidance,
            image_roles: media.image_roles,
            performance_mode: self.performance_mode,
            lip_sync_window: self.lip_sync_window,
            ..Default::default()
        };
        let mut workflow = generation::resolve_plan(
            profile,
            self.capability,
            image_count,
            self.size,
            self.seconds,
            &extras,
        )?;
        if let Some(plan) = &mut workflow {
            plan.seed = plan.resolve_seed(self.seed)?;
            self.seed = plan.seed;
            self.size = plan.dimensions;
            self.seconds = plan.seconds;
            self.aspect_ratio = plan.aspect_ratio.clone();
            self.resolution = plan.resolution.clone();
            self.generate_audio = plan.generate_audio;
            self.anchor_strength = plan.anchor_strength;
            self.motion_guidance = plan.motion_guidance;
            self.performance_mode = plan.performance_mode;
            self.lip_sync_window = plan.lip_sync_window;
            extras.aspect_ratio = self.aspect_ratio.clone();
            extras.resolution = self.resolution.clone();
            extras.generate_audio = self.generate_audio;
            extras.anchor_strength = self.anchor_strength;
            extras.motion_guidance = self.motion_guidance;
            extras.performance_mode = self.performance_mode;
            extras.lip_sync_window = self.lip_sync_window;
            // The only place a newly prepared shot acquires a routing pin.
            // This value comes from the local, trusted model catalogue.
            extras.flow = Some(plan.selection.clone());
        }
        generation::validate_inputs_with(
            profile,
            self.capability,
            &self.prompt,
            image_count,
            self.size,
            self.seconds,
            Some(&extras),
        )?;
        Ok(PreparedCreation {
            request: self,
            extras,
            workflow,
        })
    }

    pub fn into_input(self, images: Vec<Vec<u8>>) -> Input {
        Input {
            capability: self.capability,
            prompt: self.prompt,
            images,
            mask: None,
            seed: self.seed,
            seconds: self.seconds,
            dimensions: self.size,
        }
    }
}
