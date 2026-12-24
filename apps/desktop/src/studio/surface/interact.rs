use super::*;
use crate::canvas::{Id, Point, Viewport};
use paida_service::{Operation, operations::Move};
use rune::{Drag, MagnifyEvent, PointerButton, WheelEvent};

// Match Rune's per-axis mouse click slop so right-drag panning begins on the
// exact same motion that suppresses secondary context menus.
const RIGHT_DRAG_SLOP: f32 = 4.;

impl Studio {
    pub(super) fn initial_layout(&mut self, w: f32, h: f32, tx: &mut Tx) {
        // Only the pristine example follows the initial window size. Never
        // refit after the user has edited the layout, panned or zoomed.
        if self.editor.initial_view != Some(self.session.board.view)
            || self.deck.active().is_some()
            || self.session.board.nodes.len() != 3
            || ![[100., 122.], [100., 430.], [503., 194.]]
                .into_iter()
                .enumerate()
                .all(|(i, pos)| {
                    self.session
                        .board
                        .get(i as u64 + 1)
                        .is_some_and(|n| n.pos == pos)
                })
        {
            self.editor.initial_view = None;
            return;
        }
        let z = ((w - 190.) / 979.).min((h - 332.) / 396.).clamp(0.48, 1.);
        let left = 100. + (w - 1510.).max(0.) * 0.5;
        let top = 122. + (h - 916.).max(0.) * 0.4;
        let eye = Viewport {
            zoom: z,
            offset: [left - 100. * z, top - 122. * z],
        };
        self.session.board.view = eye;
        self.editor.initial_view = Some(eye);
        tx.instant();
    }

    pub(in crate::studio) fn drag_movie(&mut self, t: Target, d: &mut Drag, tx: &mut Tx) {
        if self.lab.space {
            self.pan_drag(d, tx);
            return;
        }
        // Keep a slight tremor on a trackpad from moving a movie. Once
        // dragged, even returning to its original point is never a click.
        if d.phase == Phase::Down {
            self.deck.cancel_pending();
            d.data = 0.;
        }
        if d.dx.hypot(d.dy) >= 4. {
            d.data = 1.;
        }
        if d.data == 0. && d.phase != Phase::Down {
            if d.phase == Phase::Up {
                self.editor.drag = None;
                if !d.cancelled() && !tx.mods().shift {
                    self.play(t);
                }
            }
            tx.instant();
            return;
        }
        if d.data > 0. {
            self.deck.cancel_pending();
            if self.deck.mode() == Mode::Preview {
                self.deck.stop();
                self.reconcile();
            }
        }
        self.drag_node(t.node, d, tx);
    }

    pub(in crate::studio) fn drag_node(&mut self, id: Id, d: &mut Drag, tx: &mut Tx) {
        if self.lab.space {
            self.pan_drag(d, tx);
            return;
        }
        #[cfg(feature = "verify")]
        if d.phase != Phase::Move {
            super::super::meter::gesture("node", d.phase == Phase::Up, tx);
        }
        tx.instant();
        match d.phase {
            Phase::Down => {
                self.select(id, tx.mods().shift);
                self.sync_text();
                self.editor.drag = Some([0., 0.]);
            }
            Phase::Move => {
                self.editor.drag = Some([d.dx, d.dy]);
            }
            Phase::Up => {
                self.editor.drag = None;
                if d.cancelled() || d.dx.abs() + d.dy.abs() < 1. {
                    return;
                }
                let z = self.session.board.view.zoom;
                self.edit(Operation::Move(Move {
                    node_ids: self.session.selected.clone(),
                    delta: [d.dx / z, d.dy / z],
                }));
            }
        }
    }

