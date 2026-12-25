//! Floating panel geometry, drag/resize state machine, and object-safe host contract.
#![forbid(unsafe_code)]

use paida_kernel::{Bounds, DragDelta, DragPhase, HostEvent, HostFeedback, Rect, Size};

/// Interactive grip surfaces belonging to a floating panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Title,
    Left,
    Right,
    Top,
    Bottom,
}

impl Handle {
    pub const fn is_horizontal(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

/// Geometry descriptor for one edge resize handle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeHandle {
    pub handle: Handle,
    pub rect: Rect,
}

/// Token-driven bounds and size limits supplied by the host shell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelConstraints {
    pub default_size: Size,
    pub min_size: Size,
    pub max_size: Size,
    pub top_inset: f32,
    pub edge_pad: f32,
}

impl PanelConstraints {
    /// Computes the clamped viewport rectangle available to the floating panel.
    pub fn bounds(self, viewport: Size) -> Bounds {
        Bounds::new(
            self.edge_pad,
            self.top_inset,
            viewport.width - self.edge_pad,
            viewport.height - self.edge_pad,
        )
    }
}

/// Per-tab floating panel placement and active drag session.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FloatingPanel {
    placed: Option<Rect>,
    origin: Option<Grab>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Grab {
    handle: Handle,
    /// The host can temporarily inset the panel alongside a selected node.
    displayed: Rect,
    restore: Rect,
}

impl FloatingPanel {
    pub fn suspend(&mut self) {
        self.origin = None;
    }

    pub fn reset(&mut self) {
        self.suspend();
        self.placed = None;
    }

    pub fn active_handle(&self) -> Option<Handle> {
        self.origin.map(|grab| grab.handle)
    }

    pub fn is_placed(&self) -> bool {
        self.placed.is_some()
    }

    /// Resolves the panel rectangle inside `viewport`, keeping the default
    /// bottom-right anchor until the user moves or resizes the panel.
    pub fn rect(&self, viewport: Size, constraints: PanelConstraints) -> Rect {
        let bounds = constraints.bounds(viewport);
        let default = Rect::new(
            bounds.right - constraints.default_size.width,
            bounds.bottom - constraints.default_size.height,
            constraints.default_size.width,
            constraints.default_size.height,
        );
        self.placed.unwrap_or(default).clamp_within(bounds)
    }

    /// Returns the four edge resize hit areas inside a panel of `size`.
    pub fn edge_handles(size: Size, edge_hit: f32, corner_inset: f32) -> [EdgeHandle; 4] {
        [
            EdgeHandle {
                handle: Handle::Left,
                rect: Rect::new(0., corner_inset, edge_hit, size.height - 2. * corner_inset),
            },
            EdgeHandle {
                handle: Handle::Right,
                rect: Rect::new(
                    size.width - edge_hit,
                    corner_inset,
                    edge_hit,
                    size.height - 2. * corner_inset,
                ),
            },
            EdgeHandle {
                handle: Handle::Top,
                rect: Rect::new(corner_inset, 0., size.width - 2. * corner_inset, edge_hit),
            },
            EdgeHandle {
                handle: Handle::Bottom,
                rect: Rect::new(
                    corner_inset,
                    size.height - edge_hit,
                    size.width - 2. * corner_inset,
                    edge_hit,
                ),
            },
        ]
    }

    /// Returns the title drag bar hit area leaving space for leading/trailing controls.
    pub fn title_handle_rect(
        panel_width: f32,
        start: f32,
        top: f32,
        trailing_reserved: f32,
        height: f32,
    ) -> Rect {
        Rect::new(start, top, panel_width - start - trailing_reserved, height)
    }

    /// Advances the drag state machine. Returns `true` when pointer-down should
    /// also dismiss transient panel overlays (such as the history popover).
    pub fn drag(
        &mut self,
        handle: Handle,
        delta: DragDelta,
        viewport: Size,
        constraints: PanelConstraints,
    ) -> bool {
        self.drag_from(handle, delta, viewport, constraints, None)
    }

