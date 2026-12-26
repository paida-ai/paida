//! Strict `Role::Tool` outcome deserialization, proposal-node resolution, and
//! explicit safe-viewport navigation away from the Director floating overlay.
use super::chat::DIRECTOR_RT;
use super::*;
use crate::canvas::{Board, Id, Kind};
use paida_core::conversations::{Delivery, Proposal, Reference, Role, Thread};
use paida_feature_timeline_extras::{
    ExpectedProposalKind, MessageOrigin, OutcomeMessage, ProposalQuery, ToolOutcomeStatus,
    TrustedToolOutcome, fit_viewport_for_rects, resolve_trusted_outcome, safe_canvas_bounds,
};
use paida_kernel::{Bounds, Rect, Size};
use paida_service::{
    Operation,
    operations::{Many, Viewport},
};
use serde::Deserialize;
use serde_json::Value;
use session_view::ProposalTargetVm;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolOutcomeJson {
    call_id: String,
    name: String,
    status: String,
    affected_nodes: Vec<u64>,
    #[serde(default, deserialize_with = "task_id_when_present")]
    task_id: Option<u64>,
    note: String,
}

fn task_id_when_present<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<u64>, D::Error> {
    u64::deserialize(de).map(Some)
}

/// Strictly parses `paida_core`'s `tool_outcome_text` JSON payload.
/// Rejects extra keys, missing keys, duplicate keys, trailing bytes, or non-integer IDs.
pub(super) fn parse_tool_outcome(raw: &str) -> Option<TrustedToolOutcome> {
    let parsed: ToolOutcomeJson = serde_json::from_str(raw).ok()?;
    let status = ToolOutcomeStatus::parse(&parsed.status)?;
    let submitted = parsed.name == "propose_generation" && status == ToolOutcomeStatus::Executed;
    if parsed.task_id.is_some() != submitted || parsed.task_id == Some(0) {
        return None;
    }
    Some(TrustedToolOutcome {
        call_id: parsed.call_id,
        name: parsed.name,
        status,
        affected_nodes: parsed.affected_nodes,
        task_id: parsed.task_id,
        note: parsed.note,
    })
}

