use super::*;
use crate::canvas::{Id, Node, Point, Viewport};
use rune::{Drag, Pixels, PixelsWrap, PointerButton, Shape, canvas};
use std::collections::BTreeSet;
pub(super) const MINT: u32 = 0x8ae8d1;

pub(super) enum Change {
    Move(Vec<(Id, Point)>),
    Restore(Vec<Node>, Vec<(Id, Id)>),
    Remove(Vec<Id>),
    Link(Id, Id, bool),
    Main(Id, u64),
    Image(Id, Option<PathBuf>),
}
pub(super) struct Editor {
    pub selected: Vec<Id>,
    drag: Option<Point>,
    marquee: Option<(Point, Point)>,
    pub wire: Option<(Id, Point)>,
    pub select_tool: bool,
    pub stack: Vec<Change>,
    pub future: Vec<Change>,
    pub grid: Pixels,
    pub viewport: std::cell::Cell<Point>,
    initial_view: Option<Viewport>,
    pub dirty: bool,
}
impl Editor {
    pub fn new() -> Self {
        let mut px = vec![0; 48 * 48 * 4];
        for y in 0..48 {
            for x in 0..48 {
                let dist = ((x as f32 - 23.5).powi(2) + (y as f32 - 23.5).powi(2)).sqrt();
                let d = (y * 48 + x) * 4;
                px[d..d + 4].copy_from_slice(&[
                    133,
                    145,
                    163,
                    (55. * (2.15 - dist).clamp(0., 1.)) as u8,
                ]);
            }
        }
        Self {
            selected: vec![3],
            drag: None,
            marquee: None,
            wire: None,
            select_tool: false,
            stack: vec![],
            future: vec![],
            grid: Pixels::from_rgba(48, 48, px),
            viewport: std::cell::Cell::new([1360., 850.]),
            initial_view: Some(Viewport::default()),
            dirty: false,
        }
    }
    pub fn record(&mut self, change: Change) {
        self.dirty = true;
        self.future.clear();
        self.stack.push(change);
        if self.stack.len() > 100 {
            self.stack.remove(0);
        }
    }
}
impl Studio {
    fn initial_layout(&mut self, w: f32, h: f32, tx: &mut Tx) {
        // Only the pristine example follows the initial window size. Never
        // refit after the user has edited the layout, panned or zoomed.
        if self.editor.initial_view != Some(self.board.view)
            || self.deck.active().is_some()
            || self.board.nodes.len() != 3
            || ![[100., 122.], [100., 430.], [503., 194.]]
                .into_iter()
                .enumerate()
                .all(|(i, pos)| self.board.get(i as u64 + 1).is_some_and(|n| n.pos == pos))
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
        self.board.view = eye;
        self.editor.initial_view = Some(eye);
        tx.instant();
    }
    pub(super) fn apply(&mut self, change: Change) -> Change {
        self.editor.dirty = true;
        match change {
            Change::Move(mut entries) => {
                for (id, point) in &mut entries {
                    if let Some(node) = self.board.get(*id) {
                        let mut moved = node.clone();
                        std::mem::swap(&mut moved.pos, point);
                        self.board.put(moved);
                    }
                }
                Change::Move(entries)
            }
            Change::Remove(ids) => {
                let wires = self
                    .board
                    .touching(&ids.iter().copied().collect())
                    .collect();
                if self.deck.active().is_some_and(|t| ids.contains(&t.node)) {
                    self.deck.stop();
                    self.reconcile();
                }
                let nodes = ids.iter().filter_map(|id| self.board.remove(*id)).collect();
                self.editor.selected.retain(|id| !ids.contains(id));
                Change::Restore(nodes, wires)
            }
            Change::Restore(nodes, wires) => {
                let mut ids = vec![];
                for node in nodes {
                    ids.push(node.id);
                    self.board.put(node);
                }
                for (a, b) in wires {
                    self.board.connect(a, b);
                }
                self.editor.selected = ids.clone();
                Change::Remove(ids)
            }
            Change::Link(a, b, on) => {
                if on {
                    self.board.connect(a, b);
                } else {
                    self.board.disconnect(a, b);
                }
                Change::Link(a, b, !on)
            }
            Change::Main(id, take) => {
                let old = self
                    .board
                    .nodes
                    .get_mut(&id)
                    .and_then(|v| {
                        let old = v.roll.main()?.id;
                        v.roll.choose(take);
                        Some(old)
                    })
                    .unwrap_or(take);
                self.deck.stop();
                self.reconcile();
                Change::Main(id, old)
            }
            Change::Image(id, mut image) => {
                if let Some(node) = self.board.nodes.get_mut(&id) {
                    std::mem::swap(&mut image, &mut node.image);
                }
                Change::Image(id, image)
            }
        }
    }
    pub fn undo(&mut self) {
        if let Some(c) = self.editor.stack.pop() {
            let inv = self.apply(c);
            self.editor.future.push(inv);
        }
    }
    pub fn redo(&mut self) {
        if let Some(c) = self.editor.future.pop() {
            let inv = self.apply(c);
            self.editor.stack.push(inv);
        }
    }
    pub fn delete_selection(&mut self) {
        if self.editor.selected.is_empty() {
            return;
        }
        let c = self.apply(Change::Remove(self.editor.selected.clone()));
        self.editor.record(c);
    }
    fn select(&mut self, id: Id, add: bool) {
        if add {
            if self.editor.selected.contains(&id) {
                self.editor.selected.retain(|v| *v != id);
            } else {
                self.editor.selected.push(id);
            }
        } else if !self.editor.selected.contains(&id) {
            self.editor.selected = vec![id];
        }
    }
    pub(super) fn location(&self, id: Id) -> Point {
        let mut xy = self.board.view.screen(self.board.nodes[&id].pos);
        if let Some(d) = self.editor.drag
            && self.editor.selected.contains(&id)
        {
            xy[0] += d[0];
            xy[1] += d[1];
        }
        xy
    }
    pub(super) fn drag_movie(&mut self, t: Target, d: &mut Drag, tx: &mut Tx) {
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
    pub(super) fn moving_nodes(&self) -> bool {
        self.editor.drag.is_some()
    }
    fn drag_node(&mut self, id: Id, d: &mut Drag, tx: &mut Tx) {
        #[cfg(feature = "verify")]
        if d.phase != Phase::Move {
            super::meter::gesture("node", d.phase == Phase::Up, tx);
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
                let old = self
                    .editor
                    .selected
                    .iter()
                    .map(|&i| (i, self.board.nodes[&i].pos))
                    .collect();
                self.board.move_by(&self.editor.selected, [d.dx, d.dy]);
                self.release_outside_view();
                self.editor.record(Change::Move(old));
            }
        }
    }
    fn backdrop(&mut self, d: &mut Drag, tx: &mut Tx) {
        #[cfg(feature = "verify")]
        if d.phase != Phase::Move {
            super::meter::gesture("canvas", d.phase == Phase::Up, tx);
        }
        tx.instant();
        match d.phase {
            Phase::Down => {
                d.data_xy = self.board.view.offset;
                self.editor.wire = None;
                if (self.editor.select_tool || tx.mods().shift)
                    && tx.button() == PointerButton::Primary
                {
                    self.editor.marquee = Some(([d.x, d.y], [d.x, d.y]));
                }
            }
            _ => {
                if let Some((a, _)) = self.editor.marquee {
                    let b = [d.x, d.y];
                    self.editor.marquee = Some((a, b));
                    let (lo, hi) = bounds(a, b);
                    self.editor.selected = self
                        .board
                        .in_rect(self.board.view.world(lo), self.board.view.world(hi));
                    if d.phase == Phase::Up {
                        self.editor.marquee = None;
                    }
                } else {
                    self.board.view.offset = d.data_xy;
                    if !d.cancelled() {
                        self.board.view.pan([d.dx, d.dy]);
                    }
                    self.release_outside_view();
                    if d.phase == Phase::Up {
                        self.editor.dirty = true;
                        if d.dx.abs() + d.dy.abs() < 2. {
                            self.editor.selected.clear();
                        }
                    }
                }
            }
        }
    }
    fn wire_drag(&mut self, id: Id, anchor: Point, d: &mut Drag, tx: &mut Tx) {
        tx.instant();
        let p = [anchor[0] + d.dx, anchor[1] + d.dy];
        self.editor.wire = Some((id, p));
        if d.phase == Phase::Up {
            self.editor.wire = None;
            if d.cancelled() {
                return;
            }
            let at = self.board.view.world(p);
            let e = 18. / self.board.view.zoom;
            let target = self
                .board
                .in_rect([at[0] - e, at[1] - e], [at[0] + e, at[1] + e])
                .into_iter()
                .rev()
                .find(|i| *i != id);
            if let Some(b) = target {
                if self.board.disconnect(id, b) {
                    self.editor.record(Change::Link(id, b, true));
                } else if self.board.connect(id, b) {
                    self.editor.record(Change::Link(id, b, false));
                }
            }
        }
    }
}
fn bounds(a: Point, b: Point) -> (Point, Point) {
    (
        [a[0].min(b[0]), a[1].min(b[1])],
        [a[0].max(b[0]), a[1].max(b[1])],
    )
}
fn link(shape: Shape, a: Point, b: Point, col: Color) -> Shape {
    if (a[1] - b[1]).abs() < 0.5 && a[0] < b[0] {
        return shape.stroke(vec![a, b], 1.55, col);
    }
    let bend = (0.51 * (b[0] - a[0]).abs()).clamp(45., 280.);
    let points: Vec<_> = (0..=22)
        .map(|i| {
            let t = i as f32 / 22.;
            let u = 1. - t;
            [
                a[0] * u * u * u
                    + 3. * u * u * t * (a[0] + bend)
                    + 3. * u * t * t * (b[0] - bend)
                    + b[0] * t * t * t,
                a[1] * (u * u * u + 3. * u * u * t) + b[1] * (3. * u * t * t + t * t * t),
            ]
        })
        .collect();
    shape.stroke(points, 1.55, col)
}

