//! Strict proposal validation, preview generation, staleness checks, and
//! single-undo transaction execution against the originally explicit refs.
use super::context::{MAX_NODE_ID, extract_tool_call_id, kind_str, node_fingerprint, role_str};
use super::generation::{self, GenerationPreview, Intent};
use crate::{
    Session,
    canvas::{AssetRole, Board, Id, Kind},
    conversations::{Delivery, Proposal, Reference, Role, Thread},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{collections::BTreeSet, path::Path};

const MAX_DRAFT_NODES: usize = 6;
const MAX_INPUTS_PER_NODE: usize = 32;
const MAX_TITLE_BYTES: usize = 512;
const MAX_PROMPT_BYTES: usize = 32_768;
const MAX_CALL_ID_BYTES: usize = 128;

/// Read-only preview of a proposed canvas edit on an existing node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TargetPreview {
    pub node_id: u64,
    pub old_title: String,
    pub new_title: String,
    pub old_prompt: String,
    pub new_prompt: String,
}

/// Read-only preview of a proposed new canvas draft node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DraftPreview {
    pub kind: String,
    pub role: Option<String>,
    pub title: String,
    pub prompt: String,
    pub inputs: Vec<u64>,
}

/// Read-only preview of a proposed structured 3D Director Stage update.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StagePreview {
    pub node_id: u64,
    pub title: String,
    pub summary: String,
    pub op_count: usize,
    pub measured_protected: bool,
}

/// User-facing preview for confirming or rejecting a director tool proposal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProposalPreview {
    pub call_id: String,
    pub name: String,
    pub status: String,
    pub targets: Vec<TargetPreview>,
    pub drafts: Vec<DraftPreview>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stage_edits: Vec<StagePreview>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<GenerationPreview>,
    pub stale_refs: Vec<u64>,
    pub valid: bool,
    pub issue: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct DraftSpec {
    pub kind: Kind,
    pub title: String,
    pub prompt: String,
    pub inputs: Vec<u64>,
    pub role: Option<AssetRole>,
}

#[derive(Clone, Debug)]
pub(crate) struct ReviseSpec {
    pub node_id: u64,
    pub prompt: String,
    pub title: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct StageApplySpec {
    pub node_id: u64,
    pub summary: String,
    pub ops: Vec<paida_stage3d::StageOp>,
}

#[derive(Clone, Debug)]
pub(crate) enum ParsedProposal {
    DraftNodes(Vec<DraftSpec>),
    RevisePrompt(ReviseSpec),
    StageApply(StageApplySpec),
    Generation(Box<Intent>),
}

pub(crate) struct ProposalContext {
    pub assistant_idx: usize,
    pub prop_idx: usize,
    pub user_refs: Vec<Reference>,
    pub proposal: Proposal,
}

/// Validate a tool call strictly against the turn's explicit reference set.
/// Used both in the worker before accepting a proposal and during approval.
pub(crate) fn validate_call_against_refs(
    call_id: &str,
    name: &str,
    arguments: &Value,
    explicit_refs: &BTreeSet<u64>,
) -> Result<ParsedProposal, String> {
    if call_id.is_empty()
        || call_id.len() > MAX_CALL_ID_BYTES
        || !call_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err("工具调用编号格式无效".into());
    }
    let parsed = parse_proposal_args(name, arguments)?;
    match &parsed {
        ParsedProposal::Generation(intent) => intent.check_scope(explicit_refs)?,
        ParsedProposal::DraftNodes(nodes) => {
            for spec in nodes {
                for &input_id in &spec.inputs {
                    if !explicit_refs.contains(&input_id) {
                        return Err(format!(
                            "提案引用了未授权或超出范围的节点 {input_id}，已拒绝"
                        ));
                    }
                }
            }
        }
        ParsedProposal::RevisePrompt(spec) => {
            if !explicit_refs.contains(&spec.node_id) {
                return Err(format!(
                    "提案试图修改未显式引用的节点 {}，已拒绝",
                    spec.node_id
                ));
            }
        }
        ParsedProposal::StageApply(spec) => {
            if !explicit_refs.contains(&spec.node_id) {
                return Err(format!(
                    "3D 导演台提案试图修改未显式引用的节点 {}，已拒绝",
                    spec.node_id
                ));
            }
            for inner_id in stage_op_referenced_nodes(&spec.ops) {
                if !explicit_refs.contains(&inner_id) {
                    return Err(format!(
                        "3D 导演台提案引用了未显式引用的节点 {inner_id}，已拒绝"
                    ));
                }
            }
        }
    }
    Ok(parsed)
}

