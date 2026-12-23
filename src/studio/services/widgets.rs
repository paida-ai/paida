//! Shared Phase-09 UI primitives built solely from `paida_ui` semantic tokens.
use super::Studio;
use paida_ui::{
    controls::{self, ButtonExt},
    glyph::icon as glyph,
    paint::*,
    tokens::*,
};
use rune::{Cursor, El, TextEdit, TextStyle, Tx, el, row, secret_input, text_input};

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

pub(super) fn small_chip(
    key: &str,
    name: &str,
    w: f32,
    h: f32,
    active: bool,
    act: impl Fn(&mut Studio) + 'static,
) -> El {
    row()
        .key(key.to_owned())
        .label(name.to_owned())
        .button_role()
        .center()
        .size(w, h)
        .radius(radius::SMALL)
        .fill(c(if active { ACCENT_SOFT } else { CARD }))
        .border(space::HAIR, c(if active { BLUE } else { EDGE }))
        .hover(c(if active { ACCENT_ACTIVE } else { HOVER }))
        .cursor(Cursor::Pointer)
        .child(label(name, font::CAPTION, if active { BLUE } else { SECONDARY }).truncate())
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

/// Lightweight rounded grouped card used in settings sections.
pub(super) fn card_group(w: f32, h: f32) -> El {
    el().size(w, h)
        .radius(radius::MENU)
        .fill(c(PANEL))
        .border(space::HAIR, c(EDGE_SOFT))
}

pub(super) fn status_dot(size: f32, tone: Swatch) -> El {
    el().size(size, size).radius(size * 0.5).fill(c(tone))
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

pub(super) fn input_field<G>(
    key: String,
    value: &TextEdit,
    caption_text: &str,
    hint: &str,
    w: f32,
    getter: G,
) -> El
where
    G: Fn(&mut Studio) -> Option<&mut TextEdit> + 'static,
{
    el().size(w, 56.)
        .child(label(caption_text, font::CAPTION, LESS).absolute(0., 0.))
        .child(
            el().size(w, 35.)
                .absolute(0., 20.)
                .fill(c(INPUT))
                .border(space::HAIR, c(EDGE))
                .radius(radius::ELEMENT)
                .child(
                    text_input(value, TextStyle::new(font::CONTROL, font::NORMAL))
                        .key(key)
                        .label(caption_text.to_owned())
                        .on_edit_opt(getter)
                        .color(c(INK))
                        .placeholder(hint.to_owned(), c(PLACEHOLDER))
                        .caret(c(BLUE), c(SELECTION))
                        .size(w - 18., 27.)
                        .absolute(9., 4.),
                ),
        )
}

pub(super) fn secret_field<G>(
    key: String,
    value: &rune::SecretInput,
    caption_text: &str,
    hint: &str,
    w: f32,
    getter: G,
) -> El
where
    G: Fn(&mut Studio) -> Option<&mut rune::SecretInput> + 'static,
{
    el().size(w, 56.)
        .child(label(caption_text, font::CAPTION, LESS).absolute(0., 0.))
        .child(
            el().size(w, 35.)
                .absolute(0., 20.)
                .fill(c(INPUT))
                .border(space::HAIR, c(EDGE))
                .radius(radius::ELEMENT)
                .child(
                    secret_input(value, TextStyle::new(font::CONTROL, font::NORMAL))
                        .key(key)
                        .label(caption_text.to_owned())
                        .on_secret_edit_opt(getter)
                        .color(c(INK))
                        .placeholder(hint.to_owned(), c(PLACEHOLDER))
                        .caret(c(BLUE), c(SELECTION))
                        .size(w - 18., 27.)
                        .absolute(9., 4.),
                ),
        )
}
