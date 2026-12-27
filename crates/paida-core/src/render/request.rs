//! Fixed boundary between creative surfaces and generation adapters.
//! Creation surfaces choose an installed model and supply semantic fields.
//! Adapter keys, graph IDs and arbitrary JSON are never accepted as inputs.
use super::{
    Capability, Dimensions, Input, Profile, RequestExtras, Result, generation, normalize_param,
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
}

impl From<&super::Options> for ShotParameters {
    fn from(input: &super::Options) -> Self {
        Self {
            aspect_ratio: input.aspect_ratio.clone(),
            resolution: input.resolution.clone(),
            seconds: input.seconds,
            generate_audio: input.generate_audio,
            seed: input.seed,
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
}

/// The ordered stills (including the start in anchor mode) are provided by
/// the caller at dispatch. Never send paths, the source project, or the sound
/// track of a moving reference in place of its explicitly selected audio.
#[derive(Default)]
pub struct CreationMedia {
    pub last_frame: Option<Vec<u8>>,
    pub videos: Vec<Vec<u8>>,
    pub audios: Vec<Vec<u8>>,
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
        let mut extras = RequestExtras {
            model_override: self.model.clone(),
            aspect_ratio: self.aspect_ratio.clone(),
            resolution: self.resolution.clone(),
            generate_audio: self.generate_audio,
            last_frame: media.last_frame,
            videos: media.videos,
            audios: media.audios,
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
            extras.aspect_ratio = self.aspect_ratio.clone();
            extras.resolution = self.resolution.clone();
            extras.generate_audio = self.generate_audio;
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
