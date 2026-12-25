//! Per-project director panel. Floating geometry is independent of the dock.
use super::*;
use paida_feature_panels::{FloatingPanel, Handle, PanelConstraints, PanelEvent, PanelsHost};
use paida_kernel::{DragDelta, DragPhase, HostEvent, HostFeedback, Rect, Size, Slot, StateSlots};
use paida_ui::appearance::Elevation;
use rune::{Cursor, Drag};

static DIRECTOR_PANEL: Slot<FloatingPanel> = Slot::new();

#[derive(Default)]
pub(in crate::studio::shell) struct Float {
    pub(super) dock: dock::Dock,
    pub(super) history: bool,
    pub(super) fresh: bool,
    pub(super) reading: Option<Id>,
    pub(super) reveal: Slide,
}

fn constraints() -> PanelConstraints {
    PanelConstraints {
        default_size: Size::from_array(metrics::DIRECTOR),
        min_size: Size::from_array(metrics::DIRECTOR_MIN),
        max_size: Size::from_array(metrics::DIRECTOR_MAX),
        top_inset: metrics::TITLE_BAR + metrics::STUDIO_HEAD,
        edge_pad: space::SM,
    }
}

fn drag_delta(d: &Drag) -> DragDelta {
    let phase = match d.phase {
        Phase::Down => DragPhase::Down,
        Phase::Move => DragPhase::Move,
        Phase::Up => DragPhase::Up,
    };
    DragDelta::new(phase, d.dx, d.dy, d.cancelled())
}

struct DirectorPanelAdapter<'a> {
    studio: &'a mut Studio,
    tx: &'a mut Tx,
    viewport: Size,
}

impl HostFeedback for DirectorPanelAdapter<'_> {
    fn emit(&mut self, event: HostEvent) {
        match event {
            HostEvent::ClearHints => self.studio.shell.clear_hints(),
            HostEvent::RequestRedraw => self.tx.instant(),
        }
    }
}

impl PanelsHost for DirectorPanelAdapter<'_> {
    fn viewport(&self) -> Size {
        self.viewport
    }

    fn panel_constraints(&self) -> PanelConstraints {
        constraints()
    }

    fn displayed_rect(&self) -> Option<Rect> {
        Some(panel_rect(
            self.studio,
            self.viewport.width,
            self.viewport.height,
        ))
    }

    fn panel_mut(&mut self) -> &mut FloatingPanel {
        self.studio.shell.work.slots.get_or_default(&DIRECTOR_PANEL)
    }

    fn on_panel_event(&mut self, event: PanelEvent) {
        match event {
            PanelEvent::DismissHistory => self.studio.shell.work.floating.history = false,
        }
    }
}

impl Float {
    pub(in crate::studio::shell) fn suspend(&mut self, slots: &mut StateSlots) {
        if let Some(panel) = slots.get_mut(&DIRECTOR_PANEL) {
            panel.suspend();
        }
        self.dock.suspend();
        self.history = false;
        self.reveal = Slide::default();
    }

    pub(in crate::studio::shell) fn tick(&mut self, time: f64, reduce: bool) -> bool {
        self.dock.tick(time, reduce) | self.reveal.step(time, self.history, duration::MENU, reduce)
    }

    pub(super) fn reset(&mut self, slots: &mut StateSlots) {
        self.suspend(slots);
        if let Some(panel) = slots.get_mut(&DIRECTOR_PANEL) {
            panel.reset();
        }
    }
}

fn edge_meta(handle: Handle) -> (&'static str, &'static str) {
    match handle {
        Handle::Left => ("agent-splitter", "从左侧调整对话面板宽度"),
        Handle::Right => ("agent-east", "从右侧调整对话面板宽度"),
        Handle::Top => ("agent-north", "从顶部调整对话面板高度"),
        Handle::Bottom => ("agent-south", "从底部调整对话面板高度"),
        Handle::Title => ("agent-move", "拖动对话面板"),
    }
}

pub(super) fn panel_rect(s: &Studio, w: f32, h: f32) -> Rect {
    let viewport = Size::new(w, h);
    let limits = constraints();
    let fallback = FloatingPanel::default();
    let floating = s
        .shell
        .work
        .slots
        .get(&DIRECTOR_PANEL)
        .unwrap_or(&fallback)
        .rect(viewport, limits);
    let pinned = s.shell.work.floating.dock.pinned && dock::available(s, w);
    let floating = if pinned {
        floating
    } else {
        crate::studio::panel::room_for_editor(s, w, h, floating)
    };
    dock::rect(s, w, h, floating)
}

