//! Per-project overlay geometry. Neither showing nor moving this panel changes
//! the viewport used for world coordinates, selection, hit testing or fit.
use super::*;
use paida_ui::appearance::Elevation;
use rune::{Cursor, Drag};

type Rect = [f32; 4];

#[derive(Clone, Copy, PartialEq)]
enum Handle {
    Title,
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Default)]
pub(in crate::studio::shell) struct Float {
    placed: Option<Rect>,
    origin: Option<(Handle, Rect)>,
    pub(super) history: bool,
    pub(super) fresh: bool,
    pub(super) reading: Option<Id>,
    pub(super) reveal: Slide,
}

fn bounds(w: f32, h: f32) -> Rect {
    let pad = space::SM;
    let top = metrics::TITLE_BAR + metrics::STUDIO_HEAD;
    [pad, top, w - pad, h - pad]
}

impl Float {
    pub(in crate::studio::shell) fn suspend(&mut self) {
        self.origin = None;
        self.history = false;
        self.reveal = Slide::default();
    }

    pub(in crate::studio::shell) fn tick(&mut self, time: f64, reduce: bool) -> bool {
        self.reveal.step(time, self.history, duration::MENU, reduce)
    }

    pub(super) fn reset(&mut self) {
        self.suspend();
        self.placed = None;
    }

    fn rect(&self, w: f32, h: f32) -> Rect {
        let [left, top, right, bottom] = bounds(w, h);
        let [dw, dh] = metrics::DIRECTOR;
        let [x, y, width, height] = self.placed.unwrap_or([right - dw, bottom - dh, dw, dh]);
        let width = width.min((right - left).max(1.));
        let height = height.min((bottom - top).max(1.));
        [
            x.clamp(left, (right - width).max(left)),
            y.clamp(top, (bottom - height).max(top)),
            width,
            height,
        ]
    }

    fn drag(&mut self, handle: Handle, d: &mut Drag, w: f32, h: f32) {
        if d.phase == Phase::Down {
            self.origin = Some((handle, self.rect(w, h)));
            self.history = false;
            return;
        }
        let Some((owner, [x, y, width, height])) = self.origin else {
            return;
        };
        if owner != handle {
            return;
        }
        if d.phase == Phase::Up {
            self.origin = None;
        }
        if d.cancelled() {
            self.placed = Some([x, y, width, height]);
            return;
        }
        let [l, t, r, b] = bounds(w, h);
        let [min_w, min_h] = metrics::DIRECTOR_MIN;
        let [max_w, max_h] = metrics::DIRECTOR_MAX;
        let area = match handle {
            Handle::Title => [
                (x + d.dx).clamp(l, (r - width).max(l)),
                (y + d.dy).clamp(t, (b - height).max(t)),
                width,
                height,
            ],
            Handle::Left => {
                let n = (width - d.dx).clamp(min_w, max_w.min(x + width - l).max(min_w));
                [x + width - n, y, n, height]
            }
            Handle::Right => [
                x,
                y,
                (width + d.dx).clamp(min_w, max_w.min(r - x).max(min_w)),
                height,
            ],
            Handle::Top => {
                let n = (height - d.dy).clamp(min_h, max_h.min(y + height - t).max(min_h));
                [x, y + height - n, width, n]
            }
            Handle::Bottom => [
                x,
                y,
                width,
                (height + d.dy).clamp(min_h, max_h.min(b - y).max(min_h)),
            ],
        };
        // Merely clicking the title should not detach the default bottom-right anchor.
        if d.dx != 0. || d.dy != 0. || self.placed.is_some() {
            self.placed = Some(area);
        }
    }
}

pub(super) fn attach(s: &Studio, root: El, w: f32, h: f32, t: f32) -> El {
    let work = &s.shell.work;
    let root = if work.floating.history && notes(s).next().is_some() {
        root.child(
            super::super::panel_backing(w, h)
                .key("dismiss-director-history")
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.shell.work.floating.history = false;
                    tx.instant();
                })
                .on_secondary_press_local(|s: &mut Studio, _, tx| {
                    s.shell.work.floating.history = false;
                    tx.instant();
                }),
        )
    } else {
        root
    };
    let [x, y, width, height] = work.floating.rect(w, h);
    let active = work.floating.origin.map(|(kind, _)| kind);
    let mut panel = sidebar(s, width, height);
    // A row of title buttons and a separate grab surface share the header.
    // Keep the toolbar accessible even at minimum width.
    let has_history = notes(s).next().is_some();
    let start = if has_history { 134. } else { space::XS };
    let title = "拖动对话面板";
    let bar = box_at(
        start,
        space::XS,
        width - start - 124.,
        metrics::DIRECTOR_HEADER - space::MD,
    )
    .key("agent-move")
    .role("group")
    .label(title)
    .cursor(if active == Some(Handle::Title) {
        Cursor::Grabbing
    } else {
        Cursor::Grab
    })
    .on_drag(move |s: &mut Studio, d, tx| {
        s.shell.clear_hints();
        s.shell.work.floating.drag(Handle::Title, d, w, h);
        tx.instant();
    });
    panel = panel.child(paida_ui::hint::<Studio>(bar, "agent-move", title));
    let hit = metrics::DIRECTOR_EDGE;
    let inset = radius::PANEL;
    for (handle, key, name, [px, py, pw, ph]) in [
        (
            Handle::Left,
            "agent-splitter",
            "从左侧调整对话面板宽度",
            [0., inset, hit, height - 2. * inset],
        ),
        (
            Handle::Right,
            "agent-east",
            "从右侧调整对话面板宽度",
            [width - hit, inset, hit, height - 2. * inset],
        ),
        (
            Handle::Top,
            "agent-north",
            "从顶部调整对话面板高度",
            [inset, 0., width - 2. * inset, hit],
        ),
        (
            Handle::Bottom,
            "agent-south",
            "从底部调整对话面板高度",
            [inset, height - hit, width - 2. * inset, hit],
        ),
    ] {
        let horizontal = matches!(handle, Handle::Left | Handle::Right);
        let edge = box_at(px, py, pw, ph)
            .key(key)
            .role("separator")
            .label(name)
            .cursor(if horizontal {
                Cursor::ResizeEw
            } else {
                Cursor::ResizeNs
            })
            .on_drag(move |s: &mut Studio, d, tx| {
                s.shell.clear_hints();
                s.shell.work.floating.drag(handle, d, w, h);
                tx.instant();
            });
        panel = panel.child(edge);
    }
    if let Some(menu) = super::history::overlay(s, width, height) {
        panel = panel.child(menu);
    }
    let layer = box_at(x, y + space::LG * (1. - t), width, height)
        .radius(radius::PANEL)
        .fill(c(PANEL))
        .elevation(POPOVER_SHADOW)
        .layer_opacity(t)
        .child(panel);
    root.child(if work.assistant { layer } else { layer.inert() })
}
