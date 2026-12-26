//! Concrete view-model types and Unicode-safe windowing helpers for `session-view`.

/// Default number of trailing timeline messages rendered at once.
pub const DEFAULT_WINDOW_LIMIT: usize = 48;

/// Maximum Unicode scalar values per rendered text chunk to keep long messages responsive.
pub const MAX_SEGMENT_CHARS: usize = 1200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimelineRole {
    User,
    Assistant,
    Tool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimelineDelivery {
    Streaming,
    Complete,
    Stopped,
    Failed,
    Interrupted,
}

impl TimelineDelivery {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Streaming => "回复中…",
            Self::Complete => "",
            Self::Stopped => "已停止",
            Self::Failed => "回复失败",
            Self::Interrupted => "回复中断",
        }
    }

    pub const fn is_terminal_problem(self) -> bool {
        matches!(self, Self::Stopped | Self::Failed | Self::Interrupted)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineRefVm {
    pub node_id: u64,
    pub title: String,
    pub kind_label: String,
    pub alive: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProposalStatus {
    Pending,
    Approved,
    Executed,
    Rejected,
    Failed,
    Stale,
}

impl ProposalStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pending => "待确认",
            Self::Approved => "已锁定",
            Self::Executed => "已应用",
            Self::Rejected => "已拒绝",
            Self::Failed => "执行失败",
            Self::Stale => "已过期",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalTargetVm {
    pub node_id: u64,
    pub old_title: String,
    pub new_title: String,
    pub old_prompt: String,
    pub new_prompt: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalDraftVm {
    pub kind_label: String,
    pub role_label: Option<String>,
    pub title: String,
    pub prompt: String,
    pub inputs: Vec<u64>,
    pub input_labels: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalLocateVm {
    pub label: String,
    pub enabled: bool,
    pub tooltip: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenerationCardVm {
    pub destination: String,
    pub sources: Vec<String>,
    pub prompt: String,
    pub task: Option<String>,
    pub can_track: bool,
    pub completed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalCardVm {
    pub call_id: String,
    pub title: String,
    pub status: ProposalStatus,
    pub valid: bool,
    pub issue: Option<String>,
    pub notice: Option<String>,
    pub stale_refs: Vec<u64>,
    pub stale_labels: Vec<String>,
    pub targets: Vec<ProposalTargetVm>,
    pub drafts: Vec<ProposalDraftVm>,
    pub generation: Option<GenerationCardVm>,
    pub expanded: bool,
    pub can_decide: bool,
    pub is_pending_decision: bool,
    pub show_diff: bool,
    pub locate: Option<ProposalLocateVm>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineMessageVm {
    pub id: u64,
    pub role: TimelineRole,
    pub text: String,
    pub delivery: TimelineDelivery,
    pub refs: Vec<TimelineRefVm>,
    pub proposals: Vec<ProposalCardVm>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuggestionVm {
    pub icon: &'static str,
    pub label: String,
}

/// Complete read-only snapshot rendered by [`crate::view`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineVm {
    pub thread_id: Option<u64>,
    pub heading: String,
    pub stage_name: String,
    pub empty_suggestions: Vec<SuggestionVm>,
    pub messages: Vec<TimelineMessageVm>,
    pub visible_limit: usize,
    pub stick_bottom: bool,
    pub busy: bool,
    /// When `false`, the host composer renders the single stop button and this
    /// timeline omits duplicate stop controls.
    pub show_stop_control: bool,
    pub error: Option<String>,
    pub can_continue: bool,
    pub show_settings_cta: bool,
    pub input_focus_key: String,
    pub model_badge: Option<String>,
}

impl TimelineVm {
    pub fn empty(stage_name: impl Into<String>, suggestions: Vec<SuggestionVm>) -> Self {
        Self {
            thread_id: None,
            heading: "导演对话".into(),
            stage_name: stage_name.into(),
            empty_suggestions: suggestions,
            messages: Vec::new(),
            visible_limit: DEFAULT_WINDOW_LIMIT,
            stick_bottom: true,
            busy: false,
            show_stop_control: true,
            error: None,
            can_continue: false,
            show_settings_cta: false,
            input_focus_key: "director-input".into(),
            model_badge: None,
        }
    }
}

/// Returns `(hidden_count, slice)` for a bounded trailing window of messages.
pub fn visible_window<T>(items: &[T], limit: usize) -> (usize, &[T]) {
    let keep = limit.max(1);
    if items.len() <= keep {
        (0, items)
    } else {
        let start = items.len() - keep;
        (start, &items[start..])
    }
}

/// Truncates a string to at most `max_chars` Unicode scalar values.
pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        let keep = max_chars.saturating_sub(1);
        let prefix: String = head.chars().take(keep).collect();
        format!("{prefix}…")
    } else {
        head
    }
}

/// Splits long Unicode text along safe line or char boundaries so individual
/// Rune text nodes stay fast and never split a multi-byte scalar value.
pub fn split_unicode_chunks(text: &str, max_chars: usize) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let cap = max_chars.max(1);
    let mut chunks = Vec::new();
    let mut start = 0usize;
    while start < text.len() {
        let rest = &text[start..];
        let mut count = 0usize;
        let mut end = rest.len();
        let mut last_newline = None;
        for (byte_idx, ch) in rest.char_indices() {
            if count == cap {
                end = byte_idx;
                break;
            }
            if ch == '\n' {
                last_newline = Some(byte_idx + ch.len_utf8());
            }
            count += 1;
        }
        if end < rest.len()
            && let Some(nl) = last_newline
            && nl > 0
        {
            end = nl;
        }
        let slice = &rest[..end];
        let trimmed = slice.strip_suffix('\n').unwrap_or(slice);
        if !trimmed.is_empty() {
            chunks.push(trimmed);
        }
        start += end.max(rest.chars().next().map_or(1, char::len_utf8));
    }
    chunks
}
