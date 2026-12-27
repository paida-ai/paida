//! Thin shell adapter connecting `paida_core::Session::director_*` APIs and
//! the decoupled `paida_feature_*` crates via `StateSlots`.
use super::context::{
    chat_models, current_thread_context, services_signature, sync_director_context,
};
use super::timeline::{PreviewCacheKey, refresh_preview_cache};
use super::*;
use crate::canvas::{AssetRole, Kind};
use paida_core::director::{ProposalPreview, SendTurn};
use paida_feature_composer_input::{
    self as composer_feat, ComposerEffect, ComposerEvent, ComposerHost, ComposerMode,
    ComposerState, DraftSnapshot, SendAvailability,
};
use paida_feature_history::{
    self as history_feat, HistoryEffect, HistoryEvent, HistoryHost, HistoryState, ThreadSummaryItem,
};
use paida_feature_mentions::{
    self as mentions_feat, MentionCandidate, MentionKind, MentionsEffect, MentionsEvent,
    MentionsHost, MentionsState, RefScope,
};
use paida_feature_timeline_extras::ExtrasState;
use paida_kernel::{HostEvent, HostFeedback, Slot};
use rune::TextEdit;
use std::{collections::BTreeMap, path::PathBuf, time::Duration};

pub(super) static DIRECTOR_RT: Slot<DirectorRuntime> = Slot::new();
pub(super) static DIRECTOR_COMPOSER: Slot<ComposerState> = Slot::new();
pub(super) static DIRECTOR_MENTIONS: Slot<MentionsState> = Slot::new();
pub(super) static DIRECTOR_HISTORY: Slot<HistoryState> = Slot::new();
pub(super) static DIRECTOR_EXTRAS: Slot<ExtrasState> = Slot::new();

pub(super) struct DirectorRuntime {
    pub initialized_root: Option<PathBuf>,
    pub history_cache: Vec<ThreadSummaryItem>,
    pub history_search: TextEdit,
    pub last_busy: bool,
    pub last_services_sig: u64,
    pub user_started_fresh: bool,
    pub history_dirty: bool,
    pub history_loaded_at_root: bool,
    pub notice: Option<String>,
    pub last_input_text: String,
    pub last_history_query: String,
    pub skills_open: bool,
    pub prefs_open: bool,
    pub strength_open: bool,
    pub previews: BTreeMap<PreviewCacheKey, ProposalPreview>,
    pub last_preview_rev: u64,
}

impl Default for DirectorRuntime {
    fn default() -> Self {
        Self {
            initialized_root: None,
            history_cache: Vec::new(),
            history_search: TextEdit::new(""),
            last_busy: false,
            last_services_sig: 0,
            user_started_fresh: false,
            history_dirty: true,
            history_loaded_at_root: false,
            notice: None,
            last_input_text: String::new(),
            last_history_query: String::new(),
            skills_open: false,
            prefs_open: false,
            strength_open: false,
            previews: BTreeMap::new(),
            last_preview_rev: 0,
        }
    }
}

struct ComposerAdapter<'a> {
    studio: &'a mut Studio,
    tx: Option<&'a mut Tx>,
}

impl HostFeedback for ComposerAdapter<'_> {
    fn emit(&mut self, event: HostEvent) {
        match event {
            HostEvent::ClearHints => self.studio.shell.clear_hints(),
            HostEvent::RequestRedraw => {
                if let Some(tx) = self.tx.as_deref_mut() {
                    tx.instant();
                }
            }
        }
    }
}

impl ComposerHost for ComposerAdapter<'_> {
    fn composer_mut(&mut self) -> &mut ComposerState {
        self.studio
            .shell
            .work
            .slots
            .get_or_default(&DIRECTOR_COMPOSER)
    }
}

struct MentionsAdapter<'a> {
    studio: &'a mut Studio,
    tx: Option<&'a mut Tx>,
}

impl HostFeedback for MentionsAdapter<'_> {
    fn emit(&mut self, event: HostEvent) {
        match event {
            HostEvent::ClearHints => self.studio.shell.clear_hints(),
            HostEvent::RequestRedraw => {
                if let Some(tx) = self.tx.as_deref_mut() {
                    tx.instant();
                }
            }
        }
    }
}

