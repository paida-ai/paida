//! A single projection for paint, hit-testing, panning, zoom and insertion.
//! No implicit fit-to-content after editing or navigating an open board.
use super::*;
use graph::GROUPS;
use rune::{Drag, Phase, PointerButton};

#[derive(Clone, Copy)]
pub struct Eye {
    pub origin: [f32; 2],
    pub z: f32,
    pub centre: [f32; 2],
    pub size: [f32; 2],
}
impl Eye {
    pub fn new(s: &Desk, w: f32, h: f32, plain: bool) -> Self {
        let centre = [w / 2. + if plain { 14. } else { 0. }, h / 2.];
        let [x, y, ww, hh] = s
            .state()
            .frame
            .or_else(|| s.board().bounds(None))
            .unwrap_or([0.; 4]);
        let base = if ww == 0. || hh == 0. {
            1.
        } else {
            ((w - if plain { 176. } else { 105. }) / ww)
                .min((h - 235.) / hh)
                .clamp(0.05, 1.)
        };
        let z = (base * s.state().zoom).clamp(0.05, 4.);
        let [px, py] = s.state().pan;
        Self {
            origin: [
                centre[0] + px - z * (x + ww / 2.),
                centre[1] + py - z * (y + hh / 2.),
            ],
            z,
            centre,
            size: [w, h],
        }
    }
    pub fn map(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        [x * self.z + self.origin[0], y * self.z + self.origin[1]]
    }
    pub fn world(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        [(x - self.origin[0]) / self.z, (y - self.origin[1]) / self.z]
    }
    pub fn point(self, p: [f32; 2], plain: bool) -> [f32; 2] {
        [p[0] - if plain { 0. } else { work::RAIL }, p[1] - BAR]
    }
    pub fn endpoint(self, n: &graph::Node, out: bool) -> [f32; 2] {
        let [x, y] = self.map(n.pos);
        [
            x + if out { n.width * self.z + 11. } else { -11. },
            y + n.height() * self.z / 2.,
        ]
    }
    pub fn hit(self, b: &graph::Board, p: [f32; 2], except: usize) -> Option<usize> {
        let [x, y] = self.world(p);
        let reach = 20. / self.z;
        b.nodes.iter().enumerate().rev().find_map(|(i, n)| {
            (i != except
                && !n.hidden
                && x > n.pos[0] - reach
                && x < n.pos[0] + n.width + reach
                && y > n.pos[1] - reach
                && y < n.pos[1] + n.height() + reach)
                .then_some(i)
        })
    }
}
impl Desk {
    pub fn current_eye(&self) -> Eye {
        let [w, h] = self.window.get();
        let plain = matches!(self.tabs.active, Page::Canvas(_));
        let (inner, _, _) = work::widths(self, w, plain);
        Eye::new(self, inner, h - BAR, plain)
    }
    pub fn reveal(&mut self, i: usize) {
        let eye = self.current_eye();
        let n = &self.board().nodes[i];
        let pixel = eye.map(n.centre());
        if pixel[0] < 80.
            || pixel[1] < 100.
            || pixel[0] > eye.size[0] - 32.
            || pixel[1] > eye.size[1] - 55.
        {
            self.freeze();
            self.active().pan[0] += eye.centre[0] - pixel[0];
            self.active().pan[1] += eye.centre[1] - pixel[1];
        }
    }
    fn background(&mut self, eye: Eye, d: &mut Drag, tx: &mut Tx) {
        tx.instant();
        let cur = [d.x, d.y];
        if d.phase == Phase::Down {
            d.data_xy = self.state().pan;
            d.data = if self.space || self.stage_ui().hand || tx.button() == PointerButton::Middle {
                1.
            } else {
                0.
            };
            if self.stage_ui().source.is_none() {
                self.edit_ui().placement = None;
            }
            return;
        }
        if d.cancelled() {
            if d.data == 1. {
                self.active().pan = d.data_xy
            }
            self.edit_ui().rubber = None;
            return;
        }
        let dist = d.dx.hypot(d.dy);
        if d.phase == Phase::Up && dist < 4. && self.stage_ui().rubber.is_none() {
            if self.stage_ui().source.is_some() {
                self.new_at(eye, cur);
                return;
            }
            self.clear_selection();
            if d.clicks == 2 && !self.space {
                self.new_at(eye, cur)
            }
            return;
        }
        if dist < 4. && d.phase == Phase::Move {
            return;
        }
        if d.data == 1. {
            self.tap_media = false;
            if !self.board().is_empty() {
                self.freeze();
                self.active().pan = [d.data_xy[0] + d.dx, d.data_xy[1] + d.dy];
            }
            return;
        }
        if self.board().is_empty() {
            return;
        }
        let a = [d.start_x, d.start_y];
        let p = eye.world(a);
        let q = eye.world(cur);
        let (x, y) = (p[0].min(q[0]), p[1].min(q[1]));
        let (r, b) = (p[0].max(q[0]), p[1].max(q[1]));
        self.edit_ui().rubber = Some((a, cur));
        let mut ids = self
            .board()
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(k, n)| {
                (!n.hidden
                    && n.pos[0] <= r
                    && n.pos[1] <= b
                    && n.pos[0] + n.width >= x
                    && n.pos[1] + n.height() >= y)
                    .then_some(k)
            })
            .collect::<Vec<_>>();
        if d.phase == Phase::Up {
            self.edit_ui().rubber = None;
            if tx.mods().shift {
                for i in self.selected_nodes() {
                    if !ids.contains(&i) {
                        ids.push(i)
                    }
                }
            }
            self.set_selection(ids);
        }
    }
    pub fn wire_drag(&mut self, eye: Eye, i: usize, d: &mut Drag, tx: &mut Tx) {
        tx.instant();
        if d.cancelled() {
            self.cancel_board_action();
            return;
        }
        let base = eye.endpoint(&self.board().nodes[i], true);
        let p = [base[0] + d.dx, base[1] + d.dy];
        match d.phase {
            Phase::Down => {
                if self.stage_ui().source == Some(i) {
                    d.data = 1.;
                }
                self.edit_ui().source = Some(i);
                self.edit_ui().wire = Some(base);
            }
            Phase::Move => self.edit_ui().wire = Some(p),
            Phase::Up => {
                if d.dx.hypot(d.dy) < 4. {
                    if d.data == 1. {
                        self.edit_ui().source = None;
                    }
                    self.edit_ui().wire = None;
                } else if let Some(to) = eye.hit(self.board(), p, i) {
                    self.link(i, to);
                } else if p[0] > 0. && p[1] > 0. && p[0] < eye.size[0] && p[1] < eye.size[1] {
                    self.edit_ui().wire = Some(p);
                    self.new_at(eye, p);
                } else {
                    self.cancel_board_action();
                }
            }
        }
    }
}
fn curve(path: Shape, a: [f32; 2], b: [f32; 2], colour: Color) -> Shape {
    let bend = ((b[0] - a[0]).abs() * 0.52).max(25.);
    let points = (0..=34)
        .map(|i| {
            let t = i as f32 / 34.;
            let u = 1. - t;
            [
                a[0] * u * u * u
                    + 3. * u * u * t * (a[0] + bend)
                    + 3. * u * t * t * (b[0] - bend)
                    + b[0] * t * t * t,
                a[1] * u * u * (1. + 2. * t) + b[1] * t * t * (1. + 2. * u),
            ]
        })
        .collect::<Vec<_>>();
    path.stroke(points, 1.05, colour)
}