pub(crate) fn find_proposal_context(
    thread: &Thread,
    message_id: u64,
    call_id: &str,
) -> Result<ProposalContext, String> {
    if message_id == 0 || call_id.is_empty() {
        return Err("消息编号或调用编号无效".into());
    }
    let assistant_idx = thread
        .messages
        .iter()
        .position(|m| m.id == message_id)
        .ok_or_else(|| format!("找不到消息 {message_id}"))?;
    let assistant = &thread.messages[assistant_idx];
    if assistant.role != Role::Assistant {
        return Err("目标消息不是导演回复".into());
    }
    if assistant.state != Delivery::Complete {
        return Err("仅已完整结束的回复提案可以处理".into());
    }

    let user_idx = thread.messages[..assistant_idx]
        .iter()
        .rposition(|m| m.role == Role::User)
        .ok_or("找不到该提案对应的原始用户请求")?;
    if thread.messages[user_idx + 1..assistant_idx]
        .iter()
        .any(|m| m.role == Role::Assistant)
    {
        return Err("提案与原始用户请求的配对关系异常".into());
    }

    let user_refs = thread.messages[user_idx].refs.clone();
    let mut seen_refs = BTreeSet::new();
    for r in &user_refs {
        if r.node_id == 0 || r.node_id > MAX_NODE_ID || !seen_refs.insert(r.node_id) {
            return Err("原始引用记录无效或存在重复".into());
        }
    }

    let matching_indices: Vec<usize> = assistant
        .proposals
        .iter()
        .enumerate()
        .filter_map(|(i, p)| (p.call_id == call_id).then_some(i))
        .collect();
    let prop_idx = match matching_indices.as_slice() {
        [] => return Err(format!("找不到提案 {call_id}")),
        [only] => *only,
        _ => return Err("消息中存在重复的提案调用编号".into()),
    };

    if thread
        .messages
        .iter()
        .filter(|m| m.role == Role::Tool)
        .any(|m| extract_tool_call_id(&m.text).as_deref() == Some(call_id))
    {
        return Err("该提案已有执行或处理记录，不能重复操作".into());
    }

    Ok(ProposalContext {
        assistant_idx,
        prop_idx,
        user_refs,
        proposal: assistant.proposals[prop_idx].clone(),
    })
}

/// Build a read-only preview showing drafted nodes, target diffs, and any
/// stale or deleted references without touching the board or network.
pub fn preview_proposal(
    board: &Board,
    root: &Path,
    user_refs: &[Reference],
    proposal: &Proposal,
) -> ProposalPreview {
    preview_on_canvas(board, root, user_refs, proposal, board.active_canvas_id())
}