impl MentionsHost for MentionsAdapter<'_> {
    fn mentions_mut(&mut self) -> &mut MentionsState {
        self.studio
            .shell
            .work
            .slots
            .get_or_default(&DIRECTOR_MENTIONS)
    }
    fn refs_mut(&mut self) -> &mut Vec<u64> {
        &mut self.studio.shell.work.refs
    }
    fn candidates(&self) -> Vec<MentionCandidate> {
        mention_candidates(self.studio)
    }
}

struct HistoryAdapter<'a> {
    studio: &'a mut Studio,
    tx: Option<&'a mut Tx>,
}

impl HostFeedback for HistoryAdapter<'_> {
    fn emit(&mut self, event: HostEvent) {
        match event {
            HostEvent::ClearHints => self.studio.shell.clear_hints(),
            HostEvent::RequestRedraw => {
                if let Some(tx) = self.tx.as_deref_mut() {
                    tx.instant();
                }
            }
        }
    }
}

impl HistoryHost for HistoryAdapter<'_> {
    fn history_mut(&mut self) -> &mut HistoryState {
        self.studio
            .shell
            .work
            .slots
            .get_or_default(&DIRECTOR_HISTORY)
    }
}

pub(super) fn mention_candidates(s: &Studio) -> Vec<MentionCandidate> {
    s.board
        .nodes
        .values()
        .rev()
        .filter_map(|node| {
            let (kind, has_image_bytes) = match node.kind {
                Kind::Text => (MentionKind::Text, false),
                Kind::Image => (MentionKind::Image, node.image.is_some()),
                Kind::Video => (MentionKind::Video, node.roll.main().is_some()),
                Kind::Audio => (MentionKind::Audio, false),
                Kind::Timeline => return None,
                Kind::Stage3D => (
                    MentionKind::Image,
                    node.stage.as_ref().is_some_and(|st| st.poster.is_some()),
                ),
            };
            let role_label = match node.role() {
                AssetRole::Plain if node.kind == Kind::Stage3D => "3D 导演台",
                AssetRole::Plain => kind.label(),
                AssetRole::Character => "角色",
                AssetRole::Scene => "场景",
                AssetRole::Prop => "道具",
                AssetRole::Script => "剧本",
                AssetRole::Dialogue => "对白",
                AssetRole::Note => "手记",
                AssetRole::Storyboard => "分镜",
            };
            Some(MentionCandidate {
                id: node.id,
                title: node.title.clone(),
                kind,
                role_label: role_label.to_owned(),
                has_image_bytes,
            })
        })
        .collect()
}

pub(super) fn ref_scope(s: &Studio) -> RefScope {
    let candidates = mention_candidates(s);
    MentionsState::summarize_refs(&s.shell.work.refs, &candidates)
}

pub(super) fn draft_snapshot(s: &Studio) -> DraftSnapshot {
    let scope = ref_scope(s);
    DraftSnapshot {
        text: s.shell.work.message.text.clone(),
        ref_count: scope.total,
        image_ref_count: scope.visual_asset_count,
        audio_ref_count: scope.audio_count,
        deleted_ref_count: scope.deleted_count,
        busy: s.session.director_busy(),
    }
}

pub(super) fn has_chat_models(s: &Studio) -> bool {
    let (models, _) = chat_models(s);
    !models.is_empty()
}

pub(super) fn active_mode(s: &Studio) -> ComposerMode {
    if has_chat_models(s) {
        ComposerMode::Chat
    } else {
        ComposerMode::Notes
    }
}

pub(super) fn has_thread_history(s: &Studio) -> bool {
    s.shell
        .work
        .slots
        .get(&DIRECTOR_RT)
        .is_some_and(|rt| !rt.history_cache.is_empty())
        || s.session.director_current().is_some()
}

pub(super) fn send_availability(s: &Studio) -> SendAvailability {
    let draft = draft_snapshot(s);
    match s.shell.work.slots.get(&DIRECTOR_COMPOSER) {
        Some(state) => state.availability(&draft),
        None => ComposerState::default().availability(&draft),
    }
}

