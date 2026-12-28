//! Portable multi-character voice cast profiles and per-shot structured
//! dialogue tracks (Studio 12.12 / ADR 0016). Credentials, service URLs, and
//! host filesystem paths never enter these project records.
mod ops;
pub(crate) mod summary;

pub use crate::audio::DialoguePrepareAudio;
pub use ops::{
    DialogueLineInput, DialogueTrackResult, DialogueTrackUpdate, SpeakerReassign,
    VoiceCastAudioItem, VoiceCastEntry, VoiceCastList,
};

use crate::{
    canvas::Id,
    continuity::{MAX_SAFE_ID, validate_safe_line},
    session::Result,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_ON_CAMERA_CAST: usize = 4;
pub const MAX_DIALOGUE_LINES: usize = 32;
pub const MAX_LINE_TEXT_BYTES: usize = 1024;
pub const MAX_DIALOGUE_MS: u32 = 600_000;
pub const MIN_LINE_GAIN_DECI_DB: i16 = -240;
pub const MAX_LINE_GAIN_DECI_DB: i16 = 120;
pub const MIN_AMBIENCE_GAIN_DECI_DB: i16 = -360;
pub const MAX_AMBIENCE_GAIN_DECI_DB: i16 = 60;
pub const DEFAULT_AMBIENCE_GAIN_DECI_DB: i16 = -180;

pub(crate) fn is_zero_i16(v: &i16) -> bool {
    *v == 0
}

pub(crate) fn is_default_performance_mode(v: &Option<crate::generation::PerformanceMode>) -> bool {
    v.is_none_or(|m| m.is_default())
}

/// Delivery mode for a single dialogue line (A5 phone/off-screen separation).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DialogueDelivery {
    /// On-camera character speaks directly (eligible for lip-sync driving).
    #[default]
    SpeakingOnCamera,
    /// Off-screen narrator or character (on-camera subjects must not mouth words).
    OffScreen,
    /// Off-screen telephone/intercom line (applies 300-3400 Hz telephony filter on local mix).
    PhoneLine,
}

impl DialogueDelivery {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SpeakingOnCamera => "speaking_on_camera",
            Self::OffScreen => "off_screen",
            Self::PhoneLine => "phone_line",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::SpeakingOnCamera => "出镜开口",
            Self::OffScreen => "画外音",
            Self::PhoneLine => "电话声",
        }
    }
}

/// One structured dialogue line inside a video node's `DialogueTrack`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DialogueLine {
    pub line_id: Id,
    /// Project-wide Character image node ID for voice inheritance and mismatch checks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker_node_id: Option<Id>,
    /// Optional display label fallback when `speaker_node_id` is unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker_label: Option<String>,
    #[serde(default)]
    pub delivery: DialogueDelivery,
    /// Spoken line text (kept out of silent positive prompts to avoid onscreen captions).
    pub text: String,
    /// Shot-local inclusive start and exclusive end timestamps in milliseconds.
    pub start_ms: u32,
    pub end_ms: u32,
    /// Optional explicit audio node ID; falls back to the speaker card's `voice_node_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_node_id: Option<Id>,
    /// Optional trim bounds inside the source audio asset (milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_start_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_end_ms: Option<u32>,
    /// Mix gain in tenths of a dB (`-240..=120`, i.e. `-24.0..=+12.0 dB`).
    #[serde(default, skip_serializing_if = "is_zero_i16")]
    pub gain_deci_db: i16,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub muted: bool,
}

impl DialogueLine {
    pub fn validate(&self) -> Result<()> {
        if self.line_id == 0 || self.line_id > MAX_SAFE_ID {
            return Err("对白句编号无效".into());
        }
        if let Some(sid) = self.speaker_node_id
            && (sid == 0 || sid > MAX_SAFE_ID)
        {
            return Err("发声角色节点编号无效".into());
        }
        if let Some(label) = &self.speaker_label {
            validate_safe_line(label, "发声人标签", 64)?;
        }
        validate_dialogue_text(&self.text)?;
        if self.start_ms >= self.end_ms || self.end_ms > MAX_DIALOGUE_MS {
            return Err("对白起止时间需满足 0 <= start_ms < end_ms <= 600000 毫秒".into());
        }
        if let Some(aid) = self.audio_node_id
            && (aid == 0 || aid > MAX_SAFE_ID)
        {
            return Err("对白音频节点编号无效".into());
        }
        if let Some(s) = self.source_start_ms
            && s > MAX_DIALOGUE_MS
        {
            return Err("源音频裁剪起点超出 600000 毫秒上限".into());
        }
        if let Some(e) = self.source_end_ms
            && (e == 0 || e > MAX_DIALOGUE_MS)
        {
            return Err("源音频裁剪终点需在 1 至 600000 毫秒之间".into());
        }
        if let (Some(s), Some(e)) = (self.source_start_ms, self.source_end_ms)
            && s >= e
        {
            return Err("源音频裁剪起点必须小于终点".into());
        }
        if !(MIN_LINE_GAIN_DECI_DB..=MAX_LINE_GAIN_DECI_DB).contains(&self.gain_deci_db) {
            return Err("单句增益需在 -24.0 dB 至 +12.0 dB 之间".into());
        }
        Ok(())
    }

