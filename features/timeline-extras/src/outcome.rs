//! Strict trusted `Role::Tool` outcome resolution and plain-language proposal
//! card presentation policy. Free of UI framework, core, and service crates.
use crate::MAX_SAFE_NODE_ID;
use std::collections::BTreeSet;

/// Matches `paida-core`'s bounded draft node count per proposal.
pub const MAX_DRAFT_NODES: usize = 6;

/// Generic issue text returned by `preview_proposal` for any non-pending proposal.
/// Suppressed for executed/rejected/approved cards and replaced with real notes for failures.
pub const GENERIC_NON_PENDING_ISSUE: &str = "该提案已处理或已失效";

/// Validated outcome status stored in a trusted `Role::Tool` record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolOutcomeStatus {
    Executed,
    Rejected,
    Failed,
}

impl ToolOutcomeStatus {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "executed" => Some(Self::Executed),
            "rejected" => Some(Self::Rejected),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

/// Sanitized representation of a strict `tool_outcome_text` JSON record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustedToolOutcome {
    pub call_id: String,
    pub name: String,
    pub status: ToolOutcomeStatus,
    pub affected_nodes: Vec<u64>,
    pub task_id: Option<u64>,
    pub note: String,
}

/// Structural role of a persisted conversation message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageOrigin {
    User,
    Assistant,
    Tool,
}

/// Lightweight view of one persisted message in sequence order.
#[derive(Clone, Debug)]
pub struct OutcomeMessage<'a> {
    pub id: u64,
    pub role: MessageOrigin,
    pub proposal_call_ids: &'a [&'a str],
    /// Parsed `call_id` string for any `Tool` message carrying JSON with `call_id`,
    /// used solely to detect conflicting or malformed duplicate records.
    pub raw_tool_call_id: Option<&'a str>,
    pub parsed_outcome: Option<&'a TrustedToolOutcome>,
}

/// Expected shape of `affected_nodes` derived from the proposal's own arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExpectedProposalKind {
    DraftNodes { expected_count: usize },
    RevisePrompt { target_node_id: u64 },
    Generation { target_node_id: Option<u64> },
    Other,
}

/// Scoped lookup parameters ensuring resolution stays within one project,
/// one active thread, and one complete assistant message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalQuery<'a> {
    pub project_matches: bool,
    pub thread_id: u64,
    pub active_thread_id: u64,
    pub assistant_idx: usize,
    pub assistant_complete: bool,
    pub call_id: &'a str,
    pub tool_name: &'a str,
    pub proposal_status: &'a str,
    pub expected: ExpectedProposalKind,
}

