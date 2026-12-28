//! Session operations for project-wide voice cast listing and single-step
//! undoable dialogue track authoring, speaker reassignment, and A5 checks.
use super::{
    DialogueDelivery, DialogueLine, DialogueTrack, MAX_DIALOGUE_LINES, validate_dialogue_text,
};
use crate::{
    Session,
    canvas::{AssetRole, Id, Kind},
    continuity::validate_safe_line,
    session::{Change, Result},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

fn inherit_voice_default() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DialogueLineInput {
    /// Omit or pass `None` to allocate a fresh stable `line_id`.
    #[serde(default)]
    pub line_id: Option<Id>,
    #[serde(default)]
    pub speaker_node_id: Option<Id>,
    #[serde(default)]
    pub speaker_label: Option<String>,
    #[serde(default)]
    pub delivery: DialogueDelivery,
    pub text: String,
    pub start_ms: u32,
    pub end_ms: u32,
    #[serde(default)]
    pub audio_node_id: Option<Id>,
    #[serde(default)]
    pub source_start_ms: Option<u32>,
    #[serde(default)]
    pub source_end_ms: Option<u32>,
    #[serde(default)]
    pub gain_deci_db: i16,
    #[serde(default)]
    pub muted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpeakerReassign {
    pub line_id: Id,
    #[serde(default)]
    pub speaker_node_id: Option<Id>,
    #[serde(default)]
    pub speaker_label: Option<String>,
    #[serde(default)]
    pub clear_speaker: bool,
    /// When true (default), switches `audio_node_id` to the new speaker's
    /// `AssetCard.voice_node_id` and resets stale source trim bounds.
    #[serde(default = "inherit_voice_default")]
    pub inherit_speaker_voice: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DialogueTrackUpdate {
    pub node_id: Id,
    pub on_camera_node_ids: Option<Vec<Id>>,
    pub lines: Option<Vec<DialogueLineInput>>,
    pub upsert_line: Option<DialogueLineInput>,
    pub remove_line_id: Option<Id>,
    pub reassign_speaker: Option<SpeakerReassign>,
    pub ambience_node_id: Option<Id>,
    #[serde(default)]
    pub clear_ambience: bool,
    pub ambience_gain_deci_db: Option<i16>,
    #[serde(default)]
    pub clear_track: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DialogueTrackResult {
    pub node_id: Id,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dialogue: Option<DialogueTrack>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VoiceCastEntry {
    pub node_id: Id,
    pub canvas_id: Id,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_node_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_node_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_default_delivery: Option<DialogueDelivery>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_tts_preset: Option<String>,
    /// `"live"`, `"archived_canvas"`, `"missing"`, or `"unbound"`.
    pub voice_health: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_sample_rate: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_channels: Option<u8>,
    pub has_image: bool,
    pub voice_available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VoiceCastAudioItem {
    pub node_id: Id,
    pub canvas_id: Id,
    pub title: String,
    pub has_audio: bool,
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channels: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VoiceCastList {
    pub cast: Vec<VoiceCastEntry>,
    pub available_audios: Vec<VoiceCastAudioItem>,
    pub total_cast: usize,
    pub total_audios: usize,
}

impl Session {
    /// Lists all live Character cards across every non-deleted canvas with
    /// their voice profile metadata and audio health. Never exposes host paths
    /// or service credentials.
    pub fn voice_cast_list(&self) -> VoiceCastList {
        let mut cast = Vec::new();
        let mut available_audios = Vec::new();
        for node in self.board.project_nodes() {
            let Some(canvas_id) = self.board.canvas_for_node(node.id) else {
                continue;
            };
            if node.kind == Kind::Audio {
                let asset = node.audio.as_ref();
                let available = asset.is_some_and(|a| {
                    crate::audio::is_safe_audio_path(&a.file)
                        && self
                            .root
                            .join(&a.file)
                            .symlink_metadata()
                            .is_ok_and(|m| m.is_file() && !m.is_symlink())
                });
                available_audios.push(VoiceCastAudioItem {
                    node_id: node.id,
                    canvas_id,
                    title: node.title.clone(),
                    has_audio: asset.is_some(),
                    available,
                    duration_ms: asset.map(|a| a.duration_ms),
                    sample_rate: asset.and_then(|a| a.sample_rate),
                    channels: asset.and_then(|a| a.channels),
                });
                continue;
            }
            if node.kind != Kind::Image || node.role() != AssetRole::Character {
                continue;
            }
            let card = node.asset_card.as_deref();
            let voice_node_id = card.and_then(|c| c.voice_node_id);
            let (voice_health, voice_title, voice_duration_ms, voice_sample_rate, voice_channels, voice_available) =
                match voice_node_id {
                    None => ("unbound".into(), None, None, None, None, false),
                    Some(vid) => match self.board.project_node(vid) {
                        Some(vnode) if vnode.kind == Kind::Audio => {
                            let asset = vnode.audio.as_ref();
                            let avail = asset.is_some_and(|a| {
                                crate::audio::is_safe_audio_path(&a.file)
                                    && self
                                        .root
                                        .join(&a.file)
                                        .symlink_metadata()
                                        .is_ok_and(|m| m.is_file() && !m.is_symlink())
                            });
                            (
                                "live".into(),
                                Some(vnode.title.clone()),
                                asset.map(|a| a.duration_ms),
                                asset.and_then(|a| a.sample_rate),
                                asset.and_then(|a| a.channels),
                                avail,
                            )
                        }
                        Some(_) => ("missing".into(), None, None, None, None, false),
                        None if self.board.stored_nodes().any(|n| n.id == vid) => {
                            ("archived_canvas".into(), None, None, None, None, false)
                        }
                        None => ("missing".into(), None, None, None, None, false),
                    },
                };
            cast.push(VoiceCastEntry {
                node_id: node.id,
                canvas_id,
                title: node.title.clone(),
                subject_key: card.map(|c| c.subject_key.clone()),
                base_node_id: card.and_then(|c| c.base_node_id),
                variant_label: card.and_then(|c| c.variant_label.clone()),
                voice_node_id,
                voice_label: card.and_then(|c| c.voice_label.clone()),
                voice_default_delivery: card.and_then(|c| c.voice_default_delivery),
                voice_tts_preset: card.and_then(|c| c.voice_tts_preset.clone()),
                voice_health,
                voice_title,
                voice_duration_ms,
                voice_sample_rate,
                voice_channels,
                has_image: node.image.is_some(),
                voice_available,
            });
        }
        cast.sort_by_key(|e| e.node_id);
        available_audios.sort_by_key(|a| a.node_id);
        let total_cast = cast.len();
        let total_audios = available_audios.len();
        VoiceCastList {
            cast,
            available_audios,
            total_cast,
            total_audios,
        }
    }

    /// Resolves the effective audio node for a dialogue line, falling back to
    /// the speaker's `AssetCard.voice_node_id` when no per-line override is set.
    pub fn resolve_line_audio_node(&self, line: &DialogueLine) -> Option<Id> {
        line.audio_node_id.or_else(|| {
            line.speaker_node_id
                .and_then(|sid| self.board.project_node(sid))
                .and_then(|n| n.asset_card.as_deref())
                .and_then(|c| c.voice_node_id)
        })
    }

    /// Non-blocking A5 consistency diagnostics for a dialogue track.
    pub fn dialogue_warnings(&self, track: &DialogueTrack) -> Vec<String> {
        let mut warnings = Vec::new();
        for line in &track.lines {
            if line.muted {
                continue;
            }
            if line.delivery == DialogueDelivery::SpeakingOnCamera {
                if let Some(sid) = line.speaker_node_id {
                    if !track.on_camera_node_ids.is_empty()
                        && !track.on_camera_node_ids.contains(&sid)
                    {
                        warnings.push(format!(
                            "对白句 #{} 设为出镜开口，但发声角色 [{}] 未在出镜角色名单内，疑似错配；请改派发声人或改为画外/电话声",
                            line.line_id, sid
                        ));
                    }
                } else if !track.on_camera_node_ids.is_empty() {
                    warnings.push(format!(
                        "对白句 #{} 设为出镜开口但未绑定发声角色，建议指定出镜角色以继承声线",
                        line.line_id
                    ));
                }
            } else if let Some(sid) = line.speaker_node_id
                && track.on_camera_node_ids.contains(&sid)
            {
                warnings.push(format!(
                    "对白句 #{} 设为{}，但发声角色 [{}] 同时在出镜名单中，请核对是否应设为出镜开口",
                    line.line_id,
                    line.delivery.label(),
                    sid
                ));
            }
            match self.resolve_line_audio_node(line) {
                None => warnings.push(format!(
                    "对白句 #{} 尚未绑定音频且发声角色未配置默认声线",
                    line.line_id
                )),
                Some(aid) => match self.board.project_node(aid) {
                    Some(node) if node.kind == Kind::Audio && node.audio.is_some() => {}
                    Some(_) => warnings.push(format!(
                        "对白句 #{} 关联的音频节点 [{}] 尚未导入或生成音频",
                        line.line_id, aid
                    )),
                    None if self.board.stored_nodes().any(|n| n.id == aid) => warnings.push(
                        format!("对白句 #{} 关联的音频节点 [{}] 所在画布已删除", line.line_id, aid),
                    ),
                    None => warnings.push(format!(
                        "对白句 #{} 关联的音频节点 [{}] 已删除",
                        line.line_id, aid
                    )),
                },
            }
        }
        warnings
    }

    fn require_live_character(&self, id: Id, label: &str) -> Result<()> {
        let node = self
            .board
            .project_node(id)
            .ok_or_else(|| format!("找不到{label}节点 {id}（或所在画布已删除）"))?;
        if node.kind != Kind::Image || node.role() != AssetRole::Character {
            return Err(format!("{label}节点 {id} 必须是角色图片卡"));
        }
        Ok(())
    }

    fn require_live_audio(&self, id: Id, label: &str) -> Result<()> {
        let node = self
            .board
            .project_node(id)
            .ok_or_else(|| format!("找不到{label}音频节点 {id}（或所在画布已删除）"))?;
        if node.kind != Kind::Audio {
            return Err(format!("{label}节点 {id} 必须是音频节点"));
        }
        Ok(())
    }

    fn validate_track_links(&self, track: &DialogueTrack) -> Result<()> {
        for &cid in &track.on_camera_node_ids {
            self.require_live_character(cid, "出镜角色")?;
        }
        for line in &track.lines {
            if let Some(sid) = line.speaker_node_id {
                self.require_live_character(sid, "发声角色")?;
            }
            if let Some(aid) = line.audio_node_id {
                self.require_live_audio(aid, "对白")?;
            }
        }
        if let Some(amb) = track.ambience_node_id {
            self.require_live_audio(amb, "默认环境声")?;
        }
        Ok(())
    }

    fn materialize_line(
        &self,
        input: DialogueLineInput,
        next_id: &mut Id,
        existing_ids: &BTreeSet<Id>,
    ) -> Result<DialogueLine> {
        let line_id = match input.line_id {
            Some(id) if id != 0 => id,
            _ => {
                *next_id = next_id.checked_add(1).ok_or("编号已用尽")?;
                while existing_ids.contains(next_id) {
                    *next_id = next_id.checked_add(1).ok_or("编号已用尽")?;
                }
                *next_id
            }
        };
        let speaker_label = input
            .speaker_label
            .as_deref()
            .map(|s| validate_safe_line(s, "发声人标签", 64).map(str::to_owned))
            .transpose()?;
        let text = validate_dialogue_text(&input.text)?.to_owned();
        let audio_node_id = input.audio_node_id.or_else(|| {
            input
                .speaker_node_id
                .and_then(|sid| self.board.project_node(sid))
                .and_then(|n| n.asset_card.as_deref())
                .and_then(|c| c.voice_node_id)
        });
        let line = DialogueLine {
            line_id,
            speaker_node_id: input.speaker_node_id,
            speaker_label,
            delivery: input.delivery,
            text,
            start_ms: input.start_ms,
            end_ms: input.end_ms,
            audio_node_id,
            source_start_ms: input.source_start_ms,
            source_end_ms: input.source_end_ms,
            gain_deci_db: input.gain_deci_db,
            muted: input.muted,
        };
        line.validate()?;
        Ok(line)
    }

    /// Atomically updates a `Kind::Video` node's structured `DialogueTrack` in
    /// one undoable step. Never touches external services.
    pub fn dialogue_track_update(
        &mut self,
        req: DialogueTrackUpdate,
    ) -> Result<DialogueTrackResult> {
        if req.ambience_node_id.is_some() && req.clear_ambience {
            return Err("不能同时设置与清除默认环境声".into());
        }
        if req.clear_track
            && (req.on_camera_node_ids.is_some()
                || req.lines.is_some()
                || req.upsert_line.is_some()
                || req.remove_line_id.is_some()
                || req.reassign_speaker.is_some()
                || req.ambience_node_id.is_some()
                || req.ambience_gain_deci_db.is_some())
        {
            return Err("clear_track 不能与其他更新字段同时使用".into());
        }
        let node = self.node(req.node_id)?;
        if node.kind != Kind::Video {
            return Err("对白轨仅适用于视频节点".into());
        }
        let prev = node.dialogue.clone();
        if req.clear_track {
            if prev.is_some() {
                self.board.nodes.get_mut(&req.node_id).unwrap().dialogue = None;
                self.record(Change::Dialogue(req.node_id, prev));
            }
            return Ok(DialogueTrackResult {
                node_id: req.node_id,
                dialogue: None,
                warnings: Vec::new(),
            });
        }

        let mut next = prev.as_deref().cloned().unwrap_or_default();
        let mut cursor = self.board.cursor();
        let mut existing_ids: BTreeSet<Id> = next.lines.iter().map(|l| l.line_id).collect();

        if let Some(cast) = req.on_camera_node_ids {
            next.on_camera_node_ids = cast;
        }
        if let Some(inputs) = req.lines {
            if inputs.len() > MAX_DIALOGUE_LINES {
                return Err(format!("单个镜头最多配置 {MAX_DIALOGUE_LINES} 句对白"));
            }
            existing_ids.clear();
            let mut built = Vec::with_capacity(inputs.len());
            for item in inputs {
                let line = self.materialize_line(item, &mut cursor, &existing_ids)?;
                if !existing_ids.insert(line.line_id) {
                    return Err("对白句编号不能重复".into());
                }
                built.push(line);
            }
            next.lines = built;
        }
        if let Some(input) = req.upsert_line {
            let line = self.materialize_line(input, &mut cursor, &existing_ids)?;
            if let Some(slot) = next.lines.iter_mut().find(|l| l.line_id == line.line_id) {
                *slot = line;
            } else {
                existing_ids.insert(line.line_id);
                next.lines.push(line);
            }
        }
        if let Some(remove_id) = req.remove_line_id {
            let before_len = next.lines.len();
            next.lines.retain(|l| l.line_id != remove_id);
            if next.lines.len() == before_len {
                return Err(format!("找不到待删除的对白句 #{remove_id}"));
            }
        }
        if let Some(reassign) = req.reassign_speaker {
            if reassign.clear_speaker
                && (reassign.speaker_node_id.is_some() || reassign.speaker_label.is_some())
            {
                return Err("不能同时清除与指定发声角色".into());
            }
            let new_voice = if reassign.clear_speaker {
                None
            } else if let Some(sid) = reassign.speaker_node_id {
                self.require_live_character(sid, "发声角色")?;
                self.board
                    .project_node(sid)
                    .and_then(|n| n.asset_card.as_deref())
                    .and_then(|c| c.voice_node_id)
            } else {
                None
            };
            let new_label = reassign
                .speaker_label
                .as_deref()
                .map(|s| validate_safe_line(s, "发声人标签", 64).map(str::to_owned))
                .transpose()?;
            let line = next
                .lines
                .iter_mut()
                .find(|l| l.line_id == reassign.line_id)
                .ok_or_else(|| format!("找不到待改派的对白句 #{}", reassign.line_id))?;
            if reassign.clear_speaker {
                line.speaker_node_id = None;
                line.speaker_label = None;
                if reassign.inherit_speaker_voice {
                    line.audio_node_id = None;
                    line.source_start_ms = None;
                    line.source_end_ms = None;
                }
            } else {
                if let Some(sid) = reassign.speaker_node_id {
                    line.speaker_node_id = Some(sid);
                    if reassign.inherit_speaker_voice && line.audio_node_id != new_voice {
                        line.audio_node_id = new_voice;
                        line.source_start_ms = None;
                        line.source_end_ms = None;
                    }
                }
                if let Some(label) = new_label {
                    line.speaker_label = Some(label);
                }
            }
        }
        if req.clear_ambience {
            next.ambience_node_id = None;
        } else if let Some(amb) = req.ambience_node_id {
            next.ambience_node_id = Some(amb);
        }
        if let Some(gain) = req.ambience_gain_deci_db {
            next.ambience_gain_deci_db = Some(gain);
        }

        next.sort_lines();
        next.validate()?;
        self.validate_track_links(&next)?;
        let warnings = self.dialogue_warnings(&next);
        let stored = (!next.is_empty()).then(|| Box::new(next.clone()));

        if cursor > self.board.cursor() {
            self.board.restore_cursor(cursor);
        }
        if stored != prev {
            self.board.nodes.get_mut(&req.node_id).unwrap().dialogue = stored.clone();
            self.record(Change::Dialogue(req.node_id, prev));
        }
        Ok(DialogueTrackResult {
            node_id: req.node_id,
            dialogue: stored.map(|b| *b),
            warnings,
        })
    }
}
