use super::*;
use crate::canvas::{Id, Point, Viewport};
use paida_service::{
    Operation,
    operations::{Empty, Link, Many, Move},
};
use rune::{Drag, Pixels, PixelsWrap, PointerButton, Shape, canvas};
use std::collections::BTreeSet;

pub(super) struct Editor {
    drag: Option<Point>,
    marquee: Option<(Point, Point)>,
    pub wire: Option<(Id, Point)>,
    pub select_tool: bool,
    pub grid: [Pixels; 2],
    pub viewport: std::cell::Cell<Point>,
    initial_view: Option<Viewport>,
}
impl Editor {
    pub fn new() -> Self {
        Self {
            drag: None,
            marquee: None,
            wire: None,
            select_tool: false,
            grid: paida_ui::welcome::grid_tiles(),
            viewport: std::cell::Cell::new([1360., 850.]),
            initial_view: Some(Viewport::default()),
        }
    }
}
impl Studio {
    fn initial_layout(&mut self, w: f32, h: f32, tx: &mut Tx) {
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
    pub(super) fn after_edit(&mut self) {
        if self.deck.active().is_some_and(|t| {
            self.session
                .board
                .get(t.node)
                .is_none_or(|n| n.roll.clip(t.take).is_none())
        }) {
            self.deck.stop();
            self.reconcile()
        }
        self.draft = panel::Draft::new(&self.session.board, self.session.selected.first().copied());
    }
    pub fn undo(&mut self) {
        self.edit(Operation::Undo(Empty {}));
    }
    pub fn redo(&mut self) {
        self.edit(Operation::Redo(Empty {}));
    }
    pub fn delete_selection(&mut self) {
        if !self.session.selected.is_empty() {
            self.edit(Operation::Delete(Many {
                node_ids: self.session.selected.clone(),
            }));
        }
    }
    fn select(&mut self, id: Id, add: bool) {
        if add {
            if self.session.selected.contains(&id) {
                self.session.selected.retain(|v| *v != id);
            } else {
                self.session.selected.push(id);
            }
        } else if !self.session.selected.contains(&id) {
            self.session.selected = vec![id];
        }
    }
    pub(super) fn location(&self, id: Id) -> Point {
        let mut xy = self
            .session
            .board
            .view
            .screen(self.session.board.nodes[&id].pos);
        if let Some(d) = self.editor.drag
            && self.session.selected.contains(&id)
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
    pub(super) fn editor_key(&mut self, _e: &KeyEvent, _tx: &mut Tx) -> bool {
        false
    }
    pub(super) fn editor_blocking(&self) -> bool {
        false
    }
    pub(super) fn editor_poll(&mut self, _clock: f64, _reduce: bool, _tx: &mut Tx) -> bool {
        false
    }
    pub(super) fn editor_overlay(&self, _w: f32, _h: f32) -> Option<El> {
        None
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
                let z = self.session.board.view.zoom;
                self.edit(Operation::Move(Move {
                    node_ids: self.session.selected.clone(),
                    delta: [d.dx / z, d.dy / z],
                }));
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
                d.data_xy = self.session.board.view.offset;
                self.editor.wire = None;
                if (self.editor.select_tool || tx.mods().shift)
                    && tx.button() == PointerButton::Primary
                {
                    self.editor.marquee = Some(([d.x, d.y], [d.x, d.y]));
                }
            }
            _ => {
                if self.shell.enabled
                    && d.phase == Phase::Up
                    && !d.cancelled()
                    && d.dx.hypot(d.dy) < 3.
                    && tx.button() == PointerButton::Primary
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
            let at = self.session.board.view.world(p);
            let e = 18. / self.session.board.view.zoom;
            let target = self
                .session
                .board
                .in_rect([at[0] - e, at[1] - e], [at[0] + e, at[1] + e])
                .into_iter()
                .rev()
                .find(|i| *i != id);
            if let Some(b) = target {
                let connect = !self.session.board.inputs(b).contains(&id);
                let link = Link { from: id, to: b };
                self.edit(if connect {
                    Operation::Connect(link)
                } else {
                    Operation::Disconnect(link)
                });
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
    let eye = s.session.board.view;
    let mut gap = 18. * eye.zoom;
    while gap < 15. {
        gap *= 2.;
    }
    while gap > 30. {
        gap *= 0.5;
    }
    let dx = eye.offset[0].rem_euclid(gap);
    let dy = eye.offset[1].rem_euclid(gap);
    let mut page = el()
        // A retiring board stays visible, but has no interactive identity
        // until a successful hand-off or recovery of the previous session.
        .key(if s.project_transition_pending() {
            "retiring-surface"
        } else {
            "surface"
        })
        .absolute(0., 0.)
        .size(w, h)
        .fill(c(tone::CANVAS))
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
                s.session.board.view.pan([ev.dx, ev.dy]);
            } else {
                s.session
                    .board
                    .view
                    .zoom_at([ev.x, ev.y], (ev.dy * 0.003).clamp(-1., 1.).exp());
            }
            s.session.changed();
            s.release_outside_view();
            true
        })
        .on_magnify(|s: &mut Studio, ev, tx| {
            tx.instant();
            s.session.board.view.zoom_at([ev.x, ev.y], 1. + ev.delta);
            s.session.changed();
            s.release_outside_view();
            true
        })
        .child(
            el().key("background")
                .absolute(0., 0.)
                .size(w, h)
                .pixels_wrap(
                    &s.editor.grid[usize::from(paida_ui::appearance::dark())],
                    [dx, dy, gap, gap],
                    PixelsWrap::Repeat,
                )
                .layer_opacity(if s.board.nodes.is_empty() { 0.78 } else { 0.46 })
                .pointer_buttons([PointerButton::Middle])
                .on_secondary_press_local(|s: &mut Studio, p, tx| {
                    if s.shell.enabled {
                        s.open_popup([p.x, p.y], false);
                        tx.instant();
                    }
                })
                .on_drag(Studio::backdrop),
        );
    if s.shell.enabled && s.session.board.nodes.is_empty() && !s.shell.hide_intro() {
        page = page.child(super::shell::empty(s, w, h));
    }
    let mut ids: BTreeSet<_> = s
        .session
        .board
        .in_rect(eye.world([-32., -66.]), eye.world([w + 32., h + 62.]))
        .into_iter()
        .collect();
    if s.editor.drag.is_some() {
        ids.extend(s.session.selected.iter().copied());
    }
    if eye.zoom < 0.22 {
        let mut overview = Shape::new();
        for id in ids {
            let n = &s.session.board.nodes[&id];
            let [x, y] = s.location(id);
            let colour = if s.session.selected.contains(&id) {
                tone::BLUE
            } else {
                match n.kind {
                    Kind::Image => tone::GRID,
                    Kind::Video => tone::BLUE,
                    Kind::Text => tone::VIOLET,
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
        let size = s.session.board.nodes[&i].size;
        [
            p[0] + if output { eye.zoom * size[0] + 9. } else { -9. },
            p[1] + eye.zoom * size[1] * 0.5,
        ]
    };
    let mut wires = Shape::new();
    for (a, b) in s.session.board.touching(&ids) {
        let selected = s.session.selected.contains(&a) || s.session.selected.contains(&b);
        wires = link(
            wires,
            endpoint(a, true),
            endpoint(b, false),
            if selected {
                c(tone::BLUE)
            } else {
                c(tone::CONNECTOR)
            },
        );
    }
    if let Some((id, p)) = s.editor.wire {
        wires = link(wires, endpoint(id, true), p, c(tone::BLUE));
    }
    page = page.child(canvas(wires).size(w, h).absolute(0., 0.));
    let mut order = ids.into_iter().collect::<Vec<_>>();
    order.sort_by_key(|i| s.session.selected.contains(i));
    for id in order {
        let n = &s.session.board.nodes[&id];
        let [x, y] = s.location(id);
        let selected = s.session.selected.contains(&id);
        let (nw, nh) = (n.size[0] * eye.zoom, n.size[1] * eye.zoom);
        let main = n.roll.main();
        if selected {
            page = page.child(
                el().size(nw + 8., nh + 8.)
                    .absolute(x - 4., y - 4.)
                    .border(1.6, c(tone::BLUE))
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
        } else if let Some(scene) = lab::card(s, id, nw, nh) {
            scene
        } else if let Some(path) = &n.image {
            el().size(nw, nh)
                .radius(11.)
                .clip_rounded(11.)
                .key(format!("node-body-{id}"))
                .fill(c(tone::SLOT))
                .pixels_fit(
                    &s.still_card(id, path, n.size[0].max(360.)),
                    SurfaceFit::Fill,
                )
                .on_drag(move |s: &mut Studio, d, tx| s.drag_node(id, d, tx))
        } else {
            let card = el()
                .key(format!("node-body-{id}"))
                .size(nw, nh)
                .fill(c(tone::SURF))
                .clip_rounded(tone::radius::MENU)
                .radius(tone::radius::MENU)
                .border(1., c(tone::EDGE_SOFT))
                .on_drag(move |s: &mut Studio, d, tx| s.drag_node(id, d, tx));
            if !n.prompt.is_empty() {
                card.child(
                    label(&n.prompt, tone::font::CONTROL, tone::SECONDARY)
                        .max_w((nw - 28.).max(8.))
                        .wrap()
                        .absolute(14., 14.),
                )
            } else if nw > 125. && nh > 76. {
                let (drawing, title) = match n.kind {
                    Kind::Text => ("text", "写下想法"),
                    Kind::Image => ("image", "图片"),
                    Kind::Video => ("video", "视频"),
                };
                card.child(
                    rune::col()
                        .size(nw, nh)
                        .center()
                        .gap(tone::space::XS)
                        .child(controls::glyph(drawing, 26., tone::SUBTLE))
                        .child(label(title, tone::font::CAPTION, tone::MUTED)),
                )
            } else {
                card
            }
        };
        page = page.child(body.absolute(x, y));
        if n.camera().is_some() && nw > 126. {
            page = page.child(
                rune::row()
                    .gap(5.)
                    .items_center()
                    .center()
                    .size(75., 25.)
                    .absolute(x + 10., y + 10.)
                    .radius(12.)
                    .fill(c(tone::MEDIA).alpha(0.86))
                    .child(controls::glyph("pano", 16., tone::MEDIA_ACTIVE))
                    .child(label("360°", 12., tone::ON_MEDIA)),
            );
            if s.lab.in_card(id) && nw > 230. {
                page = page.child(
                    el().size(161., 25.)
                        .absolute(x + (nw - 161.) * 0.5, y + nh - 33.)
                        .center()
                        .radius(12.)
                        .fill(c(tone::MEDIA).alpha(0.79))
                        .child(label("拖动环视  ·  滚轮变焦", 12., tone::ON_MEDIA)),
                );
            }
        }
        if nw > 154. && s.session.jobs.waiting(id) {
            let generating = s
                .session
                .jobs
                .generating(id)
                .and_then(|task| s.session.jobs.receipt(task));
            let progress = generating
                .and_then(|r| r.percent)
                .map(|n| format!("生成中 {n}%"));
            page = page.child(
                rune::row()
                    .key(format!("working-{id}"))
                    .size(104., 27.)
                    .radius(13.5)
                    .absolute(x + 10., y + 10.)
                    .fill(c(tone::MEDIA).alpha(0.91))
                    .center()
                    .gap(6.)
                    .child(el().size(6., 6.).radius(3.).fill(c(tone::MEDIA_ACTIVE)))
                    .child(label(
                        if s.session
                            .jobs
                            .picture_task()
                            .is_some_and(|(_, source)| id == source)
                        {
                            "正在制作"
                        } else if generating.is_some() {
                            progress.as_deref().unwrap_or("正在生成")
                        } else {
                            "正在导入"
                        },
                        12.,
                        tone::ON_MEDIA,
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
                        label(
                            &n.title,
                            13.,
                            if selected {
                                tone::SECONDARY
                            } else {
                                tone::LESS
                            },
                        )
                        .truncate(),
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
                .child(el().size(9., 9.).radius(5.).fill(c(tone::CANVAS)).border(
                    1.5,
                    if selected {
                        c(tone::BLUE)
                    } else {
                        c(tone::EDGE_STRONG)
                    },
                ));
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
                .fill(c(tone::BLUE).alpha(0.09))
                .border(1., c(tone::BLUE).alpha(0.75))
                .radius(5.),
        );
    }
    page = super::panel::inspector(s, w, h, page);
    let page = super::controls::chrome(s, w, h, page);
    if s.session.jobs.picture_task().is_some() || s.lab.has_status() {
        page
    } else {
        super::panel::notice(s, w, h, page)
    }
}