/// Extracts `call_id` string from any JSON object stored in a `Role::Tool` row
/// so malformed or conflicting duplicate tool rows fail closed during resolution.
pub(super) fn raw_tool_call_id(raw: &str) -> Option<String> {
    let val: Value = serde_json::from_str(raw).ok()?;
    val.get("call_id")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Derives the expected `affected_nodes` shape and optional created node kinds
/// from the proposal's own arguments.
pub(super) fn expected_proposal(proposal: &Proposal) -> (ExpectedProposalKind, Vec<Kind>) {
    match proposal.name.as_str() {
        "propose_generation" => {
            let kind = match proposal.arguments.get("kind").and_then(Value::as_str) {
                Some("image") => Kind::Image,
                Some("video") => Kind::Video,
                _ => return (ExpectedProposalKind::Other, Vec::new()),
            };
            let target_node_id = match proposal.arguments.get("target_node_id") {
                Some(Value::Null) | None => None,
                Some(value) => match value.as_u64() {
                    Some(id) if id > 0 => Some(id),
                    _ => return (ExpectedProposalKind::Other, Vec::new()),
                },
            };
            (
                ExpectedProposalKind::Generation { target_node_id },
                vec![kind],
            )
        }
        "draft_nodes" => {
            let Some(nodes) = proposal
                .arguments
                .get("nodes")
                .and_then(Value::as_array)
                .filter(|arr| !arr.is_empty())
            else {
                return (ExpectedProposalKind::Other, Vec::new());
            };
            let mut kinds = Vec::with_capacity(nodes.len());
            for item in nodes {
                let Some(kind) =
                    item.get("kind")
                        .and_then(Value::as_str)
                        .and_then(|raw| match raw {
                            "text" => Some(Kind::Text),
                            "image" => Some(Kind::Image),
                            "video" => Some(Kind::Video),
                            _ => None,
                        })
                else {
                    return (ExpectedProposalKind::Other, Vec::new());
                };
                kinds.push(kind);
            }
            (
                ExpectedProposalKind::DraftNodes {
                    expected_count: kinds.len(),
                },
                kinds,
            )
        }
        "revise_prompt" | "stage_apply" => {
            match proposal.arguments.get("node_id").and_then(Value::as_u64) {
                Some(target_node_id) if target_node_id > 0 => (
                    ExpectedProposalKind::RevisePrompt { target_node_id },
                    Vec::new(),
                ),
                _ => (ExpectedProposalKind::Other, Vec::new()),
            }
        }
        _ => (ExpectedProposalKind::Other, Vec::new()),
    }
}

/// Resolves the unique trusted `Role::Tool` outcome owned by one proposal in
/// the active project and thread.
pub(super) fn resolve_proposal_outcome(
    project_matches: bool,
    active_thread_id: u64,
    thread: &Thread,
    assistant_idx: usize,
    proposal: &Proposal,
) -> Option<(TrustedToolOutcome, Vec<Kind>)> {
    let assistant = thread.messages.get(assistant_idx)?;
    if assistant.role != Role::Assistant {
        return None;
    }
    let (expected, expected_kinds) = expected_proposal(proposal);
    let call_id_lists: Vec<Vec<&str>> = thread
        .messages
        .iter()
        .map(|m| {
            if m.role == Role::Assistant {
                m.proposals.iter().map(|p| p.call_id.as_str()).collect()
            } else {
                Vec::new()
            }
        })
        .collect();
    let raw_ids: Vec<Option<String>> = thread
        .messages
        .iter()
        .map(|m| {
            if m.role == Role::Tool {
                raw_tool_call_id(&m.text)
            } else {
                None
            }
        })
        .collect();
    let parsed_outcomes: Vec<Option<TrustedToolOutcome>> = thread
        .messages
        .iter()
        .map(|m| {
            if m.role == Role::Tool {
                parse_tool_outcome(&m.text)
            } else {
                None
            }
        })
        .collect();

    let views: Vec<OutcomeMessage<'_>> = thread
        .messages
        .iter()
        .enumerate()
        .map(|(i, m)| OutcomeMessage {
            id: m.id,
            role: match m.role {
                Role::User => MessageOrigin::User,
                Role::Assistant => MessageOrigin::Assistant,
                Role::Tool => MessageOrigin::Tool,
            },
            proposal_call_ids: call_id_lists[i].as_slice(),
            raw_tool_call_id: raw_ids[i].as_deref(),
            parsed_outcome: parsed_outcomes[i].as_ref(),
        })
        .collect();

    let query = ProposalQuery {
        project_matches,
        thread_id: thread.id,
        active_thread_id,
        assistant_idx,
        assistant_complete: assistant.state == Delivery::Complete,
        call_id: &proposal.call_id,
        tool_name: &proposal.name,
        proposal_status: &proposal.status,
        expected,
    };
    let resolved = resolve_trusted_outcome(&views, &query)?;
    Some((resolved.clone(), expected_kinds))
}

/// Filters resolved `affected_nodes` to nodes still live on the canvas board,
/// verifying expected node kinds for `draft_nodes`.
pub(super) fn live_outcome_ids(
    board: &Board,
    outcome: &TrustedToolOutcome,
    expected_kinds: &[Kind],
) -> Vec<Id> {
    outcome
        .affected_nodes
        .iter()
        .enumerate()
        .filter_map(|(idx, &id)| {
            let node = board.get(id)?;
            if !expected_kinds.is_empty() && expected_kinds.get(idx) != Some(&node.kind) {
                return None;
            }
            Some(id)
        })
        .collect()
}

/// Checks whether the runtime's initialized project root matches the active session.
pub(super) fn project_scope_matches(s: &Studio) -> bool {
    s.session.storage.project.is_some()
        && s.shell
            .work
            .slots
            .get(&DIRECTOR_RT)
            .and_then(|rt| rt.initialized_root.as_deref())
            == Some(s.session.root.as_path())
}

/// Plain-language label for a node ID referenced in proposal cards.
pub(super) fn node_display_label(board: &Board, user_refs: &[Reference], id: u64) -> String {
    if let Some(node) = board.get(id)
        && !node.title.trim().is_empty()
    {
        return node.title.clone();
    }
    if let Some(r) = user_refs.iter().find(|r| r.node_id == id)
        && !r.title.trim().is_empty()
    {
        return r.title.clone();
    }
    format!("节点 {id}")
}

/// Builds a non-diff target summary when a non-pending `revise_prompt` target
/// has been deleted from the live board.
pub(super) fn revise_fallback_target(
    board: &Board,
    user_refs: &[Reference],
    proposal: &Proposal,
) -> Option<ProposalTargetVm> {
    if proposal.name != "revise_prompt" {
        return None;
    }
    let node_id = proposal.arguments.get("node_id")?.as_u64()?;
    let new_prompt = proposal.arguments.get("prompt")?.as_str()?.to_owned();
    let title = proposal
        .arguments
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| node_display_label(board, user_refs, node_id));
    Some(ProposalTargetVm {
        node_id,
        old_title: title.clone(),
        new_title: title,
        old_prompt: String::new(),
        new_prompt,
    })
}

