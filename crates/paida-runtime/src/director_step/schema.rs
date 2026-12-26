mod generation;

use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NodeKind {
    Text,
    Image,
    Video,
}

pub const MAX_CALLS_PER_TURN: usize = 16;
pub const MAX_DRAFT_NODES: usize = 6;
pub const MAX_INPUTS_PER_NODE: usize = 32;
/// `Number.MAX_SAFE_INTEGER` (2^53 - 1) so node IDs round-trip through QuickJS without loss.
pub const MAX_NODE_ID: u64 = 9_007_199_254_740_991;
pub const MAX_CALL_ID_BYTES: usize = 128;
pub const MAX_TITLE_BYTES: usize = 512;
pub const MAX_PROMPT_BYTES: usize = 32_768;
pub const MAX_TEXT_DELTA_BYTES: usize = 32_768;
pub const MAX_TOTAL_TEXT_BYTES: usize = 131_072;
pub const MAX_TEXT_CHUNKS: usize = 16_384;
pub const MAX_CALL_JSON_BYTES: usize = 262_144;
pub const MAX_JSON_DEPTH: usize = 8;

const DRAFT_NODES_KEYS: &[&str] = &["nodes"];
const DRAFT_NODE_KEYS: &[&str] = &["kind", "title", "prompt", "inputs", "role"];
const DRAFT_NODE_REQUIRED: &[&str] = &["kind", "title", "prompt", "inputs"];
const REVISE_PROMPT_KEYS: &[&str] = &["node_id", "prompt", "title"];
const REVISE_PROMPT_REQUIRED: &[&str] = &["node_id", "prompt"];
const STAGE_APPLY_KEYS: &[&str] = &["node_id", "summary", "ops"];
const STAGE_APPLY_REQUIRED: &[&str] = &["node_id", "summary", "ops"];
const MAX_STAGE_OPS_PER_PROPOSAL: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToolName {
    DraftNodes,
    RevisePrompt,
    StageApply,
    ProposeGeneration,
}

impl ToolName {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::DraftNodes => "draft_nodes",
            Self::RevisePrompt => "revise_prompt",
            Self::StageApply => "stage_apply",
            Self::ProposeGeneration => generation::NAME,
        }
    }
}

/// Director proposal tool schemas exposed to the future transport layer.
pub fn tools() -> Vec<Value> {
    vec![
        json!({
            "name": "draft_nodes",
            "description": "Propose 1 to 6 new canvas node drafts (text, image, or video) with optional existing numeric reference node IDs. Proposals are not executed or self-approved.",
            "parameters": {
                "type": "object",
                "additionalProperties": false,
                "required": ["nodes"],
                "properties": {
                    "nodes": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": MAX_DRAFT_NODES,
                        "items": {
                            "type": "object",
                            "additionalProperties": false,
                            "required": ["kind", "title", "prompt", "inputs"],
                            "properties": {
                                "kind": {
                                    "type": "string",
                                    "enum": ["text", "image", "video"]
                                },
                                "title": {
                                    "type": "string",
                                    "minLength": 1,
                                    "maxLength": MAX_TITLE_BYTES,
                                    "description": "Non-empty single-line title, at most 512 UTF-8 bytes."
                                },
                                "prompt": {
                                    "type": "string",
                                    "minLength": 1,
                                    "maxLength": MAX_PROMPT_BYTES,
                                    "description": "Non-empty prompt text, at most 32768 UTF-8 bytes."
                                },
                                "inputs": {
                                    "type": "array",
                                    "maxItems": MAX_INPUTS_PER_NODE,
                                    "uniqueItems": true,
                                    "items": {
                                        "type": "integer",
                                        "minimum": 1,
                                        "maximum": MAX_NODE_ID
                                    }
                                },
                                "role": {
                                    "type": "string",
                                    "enum": [
                                        "plain",
                                        "character",
                                        "scene",
                                        "prop",
                                        "script",
                                        "dialogue",
                                        "note",
                                        "storyboard"
                                    ],
                                    "description": "Optional asset role compatible with kind: plain for any kind; character/scene/prop for image only; script/dialogue/note/storyboard for text only."
                                }
                            }
                        }
                    }
                }
            }
        }),
        json!({
            "name": "revise_prompt",
            "description": "Propose revising the prompt (and optionally title) of one existing canvas node ID. Proposals are not executed or self-approved.",
            "parameters": {
                "type": "object",
                "additionalProperties": false,
                "required": ["node_id", "prompt"],
                "properties": {
                    "node_id": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_NODE_ID
                    },
                    "prompt": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": MAX_PROMPT_BYTES,
                        "description": "Non-empty prompt text, at most 32768 UTF-8 bytes."
                    },
                    "title": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": MAX_TITLE_BYTES,
                        "description": "Optional non-empty single-line title, at most 512 UTF-8 bytes."
                    }
                }
            }
        }),
        json!({
            "name": "stage_apply",
            "description": "Propose 1 to 32 structured 3D Director Stage operations (blocking actors/props, camera presets, poses, trajectories, keyframes) on one explicitly referenced 3D Director Stage node ID. Proposals are never self-approved and measured geometry is preserved.",
            "parameters": {
                "type": "object",
                "additionalProperties": false,
                "required": ["node_id", "summary", "ops"],
                "properties": {
                    "node_id": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_NODE_ID
                    },
                    "summary": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": MAX_TITLE_BYTES,
                        "description": "Concise single-line Chinese summary of the proposed 3D staging changes."
                    },
                    "ops": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": MAX_STAGE_OPS_PER_PROPOSAL,
                        "items": {
                            "type": "object",
                            "required": ["op"],
                            "properties": {
                                "op": { "type": "string", "minLength": 1, "maxLength": 64 }
                            }
                        }
                    }
                }
            }
        }),
        generation::tool(),
    ]
}