pub(super) fn attach(s: &Studio, root: El, w: f32, h: f32, t: f32) -> El {
    let work = &s.shell.work;
    let has_history = super::history::has_any_history(s);
    let more = work.floating.dock.more;
    let root = if more || (work.floating.history && has_history) {
        root.child(
            super::super::panel_backing(w, h)
                .key(if more {
                    "dismiss-agent-more"
                } else {
                    "dismiss-director-history"
                })
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.shell.work.floating.history = false;
                    s.shell.work.floating.dock.more = false;
                    tx.instant();
                })
                .on_secondary_press_local(|s: &mut Studio, _, tx| {
                    s.shell.work.floating.history = false;
                    s.shell.work.floating.dock.more = false;
                    tx.instant();
                }),
        )
    } else {
        root
    };
    let viewport = Size::new(w, h);
    let stored = work.slots.get(&DIRECTOR_PANEL);
    let rect = panel_rect(s, w, h);
    let pinned = work.floating.dock.pinned && dock::available(s, w);
    let [x, y, width, height] = rect.to_array();
    let active = stored.and_then(FloatingPanel::active_handle);
    let configured = super::chat::has_chat_models(s);
    let (composer_y, _) = super::composer_metrics(configured, height);
    let mut panel = sidebar(s, width, height, pinned, dock::available(s, w));
    if !pinned {
        // A row of title buttons and a separate grab surface share the header.
        let start = if has_history {
            super::history::title_button_width(s, width) + space::SM
        } else {
            space::XS
        };
        let title = "拖动对话面板";
        let bar_rect = FloatingPanel::title_handle_rect(
            width,
            start,
            space::XS,
            metrics::DIRECTOR_ACTIONS,
            metrics::DIRECTOR_HEADER - space::MD,
        );
        if bar_rect.width >= 16. {
            let bar = box_at(bar_rect.x, bar_rect.y, bar_rect.width, bar_rect.height)
                .key("agent-move")
                .role("group")
                .label(title)
                .cursor(if active == Some(Handle::Title) {
                    Cursor::Grabbing
                } else {
                    Cursor::Grab
                })
                .on_drag(move |s: &mut Studio, d, tx| {
                    let delta = drag_delta(d);
                    let mut adapter = DirectorPanelAdapter {
                        studio: s,
                        tx,
                        viewport,
                    };
                    paida_feature_panels::handle_drag(&mut adapter, Handle::Title, delta);
                });
            panel = panel.child(paida_ui::hint::<Studio>(bar, "agent-move", title));
        }
        for edge_handle in
            FloatingPanel::edge_handles(rect.size(), metrics::DIRECTOR_EDGE, radius::PANEL)
        {
            let handle = edge_handle.handle;
            let (key, name) = edge_meta(handle);
            let [px, py, pw, ph] = edge_handle.rect.to_array();
            let edge = box_at(px, py, pw, ph)
                .key(key)
                .role("separator")
                .label(name)
                .cursor(if handle.is_horizontal() {
                    Cursor::ResizeEw
                } else {
                    Cursor::ResizeNs
                })
                .on_drag(move |s: &mut Studio, d, tx| {
                    let delta = drag_delta(d);
                    let mut adapter = DirectorPanelAdapter {
                        studio: s,
                        tx,
                        viewport,
                    };
                    paida_feature_panels::handle_drag(&mut adapter, handle, delta);
                });
            panel = panel.child(edge);
        }
    }
    if let Some(menu) = super::overlays::mentions_popover(s, width, height, composer_y) {
        panel = panel.child(menu);
    }
    if let Some(menu) = super::overlays::skills_popover(s, width, height, composer_y) {
        panel = panel.child(menu);
    }
    if let Some(menu) = super::overlays::prefs_popover(s, width, height, composer_y) {
        panel = panel.child(menu);
    }
    if let Some(menu) = super::history::overlay(s, width, height) {
        panel = panel.child(menu);
    }
    if let Some(card) = super::confirmation::confirm_card(s, width, height) {
        panel = panel.child(card);
    }
    if more {
        panel = panel.child(dock::menu(width, height, pinned));
    }
    let mut layer = box_at(x, y + space::LG * (1. - t), width, height)
        .radius(radius::PANEL)
        .fill(c(PANEL))
        .elevation(POPOVER_SHADOW)
        .layer_opacity(t)
        .child(panel);
    if pinned {
        layer = layer.child(dock::resize_handle(s, w, height));
    }
    let root = root.child(if work.assistant { layer } else { layer.inert() });
    // The secondary menu can extend beyond the floating or docked panel.
    if work.assistant
        && !more
        && let Some(menu) = super::model_menu::director(s, w, h, rect, t)
    {
        root.child(menu)
    } else {
        root
    }
}
