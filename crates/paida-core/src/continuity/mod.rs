//! Portable cross-shot asset cards, variant lineage, stage anchors, and
//! project-level continuity packs. Credentials, service URLs, and host paths
//! never enter these project records.
mod ops;
pub(crate) mod summary;

pub use ops::{
    ContinuityPackCreate, ContinuityPackUpdate, PackAssetHealth, PackHealth, VariantCreate,
};

use crate::{
    canvas::{AssetRole, Id, Kind},
    dialogue::DialogueDelivery,
    generation::{
        AnchorStrength, LipSyncWindow, MotionGuidance, PerformanceMode, RefImageRole,
        validate_lip_sync_window, validate_negative_prompt,
    },
    session::Result,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// `Number.MAX_SAFE_INTEGER` (2^53 - 1) so IDs round-trip cleanly across JSON/JS.
pub(crate) const MAX_SAFE_ID: Id = 9_007_199_254_740_991;
pub const MAX_PACK_CHARACTERS: usize = 4;
pub const MAX_PACK_PROPS: usize = 4;
pub const MAX_TRAITS: usize = 8;
pub const MAX_STYLE_CONSTRAINTS: usize = 8;

/// Spatial and framing anchor captured from a `Kind::Stage3D` node (A2/A4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StageAnchor {
    pub stage_node_id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shot_scale: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framing_note: Option<String>,
}

impl StageAnchor {
    pub fn validate(&self) -> Result<()> {
        if self.stage_node_id == 0 || self.stage_node_id > MAX_SAFE_ID {
            return Err("片场锚点节点编号无效".into());
        }
        if let Some(snap) = &self.snapshot_id
            && !crate::stage::is_safe_stage_id(snap)
        {
            return Err("片场锚点快照编号无效".into());
        }
        if let Some(cam) = &self.camera_id {
            validate_safe_line(cam, "机位编号", 64)?;
        }
        if let Some(scale) = &self.shot_scale {
            validate_safe_line(scale, "景别", 32)?;
        }
        if let Some(note) = &self.framing_note {
            validate_safe_line(note, "构图说明", 160)?;
        }
        Ok(())
    }

    pub(crate) fn remap_copy(&mut self, map: &BTreeMap<Id, Id>) {
        if let Some(&mapped) = map.get(&self.stage_node_id) {
            self.stage_node_id = mapped;
        }
    }
}

/// Structured identity and variant lineage card attached to a Character,
/// Scene, or Prop image node (A7).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AssetCard {
    /// Stable subject identifier shared across variants (e.g. `char-linlan`).
    pub subject_key: String,
    /// Optional mother card node ID; `None` for the base card itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_node_id: Option<Id>,
    /// Variant display label (e.g. `红外套 · 第二集`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant_label: Option<String>,
    /// Immutable cross-shot traits (up to 8 entries, each <= 128 UTF-8 bytes).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub locked_traits: Vec<String>,
    /// Variant-specific traits (up to 8 entries, each <= 128 UTF-8 bytes).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub variable_traits: Vec<String>,
    /// Optional reference voice audio node ID for cross-episode character voice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_node_id: Option<Id>,
    /// Optional human-readable voice profile note (Character cards only, <= 64 bytes).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_label: Option<String>,
    /// Optional default delivery style (e.g. `phone_line` for off-screen callers).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_default_delivery: Option<DialogueDelivery>,
    /// Optional sanitized TTS voice preset label (never stores URLs or secrets, <= 64 bytes).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_tts_preset: Option<String>,
    /// Optional bound 3D stage anchor for scene/character framing continuity.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage_anchor: Option<StageAnchor>,
}

impl AssetCard {
    pub fn validate(&self, kind: Kind, role: AssetRole, self_id: Id) -> Result<()> {
        if kind != Kind::Image
            || !matches!(role, AssetRole::Character | AssetRole::Scene | AssetRole::Prop)
        {
            return Err("资产卡仅适用于角色、场景或道具图片节点".into());
        }
        validate_safe_line(&self.subject_key, "主体标识", 64)?;
        if let Some(base) = self.base_node_id
            && (base == 0 || base > MAX_SAFE_ID || base == self_id)
        {
            return Err("变体母节点编号无效".into());
        }
        if let Some(label) = &self.variant_label {
            validate_safe_line(label, "变体标签", 64)?;
        }
        validate_trait_list(&self.locked_traits, "锁定特征", MAX_TRAITS, 128)?;
        validate_trait_list(&self.variable_traits, "变体特征", MAX_TRAITS, 128)?;
        if let Some(voice) = self.voice_node_id {
            if role != AssetRole::Character {
                return Err("参考声线节点仅适用于角色资产卡".into());
            }
            if voice == 0 || voice > MAX_SAFE_ID || voice == self_id {
                return Err("角色声线节点编号无效".into());
            }
        }
        if let Some(label) = &self.voice_label {
            if role != AssetRole::Character {
                return Err("声线说明仅适用于角色资产卡".into());
            }
            validate_safe_line(label, "声线说明", 64)?;
        }
        if self.voice_default_delivery.is_some() && role != AssetRole::Character {
            return Err("默认发声形态仅适用于角色资产卡".into());
        }
        if let Some(preset) = &self.voice_tts_preset {
            if role != AssetRole::Character {
                return Err("声线音色标签仅适用于角色资产卡".into());
            }
            validate_safe_line(preset, "声线音色标签", 64)?;
        }
        if let Some(anchor) = &self.stage_anchor {
            anchor.validate()?;
        }
        Ok(())
    }