pub fn view(s: &Desk, w: f32, h: f32, plain: bool) -> El {
    let fb = s.light_canvas && plain;
    let back = if fb { 0xf2f2f4 } else { 0x0f0f0f };
    let eye = Eye::new(s, w, h, plain);
    let [cx, cy] = eye.centre;
    let blank = s.board().is_empty();
    let ui = s.stage_ui();
    let mut world = el()
        .size(w, h)
        .fill(c(back))
        .clip_rounded(0.)
        .key(format!("board-space-{}", s.board_id()));
    let gap = if blank {
        if plain { 18. } else { 11. }
    } else {
        (18. * eye.z).clamp(10., 40.)
    };
    let [px, py] = s.state().pan;
    world = world.child(
        box_at(0., 0., w, h)
            .pixels_wrap(
                &s.pics.grid,
                [
                    px.rem_euclid(gap) - gap * 0.5,
                    py.rem_euclid(gap) - gap * 0.5,
                    gap,
                    gap,
                ],
                rune::PixelsWrap::Repeat,
            )
            .layer_opacity(if blank { 0.78 } else { 0.43 })
            .key("fine-grid"),
    );
    let mut background = box_at(0., 0., w, h)
        .key("drag-board")
        .pointer_buttons([PointerButton::Middle])
        .on_secondary_press_local(move |s: &mut Desk, p, tx| {
            s.clear_selection();
            s.cancel_board_action();
            s.popup(popover::Panel::Empty, [p.x, p.y]);
            s.edit_ui().placement = Some(eye.world([p.x, p.y]));
            tx.instant()
        })
        .on_drag(move |s: &mut Desk, d, tx| s.background(eye, d, tx));
    if s.space || ui.hand {
        background = background.cursor(Cursor::Grab)
    }
    world = world
        .on_wheel(move |s: &mut Desk, e, tx| {
            if blank || s.stage_ui().menu.is_some() {
                return false;
            }
            s.freeze();
            if e.precise && !e.mods.ctrl && !e.mods.cmd {
                s.active().pan[0] += e.dx;
                s.active().pan[1] += e.dy;
            } else {
                s.zoom((e.dy * 0.0035).clamp(-1., 1.).exp(), e.x - cx, e.y - cy)
            }
            tx.instant();
            true
        })
        .on_magnify(move |s: &mut Desk, e, tx| {
            if blank {
                return false;
            }
            s.zoom(1. + e.delta, e.x - cx, e.y - cy);
            tx.instant();
            true
        })
        .child(background);
    if blank && ui.ghost.is_none() && ui.menu.is_none() && s.dialog != Dialog::Templates {
        world = world.child(start::view(s, eye, plain, fb));
    }
    let sel = s.state().selected;
    for (i, title) in GROUPS.iter().enumerate() {
        let Some([x, y, ww, hh]) = s.board().bounds(Some(i)) else {
            continue;
        };
        let [xx, yy] = eye.map([x, y]);
        let z = eye.z;
        let left = xx - 13. * z;
        let top = yy - 34. * z;
        world = world.child(
            box_at(left, top, (ww + 26.) * z, (hh + 49.) * z)
                .key(format!("group-frame-{i}"))
                .fill(c(if fb { 0x333340 } else { 0xc1c1ca }).alpha(if fb { 0.035 } else { 0.043 }))
                .border(1., c(if fb { 0xd7d7d9 } else { 0x232325 }))
                .radius(3.),
        );
        let ht = if plain { 22. } else { 19. };
        let label = el()
            .key(format!("group-{i}"))
            .role("button")
            .label(*title)
            .fill(c(if fb { INK } else { 0x202023 }))
            .hover(c(if fb { 0xe0e0e0 } else { 0x343438 }))
            .radius(5.)
            .size(26. + title.chars().count() as f32 * 11.6, ht)
            .child(icon("group", 13., if fb { BLACK } else { INK }).absolute(4., (ht - 13.) * 0.5))
            .child(txt(
                *title,
                11.,
                if fb { BLACK } else { INK },
                21.,
                (ht - 16.) * 0.5,
            ))
            .on_drag(move |s: &mut Desk, d, tx| s.graph_drag(eye, i, true, d, tx));
        world = world.child(label.cursor(Cursor::Grab).absolute(left, top - ht - 5.));
    }

    let mut wires = Shape::new();
    let set = s.selected_nodes();
    if !ui.hide_edges {
        for &(a, b) in &s.board().wires {
            let aa = &s.board().nodes[a];
            let bb = &s.board().nodes[b];
            if aa.hidden || bb.hidden {
                continue;
            }
            let tint = if set.contains(&a) || set.contains(&b) {
                c(BLUE).alpha(0.88)
            } else {
                c(if fb { 0x85868a } else { 0x777779 }).alpha(0.45)
            };
            let [mut ax, ay] = eye.endpoint(aa, true);
            let [mut bx, by] = eye.endpoint(bb, false);
            ax -= 7.;
            bx += 7.;
            wires = curve(wires, [ax, ay], [bx, by], tint);
        }
    }
    if let Some(i) = ui.source
        && let Some(end) = ui.wire
        && s.board().alive(i)
    {
        wires = curve(wires, eye.endpoint(&s.board().nodes[i], true), end, c(BLUE))
    }
    world = world.child(canvas(wires).key("wires").size(w, h).absolute(0., 0.));
    for (i, n) in s.board().nodes.iter().enumerate() {
        if n.hidden || sel == Some(i) {
            continue;
        }
        let [x, y] = eye.map(n.pos);
        if x > w + 35. || y > h + 30. || x + n.width * eye.z < -32. || y + n.height() * eye.z < -18.
        {
            continue;
        }
        world = world.child(nodes::card(s, eye, i, n, fb, set.contains(&i)));
    }
    if let Some(i) = sel
        && s.board().alive(i)
    {
        let n = &s.board().nodes[i];
        world = world.child(nodes::card(s, eye, i, n, fb, true));
        if !ui.drag
            && ui.rubber.is_none()
            && ui.source.is_none()
            && (ui.menu.is_none()
                || ui.menu.is_some_and(|m| {
                    matches!(
                        m.panel,
                        popover::Panel::Provider
                            | popover::Panel::Options
                            | popover::Panel::Reference
                    )
                }))
            && s.dialog == Dialog::None
        {
            world = composer::over(s, world, eye, i, n, fb);
        }
    }
    if let Some(([x, y], [a, b])) = ui.rubber {
        world = world.child(
            box_at(x.min(a), y.min(b), (a - x).abs(), (b - y).abs())
                .fill(c(BLUE).alpha(0.10))
                .border(1., c(BLUE))
                .radius(3.),
        )
    }
    if let Some((kind, centre)) = ui.ghost {
        world = world.child(gestures::preview(s, kind, centre, eye))
    }
    world = stage_ui::tools(s, world, eye, plain, fb);
    if let Some(menu) = ui.menu
        && s.dialog == Dialog::None
    {
        world = world.child(popover::view(s, menu, w, h));
    }
    world
}