    fn drag_from(
        &mut self,
        handle: Handle,
        delta: DragDelta,
        viewport: Size,
        constraints: PanelConstraints,
        displayed: Option<Rect>,
    ) -> bool {
        if delta.phase == DragPhase::Down {
            let restore = self.rect(viewport, constraints);
            self.origin = Some(Grab {
                handle,
                displayed: displayed.unwrap_or(restore),
                restore,
            });
            return true;
        }
        let Some(Grab {
            handle: owner,
            displayed: origin,
            restore,
        }) = self.origin
        else {
            return false;
        };
        if owner != handle {
            return false;
        }
        if delta.phase == DragPhase::Up {
            self.origin = None;
        }
        if delta.cancelled || (delta.dx == 0. && delta.dy == 0.) {
            if delta.cancelled || self.placed.is_some() {
                self.placed = Some(restore);
            }
            return false;
        }
        let bounds = constraints.bounds(viewport);
        let min_w = constraints.min_size.width;
        let min_h = constraints.min_size.height;
        let max_w = constraints.max_size.width;
        let max_h = constraints.max_size.height;
        let area = match handle {
            Handle::Title => Rect::new(
                (origin.x + delta.dx)
                    .clamp(bounds.left, (bounds.right - origin.width).max(bounds.left)),
                (origin.y + delta.dy)
                    .clamp(bounds.top, (bounds.bottom - origin.height).max(bounds.top)),
                origin.width,
                origin.height,
            ),
            Handle::Left => {
                let width = (origin.width - delta.dx)
                    .clamp(min_w, max_w.min(origin.right() - bounds.left).max(min_w));
                Rect::new(origin.right() - width, origin.y, width, origin.height)
            }
            Handle::Right => Rect::new(
                origin.x,
                origin.y,
                (origin.width + delta.dx)
                    .clamp(min_w, max_w.min(bounds.right - origin.x).max(min_w)),
                origin.height,
            ),
            Handle::Top => {
                let height = (origin.height - delta.dy)
                    .clamp(min_h, max_h.min(origin.bottom() - bounds.top).max(min_h));
                Rect::new(origin.x, origin.bottom() - height, origin.width, height)
            }
            Handle::Bottom => Rect::new(
                origin.x,
                origin.y,
                origin.width,
                (origin.height + delta.dy)
                    .clamp(min_h, max_h.min(bounds.bottom - origin.y).max(min_h)),
            ),
        };
        self.placed = Some(area);
        false
    }
}

/// Feature-specific events emitted to the shell adapter during panel interactions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelEvent {
    DismissHistory,
}

/// Object-safe host boundary implemented by the desktop shell adapter.
pub trait PanelsHost: HostFeedback {
    fn viewport(&self) -> Size;
    fn panel_constraints(&self) -> PanelConstraints;
    fn displayed_rect(&self) -> Option<Rect> {
        None
    }
    fn panel_mut(&mut self) -> &mut FloatingPanel;
    fn on_panel_event(&mut self, event: PanelEvent);
}

