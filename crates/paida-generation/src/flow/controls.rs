//! Model-agnostic creative consistency, motion, and dialogue performance
//! controls shared across `paida-generation` and `paida-core`. Provider-private
//! parameters such as `prompt_neg`, `cfg`, `keyframe_until`, `guide_megapixels`,
//! `audio`, `audio_mode`, `forced`, and `dub` never cross this boundary.
use crate::Result;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_NEGATIVE_PROMPT_BYTES: usize = 2048;
pub const MAX_LIP_SYNC_WINDOW_MS: u32 = 600_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PerformanceMode {
    /// Compatible with 12.11 default behavior (determined by model default and `generate_audio`).
    #[default]
    Auto,
    /// Spoken lip-sync driven by one audio track (Tela maps `audio="forced"` or `"forced:START-END"`).
    LipSync,
    /// Voice/rhythm guidance with 1-3 audio references (Tela maps `audio="generate"`).
    VoiceGuide,
    /// On-camera subject listens in silence to off-screen/phone dialogue (forbids audio upload; Tela maps `audio="none"`).
    SilentListen,
    /// Ambient sound only, no spoken dialogue (forbids audio upload; Tela maps `audio="none"` or `"generate"`).
    AmbientOnly,
}

impl PerformanceMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::LipSync => "lip_sync",
            Self::VoiceGuide => "voice_guide",
            Self::SilentListen => "silent_listen",
            Self::AmbientOnly => "ambient_only",
        }
    }

    pub fn is_default(self) -> bool {
        matches!(self, Self::Auto)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LipSyncWindow {
    pub start_ms: u32,
    pub end_ms: u32,
}

pub fn validate_lip_sync_window(window: LipSyncWindow) -> Result<LipSyncWindow> {
    if window.start_ms >= window.end_ms || window.end_ms > MAX_LIP_SYNC_WINDOW_MS {
        return Err("局部口型同步区间需满足 0 <= start_ms < end_ms <= 600000 毫秒".into());
    }
    Ok(window)
}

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
