//! Director hand-off. The panel can collect references and write a local
//! note today. There is no fabricated model message or implicit generation.
use super::*;
use crate::canvas::{Id, Kind};
use hub::{Dialog, Source};
use rune::{Phase, TextEdit};
mod floating;
mod history;
pub(super) use floating::Float;
use history::notes;

impl Studio {
    pub(in crate::studio) fn show_director(&mut self, id: Option<Id>) {
        self.sync_text();
        self.dismiss_hub();
        self.shell.popup = None;
        self.shell.reset_hover();
        self.shell.work.assistant = true;
        self.shell.work.floating.suspend();
        self.shell.work.floating.reading = None;
        if self.shell.work.message.text.is_empty() {
            self.shell.work.message = TextEdit::new("").with_return_inserts_newline(true);
        }
        if let Some(id) = id {
            self.add_reference(id);
        }
    }
    pub(in crate::studio::shell) fn hide_director(&mut self) {
        self.shell.work.assistant = false;
        self.shell.work.suspend();
        self.shell.clear_hints();
    }
    pub(in crate::studio::shell) fn add_reference(&mut self, id: Id) {
        let work = &mut self.shell.work;
        work.refs.retain(|id| self.session.board.get(*id).is_some());
        if work.refs.contains(&id) || self.session.board.get(id).is_none() {
            return;
        }
        if work.refs.len() >= 32 {
            self.session.jobs.note("一份手记最多引用 32 个节点");
        } else {
            work.refs.push(id);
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
        if self.shell.work.floating.history {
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
                    self.shell.work.floating.history = false;
                    tx.focus("list-conversations", false);
                }
                Key::Up | Key::Down | Key::Tab => {
                    let up = e.key == Key::Up || (e.key == Key::Tab && e.mods.shift);
                    if let Some(i) = paida_ui::menu::advance(current, ids.len(), up, |_| true) {
                        tx.focus(&format!("director-history-{}", ids[i]), false);
                    }
                }
                Key::Enter => {
                    let f = &mut self.shell.work.floating;
                    f.reading = Some(ids[current.unwrap_or(0)]);
                    f.history = false;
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
        let button = controls::action(
            "agent-on",
            "与 AI 对话 · 本地手记",
            bw,
            bh,
            |s: &mut Studio, _| s.show_director(None),
        )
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
        root = root.child(
            paida_ui::hint::<Studio>(button, "agent-on", "收集参考，保存本地导演手记")
                .absolute(x, y),
        );
    }
    root
}
fn sidebar(s: &Studio, w: f32, h: f32) -> El {
    let editing = h < 620.;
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
        .child(history::title_button(s));
    let can_return = s
        .shell
        .work
        .floating
        .reading
        .is_some_and(|id| s.board.get(id).is_some());
    let can_start = !s.shell.work.floating.fresh
        && notes(s).next().is_some()
        && s.shell.work.message.text.is_empty()
        && s.shell.work.refs.is_empty();
    for (i, (key, glyph, name, enabled)) in [
        (
            "agent-new",
            "newchat",
            if can_return {
                "返回当前草稿"
            } else if can_start {
                "新建手记"
            } else if !s.shell.work.message.text.is_empty() {
                "请先保存当前手记"
            } else {
                "当前为新会话，可在下方记录手记"
            },
            can_return || can_start,
        ),
        ("agent-width", "reset", "恢复浮窗位置和大小", true),
        ("agent-close", "float-hide", "收起对话", true),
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
                        let floating = &mut s.shell.work.floating;
                        floating.reading = None;
                        if can_start && !can_return {
                            floating.fresh = true;
                        }
                        tx.focus("director-input", false);
                    }
                    1 => s.shell.work.floating.reset(),
                    _ => {
                        tx.blur();
                        s.hide_director();
                    }
                },
            )
            .absolute(w - 120. + i as f32 * 38., space::SM),
        );
    }
    let input_h = if editing { 126. } else { 164. };
    let y = h - input_h - 25.;
    outside
        .child(content(s, w - 42., y - 76.).absolute(21., 60.))
        .child(composer(s, w - 12., input_h).absolute(6., y))
        .child(
            center(
                "手记仅保存到画布，未连接对话模型",
                font::DETAIL,
                LESS,
                w,
                19.,
            )
            .absolute(0., h - 23.),
        )
}
fn content(s: &Studio, w: f32, h: f32) -> El {
    if let Some(page) = history::reading(s, w, h) {
        return page;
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
    let (name, suggestions) = match s.shell.work.stage {
        Stage::Canvas => (
            "画布创作",
            ["换一套人物造型", "用参考图生成视频", "优化这一组的构图"],
        ),
        Stage::Assets | Stage::AssetList => (
            "资产设计",
            [
                "补充角色的造型细节",
                "设计场景的昼夜变化",
                "整理这一场的道具",
            ],
        ),
        Stage::Script => (
            "剧本创作",
            ["补充这一场的动作", "整理对白和人物关系", "标注出镜的角色"],
        ),
        Stage::Shots => (
            "分镜设计",
            ["试两种近景", "保持对白，改变构图", "标注这一镜的运镜"],
        ),
        Stage::Edit => (
            "本集粗剪",
            ["检查剪辑节奏", "保留对白，调整画面", "检查前后衔接"],
        ),
    };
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
    for (i, name) in suggestions.into_iter().take(count).enumerate() {
        let width = (name.chars().count() as f32 * font::BODY + 66.).min(w);
        panel = panel.child(
            controls::action(
                format!("suggestion-{i}"),
                name,
                width,
                line_height,
                move |s: &mut Studio, tx| {
                    let mut value = s.shell.work.message.text.clone();
                    if !value.is_empty() {
                        value.push('\n');
                    }
                    value.push_str(name);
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
                icon(["person", "video", "frame"][i], font::SECTION, INK)
                    .absolute(space::MD, (line_height - font::SECTION) * 0.5),
            )
            .child(txt(name, font::BODY, INK, 40., (line_height - 19.) * 0.5))
            .absolute((w - width) * 0.5, y + 44. + i as f32 * pitch),
        );
    }
    panel
}
fn composer(s: &Studio, w: f32, h: f32) -> El {
    let work = &s.shell.work;
    let mut field = el().size(w, h).radius(radius::TILE).fill(c(INPUT)).border(
        space::HAIR,
        c(if work.message.focused {
            FIELD.focus
        } else {
            EDGE
        }),
    );
    let mut top = 14.;
    if !work.refs.is_empty() {
        let mut refs = rune::row()
            .size(w - 32., 26.)
            .gap(space::XS)
            .key("reference-strip")
            .clip_rounded(radius::ELEMENT)
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            });
        for id in work.refs.iter().copied() {
            let title = s
                .board
                .get(id)
                .map(|n| n.title.as_str())
                .unwrap_or("节点已删除");
            let name = trim(title, 6);
            let width = 40. + name.chars().count() as f32 * font::CAPTION;
            refs = refs.child(
                controls::action(
                    format!("drop-ref-{id}"),
                    format!("移除引用 {title}"),
                    width,
                    26.,
                    move |s: &mut Studio, _| s.shell.work.refs.retain(|v| *v != id),
                )
                .radius(radius::ELEMENT)
                .fill(c(PAPER))
                .hover(c(ROW.hover))
                .press(c(ROW.pressed))
                .child(txt(name, font::CAPTION, INK, 9., 4.))
                .child(icon("close", 12., LESS).absolute(width - 22., 7.)),
            );
        }
        field = field.child(refs.absolute(16., 9.));
        top = 41.;
    }
    let input = controls::edit(
        "director-input",
        &work.message,
        |s: &mut Studio| &mut s.shell.work.message,
        "输入想法、剧本或引用素材，记录拍摄要求",
        w - 36.,
        h - top - 49.,
        font::CONTROL,
    )
    .wrap();
    field = field
        .child(text_viewport("director-text", input, w - 36., h - top - 49.).absolute(16., top));
    for (i, (key, glyph, title)) in [
        ("agent-attach", "add", "导入并引用素材"),
        ("agent-options", "select", "引用画布中选中的节点"),
        ("agent-skill", "prompt", "创作技能"),
        ("agent-mention", "at", "引用画布节点"),
    ]
    .into_iter()
    .enumerate()
    {
        field = field.child(
            controls::tool(
                key,
                glyph,
                title,
                32.,
                32.,
                if i == 1 && s.session.selected.is_empty() {
                    Style::Disabled
                } else {
                    Style::Plain
                },
                move |s: &mut Studio, tx| match i {
                    0 => s.request_file(Source::Director, None, tx),
                    1 => {
                        for id in s.session.selected.clone() {
                            s.add_reference(id);
                        }
                        tx.focus("director-input", false);
                    }
                    2 => s.show_dialog(Dialog::Skills(Source::Director)),
                    _ => s.show_dialog(Dialog::Pick(Source::Director)),
                },
            )
            .absolute(10. + i as f32 * 36., h - 43.),
        );
    }
    field.child(
        hub::send(
            "director-save",
            "保存手记到画布 · Ctrl / ⌘ + Enter",
            !work.message.text.trim().is_empty(),
            Source::Director,
        )
        .absolute(w - 46., h - 43.),
    )
}
