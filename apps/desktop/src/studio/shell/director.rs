//! Director floating panel — pure Jimeng-style AI conversation assistant
//! with explicit confirmation, reference scoping, history, and proposal review.
use super::*;
use crate::canvas::Id;
use crate::studio::services::SettingsSection;
use paida_feature_composer_input::ComposerEvent;
use paida_feature_history::HistoryEvent;
use paida_feature_mentions::{MentionsEvent, MentionsState};
use rune::{Phase, TextEdit};
mod chat;
mod composer;
mod context;
mod floating;
mod history;
mod outcome;
mod overlays;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_proposals;
mod timeline;
pub(super) use floating::Float;

impl Studio {
    pub(in crate::studio) fn show_director(&mut self, id: Option<Id>) {
        self.sync_text();
        self.dismiss_hub();
        self.shell.popup = None;
        self.shell.reset_hover();
        self.shell.work.assistant = true;
        self.shell.work.floating.suspend(&mut self.shell.work.slots);
        self.shell.work.floating.reading = None;
        if let Some(composer) = self.shell.work.slots.get_mut(&chat::DIRECTOR_COMPOSER) {
            composer.suspend_overlays();
        }
        if let Some(mentions) = self.shell.work.slots.get_mut(&chat::DIRECTOR_MENTIONS) {
            mentions.close();
        }
        if let Some(rt) = self.shell.work.slots.get_mut(&chat::DIRECTOR_RT) {
            rt.skills_open = false;
            rt.prefs_open = false;
        }
        if self.shell.work.message.text.is_empty() {
            self.shell.work.message = TextEdit::new("").with_return_inserts_newline(true);
        }
        if let Some(id) = id {
            self.add_reference(id);
        }
        chat::sync_director_state(self);
    }
    pub(in crate::studio::shell) fn hide_director(&mut self) {
        self.shell.work.assistant = false;
        self.shell.work.suspend();
        if let Some(composer) = self.shell.work.slots.get_mut(&chat::DIRECTOR_COMPOSER) {
            composer.suspend_overlays();
        }
        if let Some(mentions) = self.shell.work.slots.get_mut(&chat::DIRECTOR_MENTIONS) {
            mentions.close();
        }
        if let Some(rt) = self.shell.work.slots.get_mut(&chat::DIRECTOR_RT) {
            rt.skills_open = false;
            rt.prefs_open = false;
        }
        self.shell.clear_hints();
    }
    pub(in crate::studio::shell) fn open_director_skills(&mut self, tx: &mut Tx) {
        self.shell.work.floating.history = false;
        if let Some(m) = self.shell.work.slots.get_mut(&chat::DIRECTOR_MENTIONS) {
            m.close();
        }
        if let Some(c) = self.shell.work.slots.get_mut(&chat::DIRECTOR_COMPOSER) {
            c.suspend_overlays();
        }
        let rt = self.shell.work.slots.get_or_default(&chat::DIRECTOR_RT);
        rt.prefs_open = false;
        rt.skills_open = true;
        tx.instant();
    }
    pub(in crate::studio::shell) fn add_reference(&mut self, id: Id) {
        let candidates = chat::mention_candidates(self);
        match MentionsState::add_ref(&mut self.shell.work.refs, &candidates, id) {
            paida_feature_mentions::AddOutcome::LimitReached => {
                self.session.jobs.note("一份手记最多引用 32 个节点");
            }
            paida_feature_mentions::AddOutcome::Added
            | paida_feature_mentions::AddOutcome::Duplicate
            | paida_feature_mentions::AddOutcome::Missing => {}
        }
    }
    pub(in crate::studio::shell) fn save_director(&mut self) {
        let work = &self.shell.work;
        let note = work.message.text.clone();
        if note.trim().is_empty() {
            return;
        }
        let refs = work.refs.clone();
        if refs.iter().any(|id| self.board.get(*id).is_none()) {
            self.session
                .jobs
                .note("引用的节点已删除，请移除失效引用后再保存");
            return;
        }
        let selection = (!work.stage.on_canvas()).then(|| self.session.selected.clone());
        if self.save_writing("导演手记", &note, refs).is_some() {
            if let Some(ids) = selection {
                self.session.selected = ids;
                self.sync_text();
            }
            let work = &mut self.shell.work;
            work.message = TextEdit::new("").with_return_inserts_newline(true);
            work.refs.clear();
            work.floating.reading = None;
            work.floating.fresh = false;
            self.session.jobs.note("导演手记已放入画布");
        }
    }
    pub(in crate::studio::shell) fn director_chat_active(&self) -> bool {
        chat::has_chat_models(self)
    }
    pub(in crate::studio::shell) fn sync_director_history_query(&mut self) {
        if let Some(rt) = self.shell.work.slots.get(&chat::DIRECTOR_RT) {
            let query = rt.history_search.text.clone();
            let hs = self
                .shell
                .work
                .slots
                .get_or_default(&chat::DIRECTOR_HISTORY);
            if hs.query() != query {
                hs.set_query(query);
            }
        }
    }
}