pub(super) fn sync_director_state(s: &mut Studio) {
    let (models, default_sid) = chat_models(s);
    let sig = services_signature(s);
    let has_models = !models.is_empty();
    let project_open = s.session.storage.project.is_some();
    let root = project_open.then(|| s.session.root.clone());

    let composer_missing = s.shell.work.slots.get(&DIRECTOR_COMPOSER).is_none();
    let (need_catalog, need_history, first_load_for_root, root_changed) = {
        let rt = s.shell.work.slots.get_or_default(&DIRECTOR_RT);
        let root_changed = rt.initialized_root != root;
        if root_changed {
            rt.initialized_root = root.clone();
            rt.history_cache.clear();
            rt.history_search = TextEdit::new("");
            rt.last_history_query.clear();
            rt.history_loaded_at_root = false;
            rt.user_started_fresh = false;
            rt.history_dirty = project_open;
            rt.previews.clear();
            rt.notice = None;
            rt.skills_open = false;
            rt.prefs_open = false;
        }
        let need_cat = rt.last_services_sig != sig || composer_missing;
        if need_cat || root_changed {
            rt.strength_open = false;
        }
        rt.last_services_sig = sig;
        (
            need_cat,
            project_open && rt.history_dirty,
            project_open && !rt.history_loaded_at_root,
            root_changed,
        )
    };

    if root_changed {
        let composer = s.shell.work.slots.get_or_default(&DIRECTOR_COMPOSER);
        composer.suspend_overlays();
        s.shell
            .work
            .slots
            .get_or_default(&DIRECTOR_MENTIONS)
            .close();
        s.shell
            .work
            .slots
            .get_or_default(&DIRECTOR_HISTORY)
            .reset_filter();
        *s.shell.work.slots.get_or_default(&DIRECTOR_EXTRAS) = ExtrasState::new();
    }

    if need_catalog {
        s.shell
            .work
            .slots
            .get_or_default(&DIRECTOR_COMPOSER)
            .sync_catalog_rev(models, default_sid, sig);
    }

    if need_history {
        let summaries = s
            .session
            .director_history()
            .unwrap_or_default()
            .into_iter()
            .map(|t| ThreadSummaryItem {
                id: t.id,
                title: t.title,
                service: t.service,
                model: t.model,
                updated_ms: t.updated_ms,
            })
            .collect::<Vec<_>>();
        let has_threads = !summaries.is_empty();
        let latest_id = summaries
            .iter()
            .max_by(|a, b| {
                a.updated_ms
                    .cmp(&b.updated_ms)
                    .then_with(|| a.id.cmp(&b.id))
            })
            .map(|t| t.id);
        let rt = s.shell.work.slots.get_or_default(&DIRECTOR_RT);
        rt.history_cache = summaries;
        rt.history_dirty = false;
        rt.history_loaded_at_root = true;
        let fresh = rt.user_started_fresh;
        s.shell
            .work
            .slots
            .get_or_default(&DIRECTOR_HISTORY)
            .sync_default_tab(has_threads, has_models);
        if first_load_for_root
            && has_models
            && !fresh
            && !s.session.director_busy()
            && s.session.director_current().is_none()
            && let Some(id) = latest_id
            && s.session.director_open(id).is_ok()
            && let Some(thread) = s.session.director_current().cloned()
        {
            s.shell
                .work
                .slots
                .get_or_default(&DIRECTOR_COMPOSER)
                .adopt_thread_model(&thread.service, &thread.model);
        }
    }

    sync_director_context(s);
    refresh_preview_cache(s);
}

