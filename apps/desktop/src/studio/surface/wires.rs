use super::*;
use crate::canvas::{Id, Point};
use paida_service::{
    Operation,
    operations::{Link, Reconnect},
};
use paida_ui::tokens::drama;
use rune::{Color, Drag, Shape, canvas};

pub(super) const HIT_RADIUS: f32 = 7.;
const RETURN_BOUNDS: f32 = 180.;
const DRAG_THRESHOLD: f32 = 4.;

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

fn node_edge(s: &Studio, id: Id, output: bool) -> Point {
    let p = s.location(id);
    let zoom = s.session.board.view.zoom;
    let size = resize::size(s, id);
    [
        p[0] + if output { zoom * size[0] } else { 0. },
        p[1] + zoom * size[1] * 0.5,
    ]
}

fn port_scale(zoom: f32) -> f32 {
    (zoom * 1.65).clamp(0.6, 1.)
}

pub(super) fn port_pos(s: &Studio, id: Id, output: bool) -> Point {
    let [x, y] = node_edge(s, id, output);
    let offset = if s.drama_canvas() {
        let gutter = if s.board.nodes[&id].kind == Kind::Timeline {
            38.
        } else if s.board.nodes[&id].role() == crate::canvas::AssetRole::Script {
            22.
        } else {
            tone::space::XL
        };
        gutter * s.board.view.zoom.clamp(0.48, 1.1)
    } else {
        18. * port_scale(s.board.view.zoom)
    };
    [x + if output { offset } else { -offset }, y]
}

struct Edge {
    ids: (Id, Id),
    start: Point,
    end: Point,
    active: bool,
}

/// Share culling between paint, animation and both mouse buttons. Endpoints
/// outside the window do not imply the curve is outside the window.
fn visible_edge(s: &Studio, (a, b): (Id, Id), active: bool) -> Option<Edge> {
    if s.editor
        .reconnect
        .is_some_and(|r| r.old_from == a && r.old_to == b)
    {
        return None;
    }
    let [w, h] = s.editor.viewport.get();
    let start = node_edge(s, a, true);
    let end = node_edge(s, b, false);
    let pad = if end[0] < start[0] {
        RETURN_BOUNDS
    } else {
        HIT_RADIUS
    };
    if start[0].max(end[0]) < -pad
        || start[0].min(end[0]) > w + pad
        || start[1].max(end[1]) < -pad
        || start[1].min(end[1]) > h + pad
    {
        return None;
    }
    Some(Edge {
        ids: (a, b),
        start,
        end,
        active,
    })
}

fn visible_edges(s: &Studio) -> impl Iterator<Item = Edge> + '_ {
    let selected: std::collections::BTreeSet<_> = s.session.selected.iter().copied().collect();
    s.board.links().filter_map(move |(a, b)| {
        let active = s.editor.selected_link == Some((a, b))
            || selected.contains(&a)
            || selected.contains(&b);
        visible_edge(s, (a, b), active)
    })
}

/// Animation polling uses the board's forward and reverse indexes. It must
/// not walk the entire project for each tick of a single selected edge.
pub(super) fn animated_edge_visible(s: &Studio) -> bool {
    if s.editor.hide_wires || s.board.view.zoom < 0.05 {
        return false;
    }
    if let Some((a, b)) = s.editor.selected_link
        && s.board.has_link(a, b)
        && visible_edge(s, (a, b), true).is_some()
    {
        return true;
    }
    if s.session.selected.is_empty() {
        return false;
    }
    let ids = s.session.selected.iter().copied().collect();
    s.board
        .touching(&ids)
        .any(|edge| visible_edge(s, edge, true).is_some())
}

