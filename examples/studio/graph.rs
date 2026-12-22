//! In-memory set dressing for the design. A canvas can be viewed independently and inside a short.
use super::*;
use crate::nodes;
use rune::{Drag, Phase};
pub const GROUPS: [&str; 5] = ["人物设定", "道具", "场景", "关键帧", "镜头素材"];
pub const NOTE: usize = 98;
pub const EMPTY: usize = 99;
#[derive(Clone)]
pub struct Node {
    pub name: String,
    pub art: usize,
    pub pos: [f32; 2],
    pub width: f32,
    pub group: Option<usize>,
    pub versions: Vec<usize>,
    pub main: usize,
    pub strokes: Vec<Vec<[f32; 2]>>,
    pub request: String,
}
impl Node {
    fn new(art: usize, x: f32, y: f32, w: f32, group: Option<usize>) -> Self {
        let versions = if TAKES.contains(&art) {
            std::iter::once(art)
                .chain(TAKES.into_iter().filter(|a| *a != art))
                .collect()
        } else {
            vec![art]
        };
        Self {
            name: scene_name(art).into(),
            art,
            pos: [x, y],
            width: w,
            group,
            versions,
            main: 0,
            strokes: vec![],
            request: String::new(),
        }
    }
    pub fn choose(&mut self, i: usize) {
        if let Some(art) = self.versions.get(i) {
            self.main = i;
            self.art = *art;
        }
    }
}
pub struct Board {
    pub title: String,
    pub nodes: Vec<Node>,
    pub wires: Vec<(usize, usize)>,
    pub from: Option<usize>,
    pub history: Vec<Vec<[f32; 2]>>,
}
impl Board {
    pub fn empty(title: String) -> Self {
        Self {
            title,
            nodes: vec![],
            wires: vec![],
            from: None,
            history: vec![],
        }
    }
    pub fn add(&mut self, art: usize, name: &str) -> usize {
        let index = self.nodes.len();
        let x = self
            .nodes
            .iter()
            .map(|n| n.pos[0] + n.width + 110.)
            .fold(60., f32::max);
        let mut n = Node::new(art, x, 230., 330., None);
        n.name = name.to_owned();
        self.nodes.push(n);
        if let Some(old) = self.from.take() {
            self.wires.push((old, index))
        }
        index
    }
    pub fn bounds(&self, group: Option<usize>) -> Option<[f32; 4]> {
        let mut x = f32::MAX;
        let mut y = f32::MAX;
        let mut right = f32::MIN;
        let mut bottom = f32::MIN;
        for n in &self.nodes {
            if group.is_some() && n.group != group {
                continue;
            }
            x = x.min(n.pos[0]);
            y = y.min(n.pos[1]);
            right = right.max(n.pos[0] + n.width);
            bottom = bottom.max(n.pos[1] + n.width * 0.5625);
        }
        (x <= right).then_some([x, y, right - x, bottom - y])
    }
    pub fn toggle(&mut self, start: usize, end: usize) -> bool {
        if start == end || start >= self.nodes.len() || end >= self.nodes.len() {
            return false;
        }
        if self.wires.contains(&(start, end)) {
            self.wires.retain(|p| *p != (start, end));
            return true;
        }
        let mut downstream = vec![end];
        let mut visited = std::collections::HashSet::new();
        while let Some(n) = downstream.pop() {
            if n == start {
                return false;
            }
            if visited.insert(n) {
                downstream.extend(self.wires.iter().filter(|p| p.0 == n).map(|p| p.1))
            }
        }
        self.wires.push((start, end));
        true
    }
    fn move_set(&mut self, i: usize, group: bool, d: &mut Drag, zoom: f32) {
        if d.phase == Phase::Down {
            if self.history.len() >= 20 {
                self.history.remove(0);
            }
            self.history
                .push(self.nodes.iter().map(|n| n.pos).collect());
        }
        if let Some(prev) = self.history.last() {
            let delta = if d.cancelled() {
                [0., 0.]
            } else {
                [d.dx / zoom, d.dy / zoom]
            };
            for (k, pt) in prev.iter().enumerate() {
                let node = &mut self.nodes[k];
                if (!group && k == i) || (group && node.group == Some(i)) {
                    node.pos = [pt[0] + delta[0], pt[1] + delta[1]];
                }
            }
        }
        if d.phase == Phase::Up && (d.cancelled() || d.dx.hypot(d.dy) < 1.) {
            self.undo_drag()
        }
    }
    pub fn undo_drag(&mut self) {
        if let Some(last) = self.history.pop() {
            for (n, p) in self.nodes.iter_mut().zip(last) {
                n.pos = p;
            }
        }
    }
}
pub fn sample() -> Vec<Board> {
    let mut full = Board::empty("全剧素材".into());
    for (pic, x, y, w, g) in [
        (4, 30, 62, 235, 0),
        (2, 30, 247, 235, 0),
        (5, 30, 548, 235, 1),
        (1, 30, 733, 235, 1),
        (0, 394, 115, 263, 2),
        (3, 394, 334, 263, 2),
        (6, 394, 554, 263, 2),
        (21, 791, 36, 232, 3),
        (20, 791, 240, 232, 3),
        (7, 791, 447, 232, 3),
        (8, 791, 658, 232, 3),
        (18, 1165, 174, 369, 4),
        (19, 1165, 480, 369, 4),
    ] {
        full.nodes
            .push(Node::new(pic, x as f32, y as f32, w as f32, Some(g)));
    }
    full.wires = vec![
        (0, 7),
        (0, 11),
        (1, 9),
        (2, 12),
        (3, 9),
        (4, 7),
        (5, 8),
        (5, 11),
        (5, 12),
        (6, 10),
        (7, 11),
        (8, 11),
        (8, 12),
        (9, 12),
    ];
    let mut result = vec![full];
    for (i, (title, items)) in [
        ("车厢试拍", vec![4, 3, 18, 19]),
        ("角色造型", vec![4, 2, 21]),
        ("场景与道具", vec![0, 5, 22, 1]),
    ]
    .into_iter()
    .enumerate()
    {
        let mut b = Board::empty(title.into());
        for (j, art) in items.into_iter().enumerate() {
            let (x, y, w) = [
                (30., 60., 292.),
                (30., 335., 292.),
                (521., 66., 468.),
                (521., 411., 321.),
            ][j];
            b.nodes.push(Node::new(art, x, y, w, None));
        }
        b.wires = vec![(0, 2), (1, 2)];
        if i != 1 {
            b.wires.extend([(0, 3), (1, 3)])
        }
        result.push(b);
    }
    result
}
#[derive(Clone, Copy)]
pub struct Eye {
    pub origin: [f32; 2],
    pub z: f32,
    pub centre: [f32; 2],
}
impl Eye {
    fn new(s: &Desk, w: f32, h: f32, plain: bool) -> Self {
        let centre = [w / 2. + if plain { 24. } else { 0. }, h / 2. + 13.];
        let [x, y, ww, hh] = s
            .state()
            .frame
            .or_else(|| s.board().bounds(None))
            .unwrap_or([0., 0., 600., 360.]);
        let z = ((w - if plain { 185. } else { 104. }) / ww)
            .min((h - 235.) / hh)
            .clamp(0.14, 1.23)
            * s.state().zoom;
        let pan = s.state().pan;
        let origin = [
            centre[0] + pan[0] - z * (x + ww * 0.5),
            centre[1] + pan[1] - z * (y + hh * 0.5),
        ];
        Self { origin, z, centre }
    }
    pub fn map(self, [x, y]: [f32; 2]) -> [f32; 2] {
        [x * self.z + self.origin[0], y * self.z + self.origin[1]]
    }
}
impl Desk {
    pub fn graph_drag(&mut self, eye: Eye, i: usize, group: bool, d: &mut Drag, tx: &mut Tx) {
        tx.instant();
        let b = self.board_id();
        if d.phase == Phase::Down && self.state().frame.is_none() {
            self.active().frame = self.board().bounds(None);
        }
        self.boards[b].move_set(i, group, d, eye.z);
        if !group && d.phase == Phase::Up && !d.cancelled() {
            if d.dx.hypot(d.dy) < 3. {
                let prior = self.state().selected;
                self.pick_node(i);
                if prior == Some(i) && TAKES.contains(&self.board().nodes[i].art) {
                    self.toggle_node(i)
                }
            } else {
                self.active().selected = Some(i);
            }
        }
    }
    pub fn fit(&mut self) {
        self.active().zoom = 1.;
        self.active().pan = [0., 0.];
        self.active().frame = None;
    }
    pub fn add_node(&mut self, art: usize, name: &str) {
        let i = self.board_id();
        let id = self.boards[i].add(art, name);
        self.fit();
        self.active().selected = Some(id);
        self.dialog = Dialog::None;
    }
    pub fn zoom(&mut self, ratio: f32, dx: f32, dy: f32) {
        if self.state().frame.is_none() {
            self.active().frame = self.board().bounds(None);
        }
        let st = self.active();
        let old = st.zoom;
        st.zoom = (ratio * old).clamp(0.22, 5.8);
        st.pan = [
            dx + (st.pan[0] - dx) * st.zoom / old,
            dy + (st.pan[1] - dy) * st.zoom / old,
        ];
    }
    pub fn pick_node(&mut self, i: usize) {
        let b = self.board_id();
        if let Some(from) = self.boards[b].from.take()
            && !self.boards[b].toggle(from, i)
        {
            self.alert("这次连线会形成循环，已取消")
        }
        self.active().selected = Some(i);
    }
    pub fn node_ref(&mut self, i: usize) {
        self.active().selected = Some(i);
        self.quote(self.board().nodes[i].art);
    }
    pub fn main_take(&mut self, index: usize) {
        self.stop_media();
        if let Some(node) = self.state().selected {
            let key = self.board_id();
            self.boards[key].nodes[node].choose(index);
            self.dialog = Dialog::None;
            self.alert("已切换画布主视频，分镜选用保持不变");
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
    let back = if fb {
        0xf2f2f4
    } else if plain {
        0x0f0f10
    } else {
        0x101011
    };
    let mut world = el()
        .size(w, h)
        .fill(c(back))
        .clip_rounded(0.)
        .key(format!("board-space-{}", s.board_id()));
    let eye = Eye::new(s, w, h, plain);

    let [cx, cy] = eye.centre;
    let b = s.board_id();
    if !plain || s.state().zoom > 1.15 {
        world = world.child(
            s.pics
                .dots(w, h, (eye.z * 25.).clamp(14., 29.))
                .key("fine-grid")
                .layer_opacity(0.52)
                .absolute(0., 0.),
        )
    }
    world = world
        .on_wheel(move |s: &mut Desk, e, tx| {
            if s.state().frame.is_none() {
                s.active().frame = s.board().bounds(None);
            }
            if e.precise && !e.mods.ctrl && !e.mods.cmd {
                s.active().pan[0] += e.dx;
                s.active().pan[1] += e.dy;
            } else {
                s.zoom((e.dy * 0.004).clamp(-1., 1.).exp(), e.x - cx, e.y - cy)
            }
            tx.instant();
            true
        })
        .on_magnify(move |s: &mut Desk, e, tx| {
            s.zoom(1. + e.delta, e.x - cx, e.y - cy);
            tx.instant();
            true
        })
        .child(
            box_at(0., 0., w, h)
                .key("drag-board")
                .on_drag(move |s: &mut Desk, d, tx| {
                    tx.instant();
                    if d.phase == Phase::Down {
                        d.data_xy = s.state().pan;
                    }
                    if d.cancelled() {
                        s.active().pan = d.data_xy;
                        return;
                    }
                    s.active().pan = [d.data_xy[0] + d.dx, d.data_xy[1] + d.dy];
                    if d.phase == Phase::Up && d.dx.hypot(d.dy) < 3. {
                        s.active().selected = None;
                        s.boards[b].from = None;
                    }
                }),
        );
    let sel = s.state().selected;
    if s.board().nodes.is_empty() {
        let fg = if fb { BLACK } else { INK };
        let mut empty = box_at(cx - 240., cy - 125., 480., 250.)
            .key("empty-canvas")
            .child(icon("frame", 33., MUTED).absolute(223., 4.))
            .child(center("从一份素材开始", 21., fg, 480., 46.).absolute(0., 46.))
            .child(
                center(
                    "把本机图片拖到这里，或从下方添加节点",
                    13.,
                    MUTED,
                    480.,
                    30.,
                )
                .absolute(0., 94.),
            );
        for (index, (ic, name)) in [
            ("text", "文字"),
            ("image", "图片"),
            ("video", "视频"),
            ("folder", "项目资产"),
        ]
        .into_iter()
        .enumerate()
        {
            let item = hit(
                format!("empty-create-{index}"),
                name,
                97.,
                86.,
                move |s| match index {
                    0 => {
                        s.paper = TextEdit::new("");
                        s.dialog = Dialog::Note
                    }
                    1 | 2 => s.add_node(EMPTY, &format!("{name}节点")),
                    _ => s.dialog = Dialog::Reference,
                },
            )
            .radius(13.)
            .fill(c(if fb { INK } else { SURF }))
            .border(1., c(MUTED).alpha(0.23))
            .hover(c(MUTED).alpha(0.22))
            .child(icon(ic, 22., fg).absolute(38., 17.))
            .child(center(name, 13., fg, 97., 22.).absolute(0., 49.));
            empty = empty.child(item.absolute(28. + 109. * index as f32, 149.));
        }
        world = world.child(empty);
    }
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
        world = world.child(label.absolute(left, top - ht - 5.));
    }
    let mut wires = Shape::new();
    for &(a, b) in &s.board().wires {
        let aa = &s.board().nodes[a];
        let bb = &s.board().nodes[b];
        let [ax, ay] = eye.map(aa.pos);
        let [bx, by] = eye.map(bb.pos);
        let tint = if sel == Some(a) || sel == Some(b) {
            c(BLUE).alpha(0.84)
        } else {
            c(if fb { 0x85868a } else { 0x686870 }).alpha(0.52)
        };
        wires = curve(
            wires,
            [ax + aa.width * eye.z + 4., ay + aa.width * eye.z * 0.28125],
            [bx - 4., by + bb.width * eye.z * 0.28125],
            tint,
        );
    }
    world = world.child(canvas(wires).key("wires").size(w, h).absolute(0., 0.));
    for (i, n) in s.board().nodes.iter().enumerate() {
        if sel != Some(i) {
            world = world.child(nodes::card(s, eye, i, n, fb, false));
        }
    }
    if let Some(i) = sel
        && let Some(n) = s.board().nodes.get(i)
    {
        world = world.child(nodes::card(s, eye, i, n, fb, true));
    }
    nodes::tools(s, world, w, h, plain, fb, eye.z)
}
