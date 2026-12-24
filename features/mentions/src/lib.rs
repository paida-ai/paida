//! Explicit reference attachment management, deduplication, `@` mention
//! filtering, and outbound media scope summary behind an object-safe host trait.
#![forbid(unsafe_code)]

use paida_kernel::{HostEvent, HostFeedback};

pub const MAX_REFERENCES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MentionKind {
    Text,
    Image,
    Video,
    Audio,
}

impl MentionKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Text => "文本",
            Self::Image => "图片",
            Self::Video => "视频",
            Self::Audio => "音频",
        }
    }

    /// All node kinds may be referenced in director chat; audio shares safe text metadata only.
    pub const fn supports_director_chat(self) -> bool {
        true
    }

    pub const fn has_visual_frame(self) -> bool {
        matches!(self, Self::Image | Self::Video)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MentionCandidate {
    pub id: u64,
    pub title: String,
    pub kind: MentionKind,
    pub role_label: String,
    pub has_image_bytes: bool,
}

impl MentionCandidate {
    pub fn picker_role_label(&self) -> &str {
        if self.kind == MentionKind::Audio {
            "音频 · 仅文字信息"
        } else {
            &self.role_label
        }
    }
}

/// Summary of what the currently attached references would send externally.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RefScope {
    pub total: usize,
    pub text_count: usize,
    pub image_count: usize,
    pub video_count: usize,
    pub audio_count: usize,
    pub deleted_count: usize,
    pub visual_asset_count: usize,
}

impl RefScope {
    pub fn describe(&self, include_images: bool) -> String {
        if self.total == 0 {
            return "未引用节点".into();
        }
        let mut parts = Vec::new();
        let active = self.total.saturating_sub(self.deleted_count);
        if active > 0 {
            if self.audio_count == active {
                parts.push(format!("{active} 个音频引用（仅文字信息，不附带音频文件）"));
            } else if self.audio_count > 0 {
                parts.push(format!(
                    "{active} 个引用（含 {} 个音频 · 仅文字信息，不附带音频文件）",
                    self.audio_count
                ));
            } else {
                parts.push(format!("{active} 个引用（文字信息）"));
            }
        }
        if include_images && self.visual_asset_count > 0 {
            parts.push(format!("附带 {} 张图片/封面", self.visual_asset_count));
        } else if self.visual_asset_count > 0 {
            parts.push("不含图片像素".into());
        }
        if self.deleted_count > 0 {
            parts.push(format!("含 {} 个已删除节点", self.deleted_count));
        }
        parts.join(" · ")
    }
}

/// Inline `@` mention popover state and attached reference list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MentionsState {
    open: bool,
    query: String,
    active_index: usize,
}

impl MentionsState {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn active_index(&self) -> usize {
        self.active_index
    }

    pub fn open_with(&mut self, query: impl Into<String>) {
        self.open = true;
        self.query = query.into();
        self.active_index = 0;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.query.clear();
        self.active_index = 0;
    }

    /// Deduplicates and appends `id` while preserving insertion order and enforcing the cap.
    pub fn add_ref(refs: &mut Vec<u64>, candidates: &[MentionCandidate], id: u64) -> AddOutcome {
        refs.retain(|existing| candidates.iter().any(|c| c.id == *existing));
        if refs.contains(&id) {
            return AddOutcome::Duplicate;
        }
        if !candidates.iter().any(|c| c.id == id) {
            return AddOutcome::Missing;
        }
        if refs.len() >= MAX_REFERENCES {
            return AddOutcome::LimitReached;
        }
        refs.push(id);
        AddOutcome::Added
    }

    pub fn remove_ref(refs: &mut Vec<u64>, id: u64) -> bool {
        let before = refs.len();
        refs.retain(|existing| *existing != id);
        refs.len() != before
    }

