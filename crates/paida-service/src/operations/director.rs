//! Request schemas for Director conversation operations and audio player control.
use paida_core::{
    canvas::Id,
    director::{GenerationParameters, SendTurn},
};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DirectorSend {
    pub thread_id: Option<u64>,
    pub service: Option<String>,
    pub model: Option<String>,
    pub prompt: String,
    /// Explicit node IDs from the current project. Audio nodes share safe textual metadata only.
    #[serde(default)]
    pub references: Vec<u64>,
    /// Set true only when read_media is granted and the user explicitly allows sending raw pictures.
    #[serde(default)]
    pub include_images: bool,
    #[serde(default)]
    pub tools: bool,
    /// Optional configured reasoning level. Omit to use the provider default.
    #[serde(default)]
    pub reasoning_level: Option<String>,
    /// Optional for authorized callers. False cancels this turn.
    #[serde(default = "paida_core::render::submit_by_default")]
    pub confirm: bool,
}

impl DirectorSend {
    pub fn into_turn(self) -> SendTurn {
        SendTurn {
            thread_id: self.thread_id,
            service: self.service,
            model: self.model,
            prompt: self.prompt,
            references: self.references,
            include_images: self.include_images,
            tools: self.tools,
            reasoning_level: self.reasoning_level,
            confirm: self.confirm,
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DirectorId {
    pub thread_id: u64,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DirectorDecide {
    pub thread_id: u64,
    pub message_id: u64,
    pub call_id: String,
    /// Approve a canvas edit or reject any proposal. Generation uses its own submit operation.
    pub approve: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DirectorGenerationPlan {
    pub thread_id: u64,
    pub message_id: u64,
    pub call_id: String,
    /// Optional user-selected service from generation_services.
    pub service_id: Option<String>,
    /// Optional model declared on the selected service.
    pub model: Option<String>,
    /// A user-edited prompt for this review. Changing it requires a fresh plan.
    pub prompt: Option<String>,
    /// Omit to keep the proposal's parameters. An object replaces them all,
    /// with missing values reset to service defaults. References and video mode stay fixed.
    pub parameters: Option<GenerationParameters>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DirectorGenerationSubmit {
    pub thread_id: u64,
    pub message_id: u64,
    pub call_id: String,
    /// Exact ID returned by director_generation_plan for this proposal and selection.
    #[schemars(length(min = 1))]
    pub plan_id: String,
    /// Optional for authorized callers. False cancels this submission.
    #[serde(default = "paida_core::render::submit_by_default")]
    pub confirm: bool,
    /// Set false to reject this submission if the provider has no quote.
    #[serde(default = "paida_core::render::submit_by_default")]
    pub accept_unknown_cost: bool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AudioPlayerAction {
    #[default]
    Status,
    Play,
    Pause,
    Stop,
    Seek,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AudioPlayer {
    pub action: AudioPlayerAction,
    pub node_id: Option<Id>,
    pub asset_id: Option<u64>,
    pub seconds: Option<f64>,
    /// Optional segment start offset in milliseconds for line audition (`action = "play"`).
    pub start_ms: Option<u32>,
    /// Optional segment exclusive end offset in milliseconds for line audition (`action = "play"`).
    pub end_ms: Option<u32>,
    /// Apply 300-3400 Hz telephony filter preview during audition (`action = "play"`).
    #[serde(default)]
    pub phone_filter: bool,
}
