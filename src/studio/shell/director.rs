//! Director hand-off. The panel can collect references and write a local
//! note today. There is no fabricated model message or implicit generation.
use super::*;
use crate::{
    canvas::{Id, Kind},
    studio::services::SettingsSection,
};
use hub::{Dialog, Source};
use rune::{Phase, TextEdit};

pub(super) struct Layout {
    pub inner: f32,
    width: f32,
    open: bool,
    progress: f32,
    narrow: bool,
    limit: f32,
}
impl Layout {
    pub(super) fn new(s: &Studio, w: f32) -> Self {
        let work = &s.shell.work;
        let open = work.assistant;
        let narrow = w < 1110.;
        let limit = if narrow {
            (w * 0.48).clamp(345., 515.)
        } else {
            (w - 748.).clamp(334., 620.)
        };
        let width = if work.focus {
            limit
        } else if work.width == 0. {
            metrics::AGENT
        } else {
            work.width
        }
        .clamp(334., limit);
        let progress = work.panel.read(open);
        let inner = if narrow {
            w
        } else {
            (w - (width + space::SM) * progress).round()
        };
        Self {
            inner,
            width,
            open,
            progress,
            narrow,
            limit,
        }
    }
}
impl Studio {
    pub(in crate::studio) fn show_director(&mut self, id: Option<Id>) {
        self.sync_text();
        self.dismiss_hub();
        self.shell.popup = None;
        self.shell.reset_hover();
        self.shell.work.assistant = true;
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
        let selection = (work.stage != Stage::Canvas).then(|| self.session.selected.clone());
        if self.save_writing("导演手记", &note, refs).is_some() {
            if let Some(ids) = selection {
                self.session.selected = ids;
                self.sync_text();
            }
            let work = &mut self.shell.work;
            work.message = TextEdit::new("").with_return_inserts_newline(true);
            work.refs.clear();
            self.session.jobs.note("导演手记已放入画布");
        }
    }
}

