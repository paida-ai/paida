//! Only the current document's saved notes. Browsing never activates a page,
//! selects a node, writes a note or replaces the unfinished composer.
use super::*;
use crate::canvas::Node;
use paida_ui::appearance::Elevation;

pub(super) fn notes(s: &Studio) -> impl Iterator<Item = &Node> {
    s.board
        .nodes
        .values()
        .rev()
        .filter(|n| n.role() == crate::canvas::AssetRole::Note && !n.prompt.trim().is_empty())
}

fn preview(node: &Node, count: usize) -> String {
    trim(
        &node.prompt.split_whitespace().collect::<Vec<_>>().join(" "),
        count,
    )
}

pub(super) fn title_button(s: &Studio) -> El {
    if notes(s).next().is_none() {
        return caption("新会话", font::CONTROL, font::MEDIUM, INK)
            .key("director-empty")
            .absolute(space::MD, 18.);
    }
    let caption = if s.shell.work.floating.fresh {
        "新会话"
    } else {
        "手记记录"
    };
    let btn = controls::action(
        "list-conversations",
        "本画布的手记记录",
        116.,
        metrics::ROW,
        |s: &mut Studio, tx| {
            let float = &mut s.shell.work.floating;
            float.history = !float.history;
            tx.blur();
        },
    )
    .radius(radius::ELEMENT)
    .hover(c(ROW.hover))
    .press(c(ROW.pressed))
    .a11y_selected(s.shell.work.floating.history)
    .child(txt(caption, font::CONTROL, INK, space::XS, space::XS))
    .child(
        icon("drop", font::CONTROL, LESS)
            .absolute(18. + caption.chars().count() as f32 * font::CONTROL, 11.),
    );
    paida_ui::hint::<Studio>(btn, "list-conversations", "查看当前画布的手记")
        .absolute(space::XS, 10.)
}

pub(super) fn overlay(s: &Studio, w: f32, h: f32) -> Option<El> {
    let float = &s.shell.work.floating;
    let t = float.reveal.read(float.history);
    if (!float.history && t <= 0.) || notes(s).next().is_none() {
        return None;
    }
    let width = (w - space::XL).min(328.);
    let height = (56. + notes(s).count() as f32 * 58.).min(h - 80.).min(362.);
    let mut log = rune::col()
        .size(width - space::MD, height - 52.)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT);
    for note in notes(s) {
        let id = note.id;
        let selected = float.reading == Some(id);
        let row = controls::action(
            format!("director-history-{id}"),
            format!("查看{}", note.title),
            width - space::MD,
            58.,
            move |s: &mut Studio, _| {
                let float = &mut s.shell.work.floating;
                float.reading = Some(id);
                float.history = false;
            },
        )
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .a11y_selected(selected)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .child(txt(
            trim(&note.title, 16),
            font::BODY,
            INK,
            space::SM,
            space::XS,
        ))
        .child(
            txt(preview(note, 26), font::CAPTION, LESS, space::SM, 31.)
                .max_w(width - 48.)
                .single_line()
                .truncate_fade(),
        );
        log = log.child(if selected {
            row.fill(c(TOOL.active))
        } else {
            row
        });
    }
    let menu = rect(
        space::SM,
        50. - space::XS * (1. - t),
        width,
        height,
        radius::MENU,
        MENU,
    )
    .key("director-history")
    .role("menu")
    .label("本画布手记")
    .elevation(POPOVER_SHADOW)
    .child(super::super::panel_backing(width, height))
    .child(title("本画布手记", font::BODY, space::MD, 14.))
    .child(
        controls::tool(
            "director-history-back",
            "close",
            "返回当前会话",
            metrics::HIT,
            metrics::HIT,
            Style::Plain,
            |s: &mut Studio, _| s.shell.work.floating.history = false,
        )
        .absolute(width - 40., 6.),
    )
    .child(log.absolute(space::XS, 44.))
    .layer_opacity(t);
    let layer = box_at(0., 0., w, h)
        .child(
            super::super::scrim(w, h).on_press(|s: &mut Studio, tx: &mut Tx| {
                s.shell.work.floating.history = false;
                tx.instant();
            }),
        )
        .child(menu);
    Some(if float.history { layer } else { layer.inert() })
}

pub(super) fn reading(s: &Studio, w: f32, h: f32) -> Option<El> {
    let id = s.shell.work.floating.reading?;
    let note = s.board.get(id).filter(|n| n.kind == Kind::Text)?;
    let mut content = rune::col()
        .size(w, h - 84.)
        .key("director-reading")
        .clip_rounded(radius::CONTROL)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .padding(space::SM)
        .fill(c(CARD))
        .child(
            label(note.prompt.clone(), font::BODY, INK)
                .max_w(w - 32.)
                .wrap()
                .shrink_by(0.),
        );
    for source in s.board.inputs(id).iter().filter_map(|id| s.board.get(*id)) {
        content = content.child(
            label(
                format!("@ {}", trim(&source.title, 18)),
                font::CAPTION,
                LESS,
            )
            .shrink_by(0.),
        );
    }
    Some(
        el().size(w, h)
            .child(title(trim(&note.title, 16), font::CONTROL, 0., 6.))
            .child(
                controls::tool(
                    "director-return",
                    "back",
                    "返回全部手记",
                    metrics::HIT,
                    metrics::HIT,
                    Style::Plain,
                    |s: &mut Studio, _| s.shell.work.floating.reading = None,
                )
                .absolute(w - metrics::HIT, 0.),
            )
            .child(content.absolute(0., 38.))
            .child(
                controls::button(
                    "director-cite",
                    "引用这份手记",
                    112.,
                    metrics::HIT,
                    false,
                    !s.shell.work.refs.contains(&id),
                    move |s: &mut Studio, tx| {
                        s.add_reference(id);
                        s.shell.work.floating.reading = None;
                        tx.focus("director-input", false);
                    },
                )
                .absolute(0., h - metrics::HIT),
            )
            .child(
                controls::button(
                    "director-locate",
                    "定位到画布",
                    106.,
                    metrics::HIT,
                    false,
                    true,
                    move |s: &mut Studio, _| {
                        s.go_to_note(id);
                    },
                )
                .absolute(w - 106., h - metrics::HIT),
            ),
    )
}
