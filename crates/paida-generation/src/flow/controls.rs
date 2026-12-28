//! Model-agnostic creative consistency and motion controls shared across
//! `paida-generation` and `paida-core`. Provider-private parameters such as
//! `prompt_neg`, `cfg`, `keyframe_until`, and `guide_megapixels` never cross
//! this boundary.
use crate::Result;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_NEGATIVE_PROMPT_BYTES: usize = 2048;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AnchorStrength {
    /// Tightly preserve opening/closing frame framing and composition
    /// (Tela omits `keyframe_until`, equivalent to 1.0).
    #[default]
    Strict,
    /// Lock framing and staging early, then release physical motion later
    /// (Tela maps `keyframe_until` ≈ 0.72).
    Balanced,
    /// Weak composition anchor prioritizing motion video and prompt
    /// (Tela maps `keyframe_until` ≈ 0.45 + `prefix_noise_aug`).
    Loose,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MotionGuidance {
    /// Recommended default: encode motion video at low megapixels
    /// (Tela `videos[].size = "0.23mp"`) so rough 3D blockouts do not override
    /// live-action wardrobe or prop proportions.
    #[default]
    Balanced,
    /// Motion semantics only (Tela `videos[].prompt_only = true` + low megapixels)
    /// to avoid any 3D blockout material bleed.
    SemanticOnly,
    /// Full pixel reference video (legacy 12.10 behavior).
    Full,
}

/// Semantic role of a reference image so model adapters may refine encoding
/// (e.g. `size: "match"` for Character/Prop locks) without changing reference order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RefImageRole {
    #[default]
    General,
    Character,
    Scene,
    Prop,
}

pub fn validate_negative_prompt(raw: Option<&str>) -> Result<Option<&str>> {
    let Some(s) = raw else {
        return Ok(None);
    };
    if s.len() > MAX_NEGATIVE_PROMPT_BYTES || s.chars().any(char::is_control) {
        return Err("负向提示词不能超过 2048 字节，且不能包含控制字符".into());
    }
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    Ok(Some(trimmed))
}