    pub(crate) fn remap_copy(&mut self, map: &BTreeMap<Id, Id>) {
        if let Some(sid) = &mut self.speaker_node_id
            && let Some(&mapped) = map.get(sid)
        {
            *sid = mapped;
        }
        if let Some(aid) = &mut self.audio_node_id
            && let Some(&mapped) = map.get(aid)
        {
            *aid = mapped;
        }
    }
}

/// Structured per-video-node dialogue performance track.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct DialogueTrack {
    /// Character nodes physically visible on camera in this shot (up to 4).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub on_camera_node_ids: Vec<Id>,
    /// Ordered spoken/off-screen/phone dialogue lines (up to 32).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<DialogueLine>,
    /// Optional default room-tone / ambience audio node for local dialogue mixing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ambience_node_id: Option<Id>,
    /// Ambience gain in tenths of a dB (`-360..=60`, default `-180` = `-18.0 dB`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ambience_gain_deci_db: Option<i16>,
}

impl DialogueTrack {
    pub fn is_empty(&self) -> bool {
        self.on_camera_node_ids.is_empty()
            && self.lines.is_empty()
            && self.ambience_node_id.is_none()
            && self.ambience_gain_deci_db.is_none()
    }

    pub fn line(&self, line_id: Id) -> Option<&DialogueLine> {
        self.lines.iter().find(|l| l.line_id == line_id)
    }

    pub fn sort_lines(&mut self) {
        self.lines.sort_by_key(|l| (l.start_ms, l.line_id));
    }

    pub fn validate(&self) -> Result<()> {
        if self.on_camera_node_ids.len() > MAX_ON_CAMERA_CAST {
            return Err(format!("出镜角色最多选择 {MAX_ON_CAMERA_CAST} 位"));
        }
        let mut cast_seen = BTreeSet::new();
        for &id in &self.on_camera_node_ids {
            if id == 0 || id > MAX_SAFE_ID || !cast_seen.insert(id) {
                return Err("出镜角色节点编号无效或重复".into());
            }
        }
        if self.lines.len() > MAX_DIALOGUE_LINES {
            return Err(format!("单个镜头最多配置 {MAX_DIALOGUE_LINES} 句对白"));
        }
        let mut line_seen = BTreeSet::new();
        for line in &self.lines {
            line.validate()?;
            if !line_seen.insert(line.line_id) {
                return Err("对白句编号不能重复".into());
            }
        }
        if let Some(aid) = self.ambience_node_id
            && (aid == 0 || aid > MAX_SAFE_ID)
        {
            return Err("默认环境声节点编号无效".into());
        }
        if let Some(gain) = self.ambience_gain_deci_db
            && !(MIN_AMBIENCE_GAIN_DECI_DB..=MAX_AMBIENCE_GAIN_DECI_DB).contains(&gain)
        {
            return Err("环境声增益需在 -36.0 dB 至 +6.0 dB 之间".into());
        }
        Ok(())
    }

    pub(crate) fn remap_copy(&mut self, map: &BTreeMap<Id, Id>) {
        for id in &mut self.on_camera_node_ids {
            if let Some(&mapped) = map.get(id) {
                *id = mapped;
            }
        }
        for line in &mut self.lines {
            line.remap_copy(map);
        }
        if let Some(aid) = &mut self.ambience_node_id
            && let Some(&mapped) = map.get(aid)
        {
            *aid = mapped;
        }
    }
}

pub(crate) fn validate_dialogue_text(raw: &str) -> Result<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_LINE_TEXT_BYTES
        || trimmed
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err(format!(
            "台词文本需为 1 至 {MAX_LINE_TEXT_BYTES} 字节且不含控制字符"
        ));
    }
    Ok(trimmed)
}