pub(super) fn draw(s: &Studio, w: f32, h: f32) -> El {
    s.editor.viewport.set([w, h]);
    let eye = s.board.view;
    let mut gap = 23. * eye.zoom;
    while gap < 15. {
        gap *= 2.;
    }
    while gap > 30. {
        gap *= 0.5;
    }
    let dx = eye.offset[0].rem_euclid(gap);
    let dy = eye.offset[1].rem_euclid(gap);
    let mut page = el()
        .key("surface")
        .absolute(0., 0.)
        .size(w, h)
        .fill(c(0x101113))
        .clip_rounded(0.)
        .on_layout_tx(|s: &mut Studio, [_, _, width, height], tx| {
            s.initial_layout(width, height, tx)
        })
        .on_drop_files(|s: &mut Studio, files, tx| {
            s.import_paths(None, files);
            tx.wake_after(Duration::from_millis(50));
        })
        .on_wheel(|s: &mut Studio, ev, tx| {
            tx.instant();
            if ev.precise && !ev.mods.ctrl && !ev.mods.cmd {
                s.board.view.pan([ev.dx, ev.dy]);
            } else {
                s.board
                    .view
                    .zoom_at([ev.x, ev.y], (ev.dy * 0.003).clamp(-1., 1.).exp());
            }
            s.editor.dirty = true;
            s.release_outside_view();
            true
        })
        .on_magnify(|s: &mut Studio, ev, tx| {
            tx.instant();
            s.board.view.zoom_at([ev.x, ev.y], 1. + ev.delta);
            s.editor.dirty = true;
            s.release_outside_view();
            true
        })
        .child(
            el().key("background")
                .absolute(0., 0.)
                .size(w, h)
                .pixels_wrap(&s.editor.grid, [dx, dy, gap, gap], PixelsWrap::Repeat)
                .pointer_buttons([PointerButton::Secondary, PointerButton::Middle])
                .on_drag(Studio::backdrop),
        );
    let mut ids: BTreeSet<_> = s
        .board
        .in_rect(eye.world([-32., -66.]), eye.world([w + 32., h + 62.]))
        .into_iter()
        .collect();
    if s.editor.drag.is_some() {
        ids.extend(s.editor.selected.iter().copied());
    }
    if eye.zoom < 0.22 {
        let mut overview = Shape::new();
        for id in ids {
            let n = &s.board.nodes[&id];
            let [x, y] = s.location(id);
            let colour = if s.editor.selected.contains(&id) {
                MINT
            } else {
                match n.kind {
                    Kind::Image => 0x55656f,
                    Kind::Video => 0x438b81,
                    Kind::Text => 0x666073,
                }
            };
            overview = overview.rect(
                [
                    x,
                    y,
                    (n.size[0] * eye.zoom).max(1.),
                    (n.size[1] * eye.zoom).max(1.),
                ],
                c(colour),
            );
        }
        page = page.child(canvas(overview).size(w, h).absolute(0., 0.));
        return super::controls::chrome(s, w, h, page);
    }
    let endpoint = |i, output: bool| {
        let p = s.location(i);
        let size = s.board.nodes[&i].size;
        [
            p[0] + if output { eye.zoom * size[0] + 9. } else { -9. },
            p[1] + eye.zoom * size[1] * 0.5,
        ]
    };
    let mut wires = Shape::new();
    for (a, b) in s.board.touching(&ids) {
        let selected = s.editor.selected.contains(&a) || s.editor.selected.contains(&b);
        wires = link(
            wires,
            endpoint(a, true),
            endpoint(b, false),
            if selected { c(0x548e8d) } else { c(0x3f464f) },
        );
    }
    if let Some((id, p)) = s.editor.wire {
        wires = link(wires, endpoint(id, true), p, c(MINT));
    }
    page = page.child(canvas(wires).size(w, h).absolute(0., 0.));
    let mut order = ids.into_iter().collect::<Vec<_>>();
    order.sort_by_key(|i| s.editor.selected.contains(i));
    for id in order {
        let n = &s.board.nodes[&id];
        let [x, y] = s.location(id);
        let selected = s.editor.selected.contains(&id);
        let (nw, nh) = (n.size[0] * eye.zoom, n.size[1] * eye.zoom);
        let main = n.roll.main();
        if selected {
            page = page.child(
                el().size(nw + 8., nh + 8.)
                    .absolute(x - 4., y - 4.)
                    .border(1.6, c(MINT))
                    .radius(16.),
            );
        }
        let body = if let Some(clip) = main {
            movie(
                s,
                Target {
                    node: id,
                    take: clip.id,
                },
                nw,
                nh,
                false,
            )
        } else if let Some(path) = &n.image {
            el().size(nw, nh)
                .radius(11.)
                .clip_rounded(11.)
                .key(format!("node-body-{id}"))
                .pixels_fit(&s.poster(path, n.size[0].max(360.)), SurfaceFit::Fill)
                .on_drag(move |s: &mut Studio, d, tx| s.drag_node(id, d, tx))
        } else {
            el().key(format!("node-body-{id}"))
                .size(nw, nh)
                .fill(c(0x1f2125))
                .radius(11.)
                .child(label(&n.prompt, 14., 0xe1e2e5).padding(14.))
                .on_drag(move |s: &mut Studio, d, tx| s.drag_node(id, d, tx))
        };
        page = page.child(body.absolute(x, y));
        if nw > 154. && s.jobs.waiting(id) {
            let generating = s.jobs.generation.as_ref().is_some_and(|(n, _)| *n == id);
            page = page.child(
                rune::row()
                    .key(format!("working-{id}"))
                    .size(104., 27.)
                    .radius(13.5)
                    .absolute(x + 10., y + 10.)
                    .fill(Color::srgba(0x111819e8))
                    .center()
                    .gap(6.)
                    .child(el().size(6., 6.).radius(3.).fill(c(MINT)))
                    .child(label(
                        if generating {
                            "本机生成中"
                        } else {
                            "正在导入"
                        },
                        12.,
                        0xe9faf5,
                    )),
            );
        }
        if nw > 100. {
            page = page.child(
                el().key(format!("handle-{id}"))
                    .absolute(x, y - 33.)
                    .size(nw, 30.)
                    .center_y()
                    .child(
                        label(&n.title, 13., if selected { 0xd8dfdd } else { 0x9b9fa7 }).truncate(),
                    )
                    .on_drag(move |s: &mut Studio, d, tx| s.drag_node(id, d, tx)),
            );
        }
        for output in [false, true] {
            let anchor = endpoint(id, output);
            let mut port = el()
                .key(format!("port-{id}-{output}"))
                .size(16., 16.)
                .absolute(anchor[0] - 8., anchor[1] - 8.)
                .center()
                .cursor(Cursor::Pointer)
                .child(
                    el().size(9., 9.)
                        .radius(5.)
                        .fill(c(0x121317))
                        .border(1.5, if selected { c(MINT) } else { c(0x657779) }),
                );
            if output {
                port = port.on_drag(move |s: &mut Studio, d, tx| s.wire_drag(id, anchor, d, tx));
            }
            page = page.child(port);
        }
    }
    if let Some((a, b)) = s.editor.marquee {
        let (lo, hi) = bounds(a, b);
        page = page.child(
            el().size(hi[0] - lo[0], hi[1] - lo[1])
                .absolute(lo[0], lo[1])
                .fill(c(MINT).alpha(0.09))
                .border(1., c(MINT).alpha(0.75))
                .radius(5.),
        );
    }
    page = super::panel::inspector(s, w, h, page);
    super::panel::notice(s, w, h, super::controls::chrome(s, w, h, page))
}