impl Studio {
    pub fn director_draft_text(&self) -> &str {
        &self.shell.work.message.text
    }
    pub fn director_refs(&self) -> &[Id] {
        &self.shell.work.refs
    }
    pub(super) fn director_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> Option<bool> {
        if !self.shell.work.assistant || self.shell.home_visible || self.gen_ui.page().is_some() {
            return None;
        }
        if self
            .shell
            .work
            .slots
            .get(&chat::DIRECTOR_COMPOSER)
            .is_some_and(|c| c.confirm_open())
        {
            if e.key == Key::Escape {
                self.director_dispatch_composer(ComposerEvent::CancelConfirm, tx);
                return Some(true);
            }
            return Some(false);
        }
        if self
            .shell
            .work
            .slots
            .get(&chat::DIRECTOR_COMPOSER)
            .is_some_and(|c| c.picker_open())
        {
            if e.key == Key::Escape {
                self.director_dispatch_composer(ComposerEvent::ClosePicker, tx);
                return Some(true);
            }
            return Some(false);
        }
        if self
            .shell
            .work
            .slots
            .get(&chat::DIRECTOR_RT)
            .is_some_and(|rt| rt.skills_open || rt.prefs_open)
        {
            if e.key == Key::Escape {
                if let Some(rt) = self.shell.work.slots.get_mut(&chat::DIRECTOR_RT) {
                    rt.skills_open = false;
                    rt.prefs_open = false;
                }
                tx.instant();
                return Some(true);
            }
            return Some(false);
        }
        if tx.focused() == Some("director-input")
            && e.key == Key::Enter
            && (e.mods.ctrl || e.mods.cmd)
            && self.director_chat_active()
            && !self.director_mentions_open()
            && !self.shell.work.floating.history
        {
            self.submit_director_chat(tx);
            tx.instant();
            return Some(true);
        }
        if self.director_mentions_open() {
            let chat_mode = self.director_chat_active();
            let candidates = chat::mention_candidates(self);
            let filtered_ids: Vec<u64> = self
                .shell
                .work
                .slots
                .get(&chat::DIRECTOR_MENTIONS)
                .map(|m| {
                    m.filter(&candidates, chat_mode)
                        .into_iter()
                        .map(|c| c.id)
                        .collect()
                })
                .unwrap_or_default();
            match e.key {
                Key::Escape => {
                    self.director_dispatch_mention(MentionsEvent::Close, tx);
                    return Some(true);
                }
                Key::Up | Key::Down => {
                    self.director_dispatch_mention(
                        MentionsEvent::MoveSelection {
                            up: e.key == Key::Up,
                            visible_len: filtered_ids.len(),
                        },
                        tx,
                    );
                    return Some(true);
                }
                Key::Enter if !filtered_ids.is_empty() => {
                    let active = self
                        .shell
                        .work
                        .slots
                        .get(&chat::DIRECTOR_MENTIONS)
                        .map_or(0, MentionsState::active_index);
                    let id = filtered_ids[active.min(filtered_ids.len() - 1)];
                    self.director_dispatch_mention(MentionsEvent::Add(id), tx);
                    return Some(true);
                }
                _ => {}
            }
        }
        if self.shell.work.floating.history {
            if tx.focused() == Some("director-history-search") && e.key != Key::Escape {
                return Some(false);
            }
            let ids: Vec<u64> = self
                .shell
                .work
                .slots
                .get(&chat::DIRECTOR_RT)
                .map(|rt| {
                    self.shell
                        .work
                        .slots
                        .get(&chat::DIRECTOR_HISTORY)
                        .map(|hs| hs.filter_threads(&rt.history_cache))
                        .unwrap_or_else(|| rt.history_cache.iter().collect())
                        .into_iter()
                        .map(|t| t.id)
                        .collect()
                })
                .unwrap_or_default();
            if ids.is_empty() {
                if e.key == Key::Escape {
                    self.director_dispatch_history(HistoryEvent::Close, tx);
                    tx.focus("list-conversations", false);
                    return Some(true);
                }
                return None;
            }
            let current = ids
                .iter()
                .position(|id| tx.focused() == Some(format!("director-thread-{id}").as_str()));
            match e.key {
                Key::Escape => {
                    self.director_dispatch_history(HistoryEvent::Close, tx);
                    tx.focus("list-conversations", false);
                }
                Key::Up | Key::Down | Key::Tab => {
                    let up = e.key == Key::Up || (e.key == Key::Tab && e.mods.shift);
                    if let Some(i) = paida_ui::menu::advance(current, ids.len(), up, |_| true) {
                        tx.focus(&format!("director-thread-{}", ids[i]), false);
                    }
                }
                Key::Enter => {
                    let id = ids[current.unwrap_or(0)];
                    let busy = self.session.director_busy();
                    self.director_dispatch_history(HistoryEvent::OpenThread { id, busy }, tx);
                    tx.blur();
                }
                _ => {}
            }
            tx.instant();
            return Some(true);
        }
        None
    }
}

