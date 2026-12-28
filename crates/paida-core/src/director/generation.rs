//! Director proposals cannot start jobs. An authorized submit action consumes
//! the short-lived handle of a matching, locally prepared plan.
mod review;
mod submit;

use super::context;
use crate::{
    canvas::{Board, Id, Kind, Node},
    generation::{AnchorStrength, LipSyncWindow, MotionGuidance, PerformanceMode},
    imagery::Operation,
    render::{self, VideoMode},
    session::Result,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeSet, path::Path};

pub(super) use review::Reviews;

pub(super) const TOOL: &str = "propose_generation";

/// Only an operator may choose a service or change the proposed prompt.
/// Any change requires a fresh preflight.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GenerationChoice {
    pub service_id: Option<String>,
    pub model: Option<String>,
    pub prompt: Option<String>,
    /// Omit to retain the proposal. A supplied set replaces the shot parameters,
    /// with omitted members using the provider's defaults.
    pub parameters: Option<GenerationParameters>,
}

pub use crate::render::ShotParameters as GenerationParameters;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GenerationSource {
    pub node_id: Id,
    pub title: String,
    pub kind: String,
    pub label: String,
    pub take_id: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GenerationPreview {
    pub kind: String,
    pub title: String,
    pub prompt: String,
    pub reference_ids: Vec<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_frame_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_frame_id: Option<Id>,
    pub text_reference_ids: Vec<Id>,
    #[serde(default)]
    pub video_reference_ids: Vec<Id>,
    #[serde(default)]
    pub audio_reference_ids: Vec<Id>,
    pub target_node_id: Option<Id>,
    pub target_title: Option<String>,
    pub sources: Vec<GenerationSource>,
    pub video_mode: Option<VideoMode>,
    pub aspect_ratio: Option<String>,
    pub resolution: Option<String>,
    pub seconds: Option<u32>,
    pub generate_audio: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuity_pack_id: Option<Id>,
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
    #[serde(
        default,
        skip_serializing_if = "crate::dialogue::is_default_performance_mode"
    )]
    pub performance_mode: Option<PerformanceMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lip_sync_window: Option<LipSyncWindow>,
}

