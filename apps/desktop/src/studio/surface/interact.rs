use super::*;
use crate::canvas::{Id, Point, Viewport};
use paida_service::{Operation, operations::Move};
use rune::{Drag, MagnifyEvent, PointerButton, WheelEvent};

// Match Rune's per-axis mouse click slop so right-drag panning begins on the
// exact same motion that suppresses secondary context menus.
const RIGHT_DRAG_SLOP: f32 = 4.;
const WIRE_GESTURE: f32 = -1.;
const SELECT_MEDIA: f32 = -2.;
const MARQUEE_GESTURE: f32 = 1.;
const HAND_GESTURE: f32 = 2.;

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

    // Snap one anchor only. All selected cards share its delta so a drag
    // never changes spacing inside a storyboard. The preview and the final
    // project command use the same calculation.
    fn snapped_drag(&self, id: crate::canvas::Id, delta: [f32; 2]) -> [f32; 2] {
        if !self.drama_grid_enabled() || delta[0].hypot(delta[1]) < 4. {
            return delta;
        }
        let Some(node) = self.board.get(id) else {
            return delta;
        };
        let zoom = self.board.view.zoom;
        let pitch = (18. * zoom).clamp(10., 40.);
        std::array::from_fn(|i| {
            let origin = node.pos[i] * zoom;
            ((origin + delta[i]) / pitch).round() * pitch - origin
        })
    }

    pub(in crate::studio) fn drag_movie(&mut self, t: Target, d: &mut Drag, tx: &mut Tx) {
        if d.phase != Phase::Down && d.data == WIRE_GESTURE {
            return;
        }
        if self.editor.panning
            || (d.phase == Phase::Down && (self.lab.space || !self.editor.select_tool))
        {
            self.pan_drag(d, tx);
            return;
        }
        // Keep a slight tremor on a trackpad from moving a movie. Once
        // dragged, even returning to its original point is never a click.
        if d.phase == Phase::Down {
            self.deck.cancel_pending();
            let selected = self.session.selected.as_slice() == [t.node];
            let on_screen = self.deck.active() == Some(t);
            // A first press away from the play mark selects the card.
            // Watching the hover preview or tapping the mark opts into playback.
            let node = &self.board.nodes[&t.node];
            let [w, h] = node.size.map(|v| v * self.board.view.zoom);
            let over_mark =
                (d.x - w * 0.5).hypot(d.y - h * 0.5) <= (w.min(h) * 0.1).clamp(12., 24.);
            d.data = if self.ordinary_media(node) && !selected && !on_screen && !over_mark {
                SELECT_MEDIA
            } else {
                0.
            };
        }
        if d.dx.hypot(d.dy) >= 4. {
            d.data = 1.;
        }
        if d.data <= 0. && d.phase != Phase::Down {
            if d.phase == Phase::Up {
                self.editor.drag = None;
                if !d.cancelled() && !tx.mods().shift && d.data != SELECT_MEDIA {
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
        if d.phase != Phase::Down && d.data == WIRE_GESTURE {
            return;
        }
        if self.editor.panning
            || (d.phase == Phase::Down && (self.lab.space || !self.editor.select_tool))
        {
            self.pan_drag(d, tx);
            return;
        }
        if d.phase == Phase::Down
            && !tx.mods().shift
            && tx.button() == PointerButton::Primary
            && self.pick_crossing_wire(id, d.window_point()).is_some()
        {
            d.data = WIRE_GESTURE;
            tx.instant();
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
                if d.dx.hypot(d.dy) < 4.
                    && self.board.get(id).is_some_and(|n| self.ordinary_media(n))
                {
                    self.editor.drag = Some([0., 0.]);
                } else {
                    self.editor.drag = Some(self.snapped_drag(id, [d.dx, d.dy]));
                }
            }
            Phase::Up => {
                self.editor.drag = None;
                if d.cancelled()
                    || d.dx.abs() + d.dy.abs() < 1.
                    || d.dx.hypot(d.dy) < 4.
                        && self.board.get(id).is_some_and(|n| self.ordinary_media(n))
                {
                    return;
                }
                let z = self.session.board.view.zoom;
                let displacement = self.snapped_drag(id, [d.dx, d.dy]);
                self.edit(Operation::Move(Move {
                    node_ids: self.session.selected.clone(),
                    delta: displacement.map(|d| d / z),
                }));
            }
        }
    }

    fn change_camera(&mut self, tx: &mut Tx, change: impl Fn(&mut Viewport)) {
        if self.editor.resize.is_some() {
            return;
        }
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
        if ev.mods.ctrl
            || (cfg!(target_os = "macos") && ev.mods.cmd)
            || self.drama_mouse_mode() && !ev.precise
        {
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
                if self.session.board.view.offset != d.data_xy {
                    self.session.changed();
                }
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
                self.editor.wire = None;
                self.editor.reconnect = None;
                self.editor.marquee = None;
                // Decide once, so releasing Space during a pan cannot start
                // a selection. Only a plain primary press may pick a wire.
                if self.lab.space || tx.button() != PointerButton::Primary {
                    d.data = 0.;
                    self.pan_drag(d, tx);
                } else {
                    if let Some(edge) = hit_test_wire(self, [d.x, d.y]) {
                        self.editor.selected_link = Some(edge);
                        self.session.selected.clear();
                        self.sync_text();
                        d.data = WIRE_GESTURE;
                        return;
                    }
                    if self.editor.select_tool || tx.mods().shift {
                        d.data = MARQUEE_GESTURE;
                    } else {
                        d.data = HAND_GESTURE;
                        self.pan_drag(d, tx);
                    }
                }
            }
            _ if d.data == WIRE_GESTURE => {}
            _ if d.data == MARQUEE_GESTURE => self.marquee_drag(d, tx),
            Phase::Up if d.data == HAND_GESTURE && !d.cancelled() && d.dx.hypot(d.dy) < 4. => {
                self.session.board.view.offset = d.data_xy;
                self.editor.panning = false;
                tx.set_cursor(None);
                self.backdrop_click(d);
            }
            _ => self.pan_drag(d, tx),
        }
    }

    fn backdrop_click(&mut self, d: &Drag) {
        self.editor.selected_link = None;
        self.session.selected.clear();
        self.sync_text();
        if self.shell.enabled && d.clicks == 2 {
            self.open_popup([d.x, d.y], true);
        }
    }

    fn marquee_drag(&mut self, d: &Drag, tx: &mut Tx) {
        if d.cancelled() {
            self.editor.marquee = None;
            return;
        }
        if d.dx.hypot(d.dy) < 4. && self.editor.marquee.is_none() {
            if d.phase == Phase::Up {
                self.backdrop_click(d);
            }
            return;
        }
        let a = [d.start_x, d.start_y];
        let b = [d.x, d.y];
        if d.phase == Phase::Move {
            self.editor.marquee = Some((a, b));
            return;
        }
        // As in the 05 sample, selection changes only on release. This keeps
        // cancellation lossless and avoids a board query on every mouse move.
        self.editor.marquee = None;
        let (lo, hi) = bounds(a, b);
        let view = self.session.board.view;
        let mut ids = self.session.board.in_rect(view.world(lo), view.world(hi));
        if tx.mods().shift {
            ids.extend_from_slice(&self.session.selected);
            ids.sort_unstable();
            ids.dedup();
        }
        self.editor.selected_link = None;
        self.session.selected = ids;
        self.sync_text();
    }

    pub(super) fn backdrop_context(&mut self, at: Point, tx: &mut Tx) {
        if !self.shell.enabled {
            return;
        }
        if let Some((from, to)) = hit_test_wire(self, at) {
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
