//! Safe project-scoped dispatch helpers for multi-character voice cast,
//! structured dialogue tracks, local aligned WAV preparation, and 48 kHz
//! dialogue mixing. Responses never expose host paths, content hashes, or
//! provider credentials.
use crate::operations::{DialogueMix, DialoguePrepareAudio, DialogueTrackUpdate};
use paida_core::{
    Session,
    canvas::{AssetRole, Id, Kind},
    video::DialogueMixRecord,
};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, String>;

pub(super) fn voice_cast_count(s: &Session) -> usize {
    s.board
        .project_nodes()
        .filter(|node| {
            s.board.canvas_for_node(node.id).is_some()
                && node.kind == Kind::Image
                && node.role() == AssetRole::Character
        })
        .count()
}

pub(super) fn voice_cast_list(s: &Session) -> Value {
    json!(s.voice_cast_list())
}

pub(super) fn track_update(s: &mut Session, a: DialogueTrackUpdate) -> Result<Value> {
    let result = s.dialogue_track_update(a)?;
    Ok(json!(result))
}

pub(super) fn prepare_audio(s: &mut Session, a: DialoguePrepareAudio) -> Result<Id> {
    s.dialogue_prepare_audio(a)
}

pub(super) fn mix(s: &mut Session, a: DialogueMix) -> Result<Id> {
    s.video_dialogue_mix(a)
}

/// Sanitized public view of a local 48 kHz dialogue mix record.
/// Deliberately omits host paths and private source content hashes.
pub(super) fn safe_dialogue_mix_json(m: &DialogueMixRecord) -> Value {
    let lines: Vec<Value> = m
        .lines
        .iter()
        .map(|l| {
            json!({
                "line_id": l.line_id,
                "speaker_node_id": l.speaker_node_id,
                "delivery": l.delivery,
                "audio_node_id": l.audio_node_id,
                "audio_asset_id": l.audio_asset_id,
                "start_ms": l.start_ms,
                "end_ms": l.end_ms,
                "start_sample": l.start_sample,
                "phone_filtered": l.phone_filtered,
                "gain_deci_db": l.gain_deci_db,
            })
        })
        .collect();
    json!({
        "source_take_id": m.source_take_id,
        "fps": m.fps,
        "frames": m.frames,
        "sample_rate": m.sample_rate,
        "copied_video": m.copied_video,
        "kept_original_audio": m.kept_original_audio,
        "ambience_node_id": m.ambience_node_id,
        "lines": lines,
    })
}