    fn change_camera(&mut self, tx: &mut Tx, change: impl Fn(&mut Viewport)) {
        let before = self.session.board.view;
        change(&mut self.session.board.view);
        if let Some(pan) = &mut self.editor.right_pan {
            // Preserve independent wheel/pinch changes if this drag is cancelled.
            change(&mut pan.without_pan);
        }
        if self.session.board.view != before {
            tx.instant();
            self.session.changed();
            self.release_outside_view();
        }
    }

    pub(super) fn wheel(&mut self, ev: WheelEvent, tx: &mut Tx) -> bool {
        if ev.cancelled || !ev.dy.is_finite() {
            return true;
        }
        if ev.mods.ctrl || (cfg!(target_os = "macos") && ev.mods.cmd) {
            // Match the 20% notch used by Rune's native Ctrl-wheel pinch
            // path, irrespective of the OS preference for lines per notch.
            let factor = match ev.ticks {
                Some(t) if t.is_finite() => 1.2f32.powf(t.clamp(-8., 8.)),
                _ => (ev.dy * 0.003).clamp(-1., 1.).exp(),
            };
            if factor != 1. && ev.x.is_finite() && ev.y.is_finite() {
                self.change_camera(tx, |v| v.zoom_at([ev.x, ev.y], factor));
            }
        } else {
            let x = if ev.precise { ev.dx } else { 0. };
            if x.is_finite() && (x != 0. || ev.dy != 0.) {
                self.change_camera(tx, |v| v.pan([x, ev.dy]));
            }
        }
        true
    }

    pub(super) fn magnify(&mut self, ev: MagnifyEvent, tx: &mut Tx) -> bool {
        if ev.cancelled || !ev.delta.is_finite() || !ev.x.is_finite() || !ev.y.is_finite() {
            return true;
        }
        let factor = if ev.wheel && ev.ticks.is_none() {
            ev.delta.clamp(-1., 1.).exp()
        } else {
            1. + ev.delta
        };
        if factor > 0. && factor != 1. {
            self.change_camera(tx, |v| v.zoom_at([ev.x, ev.y], factor));
        }
        true
    }

    pub(super) fn secondary_pan_drag(&mut self, d: &mut Drag, tx: &mut Tx) {
        if tx.button() != PointerButton::Secondary {
            return;
        }
        if d.phase == Phase::Down {
            self.editor.right_pan = Some(RightPan {
                without_pan: self.session.board.view,
                last: [0., 0.],
                active: false,
            });
            self.deck.cancel_pending();
            tx.set_cursor(Some(Cursor::Grabbing));
            tx.instant();
            return;
        }
        let Some(mut pan) = self.editor.right_pan.take() else {
            tx.set_cursor(None);
            return;
        };
        if d.cancelled() {
            if pan.active {
                self.session.board.view = pan.without_pan;
                self.release_outside_view();
            }
            tx.set_cursor(None);
            tx.instant();
            return;
        }
        pan.active |= d.dx.abs() > RIGHT_DRAG_SLOP || d.dy.abs() > RIGHT_DRAG_SLOP;
        if pan.active {
            let change = [d.dx - pan.last[0], d.dy - pan.last[1]];
            pan.last = [d.dx, d.dy];
            if change != [0., 0.] {
                self.session.board.view.pan(change);
                self.release_outside_view();
            }
            tx.instant();
        }
        if d.phase != Phase::Up {
            self.editor.right_pan = Some(pan);
        } else {
            tx.set_cursor(None);
            if pan.active && self.session.board.view != pan.without_pan {
                self.session.changed();
            }
            tx.instant();
        }
    }

    fn pan_drag(&mut self, d: &mut Drag, tx: &mut Tx) {
        tx.instant();
        if d.phase == Phase::Down {
            d.data_xy = self.session.board.view.offset;
            self.editor.panning = true;
            tx.set_cursor(Some(Cursor::Grabbing));
        } else {
            self.session.board.view.offset = d.data_xy;
            if !d.cancelled() {
                self.session.board.view.pan([d.dx, d.dy]);
            }
            self.release_outside_view();
            if d.phase == Phase::Up {
                self.editor.panning = false;
                tx.set_cursor(None);
                self.session.changed();
            }
        }
    }