/// The project conversation list is shared. An approval must still land on
/// the originating canvas, even when the proposal has no node references.
pub fn preview_on_canvas(
    board: &Board,
    root: &Path,
    user_refs: &[Reference],
    proposal: &Proposal,
    canvas_id: Id,
) -> ProposalPreview {
    let mut preview = ProposalPreview {
        call_id: proposal.call_id.clone(),
        name: proposal.name.clone(),
        status: proposal.status.clone(),
        targets: Vec::new(),
        drafts: Vec::new(),
        stage_edits: Vec::new(),
        generation: None,
        stale_refs: Vec::new(),
        valid: false,
        issue: None,
    };

    if board.active_canvas_id() != canvas_id {
        let name = board
            .canvas_pages()
            .into_iter()
            .find(|c| c.id == canvas_id)
            .map(|c| c.name);
        preview.issue = Some(match name {
            Some(name) => format!("请切回「{name}」查看和应用这条提案"),
            None => "提案所属画布已不可用".into(),
        });
        return preview;
    }
    let mut ref_ids = BTreeSet::new();
    for r in user_refs {
        if r.node_id == 0 || r.node_id > MAX_NODE_ID || !ref_ids.insert(r.node_id) {
            preview.issue = Some("原始引用记录无效或存在重复".into());
            return preview;
        }
    }

    let parsed = match validate_call_against_refs(
        &proposal.call_id,
        &proposal.name,
        &proposal.arguments,
        &ref_ids,
    ) {
        Ok(p) => p,
        Err(err) => {
            preview.issue = Some(err);
            return preview;
        }
    };

    match &parsed {
        ParsedProposal::Generation(intent) => {
            match intent.preview(board, root) {
                Ok(details) => preview.generation = Some(details),
                Err(issue) => {
                    preview.stale_refs = find_stale_refs(board, root, user_refs);
                    preview.issue = Some(issue);
                    return preview;
                }
            }
            if proposal.status == "pending"
                && let Err(issue) = intent.validate_destination(board)
            {
                preview.issue = Some(issue);
                return preview;
            }
        }
        ParsedProposal::DraftNodes(nodes) => {
            for spec in nodes {
                let kind = kind_str(spec.kind).unwrap_or("text").to_owned();
                preview.drafts.push(DraftPreview {
                    kind,
                    role: spec.role.map(|r| role_str(r).to_owned()),
                    title: spec.title.clone(),
                    prompt: spec.prompt.clone(),
                    inputs: spec.inputs.clone(),
                });
            }
        }
        ParsedProposal::RevisePrompt(spec) => {
            if let Some(node) = board.get(spec.node_id) {
                preview.targets.push(TargetPreview {
                    node_id: spec.node_id,
                    old_title: node.title.clone(),
                    new_title: spec.title.clone().unwrap_or_else(|| node.title.clone()),
                    old_prompt: node.prompt.clone(),
                    new_prompt: spec.prompt.clone(),
                });
            }
        }
        ParsedProposal::StageApply(spec) => {
            let Some(node) = board.get(spec.node_id) else {
                preview.issue = Some(format!("找不到 3D 导演台节点 {}", spec.node_id));
                return preview;
            };
            if node.kind != Kind::Stage3D {
                preview.issue = Some("stage_apply 只能作用于 3D 导演台节点".into());
                return preview;
            }
            let measured_protected = node
                .stage
                .as_ref()
                .and_then(|st| crate::stage::load_stage_scene_file(root, &st.stage_id).ok())
                .is_some_and(|scene| {
                    scene
                        .calibration
                        .room
                        .as_ref()
                        .is_some_and(|r| r.source == paida_stage3d::GeometrySource::Measured)
                        || scene
                            .props
                            .iter()
                            .any(|p| p.source == paida_stage3d::GeometrySource::Measured)
                });
            preview.stage_edits.push(StagePreview {
                node_id: spec.node_id,
                title: node.title.clone(),
                summary: spec.summary.clone(),
                op_count: spec.ops.len(),
                measured_protected,
            });
        }
    }

    let stale = find_stale_refs(board, root, user_refs);
    if !stale.is_empty() {
        preview.stale_refs = stale;
        preview.issue = Some("原始引用节点已被修改或删除，提案已过期".into());
        return preview;
    }

    if proposal.status != "pending" {
        preview.issue = Some("该提案已处理或已失效".into());
        return preview;
    }

    preview.valid = true;
    preview
}

pub(crate) fn find_stale_refs(board: &Board, root: &Path, user_refs: &[Reference]) -> Vec<u64> {
    let mut stale = Vec::new();
    for r in user_refs {
        let matches = (|| -> bool {
            let Some(node) = board.get(r.node_id) else {
                return false;
            };
            let Ok(kind) = kind_str(node.kind) else {
                return false;
            };
            if kind != r.kind {
                return false;
            }
            let Ok(current_fp) = node_fingerprint(node, root) else {
                return false;
            };
            current_fp == r.version
        })();
        if !matches {
            stale.push(r.node_id);
        }
    }
    stale
}

/// Apply an already-validated and durably claimed proposal inside a single
/// undoable `Session::transaction` using existing `create_with_role`, `link`,
/// and `edit_text` APIs. Never consults `session.selected` to target nodes.
pub(crate) fn execute_proposal(
    session: &mut Session,
    parsed: ParsedProposal,
    user_refs: &[Reference],
) -> Result<Vec<Id>, String> {
    let center = session.board.view.world(session.viewport.center());
    let fallback_anchor = user_refs.first().map(|r| r.node_id);

    session.transaction(|s| match parsed {
        ParsedProposal::Generation(_) => Err("生成提案请通过专用的预检和提交操作发起".into()),
        ParsedProposal::DraftNodes(nodes) => {
            let items: Vec<(Option<Id>, [f32; 2])> = nodes
                .iter()
                .map(|spec| {
                    let anchor = spec
                        .inputs
                        .first()
                        .copied()
                        .or_else(|| fallback_anchor.filter(|&aid| s.board.get(aid).is_some()));
                    (anchor, spec.kind.default_size())
                })
                .collect();
            let positions = super::placement::plan_draft_positions(&s.board, center, &items)?;
            let mut created = Vec::with_capacity(nodes.len());
            for (spec, pos) in nodes.into_iter().zip(positions) {
                let id =
                    s.create_with_role(spec.kind, pos, &spec.title, &spec.prompt, spec.role)?;
                for input_id in spec.inputs {
                    s.link(input_id, id, true)?;
                }
                created.push(id);
            }
            s.selected = created.clone();
            Ok(created)
        }
        ParsedProposal::RevisePrompt(spec) => {
            s.edit_text(spec.node_id, spec.title, Some(spec.prompt))?;
            Ok(vec![spec.node_id])
        }
        ParsedProposal::StageApply(spec) => {
            // Director proposals NEVER overwrite Measured calibration geometry.
            s.stage_apply(spec.node_id, &spec.ops, false)?;
            Ok(vec![spec.node_id])
        }
    })
}

