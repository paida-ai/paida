//! Compact controls consistent with the existing model editor. Navigation
//! remains available for a managed catalogue; write handlers are omitted.
use super::super::model_dialog_media::modal_input;
use super::{Draft, Editor, Studio, Tab, draft::Row, modal_mut};
use paida_ui::{controls, paint::*, tokens::*};
use rune::{El, Tx, col, el, row};

pub(in crate::studio::services::settings) const TABS_H: f32 = 44.;

pub(super) fn column(w: f32) -> El {
    col().w(w).shrink_by(0.).gap(space::SM)
}
pub(super) fn line(w: f32) -> El {
    row().w(w).shrink_by(0.).items_center().gap(space::XS)
}
pub(super) fn cell(w: f32, count: usize) -> f32 {
    (w - (count - 1) as f32 * space::XS) / count as f32
}
pub(super) fn title(name: impl Into<String>, w: f32) -> El {
    caption(name, font::BODY, font::MEDIUM, INK)
        .size(w, 20.)
        .truncate()
}
pub(super) fn note(value: impl Into<String>, w: f32) -> El {
    label(value, font::CAPTION, LESS).w(w).shrink_by(0.).wrap()
}
pub(super) fn warning(value: impl Into<String>, w: f32) -> El {
    label(value, font::CAPTION, WARNING)
        .w(w)
        .shrink_by(0.)
        .wrap()
}
pub(super) fn divider(w: f32) -> El {
    el().size(w, space::HAIR).fill(c(HAIRLINE)).shrink_by(0.)
}

pub(super) fn button(
    key: impl Into<String>,
    text: impl Into<String>,
    width: f32,
    selected: Option<bool>,
    disabled: bool,
    action: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    with_status(key, text, "", width, selected, disabled, action)
}

pub(super) fn with_status(
    key: impl Into<String>,
    name: impl Into<String>,
    suffix: &str,
    width: f32,
    selected: Option<bool>,
    disabled: bool,
    action: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let name = name.into();
    let text = format!("{name}{suffix}");
    let active = selected == Some(true);
    let mut b = if disabled {
        el().key(key.clone())
            .label(text.clone())
            .role("button")
            .disabled(true)
            .size(width, 30.)
    } else {
        controls::action::<Studio>(&key, &text, width, 30., move |s, tx| {
            tx.blur();
            action(s, tx);
        })
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
    };
    if let Some(selected) = selected {
        b = b.a11y_selected(selected);
    }
    let tone = match (disabled, active) {
        (true, false) => DISABLED,
        (true, true) => MUTED,
        (false, true) => INK,
        _ => LESS,
    };
    let weight = if active { font::MEDIUM } else { font::NORMAL };
    let label_width = (width
        - if suffix.is_empty() {
            space::XS
        } else {
            space::MD
        })
    .max(1.);
    let primary = caption(name, font::CAPTION, weight, tone).truncate();
    let contents = if suffix.is_empty() {
        primary
    } else {
        // Keep version and lifecycle visible even when a custom name is long.
        row()
            .max_w(label_width)
            .items_center()
            .child(primary)
            .child(caption(suffix, font::CAPTION, weight, tone).shrink_by(0.))
    };
    let b = b
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .fill(c(if active {
            SELECTED
        } else if selected.is_some() {
            MENU
        } else {
            CARD
        }))
        .center()
        .child(contents);
    let estimated = text
        .chars()
        .map(|ch| if ch.is_ascii() { 7. } else { font::CAPTION })
        .sum::<f32>();
    if estimated > label_width {
        paida_ui::hint::<Studio>(b, &key, &text)
    } else {
        b
    }
}

pub(super) fn edit(
    key: impl Into<String>,
    text: impl Into<String>,
    width: f32,
    selected: Option<bool>,
    disabled: bool,
    action: impl Fn(&mut Draft) + 'static,
) -> El {
    button(key, text, width, selected, disabled, move |s, _| {
        if let Some(m) = modal_mut(s)
            && let Some(d) = m.flow.as_mut().and_then(Editor::active_mut)
        {
            action(d);
            m.error = None;
        }
    })
}

pub(super) fn go(s: &mut Studio, tab: Tab) {
    if let Some(m) = s
        .gen_ui
        .editor
        .as_mut()
        .and_then(|e| e.model_modal.as_mut())
        && let Some(flow) = &mut m.flow
    {
        flow.tab = tab;
        flow.confirm_remove = false;
        if tab == Tab::Dependencies {
            let service = flow.service_id.clone();
            if let Some(d) = flow.active_mut() {
                super::diagnostics::refresh(d, &m.id_edit.text, &service);
            }
        }
        m.error = None;
    }
}

pub(in crate::studio::services::settings) fn tabs(editor: &Editor, w: f32, pad: f32) -> El {
    let mut bar = line(w).px(pad).h(TABS_H);
    let inner = w - 2. * pad;
    let tight = inner < 380.;
    let cw = cell(inner, 5);
    for (tab, key, label, short) in [
        (Tab::Basic, "basic", "基础信息", "基础"),
        (Tab::Workflow, "workflow", "工作流", "工作流"),
        (Tab::Parameters, "parameters", "模型参数", "参数"),
        (Tab::Bindings, "bindings", "节点绑定", "绑定"),
        (Tab::Dependencies, "dependencies", "依赖检查", "检查"),
    ] {
        bar = bar.child(button(
            format!("cfg-flow-tab-{key}"),
            if tight { short } else { label },
            cw,
            Some(editor.tab == tab),
            false,
            move |s, _| go(s, tab),
        ));
    }
    bar
}

pub(super) fn context(editor: &Editor, w: f32) -> El {
    let Some(draft) = editor.active() else {
        return el();
    };
    let caption = super::variant_title(draft);
    line(w).child(title(caption, w - 92.)).child(button(
        "cfg-flow-back",
        "切换方案",
        84.,
        None,
        false,
        |s, _| go(s, Tab::Workflow),
    ))
}

pub(super) fn field(
    d: &Draft,
    at: Row,
    name: &str,
    label: &str,
    placeholder: &str,
    w: f32,
    managed: bool,
) -> El {
    let key = format!("{}-{name}", at.prefix());
    let Some(value) = d.at(at).0.get(name) else {
        return el();
    };
    let owned = name.to_owned();
    modal_input(
        key,
        value,
        label,
        placeholder,
        w,
        name != "label",
        managed,
        move |s| {
            modal_mut(s)?
                .flow
                .as_mut()?
                .active_mut()?
                .at_mut(at)?
                .0
                .get_mut(&owned)
        },
    )
}

pub(super) fn fields(
    d: &Draft,
    at: Row,
    items: &[(&str, &str, &str)],
    w: f32,
    managed: bool,
) -> El {
    let cols = ((w + space::XS) / 136.).floor().max(1.) as usize;
    let mut group = col().w(w).shrink_by(0.).gap(space::XS);
    for block in items.chunks(cols) {
        let mut r = line(w);
        let width = cell(w, block.len());
        for &(key, label, placeholder) in block {
            r = r.child(field(d, at, key, label, placeholder, width, managed));
        }
        group = group.child(r);
    }
    group
}
