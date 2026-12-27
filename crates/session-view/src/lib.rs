//! Embeddable virtualized session message timeline built on `paida-ui`.
//! Free of desktop shell, `paida-core`, `paida-service`, and feature crate dependencies.
#![forbid(unsafe_code)]

mod model;
mod proposal;
mod view;

#[cfg(test)]
mod tests;

pub use model::{
    DEFAULT_WINDOW_LIMIT, GenerationCardVm, MAX_SEGMENT_CHARS, ProposalCardVm, ProposalDraftVm,
    ProposalLocateVm, ProposalStatus, ProposalTargetVm, SuggestionVm, TimelineDelivery,
    TimelineMessageVm, TimelineRefVm, TimelineRole, TimelineVm, split_unicode_chunks,
    truncate_chars, visible_window,
};
pub use view::view;

/// Actions emitted from timeline controls to the host adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineAction {
    Stop(u64),
    Continue,
    OpenSettings,
    DecideProposal {
        thread_id: u64,
        message_id: u64,
        call_id: String,
        approve: bool,
    },
    ToggleProposalDetails {
        thread_id: u64,
        message_id: u64,
        call_id: String,
    },
    LocateProposalNodes {
        thread_id: u64,
        message_id: u64,
        call_id: String,
    },
    GenerationSettings {
        thread_id: u64,
        message_id: u64,
        call_id: String,
    },
    Generate {
        thread_id: u64,
        message_id: u64,
        call_id: String,
    },
    TrackGeneration {
        thread_id: u64,
        message_id: u64,
        call_id: String,
    },
    PickSuggestion(usize),
    SelectRef(u64),
    LoadOlder,
    JumpLatest,
}

/// Host-independent side effects applied by the thin Rune callback wrapper.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimelineOutcome {
    pub focus_input: bool,
    pub redraw: bool,
}

impl TimelineOutcome {
    pub const REDRAW: Self = Self {
        focus_input: false,
        redraw: true,
    };
    pub const FOCUS_INPUT: Self = Self {
        focus_input: true,
        redraw: true,
    };
}

/// Object-safe boundary implemented by embedders hosting the timeline view.
pub trait TimelineHost {
    /// Resolve a completed assistant reply in the current conversation at
    /// click time. No copy of the transcript is held in the view callbacks.
    fn completed_reply(&self, thread_id: u64, message_id: u64) -> Option<&str>;
    fn on_timeline(&mut self, action: TimelineAction) -> TimelineOutcome;
}

/// Dispatches one timeline interaction through an object-safe [`TimelineHost`].
pub fn dispatch_action(host: &mut dyn TimelineHost, action: TimelineAction) -> TimelineOutcome {
    host.on_timeline(action)
}
