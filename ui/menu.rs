//! Popup geometry, navigation and row styles. Contents and commands belong to callers.
use crate::{Window, appearance::Elevation, controls, paint::*, tokens::*};
use rune::{Color, El, Tx, el};

/// Returns the origin of the first column and signed spacing for later columns.
pub fn columns(px: f32, width: f32, item: f32, count: usize) -> (f32, f32) {
    let gap = item + space::XXS;
    let margin = space::XS;
    let base = if px + item + margin > width {
        px - item
    } else {
        px
    };
    let spread = count.saturating_sub(1) as f32 * gap;
    let right = base + item + spread + margin <= width
        || base < spread + margin && base < (width - item) / 2.;
    if right {
        (
            base.clamp(margin, (width - item - spread - margin).max(margin)),
            gap,
        )
    } else {
        (
            base.clamp(
                spread + margin,
                (width - item - margin).max(spread + margin),
            ),
            -gap,
        )
    }
}

pub fn advance(
    current: Option<usize>,
    count: usize,
    up: bool,
    allowed: impl Fn(usize) -> bool,
) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let step = if up { count - 1 } else { 1 };
    let mut i = current.unwrap_or(if up { 0 } else { count - 1 }) % count;
    for _ in 0..count {
        i = (i + step) % count;
        if allowed(i) {
            return Some(i);
        }
    }
    None
}

pub fn panel(key: impl Into<String>, [x, y, w, h]: [f32; 4], progress: f32) -> El {
    rect(
        x,
        y + (1. - progress) * 3.,
        w,
        h,
        radius::MENU,
        SUBMENU.normal,
    )
    .key(key.into())
    .role("menu")
    .hit()
    .elevation(POPOVER_SHADOW)
    .layer_opacity(0.26 + 0.74 * progress)
}

pub fn item<S: Window>(
    key: impl Into<String>,
    name: &str,
    size: [f32; 2],
    enabled: bool,
    selected: bool,
    run: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    let [w, h] = size;
    let row = if enabled {
        controls::action(key, name, w, h, run)
            .hover_fill(c(SUBMENU.hover))
            .press_fill(c(SUBMENU.pressed))
            .fill(if selected {
                c(SUBMENU.active)
            } else {
                Color::TRANSPARENT
            })
    } else {
        el().size(w, h)
            .key(key.into())
            .label(name.to_owned())
            .disabled(true)
    };
    // The menu's arrow-key layer owns Return. A button-style Return binding
    // here would activate the first parent even while its child is highlighted.
    row.role("menuitem")
        .no_press_on_return()
        .focusable(enabled && selected)
        .a11y_selected(selected && enabled)
        .radius(radius::ELEMENT)
}
