//! Shared native title strip. OS insets are supplied by the host window.
use crate::{paint::*, tokens::*};
use rune::{Cursor, El, Shape, canvas, el};

pub fn measure(name: &str) -> f32 {
    name.chars()
        .map(|ch| match ch {
            ' ' => 3.8,
            '-' | '·' => 5.,
            _ if ch.is_ascii() => 7.5,
            _ => font::BODY,
        })
        .sum()
}

pub const GAP: f32 = metrics::TAB_SPACING;
#[derive(Clone, Copy)]
pub struct Slot<T> {
    pub page: T,
    pub x: f32,
    pub w: f32,
}
impl<T> Slot<T> {
    pub fn middle(&self) -> f32 {
        self.x + self.w / 2.
    }
    pub fn end(&self) -> f32 {
        self.x + self.w
    }
}
pub fn layout<T: Copy + PartialEq>(
    pages: &[T],
    active: Option<T>,
    start: f32,
    max_end: f32,
    title: impl Fn(T) -> String,
) -> (Vec<Slot<T>>, bool) {
    let available = (max_end - start).max(108.);
    let limit = ((available + GAP) / (metrics::TAB_MIN + GAP))
        .floor()
        .max(1.) as usize;
    let count = pages.len().min(limit);
    if count == 0 {
        return (vec![], false);
    }
    let hot = pages.iter().position(|p| Some(*p) == active).unwrap_or(0);
    let start_at = (hot + 1).saturating_sub(count);
    let shown = &pages[start_at..start_at + count];
    let mut ws = shown
        .iter()
        .map(|p| {
            (measure(&title(*p)) + 70.)
                .ceil()
                .clamp(metrics::TAB_NATURAL, metrics::TAB_MAX)
        })
        .collect::<Vec<_>>();
    let room = available - (count - 1) as f32 * GAP;
    // Cap wider titles at the largest common width that fits.
    let mut cap = room / count as f32;
    for _ in 0..count {
        let remaining = ws.iter().filter(|v| **v > cap).count();
        if remaining == 0 {
            break;
        }
        let fitted = ws.iter().filter(|v| **v <= cap).sum::<f32>();
        cap = (room - fitted) / remaining as f32;
    }
    let mut x = start;
    let mut list = vec![];
    for (p, w) in shown.iter().zip(ws.iter_mut()) {
        let w = w.min(cap).floor();
        list.push(Slot { page: *p, x, w });
        x += w + GAP;
    }
    (list, pages.len() > count)
}
pub fn position<T: Copy + PartialEq>(slots: &[Slot<T>], key: T, dx: f32) -> Option<usize> {
    let hot = slots.iter().find(|q| q.page == key)?;
    let middle = hot.middle() + dx;
    Some(
        slots
            .iter()
            .filter(|q| q.page != key && q.middle() < middle)
            .count(),
    )
}

pub fn preview<T: Copy + PartialEq>(slots: &[Slot<T>], moving: Option<(T, f32)>) -> Vec<Slot<T>> {
    let mut preview = slots.to_vec();
    if let Some((p, dx)) = moving
        && dx.abs() >= space::XXS
        && let Some(index) = slots.iter().position(|q| q.page == p)
        && let Some(to) = position(slots, p, dx)
    {
        let hot = preview.remove(index);
        preview.insert(to, hot);
        let mut left = slots[0].x;
        for q in &mut preview {
            if q.page != p {
                q.x = left;
            }
            left += q.w + GAP;
        }
    }
    preview
}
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