pub(super) fn draw(s: &Studio, mut root: El, w: f32, h: f32, layout: Layout) -> El {
    let Layout {
        width,
        open,
        progress: t,
        narrow,
        limit,
        ..
    } = layout;
    let top = metrics::TITLE_BAR;
    if t > 0. {
        if narrow {
            root = root.child(
                controls::action(
                    "dismiss-narrow",
                    "收起对话",
                    w,
                    h - top,
                    |s: &mut Studio, _| s.hide_director(),
                )
                .on_secondary_press_local(|_: &mut Studio, _, _| {})
                .on_wheel(|_: &mut Studio, _, _| true)
                .on_magnify(|_: &mut Studio, _, _| true)
                .fill(c(SCRIM).alpha(appearance::dim(0.5, 0.28) * t))
                .absolute(0., top),
            );
        }
        let x = (w - (width + space::SM) * t).round();
        let panel = sidebar(s, width, h - top - space::XL)
            .absolute(x, top + space::SM)
            .layer_opacity((t * 2.3).min(1.))
            .hit();
        root = root.child(if open { panel } else { panel.inert() });
        if open && t > 0.98 {
            let grip = paida_ui::splitter::rail(
                "agent-splitter",
                "调整对话面板宽度",
                1,
                h - top - 72.,
                s.shell.work.grip.at(),
                s.shell.work.drag,
            )
            .on_hover_change(|s: &mut Studio, over, tx| {
                s.shell.work.edge = over;
                tx.instant();
            })
            .on_drag(move |s: &mut Studio, d, tx| {
                if d.phase == Phase::Down {
                    d.data = width;
                    s.shell.clear_hints();
                }
                let work = &mut s.shell.work;
                work.drag = d.phase != Phase::Up;
                work.focus = false;
                work.width = if d.cancelled() {
                    d.data
                } else {
                    (d.data - d.dx).clamp(334., limit)
                };
                tx.instant();
            });
            root = root.child(grip.absolute(x - 7., top + 36.));
        }
    }
    if t < 0.15 {
        let [bw, bh] = metrics::DOCK;
        let in_canvas = s.shell.work.stage == Stage::Canvas;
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
    let head = s.project_title();
    let max_len = ((w - 225.) / font::CONTROL).clamp(5., 10.) as usize;
    let heading = trim(&head, max_len);
    let list = controls::action(
        "list-conversations",
        "查看最近手记",
        w - 185.,
        37.,
        |s: &mut Studio, _| {
            s.dashboard(hub::Section::Create);
            s.shell.hub.history = true;
            s.shell.hub.scroll = f32::MAX;
        },
    )
    .radius(radius::ELEMENT)
    .hover(c(ROW.hover))
    .press(c(ROW.pressed))
    .child(txt(&heading, font::CONTROL, INK, 8., 8.))
    .child(icon("drop", 14., LESS).absolute(16. + heading.chars().count() as f32 * 14., 11.));
    let mut outside = el()
        .size(w, h)
        .key("assistant")
        .role("group")
        .label("导演助手")
        .radius(radius::PANEL)
        .clip_rounded(radius::PANEL)
        .fill(c(PANEL))
        .border(space::HAIR, c(EDGE))
        .child(super::panel_backing(w, h))
        .child(list.absolute(14., 11.));
    for (i, (key, glyph, name)) in [
        ("agent-new", "newchat", "新建画布手记"),
        ("agent-settings", "sliders", "创作偏好"),
        ("agent-width", "expand", "切换面板宽度"),
        ("agent-close", "right", "收起对话"),
    ]
    .into_iter()
    .enumerate()
    {
        outside = outside.child(
            controls::tool(
                key,
                glyph,
                name,
                31.,
                31.,
                Style::Plain,
                move |s: &mut Studio, tx| match i {
                    0 => {
                        if !s.shell.work.message.text.trim().is_empty() {
                            s.save_director();
                        }
                        if s.shell.work.message.text.trim().is_empty() {
                            s.shell.work.refs.clear();
                            tx.focus("director-input", false);
                        }
                    }
                    1 => s.open_settings(SettingsSection::Appearance),
                    2 => {
                        let work = &mut s.shell.work;
                        if work.focus {
                            work.width = 334.;
                        }
                        work.focus = !work.focus;
                    }
                    _ => s.hide_director(),
                },
            )
            .absolute(w - 157. + i as f32 * 37., 13.),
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
    let mut panel = el().size(w, h);
    let mut notes = s
        .board
        .nodes
        .values()
        .rev()
        .filter(|n| {
            n.kind == Kind::Text
                && (n.title.starts_with("导演手记")
                    || n.title.starts_with("创作想法")
                    || s.shell.work.refs.contains(&n.id))
                && !n.prompt.trim().is_empty()
        })
        .take(24)
        .peekable();
    if notes.peek().is_some() {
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
                format!("在画布查看{}", note.title),
                w,
                91.,
                move |s: &mut Studio, _| {
                    s.enter_stage(Stage::Canvas);
                    let [w, h] = s.editor.viewport.get();
                    s.locate_node(id, w, h);
                    if w < 1110. {
                        s.hide_director();
                    }
                },
            )
            .radius(radius::MENU)
            .fill(c(CARD))
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .child(title(trim(&note.title, 19), font::BODY, 16., 11.))
            .child(
                label(text, font::BODY, LESS)
                    .max_w(w - 34.)
                    .wrap()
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
    let count = if h < 198. { 2 } else { 3 };
    let line_height = if h < 300. { 40. } else { 54. };
    let y = ((h - 92. - count as f32 * line_height) * 0.64).max(0.);
    panel = panel
        .child(icon("assistant", 22., BRAND).absolute(0., y))
        .child(title(format!("一起完成{name}"), font::BRAND, 0., y + 31.));
    let top = if h < 245. {
        70.
    } else {
        panel = panel.child(txt(
            trim(&s.project_title(), 18),
            font::BODY,
            LESS,
            0.,
            y + 60.,
        ));
        92.
    };
    for (i, name) in suggestions.into_iter().take(count).enumerate() {
        panel = panel.child(
            controls::action(
                format!("suggestion-{i}"),
                name,
                w,
                line_height - 7.,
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
            .radius(radius::MENU)
            .fill(c(CARD))
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .child(txt(name, font::BODY, LESS, 15., (line_height - 26.) / 2.))
            .child(icon("right", 16., MUTED).absolute(w - 35., (line_height - 23.) / 2.))
            .absolute(0., y + top + i as f32 * line_height),
        );
    }
    panel
}
fn composer(s: &Studio, w: f32, h: f32) -> El {
    let work = &s.shell.work;
    let mut field = el().size(w, h).radius(radius::TILE).fill(c(BG)).border(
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
        ("agent-options", "sliders", "生成服务"),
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
                Style::Plain,
                move |s: &mut Studio, tx| match i {
                    0 => s.request_file(Source::Director, None, tx),
                    1 => s.open_settings(SettingsSection::Providers),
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
            "保存到画布",
            !work.message.text.trim().is_empty(),
            Source::Director,
        )
        .absolute(w - 46., h - 43.),
    )
}
