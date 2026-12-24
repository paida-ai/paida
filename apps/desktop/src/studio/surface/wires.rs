use super::*;
use crate::canvas::{Id, Point};
use paida_service::{
    Operation,
    operations::{Link, Reconnect},
};
use rune::{Color, Drag, Shape, canvas};
use std::collections::BTreeSet;

pub(super) const HIT_RADIUS: f32 = 7.;
const SEGMENTS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WireEnd {
    From,
    To,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ReconnectDrag {
    pub old_from: Id,
    pub old_to: Id,
    pub end: WireEnd,
    pub cursor: Point,
}

pub(super) fn port_pos(s: &Studio, id: Id, output: bool) -> Point {
    let p = s.location(id);
    let zoom = s.session.board.view.zoom;
    let size = s.session.board.nodes[&id].size;
    [
        p[0] + if output {
            zoom * size[0] + 12.
        } else {
            -12.
        },
        p[1] + zoom * size[1] * 0.5,
    ]
}

pub(super) fn curve_points(a: Point, b: Point) -> Vec<Point> {
    if (a[1] - b[1]).abs() < 0.5 && a[0] < b[0] {
        return vec![a, b];
    }
    let bend = (0.51 * (b[0] - a[0]).abs()).clamp(45., 280.);
    (0..=SEGMENTS)
        .map(|i| {
            let t = i as f32 / SEGMENTS as f32;
            let u = 1. - t;
            [
                a[0] * u * u * u
                    + 3. * u * u * t * (a[0] + bend)
                    + 3. * u * t * t * (b[0] - bend)
                    + b[0] * t * t * t,
                a[1] * (u * u * u + 3. * u * u * t) + b[1] * (3. * u * t * t + t * t * t),
            ]
        })
        .collect()
}

pub(super) fn curve_midpoint(a: Point, b: Point) -> Point {
    if (a[1] - b[1]).abs() < 0.5 && a[0] < b[0] {
        return [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    }
    let bend = (0.51 * (b[0] - a[0]).abs()).clamp(45., 280.);
    let t = 0.5f32;
    let u = 0.5f32;
    [
        a[0] * u * u * u
            + 3. * u * u * t * (a[0] + bend)
            + 3. * u * t * t * (b[0] - bend)
            + b[0] * t * t * t,
        a[1] * (u * u * u + 3. * u * u * t) + b[1] * (3. * u * t * t + t * t * t),
    ]
}

fn seg_distance(p: Point, a: Point, b: Point) -> f32 {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let len_sq = abx * abx + aby * aby;
    let t = if len_sq <= f32::EPSILON {
        0.
    } else {
        (((p[0] - a[0]) * abx + (p[1] - a[1]) * aby) / len_sq).clamp(0., 1.)
    };
    let qx = a[0] + abx * t;
    let qy = a[1] + aby * t;
    (p[0] - qx).hypot(p[1] - qy)
}

pub(super) fn hit_test_wire(
    s: &Studio,
    screen_pt: Point,
    visible: &BTreeSet<Id>,
) -> Option<(Id, Id)> {
    let mut best: Option<((Id, Id), f32)> = None;
    for (a, b) in s.session.board.touching(visible) {
        let pts = curve_points(port_pos(s, a, true), port_pos(s, b, false));
        let dist = pts
            .windows(2)
            .map(|seg| seg_distance(screen_pt, seg[0], seg[1]))
            .fold(f32::MAX, f32::min);
        if dist <= HIT_RADIUS && best.is_none_or(|(_, d)| dist < d) {
            best = Some(((a, b), dist));
        }
    }
    best.map(|(edge, _)| edge)
}

pub(super) fn curve_at(a: Point, b: Point, t: f32) -> Point {
    let t = t.clamp(0., 1.);
    if (a[1] - b[1]).abs() < 0.5 && a[0] < b[0] {
        return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    }
    let bend = (0.51 * (b[0] - a[0]).abs()).clamp(45., 280.);
    let u = 1. - t;
    [
        a[0] * u * u * u
            + 3. * u * u * t * (a[0] + bend)
            + 3. * u * t * t * (b[0] - bend)
            + b[0] * t * t * t,
        a[1] * (u * u * u + 3. * u * u * t) + b[1] * (3. * u * t * t + t * t * t),
    ]
}

fn curve_tangent(a: Point, b: Point, t: f32) -> Point {
    let p0 = curve_at(a, b, (t - 0.01).max(0.));
    let p1 = curve_at(a, b, (t + 0.01).min(1.));
    let dx = p1[0] - p0[0];
    let dy = p1[1] - p0[1];
    let len = dx.hypot(dy).max(1e-4);
    [dx / len, dy / len]
}

fn stroke_flow_pulse(mut shape: Shape, a: Point, b: Point, head: f32, animated: bool) -> Shape {
    let dark = paida_ui::appearance::dark();
    if !animated {
        // Under Reduce Motion, render a crisp static directional arrow at midpoint.
        let tip = curve_at(a, b, 0.52);
        let [tx, ty] = curve_tangent(a, b, 0.52);
        let [nx, ny] = [-ty, tx];
        let back = [tip[0] - tx * 7., tip[1] - ty * 7.];
        let wing_l = [back[0] + nx * 4.5, back[1] + ny * 4.5];
        let wing_r = [back[0] - nx * 4.5, back[1] - ny * 4.5];
        return shape.stroke(vec![wing_l, tip, wing_r], 1.8, c(tone::BLUE));
    }
    // Draw a glowing directional energy comet sweeping smoothly from `a` -> `b`
    // (upstream -> downstream) so data flow direction is unmistakable.
    let tail_len = 0.20_f32;
    let steps = 8usize;
    for i in 0..steps {
        let f0 = i as f32 / steps as f32;
        let f1 = (i + 1) as f32 / steps as f32;
        let t0 = head - tail_len * (1. - f0);
        let t1 = head - tail_len * (1. - f1);
        if t1 <= 0. || t0 >= 1. {
            continue;
        }
        let s0 = t0.clamp(0., 1.);
        let s1 = t1.clamp(0., 1.);
        if (s1 - s0).abs() < 1e-4 {
            continue;
        }
        let pts = vec![
            curve_at(a, b, s0),
            curve_at(a, b, (s0 + s1) * 0.5),
            curve_at(a, b, s1),
        ];
        let glow_alpha = (f1 * f1) * if dark { 0.34 } else { 0.24 };
        shape = shape.stroke(pts.clone(), 5.8 * (0.45 + 0.55 * f1), c(tone::BLUE).alpha(glow_alpha));
        let core_col = if f1 > 0.65 {
            if dark { c(tone::SKY) } else { c(tone::BRAND) }
        } else {
            c(tone::LINK)
        };
        let core_alpha = (f1 * 0.95).clamp(0.08, 0.98);
        shape = shape.stroke(pts, 2.2 + 1.1 * f1, core_col.alpha(core_alpha));
    }
    // Crisp directional chevron & bright head tip at `head`.
    if (0.04..=0.98).contains(&head) {
        let tip = curve_at(a, b, head);
        let [tx, ty] = curve_tangent(a, b, head);
        let [nx, ny] = [-ty, tx];
        let back = [tip[0] - tx * 6.5, tip[1] - ty * 6.5];
        let wing_l = [back[0] + nx * 4., back[1] + ny * 4.];
        let wing_r = [back[0] - nx * 4., back[1] - ny * 4.];
        let head_col = if dark { c(tone::SKY) } else { c(tone::BLUE) };
        shape = shape.stroke(vec![wing_l, tip, wing_r], 1.9, head_col.alpha(0.95));
    }
    shape
}

fn stroke_link(shape: Shape, a: Point, b: Point, col: Color, width: f32) -> Shape {
    shape.stroke(curve_points(a, b), width, col)
}

impl Studio {
    pub(super) fn wire_drag(
        &mut self,
        id: Id,
        from_output: bool,
        anchor: Point,
        d: &mut Drag,
        tx: &mut Tx,
    ) {
        tx.instant();
        let p = [anchor[0] + d.dx, anchor[1] + d.dy];
        self.editor.wire = Some((id, from_output, p));
        if d.phase == Phase::Up {
            self.editor.wire = None;
            if d.cancelled() {
                return;
            }
            if let Some(other) = self.find_drop_node(p, Some(id)) {
                let (from, to) = if from_output {
                    (id, other)
                } else {
                    (other, id)
                };
                let connect = !self.session.board.inputs(to).contains(&from);
                let link = Link { from, to };
                self.edit(if connect {
                    Operation::Connect(link)
                } else {
                    Operation::Disconnect(link)
                });
            }
        }
    }

    pub(super) fn reconnect_drag(
        &mut self,
        old_from: Id,
        old_to: Id,
        end: WireEnd,
        anchor: Point,
        d: &mut Drag,
        tx: &mut Tx,
    ) {
        tx.instant();
        let p = [anchor[0] + d.dx, anchor[1] + d.dy];
        self.editor.reconnect = Some(ReconnectDrag {
            old_from,
            old_to,
            end,
            cursor: p,
        });
        if d.phase == Phase::Up {
            self.editor.reconnect = None;
            if d.cancelled() || d.dx.hypot(d.dy) < 2. {
                return;
            }
            let fixed = match end {
                WireEnd::From => old_to,
                WireEnd::To => old_from,
            };
            if let Some(target) = self.find_drop_node(p, Some(fixed)) {
                let (new_from, new_to) = match end {
                    WireEnd::From => (target, old_to),
                    WireEnd::To => (old_from, target),
                };
                self.edit(Operation::Reconnect(Reconnect {
                    old_from,
                    old_to,
                    new_from,
                    new_to,
                }));
                if self.session.board.has_link(new_from, new_to) {
                    self.editor.selected_link = Some((new_from, new_to));
                }
            } else {
                self.editor.selected_link = None;
                self.edit(Operation::Disconnect(Link {
                    from: old_from,
                    to: old_to,
                }));
            }
        }
    }

    fn find_drop_node(&self, screen_pt: Point, exclude: Option<Id>) -> Option<Id> {
        let at = self.session.board.view.world(screen_pt);
        let pad = 24. / self.session.board.view.zoom;
        self.session
            .board
            .in_rect([at[0] - pad, at[1] - pad], [at[0] + pad, at[1] + pad])
            .into_iter()
            .rev()
            .find(|id| Some(*id) != exclude)
    }
}

pub(super) fn draw_wires(
    s: &Studio,
    ids: &BTreeSet<Id>,
    w: f32,
    h: f32,
    mut page: El,
) -> El {
    let mut shape = Shape::new();
    let reconnecting = s.editor.reconnect;
    let active_link = s.editor.selected_link;
    let animated = !s.shell.reduce_motion();
    let phase = s.editor.wire_phase;
    for (a, b) in s.session.board.touching(ids) {
        if reconnecting.is_some_and(|r| r.old_from == a && r.old_to == b) {
            continue;
        }
        let is_picked = active_link == Some((a, b));
        let highlighted =
            is_picked || s.session.selected.contains(&a) || s.session.selected.contains(&b);
        let p_from = port_pos(s, a, true);
        let p_to = port_pos(s, b, false);
        shape = stroke_link(
            shape,
            p_from,
            p_to,
            if highlighted {
                c(tone::BLUE)
            } else {
                c(tone::CONNECTOR)
            },
            if is_picked {
                2.6
            } else if highlighted {
                1.85
            } else {
                1.55
            },
        );
        if highlighted {
            // Stagger dual pulses slightly on long wires for smooth continuous motion.
            shape = stroke_flow_pulse(shape, p_from, p_to, phase, animated);
            let span = (p_to[0] - p_from[0]).hypot(p_to[1] - p_from[1]);
            if animated && span > 260. {
                let second = (phase + 0.5) % 1.0;
                shape = stroke_flow_pulse(shape, p_from, p_to, second, true);
            }
        }
    }
    if let Some((id, from_output, p)) = s.editor.wire {
        let (start, end) = if from_output {
            (port_pos(s, id, true), p)
        } else {
            (p, port_pos(s, id, false))
        };
        shape = stroke_link(shape, start, end, c(tone::BLUE), 2.0);
    }
    if let Some(drag) = reconnecting {
        let (start, end) = match drag.end {
            WireEnd::From => (drag.cursor, port_pos(s, drag.old_to, false)),
            WireEnd::To => (port_pos(s, drag.old_from, true), drag.cursor),
        };
        shape = stroke_link(shape, start, end, c(tone::BLUE), 2.2);
    }
    page = page.child(canvas(shape).size(w, h).absolute(0., 0.));

    let port_cursor = if s.editor.right_pan.is_some() || s.editor.panning {
        Cursor::Grabbing
    } else {
        Cursor::Pointer
    };
    if let Some((a, b)) = active_link
        && reconnecting.is_none()
        && s.session.board.has_link(a, b)
        && s.session.board.get(a).is_some()
        && s.session.board.get(b).is_some()
    {
        let start = port_pos(s, a, true);
        let end = port_pos(s, b, false);
        let mid = curve_midpoint(start, end);
        let unlink_btn = controls::icon(
            "wire-unlink",
            "unlink",
            "断开连线 · Delete",
            false,
            move |s, _| {
                s.editor.selected_link = None;
                s.edit(Operation::Disconnect(Link { from: a, to: b }));
            },
        )
        .size(28., 28.)
        .radius(14.)
        .fill(c(tone::SURF))
        .border(1., c(tone::BLUE))
        .absolute(mid[0] - 14., mid[1] - 14.);
        page = page.child(unlink_btn);

        for (which, pos, key) in [
            (WireEnd::From, start, "wire-end-from"),
            (WireEnd::To, end, "wire-end-to"),
        ] {
            let handle = el()
                .key(key)
                .size(18., 18.)
                .absolute(pos[0] - 9., pos[1] - 9.)
                .center()
                .cursor(port_cursor)
                .label(if which == WireEnd::From {
                    "拖动重连起点"
                } else {
                    "拖动重连终点"
                })
                .child(
                    el().size(11., 11.)
                        .radius(5.5)
                        .fill(c(tone::BLUE))
                        .border(2., c(tone::CANVAS)),
                )
                .on_drag(move |s: &mut Studio, d, tx| s.reconnect_drag(a, b, which, pos, d, tx));
            page = page.child(handle);
        }
    }
    page
}

pub(super) fn draw_ports(s: &Studio, id: Id, selected: bool, mut page: El) -> El {
    let hovered = s.editor.hovered_node == Some(id);
    let wiring = s.editor.wire.is_some() || s.editor.reconnect.is_some();
    let show_port = selected || hovered || wiring;
    let active_port = selected || hovered;
    let port_cursor = if s.editor.right_pan.is_some() || s.editor.panning {
        Cursor::Grabbing
    } else {
        Cursor::Pointer
    };
    for output in [false, true] {
        // When a wire is selected, its reconnect handle owns this port's anchor.
        if s.editor
            .selected_link
            .is_some_and(|(from, to)| (output && from == id) || (!output && to == id))
        {
            continue;
        }
        let anchor = port_pos(s, id, output);
        let badge = el()
            .size(18., 18.)
            .radius(9.)
            .center()
            .fill(c(tone::SURF).alpha(if active_port { 0.98 } else { 0.88 }))
            .border(
                1.3,
                if active_port {
                    c(tone::BLUE)
                } else {
                    c(tone::EDGE_STRONG)
                },
            )
            .child(controls::glyph(
                "plus",
                10.,
                if active_port { tone::BLUE } else { tone::MUTED },
            ))
            .layer_opacity(if show_port { 1. } else { 0. });
        let port = el()
            .key(format!("port-{id}-{output}"))
            .size(22., 22.)
            .absolute(anchor[0] - 11., anchor[1] - 11.)
            .center()
            .cursor(port_cursor)
            .label(if output {
                "拖动引出连线"
            } else {
                "拖动连接输入"
            })
            .on_hover_change(move |s: &mut Studio, over, tx| {
                if over {
                    s.editor.hovered_node = Some(id);
                } else if s.editor.hovered_node == Some(id) {
                    s.editor.hovered_node = None;
                }
                tx.instant();
            })
            .on_drag(move |s: &mut Studio, d, tx| s.wire_drag(id, output, anchor, d, tx))
            .child(badge);
        page = page.child(port);
    }
    page
}