pub(crate) fn tool_outcome_text(
    call_id: &str,
    name: &str,
    status: &str,
    affected_nodes: &[u64],
    note: &str,
) -> String {
    json!({
        "call_id": call_id,
        "name": name,
        "status": status,
        "affected_nodes": affected_nodes,
        "note": note,
    })
    .to_string()
}

fn parse_proposal_args(name: &str, args: &Value) -> Result<ParsedProposal, String> {
    match name {
        generation::TOOL => Intent::parse(args)
            .map(Box::new)
            .map(ParsedProposal::Generation),
        "draft_nodes" => parse_draft_nodes(args).map(ParsedProposal::DraftNodes),
        "revise_prompt" => parse_revise_prompt(args).map(ParsedProposal::RevisePrompt),
        "stage_apply" => parse_stage_apply(args).map(ParsedProposal::StageApply),
        _ => Err("不支持的导演提案类型".into()),
    }
}

fn parse_stage_apply(args: &Value) -> Result<StageApplySpec, String> {
    let obj = args.as_object().ok_or("stage_apply 参数必须是 JSON 对象")?;
    check_object_keys(
        obj,
        &["node_id", "summary", "ops"],
        &["node_id", "summary", "ops"],
        "stage_apply",
    )?;
    let node_id = parse_node_id(&obj["node_id"], "stage_apply.node_id")?;
    let summary = parse_title(&obj["summary"], "stage_apply")?;
    let raw_ops = obj
        .get("ops")
        .and_then(Value::as_array)
        .ok_or("stage_apply.ops 必须是数组")?;
    if raw_ops.is_empty() || raw_ops.len() > 32 {
        return Err("stage_apply.ops 需包含 1 至 32 条操作".into());
    }
    let ops: Vec<paida_stage3d::StageOp> = serde_json::from_value(Value::Array(raw_ops.clone()))
        .map_err(|e| {
            format!(
                "stage_apply.ops 参数无效：{}",
                e.to_string().chars().take(120).collect::<String>()
            )
        })?;
    Ok(StageApplySpec {
        node_id,
        summary,
        ops,
    })
}

fn stage_op_referenced_nodes(ops: &[paida_stage3d::StageOp]) -> Vec<u64> {
    use paida_stage3d::StageOp;
    let mut ids = Vec::new();
    for op in ops {
        match op {
            StageOp::AddActor { character_node, .. }
            | StageOp::UpdateActor { character_node, .. } => {
                if let Some(id) = character_node {
                    ids.push(*id);
                }
            }
            StageOp::AddProp { material_node, .. } | StageOp::UpdateProp { material_node, .. } => {
                if let Some(id) = material_node {
                    ids.push(*id);
                }
            }
            StageOp::SetEnvironment {
                bg_source_node: Some(Some(id)),
                ..
            } => ids.push(*id),
            _ => {}
        }
    }
    ids
}

fn check_object_keys(
    obj: &Map<String, Value>,
    allowed: &[&str],
    required: &[&str],
    label: &str,
) -> Result<(), String> {
    for key in obj.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("{label}包含未允许字段"));
        }
    }
    for &key in required {
        if !obj.contains_key(key) {
            return Err(format!("{label}缺少必填字段 {key}"));
        }
    }
    Ok(())
}