pub(super) fn draw(s: &Studio, mut root: El, w: f32, h: f32) -> El {
    let top = metrics::TITLE_BAR;
    let t = s.shell.work.panel.read(s.shell.work.assistant);
    if t > 0. {
        root = floating::attach(s, root, w, h, t);
    }
    if t < 0.15 {
        let [bw, bh] = metrics::DOCK;
        let in_canvas = s.shell.work.stage.on_canvas() || s.shell.work.stage == Stage::AssetList;
        let configured = chat::has_chat_models(s);
        let tip = if configured {
            "打开导演助手，与 AI 协作创作"
        } else {
            "打开导演助手（需先配置文本模型）"
        };
        let label_name = "与 AI 对话";
        let button = controls::action("agent-on", label_name, bw, bh, |s: &mut Studio, _| {
            s.show_director(None);
        })
        .fill(c(SURF))
        .gradient(rune::Color::TRANSPARENT, c(art::SHIMMER).alpha(0.12))
        .border(space::HAIR, c(SLOT))
        .radius(bh / 2.)
        .hover(c(HOVER))
        .press(c(ROW.pressed))
        .press_scale(duration::PRESS_SCALE)
        .child(icon("assistant", 18., BRAND).absolute(15., 9.))
        .child(txt("与 AI 对话", font::NAV, INK, 41., 8.))
        .layer_opacity((1. - t / 0.15).max(0.));
        let x = if in_canvas {
            w - bw - space::MD
        } else {
            w - 522.
        };
        let y = if in_canvas {
            h - bh - space::MD
        } else {
            top + 12.
        };
        root = root.child(paida_ui::hint::<Studio>(button, "agent-on", tip).absolute(x, y));
    }
    root
}

pub(super) fn composer_metrics(_configured: bool, h: f32) -> (f32, f32) {
    let editing = h < 620.;
    let input_h = if editing { 108. } else { 126. };
    let composer_y = h - input_h - 24.;
    (composer_y, input_h)
}