impl Studio {
    /// Polls background director stream deltas even when the panel is hidden or occluded.
    pub(in crate::studio) fn tick_director(&mut self, tx: &mut Tx) -> bool {
        let mut changed = self.session.director_tick();
        if self.shell.work.assistant {
            let input_text = self.shell.work.message.text.clone();
            let input_changed = {
                let rt = self.shell.work.slots.get_or_default(&DIRECTOR_RT);
                if rt.last_input_text != input_text {
                    rt.last_input_text = input_text;
                    true
                } else {
                    false
                }
            };
            if input_changed && self.director_chat_active() {
                self.sync_director_mentions_from_text();
                changed = true;
            }
            if !self.shell.work.floating.history {
                let stale_query = {
                    let rt = self.shell.work.slots.get_or_default(&DIRECTOR_RT);
                    if !rt.history_search.text.is_empty() || !rt.last_history_query.is_empty() {
                        rt.history_search = TextEdit::new("");
                        rt.last_history_query.clear();
                        true
                    } else {
                        false
                    }
                };
                if stale_query {
                    self.shell
                        .work
                        .slots
                        .get_or_default(&DIRECTOR_HISTORY)
                        .reset_filter();
                    changed = true;
                }
            }
            let query_changed = {
                let rt = self.shell.work.slots.get_or_default(&DIRECTOR_RT);
                let q = rt.history_search.text.clone();
                if rt.last_history_query != q {
                    rt.last_history_query = q;
                    true
                } else {
                    false
                }
            };
            if query_changed {
                self.sync_director_history_query();
                changed = true;
            }
        }
        let now_busy = self.session.director_busy();
        let (was_busy, need_sync) = {
            let rt = self.shell.work.slots.get_or_default(&DIRECTOR_RT);
            let was = rt.last_busy;
            rt.last_busy = now_busy;
            if was && !now_busy {
                rt.history_dirty = true;
            }
            let board_changed = rt.last_preview_rev != self.session.revision
                && self
                    .session
                    .director_current()
                    .is_some_and(|t| t.messages.iter().any(|m| !m.proposals.is_empty()));
            let cur_root = self
                .session
                .storage
                .project
                .as_ref()
                .map(|_| self.session.root.clone());
            (
                was,
                rt.history_dirty
                    || board_changed
                    || (self.shell.work.assistant && rt.initialized_root != cur_root),
            )
        };
        if was_busy != now_busy {
            changed = true;
        }
        if need_sync {
            sync_director_state(self);
            changed = true;
        }
        if now_busy {
            tx.wake_after(Duration::from_millis(50));
        }
        if changed {
            tx.instant();
        }
        changed
    }

    pub(super) fn sync_director_mentions_from_text(&mut self) {
        let text = self.shell.work.message.text.clone();
        let active =
            mentions_feat::active_mention_query(&text, text.len()).map(|(_, q)| q.to_owned());
        let state = self.shell.work.slots.get_or_default(&DIRECTOR_MENTIONS);
        if let Some(query) = active {
            state.open_with(query);
        } else if state.is_open() {
            state.close();
        }
    }

    pub(super) fn director_mentions_open(&self) -> bool {
        self.shell
            .work
            .slots
            .get(&DIRECTOR_MENTIONS)
            .is_some_and(MentionsState::is_open)
    }

    pub(super) fn director_dispatch_composer(&mut self, event: ComposerEvent, tx: &mut Tx) {
        let sender = |s: &Studio| {
            let signature = s
                .shell
                .work
                .slots
                .get(&DIRECTOR_RT)
                .map(|rt| rt.last_services_sig);
            (signature, current_thread_context(s))
        };
        let before = matches!(event, ComposerEvent::Submit(_)).then(|| sender(self));
        sync_director_state(self);
        // A catalogue or thread change during dispatch must not redirect the
        // user's draft to a different recipient on the same click.
        if before.is_some_and(|old| old != sender(self)) {
            self.apply_composer_effects(
                vec![ComposerEffect::ShowBlocked(
                    "对话或模型已变化，请检查输入后重试".into(),
                )],
                tx,
            );
            return;
        }
        if matches!(
            event,
            ComposerEvent::TogglePicker
                | ComposerEvent::ClosePicker
                | ComposerEvent::SelectModel { .. }
        ) {
            self.shell
                .work
                .slots
                .get_or_default(&DIRECTOR_RT)
                .strength_open = false;
        }
        let effects = {
            let mut adapter = ComposerAdapter {
                studio: self,
                tx: Some(tx),
            };
            composer_feat::step(&mut adapter, event)
        };
        self.apply_composer_effects(effects, tx);
    }