fn parse_draft_nodes(args: &Value) -> Result<Vec<DraftSpec>, String> {
    let obj = args.as_object().ok_or("draft_nodes 参数必须是 JSON 对象")?;
    check_object_keys(obj, &["nodes"], &["nodes"], "draft_nodes")?;
    let raw_nodes = obj
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or("draft_nodes.nodes 必须是数组")?;
    if raw_nodes.is_empty() || raw_nodes.len() > MAX_DRAFT_NODES {
        return Err(format!("draft_nodes 需包含 1 至 {MAX_DRAFT_NODES} 个节点"));
    }

    let mut out = Vec::with_capacity(raw_nodes.len());
    for (i, item) in raw_nodes.iter().enumerate() {
        let label = format!("draft_nodes.nodes[{i}]");
        let nobj = item
            .as_object()
            .ok_or_else(|| format!("{label} 必须是对象"))?;
        check_object_keys(
            nobj,
            &["kind", "title", "prompt", "inputs", "role"],
            &["kind", "title", "prompt", "inputs"],
            &label,
        )?;
        let kind = match nobj["kind"].as_str() {
            Some("text") => Kind::Text,
            Some("image") => Kind::Image,
            Some("video") => Kind::Video,
            _ => return Err(format!("{label}.kind 仅支持 text、image 或 video")),
        };
        let title = parse_title(&nobj["title"], &label)?;
        let prompt = parse_prompt(&nobj["prompt"], &label)?;
        let inputs = parse_inputs(&nobj["inputs"], &label)?;
        let role = match nobj.get("role") {
            None => None,
            Some(v) => {
                let raw = v
                    .as_str()
                    .ok_or_else(|| format!("{label}.role 必须是字符串"))?;
                let parsed: AssetRole = serde_json::from_value(Value::String(raw.to_owned()))
                    .map_err(|_| format!("{label}.role 无法识别"))?;
                parsed.validate(kind)?;
                Some(parsed)
            }
        };
        out.push(DraftSpec {
            kind,
            title,
            prompt,
            inputs,
            role,
        });
    }
    Ok(out)
}

fn parse_revise_prompt(args: &Value) -> Result<ReviseSpec, String> {
    let obj = args
        .as_object()
        .ok_or("revise_prompt 参数必须是 JSON 对象")?;
    check_object_keys(
        obj,
        &["node_id", "prompt", "title"],
        &["node_id", "prompt"],
        "revise_prompt",
    )?;
    let node_id = parse_node_id(&obj["node_id"], "revise_prompt.node_id")?;
    let prompt = parse_prompt(&obj["prompt"], "revise_prompt")?;
    let title = match obj.get("title") {
        None => None,
        Some(v) => Some(parse_title(v, "revise_prompt")?),
    };
    Ok(ReviseSpec {
        node_id,
        prompt,
        title,
    })
}

fn parse_inputs(val: &Value, label: &str) -> Result<Vec<u64>, String> {
    let items = val
        .as_array()
        .ok_or_else(|| format!("{label}.inputs 必须是节点编号数组"))?;
    if items.len() > MAX_INPUTS_PER_NODE {
        return Err(format!("{label}.inputs 超过 {MAX_INPUTS_PER_NODE} 个上限"));
    }
    let mut seen = BTreeSet::new();
    let mut ids = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let id = parse_node_id(item, &format!("{label}.inputs[{i}]"))?;
        if !seen.insert(id) {
            return Err(format!("{label}.inputs 包含重复节点编号 {id}"));
        }
        ids.push(id);
    }
    Ok(ids)
}

fn parse_node_id(val: &Value, field: &str) -> Result<u64, String> {
    let id = val
        .as_u64()
        .ok_or_else(|| format!("{field} 必须是正整数节点编号"))?;
    if id == 0 || id > MAX_NODE_ID {
        return Err(format!("{field} 超出有效节点编号范围"));
    }
    Ok(id)
}

fn parse_title(val: &Value, label: &str) -> Result<String, String> {
    let raw = val
        .as_str()
        .ok_or_else(|| format!("{label}.title 必须是字符串"))?;
    if raw
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err(format!("{label}.title 不能包含换行或控制字符"));
    }
    let title = raw.trim();
    if title.is_empty() {
        return Err(format!("{label}.title 不能为空"));
    }
    if title.len() > MAX_TITLE_BYTES {
        return Err(format!("{label}.title 超过 {MAX_TITLE_BYTES} 字节限制"));
    }
    Ok(title.to_owned())
}

fn parse_prompt(val: &Value, label: &str) -> Result<String, String> {
    let raw = val
        .as_str()
        .ok_or_else(|| format!("{label}.prompt 必须是字符串"))?;
    if raw
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(format!("{label}.prompt 包含不允许的控制字符"));
    }
    if raw.trim().is_empty() {
        return Err(format!("{label}.prompt 不能为空"));
    }
    if raw.len() > MAX_PROMPT_BYTES {
        return Err(format!("{label}.prompt 超过 {MAX_PROMPT_BYTES} 字节限制"));
    }
    Ok(raw.to_owned())
}