/// The wire prompt includes linked text. It is available to the native
/// generation controls only. The transport receives IDs and a character count.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GenerationReview {
    pub plan_id: String,
    pub thread_id: Id,
    pub message_id: Id,
    pub call_id: String,
    pub preview: GenerationPreview,
    pub service_name: String,
    pub estimate: render::Estimate,
    pub canvas_id: Id,
    pub revision: u64,
    pub expires_in_secs: u64,
    #[serde(skip)]
    pub wire_prompt: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GenerationSubmission {
    pub task_id: Id,
    pub node_id: Id,
    pub status: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Intent {
    kind: String,
    title: String,
    prompt: String,
    reference_ids: Vec<Id>,
    #[serde(default)]
    first_frame_id: Option<Id>,
    #[serde(default)]
    last_frame_id: Option<Id>,
    #[serde(default)]
    text_reference_ids: Vec<Id>,
    #[serde(default)]
    video_reference_ids: Vec<Id>,
    #[serde(default)]
    audio_reference_ids: Vec<Id>,
    target_node_id: Option<Id>,
    video_mode: Option<VideoMode>,
    aspect_ratio: Option<String>,
    resolution: Option<String>,
    seconds: Option<u32>,
    generate_audio: Option<bool>,
    #[serde(default)]
    continuity_pack_id: Option<Id>,
    #[serde(default)]
    anchor_strength: Option<AnchorStrength>,
    #[serde(default)]
    motion_guidance: Option<MotionGuidance>,
    #[serde(default)]
    negative_prompt: Option<String>,
    #[serde(default)]
    no_onscreen_text: Option<bool>,
    #[serde(default)]
    shot_scale: Option<String>,
    #[serde(default)]
    performance_mode: Option<PerformanceMode>,
    #[serde(default)]
    lip_sync_window: Option<LipSyncWindow>,
}

impl Intent {
    pub(super) fn parse(value: &Value) -> Result<Self> {
        crate::director_step::validate_generation_args(value)
            .map_err(|_| "生成提案的参数、引用顺序或数量不符合要求")?;
        serde_json::from_value(value.clone()).map_err(|_| "无法读取生成提案".into())
    }

    fn is_visual_ref(&self, id: Id) -> bool {
        self.reference_ids.contains(&id)
            || self.first_frame_id == Some(id)
            || self.last_frame_id == Some(id)
    }

    fn inputs(&self) -> impl Iterator<Item = Id> + '_ {
        self.reference_ids
            .iter()
            .copied()
            .chain(self.first_frame_id)
            .chain(self.last_frame_id)
            .chain(self.video_reference_ids.iter().copied())
            .chain(self.audio_reference_ids.iter().copied())
            .chain(self.text_reference_ids.iter().copied())
    }

    pub(super) fn check_scope(&self, refs: &BTreeSet<Id>) -> Result<()> {
        for id in self.inputs().chain(self.target_node_id) {
            if !refs.contains(&id) {
                return Err(format!("生成提案使用了未在本轮显式引用的节点 {id}"));
            }
        }
        Ok(())
    }

    fn media_kind(&self) -> Kind {
        if self.kind == "image" {
            Kind::Image
        } else {
            Kind::Video
        }
    }

    pub(super) fn preview(&self, board: &Board, root: &Path) -> Result<GenerationPreview> {
        let target = self
            .target_node_id
            .map(|id| {
                let node = board.get(id).ok_or("找不到指定的回填节点")?;
                if node.kind != self.media_kind() || node.camera().is_some() {
                    return Err("回填节点与提案的生成类型不匹配");
                }
                Ok(context::sanitize_ref_title(&node.title))
            })
            .transpose()?;
        if let Some(pid) = self.continuity_pack_id
            && !board.continuity_packs.contains_key(&pid)
        {
            return Err(format!("找不到一致性锁定包 {pid}"));
        }
        let mut sources = Vec::new();
        let mut seen = BTreeSet::new();
        for id in self.inputs() {
            if !seen.insert(id) {
                continue;
            }
            let node = board
                .get(id)
                .ok_or_else(|| format!("参考节点 {id} 已不存在"))?;
            let label = if self.first_frame_id == Some(id) {
                let _ = visual_label(node)
                    .ok_or_else(|| format!("节点 {id} 没有可作为起幅锚点的图片或封面"))?;
                "起幅锚点"
            } else if self.last_frame_id == Some(id) {
                let _ = visual_label(node)
                    .ok_or_else(|| format!("节点 {id} 没有可作为收幅锚点的图片或封面"))?;
                "收幅锚点"
            } else if self.reference_ids.contains(&id) {
                let base = visual_label(node)
                    .ok_or_else(|| format!("节点 {id} 没有可发送的图片或封面"))?;
                if node.kind == Kind::Video && is_stage_clip(board, root, node) {
                    "3D 预演主候选封面"
                } else {
                    base
                }
            } else if self.video_reference_ids.contains(&id) {
                if node.kind != Kind::Video || node.roll.main().is_none() {
                    return Err(format!("节点 {id} 没有可发送的主候选视频"));
                }
                "视频主候选画面（无声）"
            } else if self.audio_reference_ids.contains(&id) {
                if node.kind != Kind::Audio || node.audio.is_none() {
                    return Err(format!("节点 {id} 没有可发送的音频"));
                }
                "参考音频（完整声音）"
            } else if node.kind == Kind::Text && !node.prompt.trim().is_empty() {
                "文本正文"
            } else {
                return Err(format!("节点 {id} 不是有正文的文本节点"));
            };
            sources.push(GenerationSource {
                node_id: id,
                title: context::sanitize_ref_title(&node.title),
                kind: context::kind_str(node.kind)?.into(),
                label: label.into(),
                take_id: node.roll.main().map(|c| c.id),
            });
        }
        Ok(GenerationPreview {
            kind: self.kind.clone(),
            title: self.title.clone(),
            prompt: self.prompt.clone(),
            reference_ids: self.reference_ids.clone(),
            first_frame_id: self.first_frame_id,
            last_frame_id: self.last_frame_id,
            text_reference_ids: self.text_reference_ids.clone(),
            video_reference_ids: self.video_reference_ids.clone(),
            audio_reference_ids: self.audio_reference_ids.clone(),
            seed: None,
            target_node_id: self.target_node_id,
            target_title: target,
            sources,
            video_mode: self.video_mode,
            aspect_ratio: self.aspect_ratio.clone(),
            resolution: self.resolution.clone(),
            seconds: self.seconds,
            generate_audio: self.generate_audio,
            continuity_pack_id: self.continuity_pack_id,
            anchor_strength: self.anchor_strength,
            motion_guidance: self.motion_guidance,
            negative_prompt: self.negative_prompt.clone(),
            no_onscreen_text: self.no_onscreen_text,
            shot_scale: self.shot_scale.clone(),
            performance_mode: self.performance_mode,
            lip_sync_window: self.lip_sync_window,
        })
    }

    pub(super) fn validate_destination(&self, board: &Board) -> Result<()> {
        if let Some(id) = self.target_node_id {
            let target = board.get(id).ok_or("找不到指定的回填节点")?;
            if target.kind != self.media_kind() || target.camera().is_some() {
                return Err("回填节点类型无效".into());
            }
            if target.kind == Kind::Image && target.image.is_some() {
                return Err("图片只能回填到空图片节点，请改为新建结果".into());
            }
            for source in self.inputs() {
                if !board.has_link(source, id) && !board.can_connect(source, id) {
                    return Err("引用与回填节点之间会产生循环，请另选目标".into());
                }
            }
        }
        Ok(())
    }
}

/// A captured picture already carries a durable recipe. Never infer an
/// association from user-editable titles or from the latest selected stage.
pub(super) fn visual_label(node: &Node) -> Option<&'static str> {
    match node.kind {
        Kind::Image if node.image.is_some() => {
            if let Some(recipe) = node.recipe.as_ref()
                && matches!(recipe.operation, Operation::StageShot { .. })
                && node.image.as_ref() == Some(&recipe.source)
            {
                if recipe
                    .source
                    .file_name()?
                    .to_string_lossy()
                    .starts_with("stage-depth-")
                {
                    return Some("3D 深度图");
                }
                return Some("3D 机位照片");
            }
            Some("参考图")
        }
        Kind::Stage3D if node.stage.as_ref()?.poster.is_some() => Some("3D 片场封面"),
        Kind::Video if node.roll.main().is_some() => Some("视频主候选封面"),
        _ => None,
    }
}

fn is_stage_clip(board: &Board, root: &Path, node: &Node) -> bool {
    let Some(take) = node.roll.main() else {
        return false;
    };
    board
        .inputs(node.id)
        .into_iter()
        .filter_map(|id| board.get(id)?.stage.as_ref())
        .any(|stage| {
            crate::stage::load_stage_history_file(root, &stage.stage_id).is_ok_and(|items| {
                items.iter().any(|item| {
                    item.kind == crate::stage3d::StageHistoryKind::Video && item.file == take.file
                })
            })
        })
}
