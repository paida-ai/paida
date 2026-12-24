//! Director floating panel. Preserves local notes when no chat model is
//! configured, and upgrades to real streaming AI conversation with explicit
//! confirmation, reference scoping, history, and proposal review when configured.
use super::*;
use crate::canvas::{Id, Kind};
use crate::studio::services::SettingsSection;
use paida_feature_composer_input::{ComposerEvent, ComposerMode};
use paida_feature_history::{HistoryEvent, HistoryTab};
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
use history::notes;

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
        self.shell.clear_hints();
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
        chat::active_mode(self) == ComposerMode::Chat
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
    fn go_to_note(&mut self, id: Id) {
        let [w, h] = self.editor.viewport.get();
        self.enter_stage(self.shell.work.canvas());
        self.locate_node(id, w, h);
        if w < 1110. {
            self.hide_director();
        }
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
            let dual = chat::show_history_tabs(self);
            let tab = if dual {
                chat::history_tab(self)
            } else {
                HistoryTab::Notes
            };
            if tab == HistoryTab::Threads {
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
            let ids: Vec<_> = history::notes(self).map(|n| n.id).collect();
            if ids.is_empty() {
                self.shell.work.floating.history = false;
                return None;
            }
            let current = ids
                .iter()
                .position(|id| tx.focused() == Some(format!("director-history-{id}").as_str()));
            match e.key {
                Key::Escape => {
                    self.director_dispatch_history(HistoryEvent::Close, tx);
                    tx.focus("list-conversations", false);
                }
                Key::Up | Key::Down | Key::Tab => {
                    let up = e.key == Key::Up || (e.key == Key::Tab && e.mods.shift);
                    if let Some(i) = paida_ui::menu::advance(current, ids.len(), up, |_| true) {
                        tx.focus(&format!("director-history-{}", ids[i]), false);
                    }
                }
                Key::Enter => {
                    let id = ids[current.unwrap_or(0)];
                    self.director_dispatch_history(HistoryEvent::ReadNote(id), tx);
                    tx.blur();
                }
                _ => {}
            }
            tx.instant();
            return Some(true);
        }
        let float = &mut self.shell.work.floating;
        if e.key == Key::Escape
            && tx.focused() != Some("director-input")
            && float.reading.take().is_some()
        {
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
            "打开导演助手，进行 AI 对话或记录本地手记"
        } else {
            "收集参考，保存本地导演手记"
        };
        let label_name = if configured {
            "与 AI 对话"
        } else {
            "与 AI 对话 · 本地手记"
        };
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

fn sidebar(s: &Studio, w: f32, h: f32) -> El {
    let editing = h < 620.;
    let configured = chat::has_chat_models(s);
    let chat_mode = chat::active_mode(s) == ComposerMode::Chat;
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
    let can_return = s
        .shell
        .work
        .floating
        .reading
        .is_some_and(|id| s.board.get(id).is_some());
    let can_start = if chat_mode {
        !busy && (can_return || s.session.director_current().is_some())
    } else {
        !s.shell.work.floating.fresh
            && notes(s).next().is_some()
            && s.shell.work.message.text.is_empty()
            && s.shell.work.refs.is_empty()
    };
    let new_label = if chat_mode && busy {
        "回复中，请先停止"
    } else if can_return {
        "返回当前草稿"
    } else if can_start {
        if chat_mode {
            "新建对话"
        } else {
            "新建手记"
        }
    } else if !chat_mode && !s.shell.work.message.text.is_empty() {
        "请先保存当前手记"
    } else {
        "当前为新会话，可在下方输入"
    };
    for (i, (key, glyph, name, enabled)) in [
        ("agent-new", "newchat", new_label, can_return || can_start),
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
                metrics::HIT,
                metrics::HIT,
                if enabled {
                    Style::Plain
                } else {
                    Style::Disabled
                },
                move |s: &mut Studio, tx| match i {
                    0 => {
                        if chat::active_mode(s) == ComposerMode::Chat {
                            s.director_new_thread(tx);
                        } else {
                            let floating = &mut s.shell.work.floating;
                            floating.reading = None;
                            if can_start && !can_return {
                                floating.fresh = true;
                            }
                            tx.focus("director-input", false);
                        }
                    }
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
            .absolute(w - 120. + i as f32 * 38., space::SM),
        );
    }

    let mut content_y = 60.;
    if configured {
        outside = outside.child(mode_bar(s, w - 24.).absolute(12., 52.));
        content_y = 86.;
    }
    let input_h = match (chat_mode, editing) {
        (true, true) => 140.,
        (true, false) => 164.,
        (false, true) => 126.,
        (false, false) => 164.,
    };
    let composer_y = h - input_h - 25.;
    let body_h = (composer_y - content_y - 12.).max(60.);

    outside = outside
        .child(content(s, w - 42., body_h).absolute(21., content_y))
        .child(composer::composer(s, w - 12., input_h).absolute(6., composer_y));
    if let Some(mentions) = overlays::mentions_popover(s, w, composer_y) {
        outside = outside.child(mentions);
    }
    outside.child(footer(s, w, h, configured, chat_mode))
}

fn mode_bar(s: &Studio, w: f32) -> El {
    let chat_mode = chat::active_mode(s) == ComposerMode::Chat;
    let model = s
        .shell
        .work
        .slots
        .get(&chat::DIRECTOR_COMPOSER)
        .and_then(|c| c.active_model());
    let model_name = model.map_or("选择模型", |m| m.display_model());
    let picker_w = (w - 122.).clamp(112., 232.);
    el().size(w, 28.)
        .child(
            paida_ui::hint::<Studio>(
                controls::select(
                    "director-mode-chat",
                    "对话",
                    52.,
                    24.,
                    chat_mode,
                    |s: &mut Studio, tx| {
                        s.director_dispatch_composer(
                            ComposerEvent::SetMode(ComposerMode::Chat),
                            tx,
                        );
                    },
                ),
                "director-mode-chat",
                "切换到 AI 对话",
            )
            .absolute(0., 2.),
        )
        .child(
            paida_ui::hint::<Studio>(
                controls::select(
                    "director-mode-notes",
                    "手记",
                    52.,
                    24.,
                    !chat_mode,
                    |s: &mut Studio, tx| {
                        s.director_dispatch_composer(
                            ComposerEvent::SetMode(ComposerMode::Notes),
                            tx,
                        );
                    },
                ),
                "director-mode-notes",
                "切换到本地手记",
            )
            .absolute(56., 2.),
        )
        .child(
            paida_ui::hint::<Studio>(
                controls::action(
                    "director-model-picker",
                    format!("切换模型（当前：{model_name}）"),
                    picker_w,
                    24.,
                    |s: &mut Studio, tx| {
                        s.director_dispatch_composer(ComposerEvent::TogglePicker, tx);
                    },
                )
                .radius(radius::ELEMENT)
                .fill(c(CARD))
                .hover(c(ROW.hover))
                .press(c(ROW.pressed))
                .child(
                    caption(trim(model_name, 16), font::DETAIL, font::MEDIUM, INK)
                        .max_w(picker_w - 28.)
                        .single_line()
                        .truncate_fade()
                        .absolute(space::XS, 5.),
                )
                .child(icon("drop", 12., LESS).absolute(picker_w - 18., 6.)),
                "director-model-picker",
                &format!("切换模型（当前：{model_name}）"),
            )
            .absolute(w - picker_w, 2.),
        )
}

fn footer(s: &Studio, w: f32, h: f32, configured: bool, chat_mode: bool) -> El {
    if !configured {
        return rune::row()
            .size(w, 22.)
            .center()
            .gap(space::XS)
            .absolute(0., h - 24.)
            .child(caption(
                "手记仅保存到画布，未连接对话模型",
                font::DETAIL,
                font::NORMAL,
                LESS,
            ))
            .child(paida_ui::hint::<Studio>(
                controls::action(
                    "director-open-settings",
                    "前往服务设置配置对话模型",
                    64.,
                    18.,
                    |s: &mut Studio, _| s.open_settings(SettingsSection::TextModels),
                )
                .radius(radius::CHIP)
                .hover(c(ROW.hover))
                .press(c(ROW.pressed))
                .center()
                .child(caption("配置模型", font::DETAIL, font::MEDIUM, BLUE)),
                "director-open-settings",
                "前往服务设置配置对话模型",
            ));
    }
    let text = if chat_mode {
        let svc = s
            .shell
            .work
            .slots
            .get(&chat::DIRECTOR_COMPOSER)
            .and_then(|c| c.active_model())
            .map_or("外部服务", |m| m.display_service());
        format!("发送至 {}（含本对话历史），默认每次需确认", trim(svc, 14))
    } else {
        "本地手记 · 仅保存在当前画布".into()
    };
    el().size(w, 19.)
        .center()
        .child(
            label(text, font::DETAIL, LESS)
                .max_w((w - space::MD).max(80.))
                .single_line()
                .truncate_fade(),
        )
        .absolute(0., h - 23.)
}

fn content(s: &Studio, w: f32, h: f32) -> El {
    if let Some(page) = history::reading(s, w, h) {
        return page;
    }
    if chat::active_mode(s) == ComposerMode::Chat {
        return timeline::timeline_view(s, w, h);
    }
    let mut panel = el().size(w, h);
    let mut notes = s
        .board
        .nodes
        .values()
        .rev()
        .filter(|n| {
            n.kind == Kind::Text
                && (n.role() == crate::canvas::AssetRole::Note || s.shell.work.refs.contains(&n.id))
                && !n.prompt.trim().is_empty()
        })
        .take(24)
        .peekable();
    if !s.shell.work.floating.fresh && notes.peek().is_some() {
        let mut log = rune::col()
            .key("local-notes")
            .size(w, h - 44.)
            .gap(space::SM)
            .scroll(rune::ScrollSpec { stick_bottom: true })
            .clip_rounded(radius::CONTROL);
        let mut items = notes.collect::<Vec<_>>();
        items.reverse();
        for note in items {
            let id = note.id;
            let text = trim(
                &note.prompt.replace(['\n', '\r'], " "),
                ((w - 44.) / font::BODY * 2.) as usize,
            );
            let card = controls::action(
                format!("director-note-{id}"),
                format!("查看{}", note.title),
                w,
                91.,
                move |s: &mut Studio, _| {
                    s.shell.work.floating.reading = Some(id);
                },
            )
            .shrink_by(0.)
            .radius(radius::MENU)
            .fill(c(CARD))
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .child(title(trim(&note.title, 19), font::BODY, 16., 11.))
            .child(
                label(text, font::BODY, LESS)
                    .max_w(w - 34.)
                    .max_lines(2)
                    .absolute(16., 40.),
            );
            log = log.child(card);
        }
        return panel
            .child(icon("assistant", 18., BRAND).absolute(0., 7.))
            .child(title("导演手记", font::CONTROL, 28., 6.))
            .child(log.absolute(0., 44.));
    }
    let (name, suggestions) = timeline::stage_meta(s.shell.work.stage);
    let count = if h < 136. { 2 } else { 3 };
    let pitch = (h / 5.).clamp(32., 44.);
    let line_height = pitch - 6.;
    let y = ((h - 52. - count as f32 * pitch) * 0.42).max(0.);
    panel = panel.child(
        el().size(w, 36.)
            .center()
            .child(caption(
                format!("一起完成{name}"),
                font::BRAND,
                font::BOLD,
                INK,
            ))
            .absolute(0., y),
    );
    for (i, item) in suggestions.into_iter().take(count).enumerate() {
        let width = (item.label.chars().count() as f32 * font::BODY + 66.).min(w);
        let text_val = item.label.clone();
        let insert_val = text_val.clone();
        panel = panel.child(
            controls::action(
                format!("suggestion-{i}"),
                item.label,
                width,
                line_height,
                move |s: &mut Studio, tx| {
                    let mut value = s.shell.work.message.text.clone();
                    if !value.is_empty() {
                        value.push('\n');
                    }
                    value.push_str(&insert_val);
                    s.shell.work.message = TextEdit::new(&value).with_return_inserts_newline(true);
                    s.shell.work.message.set_caret(value.len());
                    tx.focus("director-input", false);
                },
            )
            .radius(line_height * 0.5)
            .fill(c(CARD))
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .child(
                icon(item.icon, font::SECTION, INK)
                    .absolute(space::MD, (line_height - font::SECTION) * 0.5),
            )
            .child(txt(
                text_val,
                font::BODY,
                INK,
                40.,
                (line_height - 19.) * 0.5,
            ))
            .absolute((w - width) * 0.5, y + 44. + i as f32 * pitch),
        );
    }
    panel
}
