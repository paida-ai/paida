//! Shared Phase-09 UI primitives built solely from `paida_ui` semantic tokens.
use super::Studio;
use paida_ui::{
    controls::{self, ButtonExt},
    glyph::icon as glyph,
    paint::*,
    tokens::*,
};
use rune::{Cursor, El, TextEdit, TextStyle, Tx, col, el, row, text_input};

pub(super) fn chip(
    key: &str,
    name: &str,
    w: f32,
    active: bool,
    act: impl Fn(&mut Studio) + 'static,
) -> El {
    row()
        .key(key.to_owned())
        .label(name.to_owned())
        .button_role()
        .center()
        .size(w, 33.)
        .radius(radius::ELEMENT)
        .fill(c(if active { ACCENT_SOFT } else { PAPER }))
        .hover(c(if active { ACCENT_ACTIVE } else { HOVER }))
        .press(c(SELECTED))
        .cursor(Cursor::Pointer)
        .child(
            caption(
                name,
                font::BODY,
                if active { font::MEDIUM } else { font::NORMAL },
                if active { BLUE } else { SECONDARY },
            )
            .truncate(),
        )
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            act(s);
            tx.instant();
        })
}

pub(super) fn primary(
    key: &str,
    name: &str,
    ic: &str,
    w: f32,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    row()
        .key(key.to_owned())
        .label(name.to_owned())
        .button_role()
        .gap(7.)
        .center()
        .size(w, 37.)
        .radius(radius::CONTROL)
        .fill(c(ACTION.normal))
        .hover(c(ACTION.hover))
        .press(c(ACTION.pressed))
        .cursor(Cursor::Pointer)
        .child(glyph(ic, 16., ON_PRIMARY))
        .child(caption(name, font::CONTROL, font::MEDIUM, ON_PRIMARY))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            act(s, tx);
            tx.instant();
        })
}

pub(super) fn secondary(
    key: &str,
    name: &str,
    w: f32,
    h: f32,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    el().key(key.to_owned())
        .label(name.to_owned())
        .button_role()
        .size(w, h)
        .radius(radius::CONTROL)
        .fill(c(PAPER))
        .border(space::HAIR, c(EDGE))
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .cursor(Cursor::Pointer)
        .center()
        .child(label(name, font::BODY, INK).truncate())
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            act(s, tx);
            tx.instant();
        })
}

pub(super) fn status_dot(size: f32, tone: Swatch) -> El {
    el().size(size, size)
        .shrink_by(0.)
        .radius(size * 0.5)
        .fill(c(tone))
}

pub(super) fn badge_chip(text: &str, fg: Swatch, bg: Swatch) -> El {
    let w = (text.chars().count() as f32 * 10.5 + 14.).max(28.);
    el().size(w, 20.)
        .radius(radius::CHIP)
        .fill(c(bg))
        .center()
        .child(caption(text, font::DETAIL, font::MEDIUM, fg).truncate())
}

pub(super) fn icon_btn(
    key: impl Into<String>,
    ic: &str,
    tip: &str,
    active: bool,
    run: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    controls::tool(
        key,
        ic,
        tip,
        metrics::HIT,
        metrics::HIT,
        if active {
            controls::Style::Selected
        } else {
            controls::Style::Plain
        },
        run,
    )
}

/// High-contrast solid action button (matches Settings `+ 添加供应商` / `保存`).
pub(super) fn solid_action(
    key: &str,
    name: &str,
    ic: Option<&str>,
    w: f32,
    h: f32,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let mut btn = row()
        .key(key.to_owned())
        .label(name.to_owned())
        .button_role()
        .gap(5.)
        .center()
        .size(w, h)
        .radius(radius::ELEMENT)
        .fill(c(ACTION.normal))
        .hover(c(ACTION.hover))
        .press(c(ACTION.pressed))
        .cursor(Cursor::Pointer);
    if let Some(name_ic) = ic {
        btn = btn.child(glyph(name_ic, 14., ON_PRIMARY));
    }
    btn.child(caption(name, font::BODY, font::MEDIUM, ON_PRIMARY))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            act(s, tx);
            tx.instant();
        })
}