pub(crate) fn validate_call_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.trim() != id {
        return Err("tool call id must be non-empty without surrounding whitespace".into());
    }
    if id.len() > MAX_CALL_ID_BYTES {
        return Err("tool call id exceeds maximum length".into());
    }
    if id
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err("tool call id contains forbidden control characters".into());
    }
    Ok(())
}

pub(crate) fn validate_tool_name(name: &str) -> Result<ToolName, String> {
    match name {
        "draft_nodes" => Ok(ToolName::DraftNodes),
        "revise_prompt" => Ok(ToolName::RevisePrompt),
        "stage_apply" => Ok(ToolName::StageApply),
        generation::NAME => Ok(ToolName::ProposeGeneration),
        _ => Err("unrecognized director tool name".into()),
    }
}

pub(crate) fn validate_finish_reason(reason: &str) -> Result<&'static str, String> {
    match reason {
        "stop" => Ok("stop"),
        "tool_calls" => Ok("tool_calls"),
        "length" => Ok("length"),
        "error" => Ok("error"),
        _ => Err("unrecognized step finish reason".into()),
    }
}

pub(crate) fn validate_text_delta(
    delta: &str,
    current_bytes: usize,
    chunk_count: usize,
) -> Result<usize, String> {
    if chunk_count >= MAX_TEXT_CHUNKS {
        return Err("text delta chunk limit exceeded".into());
    }
    if delta.len() > MAX_TEXT_DELTA_BYTES {
        return Err("text delta exceeds maximum chunk size".into());
    }
    if delta.contains('\0') {
        return Err("text delta contains NUL byte".into());
    }
    let next = current_bytes
        .checked_add(delta.len())
        .ok_or_else(|| "text size overflow".to_owned())?;
    if next > MAX_TOTAL_TEXT_BYTES {
        return Err("total streamed text exceeds turn limit".into());
    }
    Ok(next)
}

/// Validate one `propose_generation` object while preserving input order and prompt text.
/// The project host separately verifies canvas references, cost review and approval.
pub fn validate_generation_args(args: &Value) -> Result<(), String> {
    validate_json_depth(args, 0)?;
    generation::validate(args)
}

pub(crate) fn validate_call_args(name: ToolName, args: &Value) -> Result<Value, String> {
    validate_json_depth(args, 0)?;
    match name {
        ToolName::DraftNodes => validate_draft_nodes(args),
        ToolName::RevisePrompt => validate_revise_prompt(args),
        ToolName::StageApply => validate_stage_apply(args),
        ToolName::ProposeGeneration => generation::validate(args).map(|()| args.clone()),
    }
}

