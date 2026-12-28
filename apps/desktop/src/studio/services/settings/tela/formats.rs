//! Group the model's pixel mapping by resolution. Changing a row or selecting
//! a default affects only this draft. Per-row identities survive label edits.
use super::{
    Editor, Format, Studio,
    view::{cell, column, divider, duration, edit, heading, input, line, note},
};
use paida_ui::{
    controls::{self, Style},
    glyph::icon,
    paint::*,
    tokens::*,
};
use rune::{El, col, el};

fn timing(e: &Editor, w: f32, managed: bool) -> El {
    let first = (w * 0.24).clamp(92., 148.);
    let timing = e.default_seconds().map(duration).unwrap_or_else(|err| err);
    column(w)
        .gap(space::XS)
        .child(
            line(w)
                .child(input(
                    "cfg-tela-seconds",
                    &e.seconds,
                    "默认秒数",
                    "2",
                    first,
                    managed,
                    |e| Some(&mut e.seconds),
                ))
                .child(input(
                    "cfg-tela-durations",
                    &e.durations,
                    "可选秒数（逗号分隔）",
                    "如 2, 5, 8, 10",
                    w - first - space::XS,
                    managed,
                    |e| Some(&mut e.durations),
                )),
        )
        .child(
            line(w)
                .child(icon("clock", metrics::LABEL_ICON, LESS))
                .child(
                    label(timing, font::BODY, INK)
                        .w(w - metrics::LABEL_ICON - space::XS)
                        .wrap()
                        .key("cfg-tela-duration"),
                ),
        )
        .child(note(
            "H3 会向上补齐帧数。可选秒数留空时，仅使用默认秒数。",
            w,
        ))
}

fn format_fields(f: &Format, index: usize, w: f32) -> El {
    let narrow = w < 460.;
    let item = cell(w, if narrow { 2 } else { 4 });
    let ratio = input(
        format!("cfg-tela-ratio-{index}"),
        &f.ratio,
        "画幅",
        "16:9",
        item,
        false,
        move |e| Some(&mut e.formats.get_mut(index)?.ratio),
    );
    let res = input(
        format!("cfg-tela-resolution-{index}"),
        &f.label,
        "分辨率档位",
        "720P",
        item,
        false,
        move |e| Some(&mut e.formats.get_mut(index)?.label),
    );
    let width = input(
        format!("cfg-tela-width-{index}"),
        &f.width,
        "实际宽度",
        "1280",
        item,
        false,
        move |e| Some(&mut e.formats.get_mut(index)?.width),
    );
    let height = input(
        format!("cfg-tela-height-{index}"),
        &f.height,
        "实际高度",
        "736",
        item,
        false,
        move |e| Some(&mut e.formats.get_mut(index)?.height),
    );
    let labels = line(w).child(ratio).child(res);
    let fields = if narrow {
        column(w)
            .gap(space::XS)
            .child(labels)
            .child(line(w).child(width).child(height))
    } else {
        labels.child(width).child(height)
    };
    if let Err(err) = f.parse() {
        column(w)
            .gap(space::XXS)
            .child(fields)
            .child(label(err, font::CAPTION, WARNING).w(w).wrap())
    } else {
        fields
    }
}

fn format_row(e: &Editor, i: usize, w: f32, managed: bool) -> El {
    let f = &e.formats[i];
    let size = f
        .parse()
        .map(|v| {
            format!(
                "{}  ·  {} × {}",
                v.ratio, v.dimensions.width, v.dimensions.height
            )
        })
        .unwrap_or_else(|_| "待填写尺寸".into());
    let active = e.primary == i;
    let width = if managed {
        w
    } else {
        w - (metrics::HIT + space::XS) * 2.
    };
    let tag = if active { "默认" } else { "设为默认" };
    let title = format!("{size}，{tag}");
    let press = if managed {
        el().size(width, metrics::HIT)
            .key(format!("cfg-tela-format-{i}"))
            .label(title)
            .disabled(true)
    } else {
        controls::action::<Studio>(
            format!("cfg-tela-format-{i}"),
            title,
            width,
            metrics::HIT,
            move |s, tx| {
                if let Some(e) = edit(s)
                    && i < e.formats.len()
                {
                    e.primary = i;
                    e.current = i;
                    tx.blur();
                }
            },
        )
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
    };
    let text = caption(
        size,
        font::BODY,
        font::MEDIUM,
        if active { INK } else { LESS },
    )
    .max_w((width - 98.).max(64.))
    .truncate();
    let mut select = press
        .radius(radius::ELEMENT)
        .fill(c(if active { SELECTED } else { PANEL }))
        .a11y_selected(active)
        .shrink_by(0.)
        .child(
            line(width)
                .px(space::SM)
                .child(text)
                .child(el().grow(1.))
                .child(label(
                    if managed && !active { "" } else { tag },
                    font::CAPTION,
                    if active { INK } else { LESS },
                )),
        )
        .center();
    if managed {
        select = select.role("button");
    }
    let mut row = line(w).child(select);
    if !managed {
        let editing = e.expanded == Some(i);
        let button = |id: &str, icon: &str, title: &str, style, action: fn(&mut Editor, usize)| {
            controls::tool::<Studio>(
                format!("cfg-tela-{id}-{i}"),
                icon,
                title,
                metrics::HIT,
                metrics::HIT,
                style,
                move |s, tx| {
                    if let Some(e) = edit(s)
                        && i < e.formats.len()
                    {
                        action(e, i);
                        tx.blur();
                    }
                },
            )
        };
        row = row
            .child(button(
                "edit",
                "pencil",
                if editing {
                    "收起当前尺寸"
                } else {
                    "编辑这个尺寸"
                },
                if editing {
                    Style::Selected
                } else {
                    Style::Plain
                },
                |e, i| {
                    e.current = i;
                    e.expanded = (e.expanded != Some(i)).then_some(i)
                },
            ))
            .child(button(
                "remove",
                "trash",
                if e.formats.len() == 1 {
                    "至少保留一个尺寸"
                } else {
                    "移除这个尺寸"
                },
                if e.formats.len() == 1 {
                    Style::Disabled
                } else {
                    Style::Plain
                },
                Editor::remove_format,
            ));
    }
    row
}

