//! Proposal approval decisions, expand/collapse state, and no-auto-retry
//! interruption handling behind an object-safe host boundary.
#![forbid(unsafe_code)]

use paida_kernel::{HostEvent, HostFeedback};
use std::collections::BTreeSet;

/// Unique key identifying a single proposal within a persisted conversation.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProposalKey {
    pub thread_id: u64,
    pub message_id: u64,
    pub call_id: String,
}

impl ProposalKey {
    pub fn new(thread_id: u64, message_id: u64, call_id: impl Into<String>) -> Self {
        Self {
            thread_id,
            message_id,
            call_id: call_id.into(),
        }
    }
}

/// Per-tab timeline extras state stored in `paida_kernel::StateSlots`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtrasState {
    expanded: BTreeSet<ProposalKey>,
    handled: BTreeSet<ProposalKey>,
    visible_limit: usize,
    stick_bottom: bool,
    last_notice: Option<String>,
}

impl ExtrasState {
    pub fn new() -> Self {
        Self {
            expanded: BTreeSet::new(),
            handled: BTreeSet::new(),
            visible_limit: 48,
            stick_bottom: true,
            last_notice: None,
        }
    }

    pub fn is_expanded(&self, key: &ProposalKey) -> bool {
        self.expanded.contains(key)
    }

    pub fn is_handled(&self, key: &ProposalKey) -> bool {
        self.handled.contains(key)
    }

    pub fn visible_limit(&self) -> usize {
        self.visible_limit.max(12)
    }

    pub fn stick_bottom(&self) -> bool {
        self.stick_bottom
    }

    pub fn last_notice(&self) -> Option<&str> {
        self.last_notice.as_deref()
    }

    pub fn clear_notice(&mut self) {
        self.last_notice = None;
    }

    pub fn mark_handled(&mut self, key: ProposalKey) {
        self.handled.insert(key);
    }

    pub fn set_notice(&mut self, notice: impl Into<String>) {
        self.last_notice = Some(notice.into());
    }

    pub fn can_decide(
        &self,
        key: &ProposalKey,
        busy: bool,
        valid: bool,
        is_pending: bool,
        approve: bool,
    ) -> Result<(), String> {
        if busy {
            return Err("当前对话仍在回复中，请先停止后再处理提案".into());
        }
        if !is_pending || self.is_handled(key) {
            return Err("该提案已处理，不能重复提交".into());
        }
        if approve && !valid {
            return Err("提案校验未通过或引用已过期，无法应用".into());
        }
        Ok(())
    }