/// Applies one pointer drag sample through an object-safe [`PanelsHost`].
pub fn handle_drag(host: &mut dyn PanelsHost, handle: Handle, delta: DragDelta) {
    host.emit(HostEvent::ClearHints);
    let viewport = host.viewport();
    let constraints = host.panel_constraints();
    let displayed = if delta.phase == DragPhase::Down {
        host.displayed_rect()
    } else {
        None
    };
    let dismiss_history =
        host.panel_mut()
            .drag_from(handle, delta, viewport, constraints, displayed);
    if dismiss_history {
        host.on_panel_event(PanelEvent::DismissHistory);
    }
    host.emit(HostEvent::RequestRedraw);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_constraints() -> PanelConstraints {
        PanelConstraints {
            default_size: Size::new(400., 640.),
            min_size: Size::new(324., 360.),
            max_size: Size::new(680., 960.),
            top_inset: 108.,
            edge_pad: 12.,
        }
    }

    struct MockHost {
        viewport: Size,
        constraints: PanelConstraints,
        panel: FloatingPanel,
        host_events: Vec<HostEvent>,
        panel_events: Vec<PanelEvent>,
    }

    impl HostFeedback for MockHost {
        fn emit(&mut self, event: HostEvent) {
            self.host_events.push(event);
        }
    }

    impl PanelsHost for MockHost {
        fn viewport(&self) -> Size {
            self.viewport
        }

        fn panel_constraints(&self) -> PanelConstraints {
            self.constraints
        }

        fn panel_mut(&mut self) -> &mut FloatingPanel {
            &mut self.panel
        }

        fn on_panel_event(&mut self, event: PanelEvent) {
            self.panel_events.push(event);
        }
    }

    #[test]
    fn default_anchor_clamps_to_viewport_and_title_click_stays_anchored() {
        let constraints = sample_constraints();
        let viewport = Size::new(1370., 932.);
        let mut panel = FloatingPanel::default();
        let initial = panel.rect(viewport, constraints);
        assert_eq!(initial, Rect::new(958., 280., 400., 640.));

        assert!(panel.drag(
            Handle::Title,
            DragDelta::new(DragPhase::Down, 0., 0., false),
            viewport,
            constraints,
        ));
        assert!(!panel.drag(
            Handle::Title,
            DragDelta::new(DragPhase::Up, 0., 0., false),
            viewport,
            constraints,
        ));
        assert!(!panel.is_placed());
        assert_eq!(panel.active_handle(), None);

        let compact = panel.rect(Size::new(840., 560.), constraints);
        assert_eq!(compact, Rect::new(428., 108., 400., 440.));
    }

    #[test]
    fn drag_and_edge_resize_preserve_opposite_edges_and_limits() {
        let constraints = sample_constraints();
        let viewport = Size::new(1370., 932.);
        let mut panel = FloatingPanel::default();
        let start = panel.rect(viewport, constraints);

        panel.drag(
            Handle::Title,
            DragDelta::new(DragPhase::Down, 0., 0., false),
            viewport,
            constraints,
        );
        panel.drag(
            Handle::Title,
            DragDelta::new(DragPhase::Up, -96., -32., false),
            viewport,
            constraints,
        );
        let moved = panel.rect(viewport, constraints);
        assert_eq!(moved, Rect::new(start.x - 96., start.y - 32., 400., 640.));

        // Resize from left edge keeps right edge anchored.
        panel.drag(
            Handle::Left,
            DragDelta::new(DragPhase::Down, 0., 0., false),
            viewport,
            constraints,
        );
        // Mismatched handle owner is ignored.
        panel.drag(
            Handle::Right,
            DragDelta::new(DragPhase::Move, 200., 0., false),
            viewport,
            constraints,
        );
        panel.drag(
            Handle::Left,
            DragDelta::new(DragPhase::Up, -40., 0., false),
            viewport,
            constraints,
        );
        let widened = panel.rect(viewport, constraints);
        assert_eq!(widened.width, 440.);
        assert_eq!(widened.right(), moved.right());

        // Resize from right edge beyond max clamps to max_size.width.
        panel.drag(
            Handle::Right,
            DragDelta::new(DragPhase::Down, 0., 0., false),
            viewport,
            constraints,
        );
        panel.drag(
            Handle::Right,
            DragDelta::new(DragPhase::Up, 500., 0., false),
            viewport,
            constraints,
        );
        let clamped_right = panel.rect(viewport, constraints);
        assert_eq!(clamped_right.x, widened.x);
        assert!(clamped_right.width <= constraints.max_size.width);

        // Resize from top edge keeps bottom edge anchored and clamps to min height.
        panel.drag(
            Handle::Top,
            DragDelta::new(DragPhase::Down, 0., 0., false),
            viewport,
            constraints,
        );
        panel.drag(
            Handle::Top,
            DragDelta::new(DragPhase::Up, 0., 600., false),
            viewport,
            constraints,
        );
        let min_top = panel.rect(viewport, constraints);
        assert_eq!(min_top.height, constraints.min_size.height);
        assert_eq!(min_top.bottom(), clamped_right.bottom());

        // Resize from bottom edge clamps inside bottom inset.
        panel.drag(
            Handle::Bottom,
            DragDelta::new(DragPhase::Down, 0., 0., false),
            viewport,
            constraints,
        );
        panel.drag(
            Handle::Bottom,
            DragDelta::new(DragPhase::Up, 0., 400., false),
            viewport,
            constraints,
        );
        assert!(
            panel.rect(viewport, constraints).bottom() <= viewport.height - constraints.edge_pad
        );
    }

    #[test]
    fn cancel_restores_origin_and_suspend_keeps_placement() {
        let constraints = sample_constraints();
        let viewport = Size::new(1370., 932.);
        let mut panel = FloatingPanel::default();
        let initial = panel.rect(viewport, constraints);

        panel.drag(
            Handle::Title,
            DragDelta::new(DragPhase::Down, 0., 0., false),
            viewport,
            constraints,
        );
        panel.drag(
            Handle::Title,
            DragDelta::new(DragPhase::Move, -120., -40., false),
            viewport,
            constraints,
        );
        panel.drag(
            Handle::Title,
            DragDelta::new(DragPhase::Up, -200., -80., true),
            viewport,
            constraints,
        );
        assert_eq!(panel.rect(viewport, constraints), initial);
        assert!(panel.is_placed());

        panel.drag(
            Handle::Title,
            DragDelta::new(DragPhase::Down, 0., 0., false),
            viewport,
            constraints,
        );
        panel.suspend();
        assert_eq!(panel.active_handle(), None);
        assert!(panel.is_placed());

        panel.reset();
        assert!(!panel.is_placed());
    }

    #[test]
    fn dragging_starts_where_the_panel_is_drawn_and_cancel_restores_the_preference() {
        let constraints = sample_constraints();
        let viewport = Size::new(1110., 680.);
        let mut panel = FloatingPanel::default();
        let preference = Rect::new(318., 112., 400., 470.);
        panel.placed = Some(preference);
        let displayed = Rect::new(404., 112., 400., 470.);
        for cancelled in [true, false] {
            panel.drag_from(
                Handle::Title,
                DragDelta::new(DragPhase::Down, 0., 0., false),
                viewport,
                constraints,
                Some(displayed),
            );
            panel.drag(
                Handle::Title,
                DragDelta::new(DragPhase::Up, 23., 17., cancelled),
                viewport,
                constraints,
            );
            let target = if cancelled {
                preference
            } else {
                Rect::new(427., 129., 400., 470.)
            };
            assert_eq!(panel.rect(viewport, constraints), target);
        }
    }

    #[test]
    fn handle_drag_dispatches_via_object_safe_host() {
        let mut host = MockHost {
            viewport: Size::new(1370., 932.),
            constraints: sample_constraints(),
            panel: FloatingPanel::default(),
            host_events: Vec::new(),
            panel_events: Vec::new(),
        };

        handle_drag(
            &mut host,
            Handle::Title,
            DragDelta::new(DragPhase::Down, 0., 0., false),
        );
        assert_eq!(host.panel_events, vec![PanelEvent::DismissHistory]);
        assert_eq!(
            host.host_events,
            vec![HostEvent::ClearHints, HostEvent::RequestRedraw]
        );
        assert_eq!(host.panel.active_handle(), Some(Handle::Title));

        host.host_events.clear();
        host.panel_events.clear();
        handle_drag(
            &mut host,
            Handle::Title,
            DragDelta::new(DragPhase::Up, -50., -10., false),
        );
        assert!(host.panel_events.is_empty());
        assert_eq!(
            host.host_events,
            vec![HostEvent::ClearHints, HostEvent::RequestRedraw]
        );
        assert_eq!(host.panel.rect(host.viewport, host.constraints).x, 908.);
    }

    #[test]
    fn edge_handles_match_panel_insets() {
        let edges = FloatingPanel::edge_handles(Size::new(400., 640.), 8., 20.);
        assert_eq!(edges[0].handle, Handle::Left);
        assert_eq!(edges[0].rect, Rect::new(0., 20., 8., 600.));
        assert_eq!(edges[1].handle, Handle::Right);
        assert_eq!(edges[1].rect, Rect::new(392., 20., 8., 600.));
        assert_eq!(edges[2].handle, Handle::Top);
        assert_eq!(edges[2].rect, Rect::new(20., 0., 360., 8.));
        assert_eq!(edges[3].handle, Handle::Bottom);
        assert_eq!(edges[3].rect, Rect::new(20., 632., 360., 8.));
        assert_eq!(
            FloatingPanel::title_handle_rect(400., 134., 8., 124., 44.),
            Rect::new(134., 8., 142., 44.)
        );
    }
}