pub(super) fn curve_points(a: Point, b: Point) -> Vec<Point> {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    if dy.abs() < 0.5 && dx >= 0. {
        return vec![a, b];
    }
    let bend = if dx >= 0. {
        (dx * 0.52).max(8.).min(dx * 0.85)
    } else {
        (dx.abs() * 0.32 + dy.abs() * 0.25).clamp(40., 164.)
    };
    // Route a reverse link around the cards, including level nodes where a
    // symmetric cubic would otherwise double back through the source.
    let reverse = dx < 0. && dy.abs() < 140.;
    // The visible curve is measured in screen points. Use short polylines
    // around thumbnails and more detail on magnified arcs. Even subdivision
    // keeps the reconnect grip exactly at t = 0.5 at every zoom.
    let span = dx.abs().max(dy.abs()).max(bend);
    let minimum = if reverse { 32. } else { 8. };
    let segments = 2 * span.sqrt().ceil().clamp(minimum, 64.) as usize;
    (0..=segments)
        .map(|i| {
            let t = i as f32 / segments as f32;
            let u = 1. - t;
            let weight = t * t * (1. + 2. * u);
            let bow = if reverse {
                let side = 4. * u * t;
                side * side * (140. - dy.abs())
            } else {
                0.
            };
            [
                a[0] + dx * weight + 3. * bend * t * u * (u - t),
                a[1] + dy * weight + bow,
            ]
        })
        .collect()
}

pub(super) fn curve_midpoint(a: Point, b: Point) -> Point {
    let pts = curve_points(a, b);
    if pts.len() == 2 {
        return [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
    }
    pts[pts.len() / 2]
}

fn interpolate(a: Point, b: Point, t: f32) -> Point {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn distance(a: Point, b: Point) -> f32 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

pub(super) fn hit_test_wire(s: &Studio, p: Point) -> Option<(Id, Id)> {
    hit_test(s, p, None)
}

fn hit_test(s: &Studio, p: Point, over: Option<Id>) -> Option<(Id, Id)> {
    if s.editor.hide_wires {
        return None;
    }
    let mut best = None;
    // Over a card, reserve only the center of the foreground stroke. The
    // wider background target should not steal a card drag or movie click.
    let mut min_d = if over.is_some() { 3. } else { HIT_RADIUS };
    for edge in visible_edges(s) {
        if over.is_some_and(|id| !edge.active || id == edge.ids.0 || id == edge.ids.1) {
            continue;
        }
        // In a dense graph most visible links are far from the pointer.
        // A forward cubic lies between its endpoints. Backward curves can
        // loop outside that box, so retain their complete return envelope.
        let [a, b] = [edge.start, edge.end];
        let pad = if b[0] < a[0] { RETURN_BOUNDS } else { min_d };
        if p[0] < a[0].min(b[0]) - pad
            || p[0] > a[0].max(b[0]) + pad
            || p[1] < a[1].min(b[1]) - pad
            || p[1] > a[1].max(b[1]) + pad
        {
            continue;
        }
        let points = curve_points(a, b);
        for seg in points.windows(2) {
            let [a, b] = [seg[0], seg[1]];
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            let t =
                ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy).max(f32::EPSILON);
            let d = distance(p, interpolate(a, b, t.clamp(0., 1.)));
            if d <= min_d {
                min_d = d;
                best = Some(edge.ids);
            }
        }
    }
    best
}

/// A short, soft glint travels at uniform distance along the *drawn* line.
/// Sampling by Bézier parameter makes steep sections visibly accelerate.
fn flow(mut shape: Shape, pts: &[Point], phase: f32, width: f32) -> Shape {
    let length = pts.windows(2).map(|v| distance(v[0], v[1])).sum::<f32>();
    if length < 3. {
        return shape;
    }
    let half = (length * 0.14).clamp(6., 46.).min(length * 0.45);
    let head = phase * (length + half * 2.) - half;
    let from = (head - half).max(0.);
    let to = (head + half).min(length);
    let mut walked = 0.;
    for pair in pts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let span = distance(a, b);
        let lo = from.max(walked);
        let hi = to.min(walked + span);
        if hi > lo {
            let steps = ((hi - lo) / (half * 0.25)).ceil() as usize;
            let mut start = interpolate(a, b, (lo - walked) / span);
            for i in 1..=steps {
                let d = lo + (hi - lo) * i as f32 / steps as f32;
                let end = interpolate(a, b, (d - walked) / span);
                let k = ((d - head) / half).abs().min(1.);
                let light = 1. - k * k;
                let ink = c(tone::WIRE_GLEAM.mix(tone::BLUE, k));
                shape = shape
                    .stroke(vec![start, end], width * 3.8, ink.alpha(0.17 * light))
                    .stroke(vec![start, end], width * 1.45, ink.alpha(0.94 * light));
                start = end;
            }
        }
        walked += span;
        if walked >= to {
            break;
        }
    }
    shape
}