/// Resolves the unique trusted `Role::Tool` outcome belonging to a specific
/// proposal inside the active project and thread.
///
/// Fails closed (returns `None`) if:
/// - project or thread scope does not match,
/// - assistant message is incomplete or does not uniquely declare `call_id`,
/// - a later assistant message reuses `call_id` before any matching tool row,
/// - multiple or conflicting `Role::Tool` rows share `call_id`,
/// - `name`, `status`, or `affected_nodes` violate the proposal's contract.
pub fn resolve_trusted_outcome<'a>(
    messages: &'a [OutcomeMessage<'a>],
    query: &ProposalQuery<'_>,
) -> Option<&'a TrustedToolOutcome> {
    if !query.project_matches
        || query.thread_id == 0
        || query.thread_id != query.active_thread_id
        || !query.assistant_complete
        || query.call_id.is_empty()
        || query.tool_name.is_empty()
    {
        return None;
    }

    let expected_status = ToolOutcomeStatus::parse(query.proposal_status)?;
    let assistant = messages.get(query.assistant_idx)?;
    if assistant.role != MessageOrigin::Assistant {
        return None;
    }
    let declared_count = assistant
        .proposal_call_ids
        .iter()
        .filter(|&&id| id == query.call_id)
        .count();
    if declared_count != 1 {
        return None;
    }

    let mut match_count = 0usize;
    let mut candidate: Option<&'a TrustedToolOutcome> = None;

    for msg in &messages[query.assistant_idx + 1..] {
        match msg.role {
            MessageOrigin::User => continue,
            MessageOrigin::Assistant => {
                // Stop at the first later assistant turn that reuses this call_id;
                // subsequent tool records belong to that later turn or are ambiguous.
                if msg.proposal_call_ids.contains(&query.call_id) {
                    break;
                }
            }
            MessageOrigin::Tool => {
                let raw_matches = msg.raw_tool_call_id == Some(query.call_id);
                let parsed_matches = msg
                    .parsed_outcome
                    .is_some_and(|out| out.call_id == query.call_id);
                if !raw_matches && !parsed_matches {
                    continue;
                }
                match_count += 1;
                if match_count > 1 {
                    return None;
                }
                candidate = msg
                    .parsed_outcome
                    .filter(|out| out.call_id == query.call_id);
            }
        }
    }

    let out = candidate?;
    if out.name != query.tool_name || out.status != expected_status {
        return None;
    }
    let submitted = matches!(query.expected, ExpectedProposalKind::Generation { .. })
        && out.status == ToolOutcomeStatus::Executed;
    if out.task_id == Some(0) || out.task_id.is_some() != submitted {
        return None;
    }
    if !validate_affected_nodes(&out.affected_nodes, out.status, &query.expected) {
        return None;
    }
    Some(out)
}

fn validate_affected_nodes(
    ids: &[u64],
    status: ToolOutcomeStatus,
    expected: &ExpectedProposalKind,
) -> bool {
    if status != ToolOutcomeStatus::Executed {
        return ids.is_empty();
    }
    let mut seen = BTreeSet::new();
    for &id in ids {
        if id == 0 || id > MAX_SAFE_NODE_ID || !seen.insert(id) {
            return false;
        }
    }
    match *expected {
        ExpectedProposalKind::DraftNodes { expected_count } => {
            expected_count > 0 && expected_count <= MAX_DRAFT_NODES && ids.len() == expected_count
        }
        ExpectedProposalKind::RevisePrompt { target_node_id } => {
            target_node_id > 0 && target_node_id <= MAX_SAFE_NODE_ID && ids == [target_node_id]
        }
        ExpectedProposalKind::Generation { target_node_id } => {
            ids.len() == 1 && target_node_id.is_none_or(|target| ids[0] == target)
        }
        ExpectedProposalKind::Other => false,
    }
}

/// Visual badge tone assigned to a proposal card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardBadge {
    Pending,
    Approved,
    Executed,
    Rejected,
    Failed,
    Stale,
}

/// Explicit post-execution navigation button state for completed proposals only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocateAction {
    pub label: &'static str,
    pub enabled: bool,
    pub tooltip: String,
    pub live_node_ids: Vec<u64>,
}

/// Presentation policy computed without consulting UI frameworks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardPresentation {
    pub badge: CardBadge,
    pub issue: Option<String>,
    pub note: Option<String>,
    pub show_stale_refs: bool,
    pub show_diff: bool,
    pub locate: Option<LocateAction>,
}