    /// Interrupted, stopped, or failed turns are never retried automatically.
    pub const fn auto_retry_allowed() -> bool {
        false
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtrasEvent {
    ToggleDetails(ProposalKey),
    Decide {
        key: ProposalKey,
        approve: bool,
        busy: bool,
        valid: bool,
        is_pending: bool,
    },
    RecordDecisionResult {
        key: ProposalKey,
        ok: bool,
        message: Option<String>,
    },
    LoadOlder {
        step_size: usize,
    },
    JumpLatest,
    ClearNotice,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtrasEffect {
    CommitDecision { key: ProposalKey, approve: bool },
    ShowNotice(String),
}

/// Object-safe host trait implemented by the desktop shell adapter.
pub trait TimelineExtrasHost: HostFeedback {
    fn extras_mut(&mut self) -> &mut ExtrasState;
}

/// Advances timeline extras state through an object-safe [`TimelineExtrasHost`].
pub fn step(host: &mut dyn TimelineExtrasHost, event: ExtrasEvent) -> Vec<ExtrasEffect> {
    let mut effects = Vec::new();
    let state = host.extras_mut();
    match event {
        ExtrasEvent::ToggleDetails(key) => {
            if !state.expanded.insert(key.clone()) {
                state.expanded.remove(&key);
            }
        }
        ExtrasEvent::Decide {
            key,
            approve,
            busy,
            valid,
            is_pending,
        } => match state.can_decide(&key, busy, valid, is_pending, approve) {
            Ok(()) => effects.push(ExtrasEffect::CommitDecision { key, approve }),
            Err(reason) => {
                state.last_notice = Some(reason.clone());
                effects.push(ExtrasEffect::ShowNotice(reason));
            }
        },
        ExtrasEvent::RecordDecisionResult { key, ok, message } => {
            if ok {
                state.handled.insert(key);
            }
            state.last_notice = message;
        }
        ExtrasEvent::LoadOlder { step_size } => {
            state.visible_limit = state.visible_limit().saturating_add(step_size.max(12));
            state.stick_bottom = false;
        }
        ExtrasEvent::JumpLatest => {
            state.visible_limit = 48;
            state.stick_bottom = true;
        }
        ExtrasEvent::ClearNotice => {
            state.last_notice = None;
        }
    }
    host.emit(HostEvent::RequestRedraw);
    effects
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockHost {
        state: ExtrasState,
        events: Vec<HostEvent>,
    }

    impl HostFeedback for MockHost {
        fn emit(&mut self, event: HostEvent) {
            self.events.push(event);
        }
    }

    impl TimelineExtrasHost for MockHost {
        fn extras_mut(&mut self) -> &mut ExtrasState {
            &mut self.state
        }
    }

    #[test]
    fn guards_duplicate_stale_and_busy_proposal_decisions() {
        assert!(!ExtrasState::auto_retry_allowed());
        let mut host = MockHost {
            state: ExtrasState::new(),
            events: Vec::new(),
        };
        let key = ProposalKey::new(7, 11, "call_1");

        // Toggle expand/collapse.
        step(&mut host, ExtrasEvent::ToggleDetails(key.clone()));
        assert!(host.state.is_expanded(&key));
        step(&mut host, ExtrasEvent::ToggleDetails(key.clone()));
        assert!(!host.state.is_expanded(&key));

        // Busy blocks decision.
        let fx = step(
            &mut host,
            ExtrasEvent::Decide {
                key: key.clone(),
                approve: true,
                busy: true,
                valid: true,
                is_pending: true,
            },
        );
        assert!(matches!(fx.as_slice(), [ExtrasEffect::ShowNotice(_)]));

        // Stale blocks approve, still allows explicit reject.
        let fx = step(
            &mut host,
            ExtrasEvent::Decide {
                key: key.clone(),
                approve: true,
                busy: false,
                valid: false,
                is_pending: true,
            },
        );
        assert!(matches!(fx.as_slice(), [ExtrasEffect::ShowNotice(_)]));
        let fx = step(
            &mut host,
            ExtrasEvent::Decide {
                key: key.clone(),
                approve: false,
                busy: false,
                valid: false,
                is_pending: true,
            },
        );
        assert_eq!(
            fx,
            vec![ExtrasEffect::CommitDecision {
                key: key.clone(),
                approve: false,
            }]
        );

        // Handled proposal cannot be re-submitted.
        step(
            &mut host,
            ExtrasEvent::RecordDecisionResult {
                key: key.clone(),
                ok: true,
                message: Some("已拒绝".into()),
            },
        );
        let fx = step(
            &mut host,
            ExtrasEvent::Decide {
                key,
                approve: true,
                busy: false,
                valid: true,
                is_pending: true,
            },
        );
        assert!(matches!(fx.as_slice(), [ExtrasEffect::ShowNotice(_)]));
    }

    #[test]
    fn pagination_expands_and_jumps_back_to_latest() {
        let mut host = MockHost {
            state: ExtrasState::new(),
            events: Vec::new(),
        };
        step(&mut host, ExtrasEvent::LoadOlder { step_size: 24 });
        assert_eq!(host.state.visible_limit(), 72);
        assert!(!host.state.stick_bottom());
        step(&mut host, ExtrasEvent::JumpLatest);
        assert_eq!(host.state.visible_limit(), 48);
        assert!(host.state.stick_bottom());
    }
}