    /// Case-insensitive Unicode filter against node title, kind, role, or `#id`.
    pub fn filter<'a>(
        &self,
        candidates: &'a [MentionCandidate],
        chat_mode: bool,
    ) -> Vec<&'a MentionCandidate> {
        let needle = self.query.trim().to_lowercase();
        candidates
            .iter()
            .filter(|c| !chat_mode || c.kind.supports_director_chat())
            .filter(|c| {
                if needle.is_empty() {
                    return true;
                }
                let id_str = format!("#{}", c.id);
                c.title.to_lowercase().contains(&needle)
                    || c.kind.label().to_lowercase().contains(&needle)
                    || c.role_label.to_lowercase().contains(&needle)
                    || id_str.contains(&needle)
            })
            .collect()
    }

    pub fn summarize_refs(refs: &[u64], candidates: &[MentionCandidate]) -> RefScope {
        let mut scope = RefScope {
            total: refs.len(),
            ..RefScope::default()
        };
        for &id in refs {
            let Some(item) = candidates.iter().find(|c| c.id == id) else {
                scope.deleted_count += 1;
                continue;
            };
            match item.kind {
                MentionKind::Text => scope.text_count += 1,
                MentionKind::Image => {
                    scope.image_count += 1;
                    if item.has_image_bytes {
                        scope.visual_asset_count += 1;
                    }
                }
                MentionKind::Video => {
                    scope.video_count += 1;
                    if item.has_image_bytes {
                        scope.visual_asset_count += 1;
                    }
                }
                MentionKind::Audio => scope.audio_count += 1,
            }
        }
        scope
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddOutcome {
    Added,
    Duplicate,
    Missing,
    LimitReached,
}

/// Detects an active trailing `@query` token before `caret` (byte index clamped safely).
pub fn active_mention_query(text: &str, caret: usize) -> Option<(usize, &str)> {
    let mut safe_caret = caret.min(text.len());
    while safe_caret > 0 && !text.is_char_boundary(safe_caret) {
        safe_caret -= 1;
    }
    let before = &text[..safe_caret];
    let at_pos = before.rfind(['@', '＠'])?;
    if at_pos > 0 {
        let prev = before[..at_pos].chars().next_back()?;
        if !prev.is_whitespace() && !matches!(prev, '(' | '（' | '[' | '【' | '、' | ',' | '，')
        {
            return None;
        }
    }
    let after_at = at_pos + before[at_pos..].chars().next()?.len_utf8();
    let query = &before[after_at..];
    if query.chars().any(char::is_whitespace) || query.chars().count() > 40 {
        return None;
    }
    Some((at_pos, query))
}

/// Strips the active trailing `@query` token after a mention chip is chosen.
pub fn strip_active_mention(text: &str, caret: usize) -> (String, usize) {
    let Some((start, _)) = active_mention_query(text, caret) else {
        return (text.to_owned(), caret.min(text.len()));
    };
    let mut end = caret.min(text.len());
    while end > start && !text.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..start]);
    out.push_str(&text[end..]);
    (out, start)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MentionsEvent {
    Open(String),
    QueryChanged(String),
    Close,
    MoveSelection { up: bool, visible_len: usize },
    Add(u64),
    Remove(u64),
    ClearAll,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MentionsEffect {
    Notify(String),
    StripTriggerToken,
    FocusInput,
}

/// Object-safe host trait implemented by the desktop shell adapter.
pub trait MentionsHost: HostFeedback {
    fn mentions_mut(&mut self) -> &mut MentionsState;
    fn refs_mut(&mut self) -> &mut Vec<u64>;
    fn candidates(&self) -> Vec<MentionCandidate>;
}

/// Advances mention state and reference mutations through an object-safe [`MentionsHost`].
pub fn step(host: &mut dyn MentionsHost, event: MentionsEvent) -> Vec<MentionsEffect> {
    let mut effects = Vec::new();
    match event {
        MentionsEvent::Open(query) => {
            host.mentions_mut().open_with(query);
        }
        MentionsEvent::QueryChanged(query) => {
            host.mentions_mut().open_with(query);
        }
        MentionsEvent::Close => {
            host.mentions_mut().close();
        }
        MentionsEvent::MoveSelection { up, visible_len } => {
            let state = host.mentions_mut();
            if visible_len == 0 {
                state.active_index = 0;
            } else if up {
                state.active_index = if state.active_index == 0 {
                    visible_len - 1
                } else {
                    state.active_index - 1
                };
            } else {
                state.active_index = (state.active_index + 1) % visible_len;
            }
        }
        MentionsEvent::Add(id) => {
            let candidates = host.candidates();
            let outcome = MentionsState::add_ref(host.refs_mut(), &candidates, id);
            match outcome {
                AddOutcome::LimitReached => {
                    effects.push(MentionsEffect::Notify(format!(
                        "单次对话最多引用 {MAX_REFERENCES} 个节点"
                    )));
                }
                AddOutcome::Missing => {
                    effects.push(MentionsEffect::Notify("所选节点已不存在".into()));
                }
                AddOutcome::Added | AddOutcome::Duplicate => {
                    effects.push(MentionsEffect::StripTriggerToken);
                }
            }
            host.mentions_mut().close();
            effects.push(MentionsEffect::FocusInput);
        }
        MentionsEvent::Remove(id) => {
            MentionsState::remove_ref(host.refs_mut(), id);
        }
        MentionsEvent::ClearAll => {
            host.refs_mut().clear();
            host.mentions_mut().close();
        }
    }
    host.emit(HostEvent::RequestRedraw);
    effects
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockHost {
        state: MentionsState,
        refs: Vec<u64>,
        candidates: Vec<MentionCandidate>,
        events: Vec<HostEvent>,
    }

    impl HostFeedback for MockHost {
        fn emit(&mut self, event: HostEvent) {
            self.events.push(event);
        }
    }

    impl MentionsHost for MockHost {
        fn mentions_mut(&mut self) -> &mut MentionsState {
            &mut self.state
        }
        fn refs_mut(&mut self) -> &mut Vec<u64> {
            &mut self.refs
        }
        fn candidates(&self) -> Vec<MentionCandidate> {
            self.candidates.clone()
        }
    }

    fn sample_candidates() -> Vec<MentionCandidate> {
        vec![
            MentionCandidate {
                id: 1,
                title: "林岚定妆".into(),
                kind: MentionKind::Image,
                role_label: "角色".into(),
                has_image_bytes: true,
            },
            MentionCandidate {
                id: 2,
                title: "雨夜电车".into(),
                kind: MentionKind::Video,
                role_label: "分镜".into(),
                has_image_bytes: true,
            },
            MentionCandidate {
                id: 3,
                title: "环境音".into(),
                kind: MentionKind::Audio,
                role_label: "音频".into(),
                has_image_bytes: false,
            },
            MentionCandidate {
                id: 4,
                title: "第一场剧本".into(),
                kind: MentionKind::Text,
                role_label: "剧本".into(),
                has_image_bytes: false,
            },
        ]
    }

    #[test]
    fn dedupes_includes_audio_metadata_only_and_rejects_missing_refs() {
        let mut host = MockHost {
            state: MentionsState::default(),
            refs: Vec::new(),
            candidates: sample_candidates(),
            events: Vec::new(),
        };
        assert!(MentionKind::Audio.supports_director_chat());
        assert!(!MentionKind::Audio.has_visual_frame());
        assert_eq!(host.candidates[2].picker_role_label(), "音频 · 仅文字信息");

        step(&mut host, MentionsEvent::Add(1));
        step(&mut host, MentionsEvent::Add(1));
        step(&mut host, MentionsEvent::Add(3));
        step(&mut host, MentionsEvent::Add(4));
        assert_eq!(host.refs, vec![1, 3, 4]);

        // Missing/stale IDs cannot be attached.
        let fx = step(&mut host, MentionsEvent::Add(999));
        assert!(matches!(fx.first(), Some(MentionsEffect::Notify(_))));
        assert_eq!(host.refs, vec![1, 3, 4]);

        host.state.open_with("林");
        let filtered = host.state.filter(&host.candidates, true);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, 1);

        host.state.open_with("");
        assert_eq!(host.state.filter(&host.candidates, true).len(), 4);
        assert_eq!(host.state.filter(&host.candidates, false).len(), 4);

        let scope = MentionsState::summarize_refs(&host.refs, &host.candidates);
        assert_eq!(scope.audio_count, 1);
        assert_eq!(scope.visual_asset_count, 1);
        assert!(scope.describe(false).contains("不含图片像素"));
        assert!(scope.describe(false).contains("仅文字信息"));
        assert!(scope.describe(true).contains("附带 1 张图片/封面"));
        assert!(scope.describe(true).contains("不附带音频文件"));

        let audio_only = MentionsState::summarize_refs(&[3], &host.candidates);
        assert_eq!(audio_only.visual_asset_count, 0);
        assert!(audio_only.describe(true).contains("仅文字信息"));

        let deleted_scope = MentionsState::summarize_refs(&[3, 999], &host.candidates);
        assert_eq!(deleted_scope.deleted_count, 1);
        assert!(deleted_scope.describe(false).contains("已删除"));

        step(&mut host, MentionsEvent::Remove(1));
        assert_eq!(host.refs, vec![3, 4]);
    }

    #[test]
    fn active_mention_query_handles_unicode_and_strips_cleanly() {
        let text = "请参考 ＠林岚 的造型";
        let caret = "请参考 ＠林岚".len();
        assert_eq!(active_mention_query(text, caret), Some((10, "林岚")));
        let (stripped, pos) = strip_active_mention(text, caret);
        assert_eq!(stripped, "请参考  的造型");
        assert_eq!(pos, 10);
        assert_eq!(active_mention_query("a@b.com", 7), None);
    }
}