/// Computes badge, error suppression, diff visibility, and completed locate action.
pub fn build_card_presentation(
    tool_name: &str,
    proposal_status: &str,
    preview_valid: bool,
    preview_issue: Option<String>,
    trusted_outcome: Option<&TrustedToolOutcome>,
    live_node_ids: Vec<u64>,
) -> CardPresentation {
    let real_preview_issue = preview_issue.filter(|msg| {
        let trimmed = msg.trim();
        !trimmed.is_empty() && trimmed != GENERIC_NON_PENDING_ISSUE
    });

    match proposal_status {
        "pending" => CardPresentation {
            badge: if preview_valid {
                CardBadge::Pending
            } else {
                CardBadge::Stale
            },
            issue: if preview_valid {
                None
            } else {
                real_preview_issue.or_else(|| Some("提案已过期，请刷新后重试".into()))
            },
            note: None,
            show_stale_refs: !preview_valid,
            show_diff: true,
            locate: None,
        },
        "executed" => {
            let locate = trusted_outcome
                .filter(|out| out.status == ToolOutcomeStatus::Executed)
                .and_then(|out| build_locate_action(tool_name, &out.affected_nodes, live_node_ids));
            CardPresentation {
                badge: CardBadge::Executed,
                issue: None,
                note: None,
                show_stale_refs: false,
                show_diff: false,
                locate,
            }
        }
        "rejected" | "cancelled" | "interrupted" => CardPresentation {
            badge: CardBadge::Rejected,
            issue: None,
            note: None,
            show_stale_refs: false,
            show_diff: false,
            locate: None,
        },
        "approved" => CardPresentation {
            badge: CardBadge::Approved,
            issue: None,
            note: Some("已确认并锁定，不会重复执行。".into()),
            show_stale_refs: false,
            show_diff: false,
            locate: None,
        },
        "completed" => CardPresentation {
            badge: CardBadge::Executed,
            issue: None,
            note: None,
            show_stale_refs: false,
            show_diff: false,
            locate: None,
        },
        "failed" => {
            let note_issue = trusted_outcome
                .filter(|out| out.status == ToolOutcomeStatus::Failed)
                .map(|out| out.note.trim())
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            CardPresentation {
                badge: CardBadge::Failed,
                issue: note_issue
                    .or(real_preview_issue)
                    .or_else(|| Some("画布变更执行失败，未应用更改".into())),
                note: None,
                show_stale_refs: false,
                show_diff: false,
                locate: None,
            }
        }
        "expired" => CardPresentation {
            badge: CardBadge::Stale,
            issue: real_preview_issue.or_else(|| Some("该提案已过期".into())),
            note: None,
            show_stale_refs: true,
            show_diff: false,
            locate: None,
        },
        _ => CardPresentation {
            badge: CardBadge::Stale,
            issue: real_preview_issue.or_else(|| Some("该提案状态异常，无法应用".into())),
            note: None,
            show_stale_refs: false,
            show_diff: false,
            locate: None,
        },
    }
}

fn build_locate_action(
    tool_name: &str,
    affected_nodes: &[u64],
    live_node_ids: Vec<u64>,
) -> Option<LocateAction> {
    if affected_nodes.is_empty() {
        return None;
    }
    let total = affected_nodes.len();
    let live = live_node_ids.len();
    let (label, tooltip) = match tool_name {
        "draft_nodes" => {
            let tip = if live == 0 {
                "对应草稿已删除或已撤销".to_owned()
            } else if live < total {
                format!(
                    "在画布中居中查看剩余 {live} 个草稿（{} 个已删除）",
                    total - live
                )
            } else if live == 1 {
                "在画布中居中查看已创建的草稿".to_owned()
            } else {
                format!("在画布中居中查看已创建的 {live} 个草稿")
            };
            ("定位草稿", tip)
        }
        "propose_generation" => {
            let tip = if live == 0 {
                "当前画布找不到生成目标"
            } else {
                "在画布中查看任务所对应的节点"
            };
            ("定位节点", tip.to_owned())
        }
        "revise_prompt" => {
            let tip = if live == 0 {
                "对应节点已删除".to_owned()
            } else {
                "在画布中查看该节点".to_owned()
            };
            ("查看节点", tip)
        }
        _ => return None,
    };
    Some(LocateAction {
        label,
        enabled: live > 0,
        tooltip,
        live_node_ids,
    })
}

/// Converts stored asset role identifiers to plain-language Chinese labels.
pub fn role_display_label(raw: &str) -> Option<&'static str> {
    match raw {
        "character" => Some("角色"),
        "scene" => Some("场景"),
        "prop" => Some("道具"),
        "script" => Some("剧本"),
        "dialogue" => Some("对白"),
        "note" => Some("手记"),
        "storyboard" => Some("分镜"),
        _ => None,
    }
}
