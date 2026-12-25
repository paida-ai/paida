//! Request schemas for Director conversation operations and audio player control.
use paida_core::{canvas::Id, director::SendTurn};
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
    /// Set true only after the user approves sending this turn and possible charges.
    #[serde(default)]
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
    /// Explicit human decision. Required on every call (true approves, false rejects).
    pub approve: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AudioPlayerAction {
    Status,
    Play,
    Pause,
    Stop,
    Seek,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AudioPlayer {
    pub action: AudioPlayerAction,
    pub node_id: Option<Id>,
    pub asset_id: Option<u64>,
    pub seconds: Option<f64>,
}
