//! Read-only dialogue track and voice cast summaries exposed to Director
//! Assistant context and reference fingerprints. Never exposes host paths or
//! provider credentials.
use crate::canvas::{Board, Node};
use serde_json::{Map, Value, json};

pub(crate) fn ref_dialogue_fingerprint(node: &Node) -> Value {
    let perf = node.shot.as_deref().and_then(|s| s.performance_mode);
    let win = node.shot.as_deref().and_then(|s| s.lip_sync_window);
    if node.dialogue.is_none() && perf.is_none() && win.is_none() {
        return Value::Null;
    }
    json!({
        "dialogue": node.dialogue,
        "performance_mode": perf,
        "lip_sync_window": win,
    })
}

pub(crate) fn append_ref_dialogue(node: &Node, board: &Board, obj: &mut Map<String, Value>) {
    if let Some(track) = node.dialogue.as_deref() {
        let on_camera: Vec<Value> = track
            .on_camera_node_ids
            .iter()
            .map(|&id| {
                json!({
                    "node_id": id,
                    "title": board.project_node(id).map(|n| n.title.as_str()).unwrap_or("已移除"),
                })
            })
            .collect();
        let lines: Vec<Value> = track
            .lines
            .iter()
            .map(|l| {
                json!({
                    "line_id": l.line_id,
                    "speaker_node_id": l.speaker_node_id,
                    "speaker_label": l.speaker_label,
                    "delivery": l.delivery,
                    "text": l.text,
                    "start_ms": l.start_ms,
                    "end_ms": l.end_ms,
                    "audio_node_id": l.audio_node_id,
                    "muted": l.muted,
                })
            })
            .collect();
        obj.insert(
            "dialogue".into(),
            json!({
                "on_camera": on_camera,
                "lines": lines,
                "ambience_node_id": track.ambience_node_id,
            }),
        );
    }
    if let Some(shot) = node.shot.as_deref() {
        if let Some(mode) = shot.performance_mode
            && !mode.is_default()
        {
            obj.insert("performance_mode".into(), json!(mode));
        }
        if let Some(win) = shot.lip_sync_window {
            obj.insert("lip_sync_window".into(), json!(win));
        }
    }
}