fn sidebar(s: &Studio, w: f32, h: f32) -> El {
    let configured = chat::has_chat_models(s);
    let busy = s.session.director_busy();
    let mut outside = el()
        .size(w, h)
        .key("assistant")
        .role("group")
        .label("导演助手")
        .radius(radius::PANEL)
        .clip_rounded(radius::PANEL)
        .fill(c(PANEL))
        .border(space::HAIR, c(EDGE_SOFT))
        .child(super::panel_backing(w, h))
        .child(history::title_button(s, w));
    let can_start = configured && !busy && s.session.director_current().is_some();
    let new_label = if !configured {
        "请先配置文本模型"
    } else if busy {
        "回复中，请先停止"
    } else if can_start {
        "新建对话"
    } else {
        "当前为新会话，可在下方输入"
    };
    for (i, (key, glyph, name, enabled)) in [
        ("agent-new", "newchat", new_label, can_start),
        ("agent-width", "reset", "恢复默认位置和大小", true),
        ("agent-close", "float-hide", "收起对话面板", true),
    ]
    .into_iter()
    .enumerate()
    {
        outside = outside.child(
            controls::tool(
                key,
                glyph,
                name,
                30.,
                30.,
                if enabled {
                    Style::Plain
                } else {
                    Style::Disabled
                },
                move |s: &mut Studio, tx| match i {
                    0 => s.director_new_thread(tx),
                    1 => {
                        let work = &mut s.shell.work;
                        work.floating.reset(&mut work.slots);
                    }
                    _ => {
                        tx.blur();
                        s.hide_director();
                    }
                },
            )
            .absolute(w - 106. + i as f32 * 34., 9.),
        );
    }

    let content_y = 50.;
    let (composer_y, input_h) = composer_metrics(configured, h);
    let body_h = (composer_y - content_y - 10.).max(60.);

    outside
        .child(content(s, w - 32., body_h, configured).absolute(16., content_y))
        .child(composer::composer(s, w - 16., input_h).absolute(8., composer_y))
        .child(footer(s, w, h, configured))
}

fn footer(s: &Studio, w: f32, h: f32, configured: bool) -> El {
    let text = if configured {
        let svc = s
            .shell
            .work
            .slots
            .get(&chat::DIRECTOR_COMPOSER)
            .and_then(|c| c.active_model())
            .map_or("外部服务", |m| m.display_service());
        format!("内容由 {} 生成 · 发送前可确认范围", trim(svc, 14))
    } else {
        "请先在「设置 → 文本模型」配置模型".to_owned()
    };
    el().size(w, 18.)
        .center()
        .child(
            label(text, font::DETAIL, MUTED)
                .max_w((w - space::MD).max(80.))
                .single_line()
                .truncate_fade(),
        )
        .absolute(0., h - 22.)
}

fn content(s: &Studio, w: f32, h: f32, configured: bool) -> El {
    if configured {
        return timeline::timeline_view(s, w, h);
    }
    let y = ((h - 146.) * 0.44).max(12.);
    el().size(w, h)
        .child(
            rune::col()
                .size(w, 146.)
                .center()
                .gap(space::SM)
                .child(icon("assistant", 30., BRAND))
                .child(caption(
                    "连接文本模型开始创作",
                    font::SECTION,
                    font::BOLD,
                    INK,
                ))
                .child(
                    label(
                        "在设置中添加任意文本模型后，即可在此进行对话、引用画布节点并生成创作建议。",
                        font::CAPTION,
                        MUTED,
                    )
                    .max_w((w - 28.).min(280.))
                    .wrap(),
                )
                .child(controls::button(
                    "director-open-settings",
                    "前往配置文本模型",
                    148.,
                    34.,
                    true,
                    true,
                    |s: &mut Studio, _| s.open_settings(SettingsSection::TextModels),
                ))
                .absolute(0., y),
        )
}