fn validate_json_depth(value: &Value, depth: usize) -> Result<(), String> {
    if depth > MAX_JSON_DEPTH {
        return Err("tool arguments exceed maximum nesting depth".into());
    }
    match value {
        Value::Array(items) => {
            for item in items {
                validate_json_depth(item, depth + 1)?;
            }
        }
        Value::Object(map) => {
            for child in map.values() {
                validate_json_depth(child, depth + 1)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn validate_object_keys(
    obj: &Map<String, Value>,
    allowed: &[&str],
    required: &[&str],
    label: &str,
) -> Result<(), String> {
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("{label} contains unexpected field"));
        }
    }
    for &key in required {
        if !obj.contains_key(key) {
            return Err(format!("{label} is missing required field '{key}'"));
        }
    }
    Ok(())
}

fn validate_draft_nodes(args: &Value) -> Result<Value, String> {
    let obj = args
        .as_object()
        .ok_or_else(|| "draft_nodes arguments must be a JSON object".to_owned())?;
    validate_object_keys(obj, DRAFT_NODES_KEYS, DRAFT_NODES_KEYS, "draft_nodes")?;
    let raw_nodes = obj
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or_else(|| "draft_nodes.nodes must be an array".to_owned())?;
    if raw_nodes.is_empty() || raw_nodes.len() > MAX_DRAFT_NODES {
        return Err(format!(
            "draft_nodes.nodes must contain 1 to {MAX_DRAFT_NODES} proposals"
        ));
    }
    let mut nodes = Vec::with_capacity(raw_nodes.len());
    for (index, item) in raw_nodes.iter().enumerate() {
        nodes.push(validate_draft_node(item, index)?);
    }
    Ok(json!({ "nodes": nodes }))
}

fn validate_draft_node(value: &Value, index: usize) -> Result<Value, String> {
    let label = format!("draft_nodes.nodes[{index}]");
    let obj = value
        .as_object()
        .ok_or_else(|| format!("{label} must be a JSON object"))?;
    validate_object_keys(obj, DRAFT_NODE_KEYS, DRAFT_NODE_REQUIRED, &label)?;

    let (kind, kind_str) = validate_kind(&obj["kind"], &label)?;
    let title = validate_title(&obj["title"], &label)?;
    let prompt = validate_prompt(&obj["prompt"], &label)?;
    let inputs = validate_inputs(&obj["inputs"], &label)?;

    let mut out = Map::new();
    out.insert("kind".into(), Value::String(kind_str.into()));
    out.insert("title".into(), Value::String(title));
    out.insert("prompt".into(), Value::String(prompt));
    out.insert(
        "inputs".into(),
        Value::Array(inputs.into_iter().map(Value::from).collect()),
    );

    if let Some(role_value) = obj.get("role") {
        let role_str = validate_role(role_value, kind, &label)?;
        out.insert("role".into(), Value::String(role_str.into()));
    }
    Ok(Value::Object(out))
}

fn validate_revise_prompt(args: &Value) -> Result<Value, String> {
    let obj = args
        .as_object()
        .ok_or_else(|| "revise_prompt arguments must be a JSON object".to_owned())?;
    validate_object_keys(
        obj,
        REVISE_PROMPT_KEYS,
        REVISE_PROMPT_REQUIRED,
        "revise_prompt",
    )?;

    let node_id = validate_node_id(&obj["node_id"], "revise_prompt.node_id")?;
    let prompt = validate_prompt(&obj["prompt"], "revise_prompt")?;

    let mut out = Map::new();
    out.insert("node_id".into(), Value::from(node_id));
    out.insert("prompt".into(), Value::String(prompt));
    if let Some(title_value) = obj.get("title") {
        let title = validate_title(title_value, "revise_prompt")?;
        out.insert("title".into(), Value::String(title));
    }
    Ok(Value::Object(out))
}

fn validate_stage_apply(args: &Value) -> Result<Value, String> {
    let obj = args
        .as_object()
        .ok_or_else(|| "stage_apply arguments must be a JSON object".to_owned())?;
    validate_object_keys(obj, STAGE_APPLY_KEYS, STAGE_APPLY_REQUIRED, "stage_apply")?;
    let node_id = validate_node_id(&obj["node_id"], "stage_apply.node_id")?;
    let summary = validate_title(&obj["summary"], "stage_apply")?;
    let raw_ops = obj
        .get("ops")
        .and_then(Value::as_array)
        .ok_or_else(|| "stage_apply.ops must be an array".to_owned())?;
    if raw_ops.is_empty() || raw_ops.len() > MAX_STAGE_OPS_PER_PROPOSAL {
        return Err(format!(
            "stage_apply.ops must contain 1 to {MAX_STAGE_OPS_PER_PROPOSAL} operations"
        ));
    }
    for (idx, item) in raw_ops.iter().enumerate() {
        let op_obj = item
            .as_object()
            .ok_or_else(|| format!("stage_apply.ops[{idx}] must be an object"))?;
        let op_name = op_obj
            .get("op")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("stage_apply.ops[{idx}].op must be a string"))?;
        if op_name.is_empty()
            || op_name.len() > 64
            || !op_name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_' || b.is_ascii_digit())
        {
            return Err(format!("stage_apply.ops[{idx}].op is invalid"));
        }
    }
    Ok(json!({
        "node_id": node_id,
        "summary": summary,
        "ops": raw_ops,
    }))
}