fn stroke_link(shape: Shape, a: Point, b: Point, col: Color, width: f32) -> Shape {
    shape.stroke(curve_points(a, b), width, col)
}

impl Studio {
    fn open_port(&mut self, id: Id, output: bool, anchor: Point, tx: &mut Tx) {
        if !self.shell.enabled || self.editor.hide_wires || self.board.get(id).is_none() {
            return;
        }
        if output && self.board.nodes[&id].kind == Kind::Timeline {
            return;
        }
        tx.blur();
        if output {
            self.downstream_menu(id, anchor, false);
        } else {
            self.sync_text();
            self.editor.selected_link = None;
            self.session.selected = vec![id];
            self.after_edit();
            self.draft.close_popover();
            self.draft
                .toggle_popover(super::super::panel::NodePopover::InputPort);
        }
        tx.instant();
    }

    pub(in crate::studio) fn pick_crossing_wire(&mut self, id: Id, p: Point) -> Option<(Id, Id)> {
        if self.editor.selected_link.is_none() && self.session.selected.is_empty() {
            return None;
        }
        let edge = hit_test(self, p, Some(id))?;
        self.editor.selected_link = Some(edge);
        self.session.selected.clear();
        self.sync_text();
        Some(edge)
    }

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
            if d.cancelled() || self.editor.hide_wires || self.board.get(id).is_none() {
                return;
            }
            if d.dx.hypot(d.dy) < DRAG_THRESHOLD {
                self.open_port(id, from_output, anchor, tx);
                return;
            }
            if let Some(other) = self.find_drop_node(p, id) {
                let (from, to) = if from_output {
                    (id, other)
                } else {
                    (other, id)
                };
                if self.board.nodes[&from].kind == Kind::Timeline {
                    self.session.jobs.note("多轨剪辑器只接收视频和音频");
                    return;
                }
                let connect = !self.session.board.inputs(to).contains(&from);
                let link = Link { from, to };
                self.edit(if connect {
                    Operation::Connect(link)
                } else {
                    Operation::Disconnect(link)
                });
            } else if from_output && self.shell.enabled {
                let [w, h] = self.editor.viewport.get();
                if (self.shell.left(w)..w).contains(&p[0])
                    && (tone::metrics::TITLE_BAR..h).contains(&p[1])
                    && !near_card(self, id, p)
                {
                    self.downstream_menu(id, p, true);
                }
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
            if d.cancelled() || d.dx.hypot(d.dy) < DRAG_THRESHOLD || self.editor.hide_wires {
                return;
            }
            let fixed = match end {
                WireEnd::From => old_to,
                WireEnd::To => old_from,
            };
            if let Some(target) = self.find_drop_node(p, fixed) {
                let (new_from, new_to) = match end {
                    WireEnd::From => (target, old_to),
                    WireEnd::To => (old_from, target),
                };
                if self.board.nodes[&new_from].kind == Kind::Timeline {
                    self.session.jobs.note("多轨剪辑器只接收视频和音频");
                    return;
                }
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

    pub(super) fn find_drop_node(&self, screen_pt: Point, exclude: Id) -> Option<Id> {
        let view = self.board.view;
        let [x, y] = view.world(screen_pt);
        let pad = if self.drama_canvas() {
            41. * view.zoom.clamp(0.48, 1.1)
        } else {
            24. * port_scale(view.zoom)
        } / view.zoom;
        // At overview scale several cards can share one port's hit region.
        // Prefer the nearest card, using paint order only for overlapping cards.
        self.board
            .in_rect([x - pad, y - pad], [x + pad, y + pad])
            .into_iter()
            .filter(|&id| id != exclude)
            .filter_map(|id| {
                let node = &self.board.nodes[&id];
                let [l, t] = node.pos;
                let dx = x - x.clamp(l, l + node.size[0]);
                let dy = y - y.clamp(t, t + node.size[1]);
                let d = dx.hypot(dy);
                (d <= pad).then_some((d, self.session.selected.contains(&id), id))
            })
            .min_by(|a, b| {
                a.0.total_cmp(&b.0)
                    .then_with(|| b.1.cmp(&a.1))
                    .then_with(|| b.2.cmp(&a.2))
            })
            .map(|(_, _, id)| id)
    }
}

/// Paint quiet lines behind the nodes. Keep the active paths on a separate
/// layer so they can be followed across a crowded board.
pub(super) fn wire_layers(s: &Studio, w: f32, h: f32) -> (El, El) {
    let mut quiet = Shape::new();
    let mut active = Shape::new();
    let animated = !s.shell.reduce_motion() && !s.snapshot && s.board.view.zoom >= 0.05;
    let scale = (s.board.view.zoom * 1.6).clamp(0.62, 1.);
    let width = 1.05 * scale;
    if !s.editor.hide_wires {
        for edge in visible_edges(s) {
            let pts = curve_points(edge.start, edge.end);
            if edge.active {
                let picked = s.editor.selected_link == Some(edge.ids);
                let stroke = if picked { 1.8 } else { 1.32 } * scale;
                if animated {
                    active = active.stroke(pts.clone(), stroke, c(tone::WIRE_FLOW));
                    active = flow(active, &pts, s.editor.wire_phase, stroke);
                } else {
                    active = active.stroke(pts, stroke, c(tone::WIRE_FLOW));
                }
            } else {
                let hovered = s
                    .editor
                    .hovered_node
                    .is_some_and(|id| id == edge.ids.0 || id == edge.ids.1);
                let ink = c(tone::WIRE).alpha(if hovered { 0.86 } else { 0.45 });
                quiet = quiet.stroke(pts, width, ink);
            }
        }
    }
    if let Some((id, from_output, p)) = s.editor.wire.or_else(|| s.wire_preview())
        && !s.editor.hide_wires
        && s.board.get(id).is_some()
    {
        let (start, end) = if from_output {
            (port_pos(s, id, true), p)
        } else {
            (p, port_pos(s, id, false))
        };
        active = stroke_link(active, start, end, c(tone::WIRE_FLOW), 1.5);
    }
    if let Some(drag) = s.editor.reconnect
        && s.board.has_link(drag.old_from, drag.old_to)
    {
        let (start, end) = match drag.end {
            WireEnd::From => (drag.cursor, port_pos(s, drag.old_to, false)),
            WireEnd::To => (port_pos(s, drag.old_from, true), drag.cursor),
        };
        active = stroke_link(active, start, end, c(tone::WIRE_FLOW), 1.5);
    }
    (
        canvas(quiet).key("wires").size(w, h).absolute(0., 0.),
        canvas(active)
            .key("active-wires")
            .size(w, h)
            .absolute(0., 0.),
    )
}

pub(super) fn wire_handles(s: &Studio, mut page: El) -> El {
    if s.editor.hide_wires {
        return page;
    }
    let reconnecting = s.editor.reconnect;
    let active_link = s.editor.selected_link;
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
        let mid = curve_midpoint(node_edge(s, a, true), node_edge(s, b, false));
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

fn near_card(s: &Studio, id: Id, [x, y]: Point) -> bool {
    let [l, t] = s.location(id);
    let [w, h] = s.board.nodes[&id].size;
    let z = s.board.view.zoom;
    let margin = if s.board.nodes[&id].kind == Kind::Timeline {
        46.
    } else {
        36.
    } * port_scale(z);
    (l - margin..=l + w * z + margin).contains(&x) && (t - margin..=t + h * z + margin).contains(&y)
}

pub(super) fn draw_ports(s: &Studio, id: Id, selected: bool, mut page: El) -> El {
    if s.editor.resize.is_some() {
        return page;
    }
    let hovered = s.editor.hovered_node == Some(id);
    let wiring = s.editor.wire.is_some() || s.editor.reconnect.is_some();
    let z = s.board.view.zoom;
    let near_drag = if let Some((source, _, cursor)) = s.editor.wire {
        source == id || near_card(s, id, cursor)
    } else {
        s.editor
            .reconnect
            .is_some_and(|r| near_card(s, id, r.cursor))
    };
    let show_port = selected || hovered || near_drag;
    let drama = s.drama_canvas();
    if s.editor.hide_wires || (!show_port && (drama || z < 0.4)) || z < 0.06 {
        return page;
    }
    let scale = if drama {
        z.clamp(0.48, 1.1)
    } else {
        port_scale(z)
    };
    let diameter = if drama { tone::space::XL } else { 18. } * scale;
    let hit = if drama && s.board.nodes[&id].kind == Kind::Timeline {
        diameter + 8.
    } else if drama {
        diameter * 2.
    } else {
        (diameter + 8.).min(36. * scale)
    };
    let port_cursor = if s.editor.right_pan.is_some() || s.editor.panning {
        Cursor::Grabbing
    } else {
        Cursor::Pointer
    };
    for output in [false, true] {
        if output && s.board.nodes[&id].kind == Kind::Timeline {
            continue;
        }
        // When a wire is selected, its reconnect handle owns this port's anchor.
        if s.editor
            .selected_link
            .is_some_and(|(from, to)| (output && from == id) || (!output && to == id))
        {
            continue;
        }
        let anchor = port_pos(s, id, output);
        let badge = el()
            .size(diameter, diameter)
            .radius(diameter * 0.5)
            .center()
            .fill(c(if drama {
                drama::CANVAS
            } else {
                tone::CANVAS_PORT
            }))
            .border(
                scale,
                c(if wiring {
                    tone::WIRE_FLOW
                } else if drama {
                    drama::CARD_EDGE
                } else {
                    tone::SUBTLE
                }),
            )
            .child(paida_ui::glyph::scaled(
                "plus",
                if drama { tone::font::LEAD } else { 11. } * scale,
                if wiring {
                    tone::WIRE_FLOW
                } else if drama {
                    drama::INK
                } else {
                    tone::LESS
                },
            ))
            .layer_opacity(if show_port { 1. } else { 0. });
        let key = format!("port-{id}-{output}");
        let label = if s.board.nodes[&id].kind == Kind::Timeline {
            "拖入或选择视频、音频"
        } else if output {
            "拖动连线或点击创建下游节点"
        } else {
            "拖动连线或点击选择输入参考"
        };
        let port = el()
            .key(key.clone())
            .size(hit, hit)
            .absolute(anchor[0] - hit * 0.5, anchor[1] - hit * 0.5)
            .center()
            .cursor(port_cursor)
            .button_role()
            .focusable(selected)
            .radius(hit * 0.5)
            .hover(c(tone::ROW.hover).alpha(if drama { 0.44 } else { 1. }))
            .press(c(tone::ROW.pressed).alpha(if drama { 0.68 } else { 1. }))
            .label(label)
            .help(label)
            .on_press(move |s: &mut Studio, tx: &mut Tx| s.open_port(id, output, anchor, tx))
            .on_hover_change(move |s: &mut Studio, over, tx| {
                if drama {
                    paida_ui::Window::hints(s).enter(&key, label, over);
                    tx.wake_after(std::time::Duration::ZERO);
                }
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
