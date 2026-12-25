//! Typed actions, labels and input fields. Disabled controls have no action
//! handler, including for direct accessibility activation.
use crate::{Window, glyph::icon, hint, paint::*, tokens::*};
use rune::{Color, Cursor, El, TextEdit, TextStyle, Tx, el, text_input};

/// A visible keyboard focus ring is opt-in in Rune. Treat the tab stop,
/// accessibility role, focus indicator and pointer policy as a single contract.
pub trait ButtonExt {
    fn button_role(self) -> Self;
}
impl ButtonExt for El {
    fn button_role(self) -> Self {
        self.role("button")
            .focusable(true)
            .keyboard_focus_only()
            .press_on_return()
            .focus_ring(1.5, 1., c(TOOL.focus))
    }
}

pub fn action<S: Window>(
    key: impl Into<String>,
    name: impl Into<String>,
    w: f32,
    h: f32,
    run: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    el().size(w, h)
        .key(key.into())
        .cursor(Cursor::Pointer)
        .button_role()
        .label(name.into())
        .on_press(move |app: &mut S, tx: &mut Tx| {
            tx.instant();
            app.hints().clear();
            app.before_action();
            run(app, tx)
        })
}

#[derive(Clone, Copy, Default)]
pub enum Style {
    #[default]
    Plain,
    Selected,
    Media,
    Disabled,
}

pub fn tool<S: Window>(
    key: impl Into<String>,
    ic: &str,
    name: &str,
    w: f32,
    h: f32,
    style: Style,
    run: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    tool_with(
        key,
        name,
        [w, h],
        style,
        |tone| icon(ic, metrics::TOOL_ICON, tone),
        run,
    )
}

/// Keep the pointer and keyboard target independent of the drawing size.
pub fn scaled_tool<S: Window>(
    key: impl Into<String>,
    ic: &str,
    name: &str,
    target: [f32; 2],
    size: f32,
    style: Style,
    run: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    tool_with(
        key,
        name,
        target,
        style,
        |tone| crate::glyph::scaled(ic, size, tone),
        run,
    )
}

fn tool_with<S: Window>(
    key: impl Into<String>,
    name: &str,
    [w, h]: [f32; 2],
    style: Style,
    drawing: impl FnOnce(Swatch) -> El,
    run: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let enabled = !matches!(style, Style::Disabled);
    let base = if enabled {
        action::<S>(&key, name, w, h, run).press_scale(duration::PRESS_SCALE)
    } else {
        el().key(key.clone())
            .size(w, h)
            .label(name.to_owned())
            .role("button")
            .disabled(true)
    };
    let (base, tone) = match style {
        Style::Media => (
            base.hover(c(ON_MEDIA).alpha(0.18))
                .press(c(ON_MEDIA).alpha(0.27))
                .focus_ring(1.5, 1., c(ON_MEDIA)),
            ON_MEDIA,
        ),
        Style::Disabled => (base, LABEL.disabled),
        Style::Plain => (base.hover(c(TOOL.hover)).press(c(TOOL.pressed)), INK),
        Style::Selected => (
            base.fill(c(TOOL.active))
                .a11y_selected(true)
                .hover(c(TOOL.hover))
                .press(c(TOOL.pressed)),
            BLUE,
        ),
    };
    let control = base.radius(radius::ELEMENT).center().child(drawing(tone));
    hint::<S>(control, &key, name)
}

/// The whole row may be clickable. Keep the switch state on that same
/// accessible element, with no second tab stop on the thumb.
pub fn switch<S: Window>(
    key: impl Into<String>,
    name: &str,
    size: [f32; 2],
    on: bool,
    enabled: bool,
    run: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let [w, h] = size;
    let tw = w.clamp(0., 38.);
    let th = h.clamp(0., 22.);
    let pad = 2.;
    let knob = (th - pad * 2.).max(0.);
    let row = if enabled {
        action(key, name, w, h, run)
    } else {
        el().size(w, h)
            .key(key.into())
            .label(name.to_owned())
            .disabled(true)
            .layer_opacity(0.55)
    };
    row.role("switch")
        .checked(on)
        .radius(radius::ELEMENT)
        .child(
            rect(
                w - tw,
                (h - th) * 0.5,
                tw,
                th,
                th * 0.5,
                if on { ACTION.normal } else { EDGE_STRONG },
            )
            .child(rect(
                if on { tw - knob - pad } else { pad },
                pad,
                knob,
                knob,
                knob * 0.5,
                if on { ON_PRIMARY } else { PANEL },
            )),
        )
}

pub fn button<S: Window>(
    key: impl Into<String>,
    name: &str,
    w: f32,
    h: f32,
    main: bool,
    enabled: bool,
    run: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let base = if enabled {
        let colors = if main { ACTION } else { ROW };
        action(key, name, w, h, run)
            .fill(c(if main { ACTION.normal } else { PAPER }))
            .press_scale(duration::PRESS_SCALE)
            .press_fill(c(colors.pressed))
            .hover_fill(c(colors.hover))
    } else {
        el().key(key.into())
            .size(w, h)
            .label(name.to_owned())
            .role("button")
            .disabled(true)
            .fill(c(ACTION.disabled))
    };
    let tone = match (enabled, main) {
        (false, _) => LABEL.disabled,
        (_, true) => ON_PRIMARY,
        _ => INK,
    };
    base.radius(radius::ELEMENT)
        .center()
        .child(caption(name, font::BODY, font::MEDIUM, tone))
}

pub fn select<S: Window>(
    key: impl Into<String>,
    name: &str,
    w: f32,
    h: f32,
    active: bool,
    run: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    action(key, name, w, h, run)
        .center()
        .radius(h * 0.5)
        .a11y_selected(active)
        .fill(if active { c(PAPER) } else { Color::TRANSPARENT })
        .hover(c(TOOL.hover))
        .press(c(TOOL.pressed))
        .child(caption(
            name,
            font::BODY,
            if active { font::BOLD } else { font::NORMAL },
            if active { LABEL.active } else { LABEL.normal },
        ))
}

pub fn edit<S: 'static>(
    key: &'static str,
    input: &TextEdit,
    get: fn(&mut S) -> &mut TextEdit,
    tip: &'static str,
    w: f32,
    h: f32,
    size: f32,
) -> El {
    let field = text_input(input, TextStyle::new(size, font::NORMAL))
        .key(key)
        .label(tip)
        .on_edit(get)
        .color(c(INK))
        .caret(c(BLUE), c(SELECTION))
        .size(w, h)
        .placeholder(tip, c(PLACEHOLDER));
    if h > 47. { field.wrap() } else { field }
}
