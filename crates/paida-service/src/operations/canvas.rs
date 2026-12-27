//! Canvas structure operations shared by MCP, HTTP and native desktop calls.
use paida_core::canvas::{ArrangeMode as CoreArrange, Id, Point};
use paida_core::template::TemplateKind as CoreTemplate;
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ArrangeMode {
    AlignLeft,
    AlignCenterX,
    AlignRight,
    AlignTop,
    AlignCenterY,
    AlignBottom,
    DistributeHorizontal,
    DistributeVertical,
    TidyGrid,
}

impl From<ArrangeMode> for CoreArrange {
    fn from(mode: ArrangeMode) -> Self {
        match mode {
            ArrangeMode::AlignLeft => Self::AlignLeft,
            ArrangeMode::AlignCenterX => Self::AlignCenterX,
            ArrangeMode::AlignRight => Self::AlignRight,
            ArrangeMode::AlignTop => Self::AlignTop,
            ArrangeMode::AlignCenterY => Self::AlignCenterY,
            ArrangeMode::AlignBottom => Self::AlignBottom,
            ArrangeMode::DistributeHorizontal => Self::DistributeHorizontal,
            ArrangeMode::DistributeVertical => Self::DistributeVertical,
            ArrangeMode::TidyGrid => Self::TidyGrid,
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TemplateKind {
    ShotPipeline,
    StoryboardStrip,
    CharacterSheet,
    SceneLighting,
}

impl From<TemplateKind> for CoreTemplate {
    fn from(kind: TemplateKind) -> Self {
        match kind {
            TemplateKind::ShotPipeline => Self::ShotPipeline,
            TemplateKind::StoryboardStrip => Self::StoryboardStrip,
            TemplateKind::CharacterSheet => Self::CharacterSheet,
            TemplateKind::SceneLighting => Self::SceneLighting,
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GroupNodes {
    /// 1 to 200 existing node IDs. Nodes already in another group migrate cleanly.
    pub node_ids: Vec<Id>,
    /// Optional group title, 1 to 64 characters without control characters.
    pub title: Option<String>,
    /// Optional semantic tag color index in 0..5.
    pub color: Option<u8>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GroupUpdate {
    pub group_id: Id,
    pub title: Option<String>,
    /// Optional semantic tag color index in 0..5.
    pub color: Option<u8>,
    /// Set true to clear the group tag color.
    #[serde(default)]
    pub clear_color: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ungroup {
    pub group_id: Id,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CloneNodes {
    /// 1 to 64 existing node IDs. Never accepts file paths.
    pub node_ids: Vec<Id>,
    pub offset: Option<Point>,
    pub anchor: Option<Point>,
    #[serde(default)]
    pub keep_external_inputs: bool,
}

/// Copy from the active canvas to another live canvas in this same project.
/// Node IDs are the only inputs. Filesystem paths and media bytes are forbidden.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CopyToCanvas {
    /// 1–64 distinct nodes, including dependencies if enabled.
    pub node_ids: Vec<Id>,
    pub target_canvas_id: Id,
    /// Explicitly authorize adding missing upstream nodes to this copy.
    #[serde(default)]
    pub include_upstream: bool,
    /// Top-left of the copied selection in target world coordinates.
    pub anchor: Option<Point>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArrangeNodes {
    /// At least 2 nodes for align/tidy, at least 3 nodes for distribute.
    pub node_ids: Vec<Id>,
    pub mode: ArrangeMode,
    /// Optional gap in 8..=240 canvas units (defaults to 32) for tidy_grid.
    pub gap: Option<f32>,
    /// Optional column count in 1..=64 for tidy_grid.
    pub columns: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApplyTemplate {
    pub template: TemplateKind,
    pub anchor: Option<Point>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Reconnect {
    pub old_from: Id,
    pub old_to: Id,
    pub new_from: Id,
    pub new_to: Id,
}