/// Square hairline icon button (used for refresh / overflow actions in Settings header).
pub(super) fn square_icon_btn(
    key: impl Into<String>,
    ic: &str,
    tip: &str,
    size: f32,
    active: bool,
    run: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let control = controls::action::<Studio>(&key, tip, size, size, run)
        .radius(radius::ELEMENT)
        .fill(c(if active { RAIL_ACTIVE } else { PANEL }))
        .border(space::HAIR, c(EDGE))
        .hover_fill(c(ROW.hover))
        .press_fill(c(ROW.pressed))
        .center()
        .child(glyph(ic, 15., if active { INK } else { LESS }));
    paida_ui::hint::<Studio>(control, &key, tip)
}

/// Subtle neutral button (`+ 添加模型`, `保存` variants).
pub(super) fn soft_btn(
    key: &str,
    name: &str,
    ic: Option<&str>,
    w: f32,
    h: f32,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let mut btn = row()
        .key(key.to_owned())
        .label(name.to_owned())
        .button_role()
        .gap(5.)
        .center()
        .size(w, h)
        .radius(radius::ELEMENT)
        .fill(c(CARD))
        .border(space::HAIR, c(EDGE))
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .cursor(Cursor::Pointer);
    if let Some(ic_name) = ic {
        btn = btn.child(glyph(ic_name, 13., INK));
    }
    btn.child(caption(name, font::CAPTION, font::MEDIUM, INK).truncate())
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            act(s, tx);
            tx.instant();
        })
}

/// Airy full-width input styled with Paida monochrome hairline tokens and optional inline error.
pub(super) fn settings_input<G>(
    key: String,
    value: &TextEdit,
    caption_text: &str,
    hint: &str,
    w: f32,
    input_h: f32,
    getter: G,
) -> El
where
    G: Fn(&mut Studio) -> Option<&mut TextEdit> + 'static,
{
    settings_input_with_error(key, value, caption_text, hint, w, input_h, None, getter)
}

/// Settings text input supporting inline `DANGER` validation errors and Enter-key autosave.
#[allow(clippy::too_many_arguments)]
pub(super) fn settings_input_with_error<G>(
    key: String,
    value: &TextEdit,
    caption_text: &str,
    hint: &str,
    w: f32,
    input_h: f32,
    error: Option<&str>,
    getter: G,
) -> El
where
    G: Fn(&mut Studio) -> Option<&mut TextEdit> + 'static,
{
    let focused = value.focused;
    let err_key = format!("{key}-error");
    let border_tone = if error.is_some() {
        DANGER
    } else if focused {
        EDGE_STRONG
    } else {
        EDGE
    };
    let mut stack = col()
        .w(w)
        .shrink_by(0.)
        .gap(4.)
        .child(label(caption_text, font::CAPTION, LESS).h(16.))
        .child(
            row()
                .size(w, input_h)
                .shrink_by(0.)
                .px(11.)
                .items_center()
                .fill(c(PANEL))
                .border(space::HAIR, c(border_tone))
                .radius(radius::ELEMENT)
                .child(
                    text_input(value, TextStyle::new(font::BODY, font::NORMAL))
                        .key(key)
                        .label(caption_text.to_owned())
                        .on_edit_opt(getter)
                        .on_submit(|s: &mut Studio, tx: &mut Tx| {
                            s.maybe_autosave(tx);
                        })
                        .single_line()
                        .color(c(INK))
                        .placeholder(hint.to_owned(), c(PLACEHOLDER))
                        .caret(c(BLUE), c(SELECTION))
                        .size((w - 22.).max(40.), 19.),
                ),
        );
    if let Some(msg) = error {
        stack = stack.child(
            label(msg, font::CAPTION, DANGER)
                .key(err_key)
                .size(w, 16.)
                .shrink_by(0.)
                .truncate(),
        );
    }
    stack
}

/// Hairline separator sized for flex columns (`shrink_by(0.)`).
pub(super) fn hairline(w: f32, tone: Swatch) -> El {
    el().size(w, space::HAIR).shrink_by(0.).fill(c(tone))
}

/// Muted pill tag (used for capability/audio tags on model rows).
pub(super) fn muted_tag(text: &str, fg: Swatch, bg: Swatch) -> El {
    let chars = text.chars().fold(0.0_f32, |acc, ch| {
        acc + if ch.is_ascii() { 6.2 } else { 10.6 }
    });
    let w = (chars + 12.).max(28.);
    el().size(w, 19.)
        .shrink_by(0.)
        .radius(radius::SMALL)
        .fill(c(bg))
        .center()
        .child(caption(text, font::DETAIL, font::MEDIUM, fg).truncate())
}
