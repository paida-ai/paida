//! Layout and type primitives in logical window points.
use crate::tokens::*;
use rune::{El, LineCap, Shape, TextStyle, canvas, el, text};

pub use crate::appearance::color as c;
pub fn box_at(x: f32, y: f32, w: f32, h: f32) -> El {
    el().size(w.max(0.), h.max(0.)).absolute(x, y)
}
pub fn rect(x: f32, y: f32, w: f32, h: f32, r: f32, tone: Swatch) -> El {
    box_at(x, y, w, h).fill(c(tone)).radius(r)
}
pub fn caption(v: impl Into<String>, size: f32, weight: f32, tone: Swatch) -> El {
    text(v.into())
        .font(TextStyle::new(size, weight))
        .color(c(tone))
}
pub fn label(v: impl Into<String>, size: f32, tone: Swatch) -> El {
    caption(v, size, font::NORMAL, tone)
}
pub fn txt(v: impl Into<String>, size: f32, tone: Swatch, x: f32, y: f32) -> El {
    label(v, size, tone).absolute(x, y)
}
pub fn title(v: impl Into<String>, size: f32, x: f32, y: f32) -> El {
    caption(v, size, font::BOLD, INK).absolute(x, y)
}
pub fn center(v: impl Into<String>, size: f32, tone: Swatch, w: f32, h: f32) -> El {
    el().size(w, h).center().child(label(v, size, tone))
}

/// A single line box keeps the glyph and CJK/Latin label on one optical axis.
/// Only the text may shrink. The hit area and row height belong to the control.
pub fn icon_label(
    drawing: &str,
    title: impl Into<String>,
    size: f32,
    text_size: f32,
    tone: Swatch,
    width: f32,
    height: f32,
) -> El {
    rune::row()
        .size(width, height)
        .center()
        .gap(space::XXS)
        .child(crate::glyph::scaled(drawing, size, tone).shrink_by(0.))
        .child(
            label(title, text_size, tone)
                .max_w((width - size - space::XXS).max(1.))
                .single_line()
                .truncate_fade(),
        )
}

pub fn border(x: f32, y: f32, w: f32, h: f32) -> El {
    rect(x, y, w, h, 0., EDGE)
}
/// Multiline editors receive natural document height inside a bounded viewport.
/// Keep the scrollbar, pointer and caret local even when the host panel scrolls.
pub fn text_viewport(key: impl Into<String>, field: El, w: f32, h: f32) -> El {
    rune::col()
        .key(key.into())
        .size(w, h)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(0.)
        .child(field.w(w).min_h(h).shrink_by(0.).wrap())
}

pub fn mark(d: f32) -> El {
    let shape = Shape::new()
        .fill_svg("M3 10H30V24Q30 28 26 28H7Q3 28 3 24Z", c(art::MARK))
        .fill_svg("M3 8V7Q3 4 6 4L26 1Q29 1 29 4L30 6Z", c(art::MARK_TOP))
        .fill_svg(
            "M13 14Q13 13 14 14L21 18Q22 19 21 20L14 24Q13 25 13 24Z",
            c(art::MARK_INK),
        )
        .stroke_svg(
            "M10 3L14 8M20 2L23 7",
            2.2,
            LineCap::Round,
            c(art::MARK_INK),
        );
    canvas(shape.view_box(33., 31.)).size(d, d * 0.94)
}
pub fn trim(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_owned()
    } else {
        format!(
            "{}…",
            s.chars().take(n.saturating_sub(1)).collect::<String>()
        )
    }
}