/// Centers and fits live nodes from a completed, trusted proposal execution
/// inside the unobstructed canvas region away from the right floating overlay.
/// Only invoked on an explicit user click.
pub(super) fn locate_proposal_nodes(
    s: &mut Studio,
    thread_id: u64,
    message_id: u64,
    call_id: &str,
) {
    if !project_scope_matches(s) {
        return;
    }
    let Some(thread) = s
        .session
        .director_current()
        .filter(|t| t.id == thread_id)
        .cloned()
    else {
        return;
    };
    let Some(assistant_idx) = thread.messages.iter().position(|m| m.id == message_id) else {
        return;
    };
    let msg = &thread.messages[assistant_idx];
    if msg.role != Role::Assistant || msg.state != Delivery::Complete {
        return;
    }
    let Some(proposal) = msg.proposals.iter().find(|p| p.call_id == call_id) else {
        return;
    };
    if proposal.status != "executed" {
        return;
    }
    let Some((outcome, expected_kinds)) =
        resolve_proposal_outcome(true, thread.id, &thread, assistant_idx, proposal)
    else {
        return;
    };
    let live = live_outcome_ids(&s.board, &outcome, &expected_kinds);
    if live.is_empty() {
        let notice = if proposal.name == "draft_nodes" {
            "对应草稿已删除或已撤销"
        } else {
            "对应节点已删除"
        };
        s.session.jobs.note(notice);
        return;
    }

    let [canvas_w, h] = s.editor.viewport.get();
    let window_w = s.shell.work.window_width.get().max(canvas_w);
    s.enter_stage(s.shell.work.canvas());
    // A stage change can restore a temporarily floating pinned panel.
    let w = super::dock::workspace_width(s, window_w);
    let rects: Vec<Rect> = live
        .iter()
        .filter_map(|id| s.board.get(*id))
        .map(|n| Rect::new(n.pos[0], n.pos[1], n.size[0], n.size[1]))
        .collect();
    if rects.is_empty() {
        return;
    }

    let bottom_pad = metrics::VIEW_CONTROLS[1] + 2. * space::SM + space::MD;
    let work_bounds = Bounds::new(
        s.shell.left(w) + 68.,
        metrics::TITLE_BAR + metrics::STUDIO_HEAD + space::XS,
        (w - space::LG).max(80.),
        (h - bottom_pad).max(160.),
    );
    let overlay = s
        .shell
        .work
        .assistant
        .then(|| super::floating::panel_rect(s, window_w, h))
        .filter(|_| !s.shell.work.floating.dock.pinned || !super::dock::available(s, window_w));
    let safe = safe_canvas_bounds(Size::new(w, h), work_bounds, overlay, space::MD);
    let Some((offset, zoom)) =
        fit_viewport_for_rects(&rects, safe, s.board.view.zoom, space::MD, 0.05, 1.5)
    else {
        return;
    };
    if s.edit(Operation::Select(Many { node_ids: live })) {
        s.edit(Operation::View(Viewport {
            fit: false,
            offset: Some(offset),
            zoom: Some(zoom),
        }));
    }
}
