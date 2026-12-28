//! Side-effect-free validation shared by the model boundary and the project host.
//! The host resolves this turn's references, pricing and submission privileges.
use super::{
    MAX_NODE_ID, MAX_TITLE_BYTES, validate_node_id, validate_object_keys, validate_prompt,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(super) const NAME: &str = "propose_generation";
const REQUIRED: &[&str] = &["kind", "title", "prompt", "reference_ids"];
const ALLOWED: &[&str] = &[
    "kind",
    "title",
    "prompt",
    "reference_ids",
    "text_reference_ids",
    "video_reference_ids",
    "audio_reference_ids",
    "first_frame_id",
    "last_frame_id",
    "continuity_pack_id",
    "anchor_strength",
    "motion_guidance",
    "negative_prompt",
    "no_onscreen_text",
    "shot_scale",
    "target_node_id",
    "aspect_ratio",
    "resolution",
    "video_mode",
    "seconds",
    "generate_audio",
];
const VIDEO_ONLY: &[&str] = &[
    "video_mode",
    "seconds",
    "generate_audio",
    "video_reference_ids",
    "audio_reference_ids",
    "first_frame_id",
    "last_frame_id",
    "anchor_strength",
    "motion_guidance",
];
const MAX_REFS: usize = 8;
const MAX_PROMPT: usize = 8192;
const MAX_NEGATIVE_PROMPT: usize = 2048;
// Match the serialized argument budget for a device-local conversation proposal.
const MAX_ARGS: usize = 16 * 1024;

pub(super) fn tool() -> Value {
    let node_id = json!({"type":"integer", "minimum":1, "maximum":MAX_NODE_ID});
    let references = |description: &str| {
        json!({
            "type":"array", "minItems":0, "maxItems":MAX_REFS, "uniqueItems":true,
            "items":node_id, "description":description
        })
    };
    let media = |description: &str| {
        let mut spec = references(description);
        spec["maxItems"] = 3.into();
        spec
    };
    json!({
        "name":NAME,
        "description":"Propose one image or video task for an authorized caller to submit separately. Only use node IDs explicitly referenced this turn. Never submit, choose services or approve a task.",
        "parameters":{
            "type":"object",
            "additionalProperties":false,
            "required":REQUIRED,
            "properties":{
                "kind":{"type":"string", "enum":["image","video"]},
                "title":{
                    "type":"string", "minLength":1, "maxLength":MAX_TITLE_BYTES,
                    "description":"Single line, no surrounding whitespace, at most 512 UTF-8 bytes."
                },
                "prompt":{
                    "type":"string", "minLength":1, "maxLength":MAX_PROMPT,
                    "description":"Nonblank generation prompt, preserved verbatim, at most 8192 UTF-8 bytes."
                },
                "reference_ids":references("Upload order of images, 3D stage covers or selected video take covers. No video files. Use [] without images."),
                "text_reference_ids":references("Ordered text nodes, disjoint from reference_ids."),
                "video_reference_ids":media("Reference mode only. Upload the selected take without sound, on explicit user request only."),
                "audio_reference_ids":media("Reference mode only. Upload complete audio nodes on explicit user request only."),
                "first_frame_id":{
                    "type":"integer", "minimum":1, "maximum":MAX_NODE_ID,
                    "description":"Video reference mode only. Optional opening frame anchor from this turn's explicit references, distinct from reference_ids."
                },
                "last_frame_id":{
                    "type":"integer", "minimum":1, "maximum":MAX_NODE_ID,
                    "description":"Video reference mode only. Optional closing frame anchor; requires first_frame_id and must be distinct from all other inputs."
                },
                "continuity_pack_id":{
                    "type":"integer", "minimum":1, "maximum":MAX_NODE_ID,
                    "description":"Optional project continuity pack ID to bind cross-shot character/scene/prop assets."
                },
                "anchor_strength":{
                    "type":"string", "enum":["strict","balanced","loose"],
                    "description":"Video only. Opening/closing anchor strength when anchor frames are specified."
                },
                "motion_guidance":{
                    "type":"string", "enum":["balanced","semantic_only","full"],
                    "description":"Video reference mode only. Motion video guidance mode when video_reference_ids is non-empty."
                },
                "negative_prompt":{
                    "type":"string", "minLength":1, "maxLength":MAX_NEGATIVE_PROMPT,
                    "description":"Optional single-line negative constraint, trimmed, at most 2048 UTF-8 bytes."
                },
                "no_onscreen_text":{
                    "type":"boolean",
                    "description":"Optional onscreen-text suppression flag."
                },
                "shot_scale":{
                    "type":"string", "minLength":1, "maxLength":32,
                    "description":"Optional shot framing scale label (e.g. 中景, 近景)."
                },
                "target_node_id":{
                    "type":"integer", "minimum":1, "maximum":MAX_NODE_ID,
                    "description":"An explicitly referenced empty target of matching kind, distinct from all input nodes. Omit to create a new node."
                },
                "aspect_ratio":{"type":"string", "minLength":1, "maxLength":32},
                "resolution":{"type":"string", "minLength":1, "maxLength":64},
                "video_mode":{
                    "type":"string", "enum":["reference","first_last_frame"],
                    "description":"Video only. first_last_frame needs one or two images in frame order."
                },
                "seconds":{"type":"integer", "minimum":1, "maximum":600, "description":"Video only."},
                "generate_audio":{"type":"boolean", "description":"Video only."}
            }
        }
    })
}

pub(super) fn validate(args: &Value) -> Result<(), String> {
    let obj = args
        .as_object()
        .ok_or("propose_generation requires an object")?;
    validate_object_keys(obj, ALLOWED, REQUIRED, NAME)?;
    match obj["kind"].as_str() {
        Some("image") if VIDEO_ONLY.iter().any(|key| obj.contains_key(*key)) => {
            return Err("image proposals cannot include video options".into());
        }
        Some("image" | "video") => {}
        _ => return Err("kind must be image or video".into()),
    }
    validate_line(&obj["title"], "title", MAX_TITLE_BYTES)?;
    for (key, limit) in [
        ("aspect_ratio", 32),
        ("resolution", 64),
        ("shot_scale", 32),
        ("negative_prompt", MAX_NEGATIVE_PROMPT),
    ] {
        if let Some(value) = obj.get(key) {
            validate_line(value, key, limit)?;
        }
    }
    let prompt = validate_prompt(&obj["prompt"], NAME)?;
    if prompt.len() > MAX_PROMPT || prompt.trim_matches(is_blank).is_empty() {
        return Err("prompt must be nonblank and at most 8192 UTF-8 bytes".into());
    }

    let mode = obj.get("video_mode").and_then(Value::as_str);
    let mut seen = BTreeSet::new();
    let images = validate_ids(&obj["reference_ids"], "reference_ids", &mut seen)?;
    if let Some(ids) = obj.get("text_reference_ids") {
        validate_ids(ids, "text_reference_ids", &mut seen)?;
    }
    let mut video_count = 0usize;
    for key in ["video_reference_ids", "audio_reference_ids"] {
        if let Some(ids) = obj.get(key) {
            let n = validate_ids(ids, key, &mut seen)?;
            if key == "video_reference_ids" {
                video_count = n;
            }
            if n > 3 || (n > 0 && mode == Some("first_last_frame")) {
                return Err("use at most 3 videos or audios in reference mode only".into());
            }
        }
    }
    let has_first = if let Some(first) = obj.get("first_frame_id") {
        if mode == Some("first_last_frame") {
            return Err("first_frame_id is only allowed in reference mode".into());
        }
        let id = validate_node_id(first, "first_frame_id")?;
        if !seen.insert(id) {
            return Err("generation inputs must contain distinct node IDs".into());
        }
        true
    } else {
        false
    };
    if let Some(last) = obj.get("last_frame_id") {
        if mode == Some("first_last_frame") {
            return Err("last_frame_id is only allowed in reference mode".into());
        }
        if !has_first {
            return Err("last_frame_id requires first_frame_id".into());
        }
        let id = validate_node_id(last, "last_frame_id")?;
        if !seen.insert(id) {
            return Err("generation inputs must contain distinct node IDs".into());
        }
    }
    if let Some(pack_id) = obj.get("continuity_pack_id") {
        validate_node_id(pack_id, "continuity_pack_id")?;
    }
    if let Some(target) = obj.get("target_node_id") {
        let id = validate_node_id(target, "target_node_id")?;
        if seen.contains(&id) {
            return Err("target_node_id must be distinct from every input".into());
        }
    }

    if let Some(mode_val) = obj.get("video_mode") {
        match mode_val.as_str() {
            Some("reference") => {}
            Some("first_last_frame") if (1..=2).contains(&images) => {}
            Some("first_last_frame") => {
                return Err("first_last_frame needs one or two images".into());
            }
            _ => return Err("invalid video_mode".into()),
        }
    }
    if let Some(strength) = obj.get("anchor_strength") {
        if !matches!(
            strength.as_str(),
            Some("strict" | "balanced" | "loose")
        ) {
            return Err("invalid anchor_strength".into());
        }
        if mode != Some("first_last_frame") && !has_first {
            return Err("anchor_strength requires anchor frames".into());
        }
    }
    if let Some(guidance) = obj.get("motion_guidance") {
        if !matches!(
            guidance.as_str(),
            Some("balanced" | "semantic_only" | "full")
        ) {
            return Err("invalid motion_guidance".into());
        }
        if video_count == 0 {
            return Err("motion_guidance requires video_reference_ids".into());
        }
    }
    if obj.get("no_onscreen_text").is_some_and(|v| !v.is_boolean()) {
        return Err("no_onscreen_text must be a boolean".into());
    }
    if let Some(seconds) = obj.get("seconds")
        && !matches!(seconds.as_u64(), Some(1..=600))
    {
        return Err("seconds must be an integer from 1 to 600".into());
    }
    if obj.get("generate_audio").is_some_and(|v| !v.is_boolean()) {
        return Err("generate_audio must be a boolean".into());
    }
    let encoded = serde_json::to_vec(args).map_err(|_| "invalid generation arguments")?;
    if encoded.len() > MAX_ARGS {
        return Err("generation arguments exceed 16384 UTF-8 bytes".into());
    }
    Ok(())
}

// JS String.trim also treats a byte-order mark as whitespace.
fn is_blank(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

fn validate_line(value: &Value, key: &str, limit: usize) -> Result<(), String> {
    let text = value
        .as_str()
        .ok_or_else(|| format!("{key} must be a string"))?;
    if text.is_empty()
        || text.len() > limit
        || text.trim_matches(is_blank) != text
        || text
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err(format!(
            "{key} must be a trimmed single line of at most {limit} UTF-8 bytes"
        ));
    }
    Ok(())
}

fn validate_ids(value: &Value, key: &str, seen: &mut BTreeSet<u64>) -> Result<usize, String> {
    let ids = value
        .as_array()
        .ok_or_else(|| format!("{key} must be an array"))?;
    if ids.len() > MAX_REFS {
        return Err(format!("{key} exceeds {MAX_REFS} references"));
    }
    for item in ids {
        if !seen.insert(validate_node_id(item, key)?) {
            return Err("generation inputs must contain distinct node IDs".into());
        }
    }
    Ok(ids.len())
}