    pub(crate) fn remap_copy(&mut self, map: &BTreeMap<Id, Id>) {
        if let Some(base) = &mut self.base_node_id
            && let Some(&mapped) = map.get(base)
        {
            *base = mapped;
        }
        if let Some(voice) = &mut self.voice_node_id
            && let Some(&mapped) = map.get(voice)
        {
            *voice = mapped;
        }
        if let Some(anchor) = &mut self.stage_anchor {
            anchor.remap_copy(map);
        }
    }
}

/// Project-wide cross-canvas consistency lock pack stored on `Board`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContinuityPack {
    pub id: Id,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub character_node_ids: Vec<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_node_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prop_node_ids: Vec<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage_anchor: Option<StageAnchor>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub style_constraints: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub negative_prompt: Option<String>,
    #[serde(default)]
    pub no_onscreen_text: bool,
}

impl ContinuityPack {
    pub fn validate(&self) -> Result<()> {
        if self.id == 0 || self.id > MAX_SAFE_ID {
            return Err("一致性锁定包编号无效".into());
        }
        validate_pack_name(&self.name)?;
        validate_id_list(&self.character_node_ids, "角色资产", MAX_PACK_CHARACTERS)?;
        if let Some(scene) = self.scene_node_id
            && (scene == 0 || scene > MAX_SAFE_ID)
        {
            return Err("场景资产编号无效".into());
        }
        validate_id_list(&self.prop_node_ids, "道具资产", MAX_PACK_PROPS)?;
        if let Some(anchor) = &self.stage_anchor {
            anchor.validate()?;
        }
        validate_trait_list(
            &self.style_constraints,
            "跨镜光色与画风约束",
            MAX_STYLE_CONSTRAINTS,
            160,
        )?;
        validate_negative_prompt(self.negative_prompt.as_deref())?;
        Ok(())
    }

    /// Deterministic deduplicated upload order:
    /// `character_node_ids` -> `scene_node_id` -> `prop_node_ids`.
    pub fn ordered_assets(&self) -> Vec<(Id, RefImageRole)> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for &id in &self.character_node_ids {
            if seen.insert(id) {
                out.push((id, RefImageRole::Character));
            }
        }
        if let Some(id) = self.scene_node_id
            && seen.insert(id)
        {
            out.push((id, RefImageRole::Scene));
        }
        for &id in &self.prop_node_ids {
            if seen.insert(id) {
                out.push((id, RefImageRole::Prop));
            }
        }
        out
    }
}

/// Immutable continuity provenance written on `Origin.continuity`.
/// Later edits to a `ContinuityPack` never rewrite historical takes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ContinuityTrace {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pack_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pack_name: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pack_asset_ids: Vec<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_frame_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_frame_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor_strength: Option<AnchorStrength>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion_guidance: Option<MotionGuidance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shot_scale: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_onscreen_text: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub negative_prompt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage_snapshot_id: Option<String>,
    #[serde(skip_serializing_if = "crate::dialogue::is_default_performance_mode")]
    pub performance_mode: Option<PerformanceMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lip_sync_window: Option<LipSyncWindow>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dialogue_line_ids: Vec<Id>,
}

impl ContinuityTrace {
    pub fn is_empty(&self) -> bool {
        self.pack_id.is_none()
            && self.pack_name.is_none()
            && self.pack_asset_ids.is_empty()
            && self.first_frame_id.is_none()
            && self.last_frame_id.is_none()
            && self.anchor_strength.is_none()
            && self.motion_guidance.is_none()
            && self.shot_scale.is_none()
            && !self.no_onscreen_text
            && self.negative_prompt.is_none()
            && self.stage_snapshot_id.is_none()
            && crate::dialogue::is_default_performance_mode(&self.performance_mode)
            && self.lip_sync_window.is_none()
            && self.dialogue_line_ids.is_empty()
    }

    pub fn validate(&self) -> Result<()> {
        if let Some(win) = self.lip_sync_window {
            validate_lip_sync_window(win)?;
        }
        Ok(())
    }
}

pub(crate) fn validate_pack_name(raw: &str) -> Result<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > 64
        || trimmed.len() > 256
        || trimmed
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err("锁定包名称需为 1 至 64 字且不含控制字符".into());
    }
    Ok(trimmed)
}

pub(crate) fn validate_safe_line<'a>(raw: &'a str, label: &str, max_bytes: usize) -> Result<&'a str> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > max_bytes
        || trimmed
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        || trimmed.contains("://")
        || trimmed.starts_with(['/', '\\'])
        || trimmed.contains("..\\")
        || trimmed.contains("../")
        || trimmed.contains(":\\")
    {
        return Err(format!("{label}格式无效或超出 {max_bytes} 字节限制"));
    }
    Ok(trimmed)
}

fn validate_trait_list(items: &[String], label: &str, max_items: usize, max_bytes: usize) -> Result<()> {
    if items.len() > max_items {
        return Err(format!("{label}最多填写 {max_items} 条"));
    }
    for item in items {
        validate_safe_line(item, label, max_bytes)?;
    }
    Ok(())
}

fn validate_id_list(ids: &[Id], label: &str, max_items: usize) -> Result<()> {
    if ids.len() > max_items {
        return Err(format!("{label}最多选择 {max_items} 项"));
    }
    let mut seen = BTreeSet::new();
    for &id in ids {
        if id == 0 || id > MAX_SAFE_ID || !seen.insert(id) {
            return Err(format!("{label}节点编号无效或重复"));
        }
    }
    Ok(())
}

pub(crate) fn default_subject_key(role: AssetRole, node_id: Id) -> String {
    let prefix = match role {
        AssetRole::Character => "char",
        AssetRole::Scene => "scene",
        AssetRole::Prop => "prop",
        _ => "asset",
    };
    format!("{prefix}-{node_id}")
}