fn validate_kind(value: &Value, label: &str) -> Result<(NodeKind, &'static str), String> {
    match value.as_str() {
        Some("text") => Ok((NodeKind::Text, "text")),
        Some("image") => Ok((NodeKind::Image, "image")),
        Some("video") => Ok((NodeKind::Video, "video")),
        _ => Err(format!("{label}.kind must be 'text', 'image', or 'video'")),
    }
}

fn validate_role(value: &Value, kind: NodeKind, label: &str) -> Result<&'static str, String> {
    let raw = value
        .as_str()
        .ok_or_else(|| format!("{label}.role must be a string"))?;
    let (role, compatible) = match raw {
        "plain" => ("plain", true),
        "character" => ("character", kind == NodeKind::Image),
        "scene" => ("scene", kind == NodeKind::Image),
        "prop" => ("prop", kind == NodeKind::Image),
        "script" => ("script", kind == NodeKind::Text),
        "dialogue" => ("dialogue", kind == NodeKind::Text),
        "note" => ("note", kind == NodeKind::Text),
        "storyboard" => ("storyboard", kind == NodeKind::Text),
        _ => return Err(format!("{label}.role is unrecognized")),
    };
    if !compatible {
        return Err(format!("{label}.role is incompatible with node kind"));
    }
    Ok(role)
}

fn validate_inputs(value: &Value, label: &str) -> Result<Vec<u64>, String> {
    let items = value
        .as_array()
        .ok_or_else(|| format!("{label}.inputs must be an array of node IDs"))?;
    if items.len() > MAX_INPUTS_PER_NODE {
        return Err(format!(
            "{label}.inputs exceeds maximum of {MAX_INPUTS_PER_NODE} references"
        ));
    }
    let mut seen = BTreeSet::new();
    let mut ids = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let id = validate_node_id(item, &format!("{label}.inputs[{i}]"))?;
        if !seen.insert(id) {
            return Err(format!("{label}.inputs contains duplicate node ID"));
        }
        ids.push(id);
    }
    Ok(ids)
}

fn validate_node_id(value: &Value, field: &str) -> Result<u64, String> {
    let Some(id) = value.as_u64() else {
        return Err(format!("{field} must be an unsigned integer node ID"));
    };
    if id == 0 || id > MAX_NODE_ID {
        return Err(format!("{field} is out of valid node ID range"));
    }
    Ok(id)
}

fn validate_title(value: &Value, label: &str) -> Result<String, String> {
    let raw = value
        .as_str()
        .ok_or_else(|| format!("{label}.title must be a string"))?;
    if raw
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err(format!(
            "{label}.title contains forbidden control characters"
        ));
    }
    let title = raw.trim();
    if title.is_empty() {
        return Err(format!("{label}.title must not be empty"));
    }
    if title.len() > MAX_TITLE_BYTES {
        return Err(format!(
            "{label}.title exceeds {MAX_TITLE_BYTES} UTF-8 bytes"
        ));
    }
    Ok(title.to_owned())
}

fn validate_prompt(value: &Value, label: &str) -> Result<String, String> {
    let raw = value
        .as_str()
        .ok_or_else(|| format!("{label}.prompt must be a string"))?;
    if raw
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(format!(
            "{label}.prompt contains forbidden control characters"
        ));
    }
    if raw.trim().is_empty() {
        return Err(format!("{label}.prompt must not be empty"));
    }
    if raw.len() > MAX_PROMPT_BYTES {
        return Err(format!(
            "{label}.prompt exceeds {MAX_PROMPT_BYTES} UTF-8 bytes"
        ));
    }
    Ok(raw.to_owned())
}