    fn apply_composer_effects(&mut self, effects: Vec<ComposerEffect>, tx: &mut Tx) {
        for effect in effects {
            match effect {
                ComposerEffect::SaveNote => self.save_director(),
                ComposerEffect::StopActive => {
                    if let Some(tid) = self.session.director_current().map(|t| t.id) {
                        let _ = self.session.director_stop(tid);
                    }
                }
                ComposerEffect::ShowBlocked(msg) => {
                    self.shell.work.slots.get_or_default(&DIRECTOR_RT).notice = Some(msg.clone());
                    self.session.jobs.note(msg);
                }
                ComposerEffect::DispatchChat {
                    service_id,
                    model_id,
                    include_images,
                    tools_enabled,
                    reasoning_level,
                } => self.send_director_chat(
                    service_id,
                    model_id,
                    include_images,
                    tools_enabled,
                    reasoning_level,
                    tx,
                ),
            }
        }
        tx.instant();
    }

    pub(in crate::studio::shell) fn submit_director_chat(&mut self, tx: &mut Tx) {
        if tx.key_repeat()
            || self.project_transition_pending()
            || self.shell.work.message.is_composing()
            || self.session.director_busy()
        {
            return;
        }
        let draft = draft_snapshot(self);
        self.director_dispatch_composer(ComposerEvent::Submit(draft), tx);
    }

    fn send_director_chat(
        &mut self,
        service_id: String,
        model_id: String,
        include_images: bool,
        tools_enabled: bool,
        reasoning_level: Option<String>,
        tx: &mut Tx,
    ) {
        let prompt = self.shell.work.message.text.clone();
        let references = self.shell.work.refs.clone();
        let thread_id = self.session.director_current().map(|t| t.id);
        let result = self.session.director_send(SendTurn {
            thread_id,
            service: Some(service_id),
            model: Some(model_id),
            prompt,
            references,
            include_images,
            tools: tools_enabled,
            reasoning_level,
            confirm: true,
        });
        match result {
            Ok(_tid) => {
                let bound_ctx = current_thread_context(self);
                let work = &mut self.shell.work;
                work.message = TextEdit::new("").with_return_inserts_newline(true);
                work.refs.clear();
                work.floating.reading = None;
                work.floating.fresh = false;
                work.slots
                    .get_or_default(&DIRECTOR_COMPOSER)
                    .bind_sent_thread(bound_ctx);
                let rt = work.slots.get_or_default(&DIRECTOR_RT);
                rt.user_started_fresh = false;
                rt.history_dirty = true;
                rt.last_busy = true;
                rt.notice = None;
                rt.last_input_text.clear();
                work.slots.get_or_default(&DIRECTOR_MENTIONS).close();
                sync_director_state(self);
                tx.wake_after(Duration::from_millis(25));
            }
            Err(err) => {
                self.shell.work.slots.get_or_default(&DIRECTOR_RT).notice = Some(err.clone());
                self.session.jobs.note(err);
            }
        }
    }

    pub(super) fn director_dispatch_mention(&mut self, event: MentionsEvent, tx: &mut Tx) {
        let effects = {
            let mut adapter = MentionsAdapter {
                studio: self,
                tx: Some(tx),
            };
            mentions_feat::step(&mut adapter, event)
        };
        for effect in effects {
            match effect {
                MentionsEffect::Notify(msg) => {
                    self.shell.work.slots.get_or_default(&DIRECTOR_RT).notice = Some(msg.clone());
                    self.session.jobs.note(msg);
                }
                MentionsEffect::StripTriggerToken => {
                    let current = self.shell.work.message.text.clone();
                    let (stripped, pos) =
                        mentions_feat::strip_active_mention(&current, current.len());
                    if stripped != current {
                        let mut edit = TextEdit::new(stripped).with_return_inserts_newline(true);
                        edit.set_caret(pos);
                        self.shell.work.message = edit;
                        self.shell
                            .work
                            .slots
                            .get_or_default(&DIRECTOR_RT)
                            .last_input_text = self.shell.work.message.text.clone();
                    }
                }
                MentionsEffect::FocusInput => {
                    tx.focus("director-input", false);
                }
            }
        }
        tx.instant();
    }

