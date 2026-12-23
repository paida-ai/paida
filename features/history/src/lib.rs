//! Dual-source local history browsing (device-local conversation threads and
//! canvas local notes) with search filtering and keyboard navigation.
#![forbid(unsafe_code)]

use paida_kernel::{HostEvent, HostFeedback};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HistoryTab {
    #[default]
    Notes,
    Threads,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadSummaryItem {
    pub id: u64,
    pub title: String,
    pub service: String,
    pub model: String,
    pub updated_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteSummaryItem {
    pub id: u64,
    pub title: String,
    pub preview: String,
}

/// Per-tab history popover state. Browsing never navigates away or mutates drafts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryState {
    tab: HistoryTab,
    query: String,
    active_index: usize,
    user_chose_tab: bool,
}

impl HistoryState {
    pub fn tab(&self) -> HistoryTab {
        self.tab
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn active_index(&self) -> usize {
        self.active_index
    }

    pub fn sync_default_tab(&mut self, has_threads: bool, chat_available: bool) {
        if !chat_available && !has_threads {
            self.tab = HistoryTab::Notes;
            self.user_chose_tab = false;
            return;
        }
        if !self.user_chose_tab {
            self.tab = if has_threads {
                HistoryTab::Threads
            } else {
                HistoryTab::Notes
            };
        }
    }

    pub fn set_tab(&mut self, tab: HistoryTab) {
        self.tab = tab;
        self.user_chose_tab = true;
        self.active_index = 0;
    }

    pub fn set_query(&mut self, query: impl Into<String>) {
        self.query = query.into();
        self.active_index = 0;
    }

    pub fn reset_filter(&mut self) {
        self.query.clear();
        self.active_index = 0;
    }

    pub fn filter_threads<'a>(
        &self,
        threads: &'a [ThreadSummaryItem],
    ) -> Vec<&'a ThreadSummaryItem> {
        let needle = self.query.trim().to_lowercase();
        let mut items: Vec<_> = threads
            .iter()
            .filter(|t| {
                needle.is_empty()
                    || t.title.to_lowercase().contains(&needle)
                    || t.model.to_lowercase().contains(&needle)
                    || t.service.to_lowercase().contains(&needle)
            })
            .collect();
        items.sort_by(|a, b| {
            b.updated_ms
                .cmp(&a.updated_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        items
    }

    pub fn filter_notes<'a>(&self, notes: &'a [NoteSummaryItem]) -> Vec<&'a NoteSummaryItem> {
        let needle = self.query.trim().to_lowercase();
        notes
            .iter()
            .filter(|n| {
                needle.is_empty()
                    || n.title.to_lowercase().contains(&needle)
                    || n.preview.to_lowercase().contains(&needle)
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryEvent {
    SetTab(HistoryTab),
    QueryChanged(String),
    Move { up: bool, len: usize },
    OpenThread { id: u64, busy: bool },
    ReadNote(u64),
    Close,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HistoryEffect {
    LoadThread(u64),
    ShowNote(u64),
    ClosePopover,
    Blocked(String),
}

/// Object-safe host trait implemented by the desktop shell adapter.
pub trait HistoryHost: HostFeedback {
    fn history_mut(&mut self) -> &mut HistoryState;
}

/// Advances history browsing state through an object-safe [`HistoryHost`].
pub fn step(host: &mut dyn HistoryHost, event: HistoryEvent) -> Vec<HistoryEffect> {
    let mut effects = Vec::new();
    let state = host.history_mut();
    match event {
        HistoryEvent::SetTab(tab) => state.set_tab(tab),
        HistoryEvent::QueryChanged(query) => state.set_query(query),
        HistoryEvent::Move { up, len } => {
            if len == 0 {
                state.active_index = 0;
            } else if up {
                state.active_index = if state.active_index == 0 {
                    len - 1
                } else {
                    state.active_index - 1
                };
            } else {
                state.active_index = (state.active_index + 1) % len;
            }
        }
        HistoryEvent::OpenThread { id, busy } => {
            if busy {
                effects.push(HistoryEffect::Blocked(
                    "当前对话仍在回复中，请先停止后再切换对话".into(),
                ));
            } else {
                state.reset_filter();
                effects.push(HistoryEffect::LoadThread(id));
                effects.push(HistoryEffect::ClosePopover);
            }
        }
        HistoryEvent::ReadNote(id) => {
            state.reset_filter();
            effects.push(HistoryEffect::ShowNote(id));
            effects.push(HistoryEffect::ClosePopover);
        }
        HistoryEvent::Close => {
            state.reset_filter();
            effects.push(HistoryEffect::ClosePopover);
        }
    }
    host.emit(HostEvent::RequestRedraw);
    effects
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockHost {
        state: HistoryState,
        events: Vec<HostEvent>,
    }

    impl HostFeedback for MockHost {
        fn emit(&mut self, event: HostEvent) {
            self.events.push(event);
        }
    }

    impl HistoryHost for MockHost {
        fn history_mut(&mut self) -> &mut HistoryState {
            &mut self.state
        }
    }

    #[test]
    fn filters_threads_newest_first_and_blocks_switching_while_busy() {
        let mut host = MockHost {
            state: HistoryState::default(),
            events: Vec::new(),
        };
        let threads = vec![
            ThreadSummaryItem {
                id: 1,
                title: "角色造型讨论".into(),
                service: "svc-a".into(),
                model: "alpha".into(),
                updated_ms: 10,
            },
            ThreadSummaryItem {
                id: 2,
                title: "雨夜分镜".into(),
                service: "svc-b".into(),
                model: "beta".into(),
                updated_ms: 20,
            },
        ];
        host.state.sync_default_tab(true, true);
        assert_eq!(host.state.tab(), HistoryTab::Threads);
        assert_eq!(host.state.filter_threads(&threads)[0].id, 2);

        step(&mut host, HistoryEvent::QueryChanged("beta".into()));
        let filtered = host.state.filter_threads(&threads);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, 2);

        let blocked = step(&mut host, HistoryEvent::OpenThread { id: 1, busy: true });
        assert!(matches!(blocked.as_slice(), [HistoryEffect::Blocked(_)]));

        let ok = step(&mut host, HistoryEvent::OpenThread { id: 1, busy: false });
        assert_eq!(
            ok,
            vec![HistoryEffect::LoadThread(1), HistoryEffect::ClosePopover]
        );
        assert!(host.state.query().is_empty());
    }
}