/// Select groups by the ordinal of a row rather than its editable label.
fn group_selector(e: &Editor, w: f32) -> El {
    let chosen = e.formats[e.current].label.text.trim();
    let mut all = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (index, f) in e.formats.iter().enumerate() {
        let name = f.label.text.trim();
        if seen.insert(name) {
            all.push((index, name))
        }
    }
    let n = if w < 490. { 3 } else { 6 };
    let mut rows = column(w).gap(space::XXS);
    for chunk in all.chunks(n) {
        let mut group = line(w);
        let width = cell(w, n.min(all.len()));
        for &(index, title) in chunk {
            let selected = title == chosen;
            let text = if title.is_empty() { "新档位" } else { title };
            let key = format!("cfg-tela-level-{index}");
            let button =
                controls::action::<Studio>(&key, text, width, metrics::HIT, move |s, tx| {
                    if let Some(editor) = s
                        .gen_ui
                        .editor
                        .as_mut()
                        .and_then(|f| f.model_modal.as_mut())
                        .and_then(|m| m.active_tela_mut())
                        && index < editor.formats.len()
                    {
                        editor.current = index;
                        editor.expanded = None;
                        tx.blur();
                    }
                })
                .shrink_by(0.)
                .radius(radius::ELEMENT)
                .fill(c(if selected { SELECTED } else { PANEL }))
                .a11y_selected(selected)
                .hover(c(ROW.hover))
                .press(c(ROW.pressed))
                .center()
                .child(
                    caption(
                        text,
                        font::BODY,
                        if selected { font::MEDIUM } else { font::NORMAL },
                        if selected { INK } else { LESS },
                    )
                    .max_w(width - space::SM)
                    .truncate(),
                );
            group = group.child(paida_ui::hint::<Studio>(button, &key, text));
        }
        rows = rows.child(group)
    }
    rows
}

pub(super) fn render(e: &Editor, w: f32, managed: bool) -> El {
    let mut body = column(w);
    if e.model.supports_video() {
        body = body.child(timing(e, w, managed)).child(divider(w))
    }
    let mut header = line(w).child(heading("实际输出尺寸"));
    if !managed {
        let can_add = e.formats.len() < 128;
        header = header
            .child(el().grow(1.))
            .child(controls::button::<Studio>(
                "cfg-tela-add",
                "新增规格",
                88.,
                metrics::HIT,
                false,
                can_add,
                |s, tx| {
                    if let Some(e) = edit(s) {
                        e.add_format();
                        tx.blur();
                    }
                },
            ));
    }
    let hint = if managed {
        "按档位查看实际像素，宽高已对齐至 32 的倍数。"
    } else {
        "点尺寸设为默认。分辨率是画布上的档位名称，发给服务的宽高须为 32 的倍数。"
    };
    body = body.child(column(w).gap(space::XXS).child(header).child(note(hint, w)));
    let Some(group) = e.formats.get(e.current).map(|r| r.label.text.trim()) else {
        return body;
    };
    body = body.child(group_selector(e, w));
    let mut table = col().w(w).shrink_by(0.).gap(space::XS);
    for (idx, f) in e
        .formats
        .iter()
        .enumerate()
        .filter(|(_, f)| f.label.text.trim() == group)
    {
        table = table.child(format_row(e, idx, w, managed));
        if !managed && e.expanded == Some(idx) {
            table = table.child(format_fields(f, idx, w));
        }
    }
    body.child(table)
}