    pub(super) fn director_dispatch_history(&mut self, event: HistoryEvent, tx: &mut Tx) {
        let effects = {
            let mut adapter = HistoryAdapter {
                studio: self,
                tx: Some(tx),
            };
            history_feat::step(&mut adapter, event)
        };
        for effect in effects {
            match effect {
                HistoryEffect::LoadThread(id) => {
                    let prev_id = self.session.director_current().map(|t| t.id);
                    match self.session.director_open(id) {
                        Ok(()) => {
                            let thread = self.session.director_current().cloned();
                            let work = &mut self.shell.work;
                            work.floating.reading = None;
                            work.floating.fresh = false;
                            let rt = work.slots.get_or_default(&DIRECTOR_RT);
                            rt.user_started_fresh = false;
                            rt.notice = None;
                            rt.skills_open = false;
                            rt.prefs_open = false;
                            work.slots.get_or_default(&DIRECTOR_MENTIONS).close();
                            work.slots
                                .get_or_default(&DIRECTOR_COMPOSER)
                                .suspend_overlays();
                            if prev_id != Some(id) {
                                *work.slots.get_or_default(&DIRECTOR_EXTRAS) = ExtrasState::new();
                            }
                            if let Some(t) = thread {
                                work.slots
                                    .get_or_default(&DIRECTOR_COMPOSER)
                                    .adopt_thread_model(&t.service, &t.model);
                            }
                            if has_chat_models(self) {
                                self.shell
                                    .work
                                    .slots
                                    .get_or_default(&DIRECTOR_COMPOSER)
                                    .set_mode(ComposerMode::Chat);
                            }
                            sync_director_context(self);
                            refresh_preview_cache(self);
                        }
                        Err(err) => {
                            let rt = self.shell.work.slots.get_or_default(&DIRECTOR_RT);
                            rt.notice = Some(err.clone());
                            rt.history_dirty = true;
                            self.session.jobs.note(err);
                        }
                    }
                }
                HistoryEffect::ShowNote(id) => {
                    self.shell.work.floating.reading = Some(id);
                    self.shell.work.slots.get_or_default(&DIRECTOR_RT).notice = None;
                }
                HistoryEffect::ClosePopover => {
                    self.shell.work.floating.history = false;
                    let rt = self.shell.work.slots.get_or_default(&DIRECTOR_RT);
                    rt.history_search = TextEdit::new("");
                    rt.last_history_query.clear();
                    self.shell
                        .work
                        .slots
                        .get_or_default(&DIRECTOR_HISTORY)
                        .reset_filter();
                }
                HistoryEffect::Blocked(msg) => {
                    self.shell.work.slots.get_or_default(&DIRECTOR_RT).notice = Some(msg.clone());
                    self.session.jobs.note(msg);
                }
            }
        }
        tx.instant();
    }

    pub(super) fn director_new_thread(&mut self, tx: &mut Tx) {
        if self.session.director_busy() {
            let msg = "当前对话仍在回复中，请先停止后再新建对话".to_owned();
            self.shell.work.slots.get_or_default(&DIRECTOR_RT).notice = Some(msg.clone());
            self.session.jobs.note(msg);
            return;
        }
        if let Err(err) = self.session.director_new() {
            self.session.jobs.note(err);
            return;
        }
        let work = &mut self.shell.work;
        work.floating.reading = None;
        work.floating.fresh = true;
        let rt = work.slots.get_or_default(&DIRECTOR_RT);
        rt.user_started_fresh = true;
        rt.notice = None;
        rt.skills_open = false;
        rt.prefs_open = false;
        work.slots.get_or_default(&DIRECTOR_MENTIONS).close();
        work.slots
            .get_or_default(&DIRECTOR_COMPOSER)
            .suspend_overlays();
        *work.slots.get_or_default(&DIRECTOR_EXTRAS) = ExtrasState::new();
        sync_director_context(self);
        tx.focus("director-input", false);
        tx.instant();
    }
}

#[cfg(test)]
#[path = "consent_tests.rs"]
mod consent_tests;
