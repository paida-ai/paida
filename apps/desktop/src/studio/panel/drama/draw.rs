//! Compact line icons authored for the drama canvas. Reuse Paida glyphs where
//! their paths already represent the same operation.
use super::*;
use paida_ui::{controls, paint::caption};
use rune::{LineCap, Shape, canvas};

pub(super) fn symbol(name: &str, side: f32, color: tone::Swatch) -> El {
    let d = match name {
        "toolbox" => "M3 8H21V20H3ZM8 8V5H16V8M3 12H21M10 11V14H14V11",
        "bold" => "M7 4V20H13C20 20 20 12 13 12H7H13C19 12 19 4 13 4Z",
        "strike" => "M18 7C17 2 7 2 6 7C5 13 19 11 18 17C17 22 7 22 6 17M3 12H21",
        "italic" => "M10 4H19M5 20H14M14 4L10 20",
        "underline" => "M6 3V11A6 6 0 0 0 18 11V3M5 21H19",
        "quote" => "M10 5Q4 8 4 14V18H10V12H4M20 5Q14 8 14 14V18H20V12H14",
        "paper-colour" => "M5 17L11 4H13L19 17M8 13H16",
        "divider" => "M3 12H21",
        "erase-format" => "M8 4H21M14 4L9 18M3 20L20 3M15 15L21 21M15 21L21 15",
        "wardrobe" => "M8 3Q12 9 16 3L22 7L19 12L17 11V21H7V11L5 12L2 7ZM12 7V20M9 11H10",
        "breakdown" => {
            "M6 5.8V5Q6 2.5 9 2.5H16Q20 2.5 20 6.5V14Q20 17 17.5 17H17 M7 6H12Q16 6 16 10V17Q16 21 12 21H7Q3 21 3 17V10Q3 6 7 6Z"
        }
        "quality" => {
            "M3 7V5Q3 3 6 3H18Q21 3 21 5V7M3 17V19Q3 21 6 21H18Q21 21 21 19V17M2.5 9V15M7 9V15M2.5 12H7M10 15V9H12C16 9 16 15 12 15ZM18 12H22M20 10V14"
        }
        "sound-bars" => "M3 9V15M8 4V20M13 6V18M18 3V21M22 9V15",
        "segment" => {
            "M3 5Q3 3 5 3H8Q10 3 10 5V19Q10 21 8 21H5Q3 21 3 19ZM15 12V5Q15 3 17 3H20Q22 3 22 5V8M14 20L19.5 14.5L22 17L16.5 22H14Z"
        }
        "rewrite" => {
            "M20 9V7Q20 4 16 4H7Q3 4 3 8V16Q3 20 7 20H10M10 9L15 12L10 15ZM14 18L19 13L21 15L16 20L13 21Z"
        }
        "dialogue" => {
            "M21 12V15Q21 20 15 20H6L2 22L3 17V11Q3 4 11 4H14M8 13H12M16 10L21 5L19 3L14 8L13 11Z"
        }
        "shot-3d" => {
            "M4 7L8 6L10 3H14L16 6L20 7Q22 7 22 10V18Q22 21 19 21H5Q2 21 2 18V10Q2 7 4 7ZM12 9V16M9 12.5H15"
        }
        "sync" => {
            "M7 15H5Q2 15 2 12V7Q2 4 5 4H12Q15 4 15 7V8M17 10H19Q22 10 22 13V17Q22 20 19 20H13Q10 20 10 17V16M9 14L15 10"
        }
        "send-copy" => "M4 20L3 19C3 12 7 7 14 7V3L22 11L14 19V15Q9 14 4 20Z",
        "camera-box" => {
            "M3 7H7L9 4H15L17 7H21V20H3ZM15.5 13A3.5 3.5 0 1 1 8.5 13A3.5 3.5 0 1 1 15.5 13"
        }
        "caption-edit" => {
            "M17 6H5Q2 6 2 9V16Q2 18 5 18H18Q21 18 21 15V12M7 13H7.4M11 13H11.4M21 4L14 11V14L17 13L22 8"
        }
        "prompt-pen" => {
            "M4 15L15 4Q17 2 19 4Q21 6 19 8L8 19L3 20ZM18 14Q18 18 14 18Q18 18 18 22Q18 18 22 18Q18 18 18 14Z"
        }
        "corners" => "M14 4H20V10M20 4L14 10M4 14V20H10M4 20L10 14",
        "ratio-auto" => "M5 4H19Q22 4 22 7V17Q22 20 19 20H5Q2 20 2 17V7Q2 4 5 4ZM2 9H16V20M11 9V20",
        "price" => "M12 2Q13 11 22 12Q13 13 12 22Q11 13 2 12Q11 11 12 2Z",
        "down-small" => "M5 9L12 15L19 9",
        "up-small" => "M5 15L12 9L19 15",
        _ => return paida_ui::glyph::scaled(name, side, color),
    };
    let shape = if name == "price" {
        Shape::new().fill_svg(d, c(color))
    } else {
        Shape::new().stroke_svg(d, 1.9, LineCap::Round, c(color))
    };
    canvas(shape.view_box(24., 24.)).size(side, side)
}

pub(super) fn action(
    key: &str,
    title: &str,
    w: f32,
    h: f32,
    selected: bool,
    disabled: Option<&str>,
    run: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let help = disabled.map_or_else(|| title.to_owned(), |why| format!("{title} · {why}"));
    let item = if disabled.is_some() {
        el().key(key.to_owned())
            .size(w, h)
            .button_role()
            .label(help.clone())
            .disabled(true)
    } else {
        controls::action(key, &help, w, h, run)
            .a11y_selected(selected)
            .hover_fill(c(if selected {
                ink::ACTION.active
            } else {
                tone::ROW.hover
            }))
            .press_fill(c(ink::ACTION.pressed))
            .focus_ring(1.5, 1., c(ink::ACTION.focus))
    };
    let item = item.radius(radius::ELEMENT).shrink_by(0.);
    let item = if selected {
        item.fill(c(ink::SELECTED))
    } else {
        item
    };
    paida_ui::hint::<Studio>(item, key, &help)
}

pub(super) fn item_text(title: impl Into<String>, size: f32, color: tone::Swatch) -> El {
    caption(title.into(), size, font::MEDIUM, color)
        .single_line()
        .truncate_fade()
}

pub(super) fn toggle(s: &mut Studio, which: NodePopover, tx: &mut Tx) {
    s.draft.toggle_popover(which);
    tx.blur();
    tx.instant();
}
