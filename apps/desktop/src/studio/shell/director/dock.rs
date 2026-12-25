//! The canvas owns the space to the left of a pinned conversation. The
//! floating rect is left untouched, even when the window is temporarily small.
use super::*;
use paida_kernel::Rect;
use paida_ui::appearance::Elevation;

#[derive(Default)]
pub(super) struct Dock {
    pub pinned: bool,
    width: Option<f32>,
    motion: Slide,
    grip: Slide,
    hovering: bool,
    dragging: bool,
    pub more: bool,
}

impl Dock {
    pub fn suspend(&mut self) {
        self.more = false;
        self.hovering = false;
        self.dragging = false;
        self.grip.snap(0.);
    }

    pub fn tick(&mut self, clock: f64, reduce: bool) -> bool {
        self.motion
            .step(clock, self.pinned, duration::PANEL, reduce)
            | self.grip.step(
                clock,
                self.hovering || self.dragging,
                duration::GRIP,
                reduce,
            )
    }

    fn width(&self, limit: f32) -> f32 {
        self.width.unwrap_or(metrics::AGENT).min(limit)
    }

    pub fn reset_width(&mut self) {
        self.width = None;
        self.suspend();
    }
}

fn limit(s: &Studio, w: f32) -> f32 {
    // Keep the full script and asset layouts when a narrow window cannot
    // accommodate both panes. Pinning resumes automatically as space returns.
    let minimum = if s.shell.work.stage == Stage::Canvas && !s.shell.shelf.open {
        metrics::DIRECTOR_CANVAS_MIN
    } else {
        metrics::DIRECTOR_ROOM_MIN
    };
    (w - minimum - space::XL).min(metrics::DIRECTOR_MAX[0])
}

pub(super) fn available(s: &Studio, w: f32) -> bool {
    limit(s, w) >= metrics::DIRECTOR_MIN[0]
}

pub(in crate::studio::shell) fn workspace_width(s: &Studio, w: f32) -> f32 {
    if !available(s, w) {
        return w;
    }
    let work = &s.shell.work;
    let dock = &work.floating.dock;
    let t = dock.motion.read(dock.pinned) * work.panel.read(work.assistant);
    (w - t * (dock.width(limit(s, w)) + space::XL)).round()
}

pub(super) fn rect(s: &Studio, w: f32, h: f32, floating: Rect) -> Rect {
    if !available(s, w) {
        return floating;
    }
    let dock = &s.shell.work.floating.dock;
    let t = dock.motion.read(dock.pinned);
    let width = dock.width(limit(s, w));
    let ease = |a: f32, b: f32| a + (b - a) * t;
    Rect::new(
        ease(floating.x, w - width - space::SM),
        ease(floating.y, metrics::TITLE_BAR + space::SM),
        ease(floating.width, width),
        ease(floating.height, h - metrics::TITLE_BAR - space::XL),
    )
}

pub(super) fn resize_handle(s: &Studio, w: f32, h: f32) -> El {
    let dock = &s.shell.work.floating.dock;
    let max = limit(s, w);
    let width = dock.width(max);
    paida_ui::splitter::rail(
        "agent-splitter",
        "调整侧栏宽度",
        2,
        h,
        dock.grip.at(),
        dock.dragging,
    )
    .absolute(-space::SM, 0.)
    .on_hover_change(|s: &mut Studio, over, tx| {
        s.shell.work.floating.dock.hovering = over;
        tx.instant();
    })
    .on_drag(move |s: &mut Studio, d, tx| {
        if d.phase == Phase::Down {
            d.data = width;
            s.shell.clear_hints();
            s.shell.work.floating.history = false;
        }
        let dock = &mut s.shell.work.floating.dock;
        dock.dragging = d.phase != Phase::Up;
        if !d.cancelled() {
            dock.width = Some((d.data - d.dx).round().clamp(metrics::DIRECTOR_MIN[0], max));
        } else {
            dock.width = Some(d.data);
        }
        tx.instant();
    })
}

pub(super) fn toggle(s: &mut Studio) {
    let work = &mut s.shell.work;
    work.floating.suspend(&mut work.slots);
    let dock = &mut work.floating.dock;
    dock.pinned = !dock.pinned;
    s.shell.clear_hints();
}

fn choose(s: &mut Studio, tx: &mut Tx, index: usize) {
    let pinned = s.shell.work.floating.dock.pinned && available(s, s.shell.work.window_width.get());
    let work = &mut s.shell.work;
    work.floating.dock.more = false;
    if index == 0 {
        if pinned {
            work.floating.dock.reset_width();
        } else {
            work.floating.reset(&mut work.slots);
        }
        tx.focus("agent-more", false);
    } else {
        s.open_settings(SettingsSection::TextModels);
    }
    tx.instant();
}

const ACTIONS: [&str; 2] = ["agent-width", "agent-settings"];

pub(super) fn menu_key(s: &mut Studio, e: &KeyEvent, tx: &mut Tx) -> bool {
    let current = ACTIONS.iter().position(|id| tx.focused() == Some(*id));
    match e.key {
        Key::Escape => {
            s.shell.work.floating.dock.more = false;
            tx.focus("agent-more", false);
        }
        Key::Tab | Key::Up | Key::Down => {
            let back = e.key == Key::Up || (e.key == Key::Tab && e.mods.shift);
            if let Some(i) = paida_ui::menu::advance(current, ACTIONS.len(), back, |_| true) {
                tx.focus(ACTIONS[i], false);
            }
        }
        Key::Enter => {
            if let Some(i) = current {
                choose(s, tx, i);
            }
        }
        _ => {}
    }
    tx.instant();
    true
}

pub(super) fn menu(w: f32, h: f32, pinned: bool) -> El {
    let width = 184.;
    let mut menu = rect_menu(
        w - width - space::MD,
        metrics::DIRECTOR_HEADER - space::XXS,
        width,
    );
    for (i, (glyph, title)) in [
        (
            "reset",
            if pinned {
                "恢复默认侧栏宽度"
            } else {
                "恢复默认位置和大小"
            },
        ),
        ("settings", "文本模型设置"),
    ]
    .into_iter()
    .enumerate()
    {
        let row = controls::action(
            ACTIONS[i],
            title,
            width - space::XS,
            metrics::HIT,
            move |s: &mut Studio, tx| choose(s, tx, i),
        )
        .role("menuitem")
        .radius(radius::ELEMENT)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .child(
            rune::row()
                .size(width - space::XS, metrics::HIT)
                .px(space::XS)
                .items_center()
                .gap(space::XS)
                .child(icon(glyph, font::SECTION, LESS))
                .child(label(title, font::BODY, INK)),
        );
        menu = menu.child(row.absolute(space::XXS, space::XXS + i as f32 * metrics::HIT));
    }
    box_at(0., 0., w, h)
        .child(
            super::super::panel_backing(w, h)
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.shell.work.floating.dock.more = false;
                    tx.instant();
                })
                .on_secondary_press_local(|s: &mut Studio, _, tx| {
                    s.shell.work.floating.dock.more = false;
                    tx.instant();
                }),
        )
        .child(menu)
}

fn rect_menu(x: f32, y: f32, w: f32) -> El {
    super::rect(x, y, w, metrics::HIT * 2. + space::XS, radius::MENU, MENU)
        .key("agent-more-menu")
        .role("menu")
        .label("更多操作")
        .border(space::HAIR, c(EDGE_SOFT))
        .elevation(POPOVER_SHADOW)
}
