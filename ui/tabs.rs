//! Shared native title strip. OS insets are supplied by the host window.
use crate::{paint::*, tokens::*};
use rune::{Cursor, El, Shape, canvas, el};

fn tail(left: bool, tone: Swatch) -> El {
    let d = if left {
        "M0 10 C6 10 10 6 10 0 V10 Z"
    } else {
        "M0 0 C0 6 4 10 10 10 H0 Z"
    };
    canvas(Shape::new().fill_svg(d, c(tone)).view_box(10., 10.)).size(10., 10.)
}

pub fn strip(w: f32) -> El {
    rect(0., 0., w, metrics::TITLE_BAR, 0., TAB.normal)
        .key("window-tabs")
        .role("tablist")
        .label("已打开的页面")
        .child(
            box_at(0., 0., w, metrics::TITLE_BAR)
                .key("window-drag")
                .window_drag(),
        )
}

pub fn tab(
    key: impl Into<String>,
    title: &str,
    x: f32,
    width: f32,
    selected: bool,
    hover: bool,
) -> El {
    let height = if selected { 38. } else { metrics::HIT };
    let tone = if selected {
        TAB.active
    } else if hover {
        TAB.hover
    } else {
        TAB.normal
    };
    let r = radius::ELEMENT;
    let base = el()
        .key(key.into())
        .label(title.to_owned())
        .role("tab")
        .a11y_selected(selected)
        .focusable(true)
        .press_on_return()
        .focus_ring(1.5, -2., c(TAB.focus))
        .size(width, height)
        .absolute(x, 6.)
        .fill(c(tone))
        .corners(if selected { [r, r, 0., 0.] } else { [r; 4] })
        .cursor(Cursor::Pointer);
    if selected {
        base.child(tail(true, tone).absolute(-10., 28.))
            .child(tail(false, tone).absolute(width, 28.))
    } else {
        base.press_fill(c(TAB.pressed))
    }
}
