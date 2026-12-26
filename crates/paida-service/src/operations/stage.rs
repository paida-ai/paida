//! Schema definitions for 3D Director Stage MCP/HTTP and native bridge operations.
use paida_core::{
    canvas::{Id, Point},
    stage3d::StageOp,
};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StageCreate {
    pub position: Point,
    pub title: Option<String>,
    /// Optional starter template: "blank", "dialogue", or "office".
    pub template: Option<String>,
    /// Copy an existing stage from this project to the active canvas. Excludes template.
    pub source_node_id: Option<Id>,
    /// Existing reference nodes to connect as inputs to the new 3D Director Stage node.
    #[serde(default)]
    pub inputs: Vec<Id>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StageApply {
    pub node_id: Id,
    pub ops: Vec<StageOp>,
    /// Must stay false unless the user explicitly approves overwriting Measured room/prop geometry.
    #[serde(default)]
    pub override_measured: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StageImportModel {
    /// Display name for the shared 3D asset in `library/models/`.
    pub name: String,
    /// Binary `.glb` content encoded as base64 without a data URI prefix (at most 16 MiB decoded via wire).
    pub data_base64: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StageSnapshotRestore {
    pub node_id: Id,
    pub snapshot_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StageCapture {
    pub node_id: Id,
    pub camera_id: Option<String>,
    /// Capture every camera in the stage into linked Image nodes in one transaction.
    #[serde(default)]
    pub all_cameras: bool,
    #[serde(default)]
    pub frame: u32,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Also emit grayscale depth maps alongside color shots.
    #[serde(default)]
    pub include_depth: bool,
    #[serde(default)]
    pub show_labels: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StageRenderVideo {
    pub node_id: Id,
    pub camera_id: Option<String>,
    /// Follow the timeline's storyboard ShotCutTrack when non-empty.
    #[serde(default)]
    pub use_shot_cuts: bool,
    pub start_frame: Option<u32>,
    pub end_frame: Option<u32>,
    pub fps: Option<u32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Optional existing Video node to append the rendered take to instead of creating a new node.
    pub target_video_node: Option<Id>,
}

#[derive(Debug, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StageViewportAction {
    Open,
    Close,
    ViewMode,
    Select,
    Focus,
    Seek,
    Play,
    Pause,
    Status,
}

#[derive(Debug, Deserialize, JsonSchema, Clone)]
#[serde(deny_unknown_fields)]
pub struct StageViewport {
    pub action: StageViewportAction,
    pub node_id: Option<Id>,
    /// View mode string: "director3d", "camera", or "plan2d".
    pub view_mode: Option<String>,
    pub entity_id: Option<String>,
    pub frame: Option<u32>,
}