    pub(super) fn backdrop(&mut self, d: &mut Drag, tx: &mut Tx) {
        #[cfg(feature = "verify")]
        if d.phase != Phase::Move {
            super::super::meter::gesture("canvas", d.phase == Phase::Up, tx);
        }
        tx.instant();
        match d.phase {
            Phase::Down => {
                d.data_xy = self.session.board.view.offset;
                self.editor.wire = None;
                self.editor.reconnect = None;
                let [w, h] = self.editor.viewport.get();
                let eye = self.session.board.view;
                if !self.lab.space && tx.button() == PointerButton::Primary {
                    let visible = self
                        .session
                        .board
                        .in_rect(eye.world([-32., -66.]), eye.world([w + 32., h + 62.]))
                        .into_iter()
                        .collect();
                    if let Some(edge) = hit_test_wire(self, [d.x, d.y], &visible) {
                        self.editor.selected_link = Some(edge);
                        self.session.selected.clear();
                        self.sync_text();
                        d.data = 2.;
                        return;
                    }
                }
                d.data = 0.;
                self.editor.selected_link = None;
                if !self.lab.space
                    && (self.editor.select_tool || tx.mods().shift)
                    && tx.button() == PointerButton::Primary
                {
                    self.editor.marquee = Some(([d.x, d.y], [d.x, d.y]));
                } else {
                    self.editor.panning = true;
                    tx.set_cursor(Some(Cursor::Grabbing));
                }
            }
            _ => {
                if d.phase == Phase::Up {
                    self.editor.panning = false;
                    tx.set_cursor(None);
                }
                if d.data == 2. {
                    return;
                }
                if self.shell.enabled
                    && d.phase == Phase::Up
                    && !d.cancelled()
                    && d.dx.hypot(d.dy) < 3.
                    && tx.button() == PointerButton::Primary
                    && !self.lab.space
                {
                    self.editor.marquee = None;
                    self.session.board.view.offset = d.data_xy;
                    self.session.selected.clear();
                    if d.clicks == 2 {
                        self.open_popup([d.x, d.y], true);
                    }
                    return;
                }
                if let Some((a, _)) = self.editor.marquee {
                    let b = [d.x, d.y];
                    self.editor.marquee = Some((a, b));
                    let (lo, hi) = bounds(a, b);
                    self.session.selected = self.session.board.in_rect(
                        self.session.board.view.world(lo),
                        self.session.board.view.world(hi),
                    );
                    if d.phase == Phase::Up {
                        self.editor.marquee = None;
                        self.sync_text();
                    }
                } else {
                    self.session.board.view.offset = d.data_xy;
                    if !d.cancelled() {
                        self.session.board.view.pan([d.dx, d.dy]);
                    }
                    self.release_outside_view();
                    if d.phase == Phase::Up {
                        self.session.changed();
                        if d.dx.abs() + d.dy.abs() < 2. {
                            self.session.selected.clear();
                            self.sync_text();
                        }
                    }
                }
            }
        }
    }

    pub(super) fn backdrop_context(&mut self, at: Point, w: f32, h: f32, tx: &mut Tx) {
        if !self.shell.enabled {
            return;
        }
        let eye = self.session.board.view;
        let visible = self
            .session
            .board
            .in_rect(eye.world([-32., -66.]), eye.world([w + 32., h + 62.]))
            .into_iter()
            .collect();
        if let Some((from, to)) = hit_test_wire(self, at, &visible) {
            self.editor.selected_link = Some((from, to));
            self.session.selected.clear();
            self.sync_text();
            self.open_link_popup(from, to, at);
        } else if let Some(gid) = groups::hit_test_group(self, at) {
            self.open_group_popup(gid, at);
        } else {
            self.open_popup(at, false);
        }
        tx.instant();
    }
}
