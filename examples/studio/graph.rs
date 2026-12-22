//! The document stores editable nodes by stable slot. Views never own generation state.
use super::*;
pub use crate::surface::{Eye, view};
pub const GROUPS: [&str; 5] = ["人物设定", "道具", "场景", "关键帧", "镜头素材"];
pub const NOTE: usize = 98;
pub const EMPTY: usize = 99;
pub type SavedView = (f32, [f32; 2], Option<[f32; 4]>);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Image,
    Video,
    Audio,
    Actor,
    Place,
    Note,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "文本",
            Self::Image => "图片",
            Self::Video => "视频",
            Self::Audio => "音频",
            Self::Note => "便签",
            Self::Actor => "角色",
            Self::Place => "场景",
        }
    }
    pub fn glyph(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Image => "image",
            Self::Video => "video",
            Self::Audio => "sound",
            Self::Note => "note",
            Self::Actor => "person",
            Self::Place => "globe",
        }
    }
    pub fn text(self) -> bool {
        matches!(self, Self::Text | Self::Note)
    }
    pub fn dimensions(self) -> [f32; 2] {
        match self {
            Self::Actor => [288., 308.],
            Self::Audio => [360., 130.],
            Self::Text | Self::Note => [330., 170.],
            _ => [360., 202.5],
        }
    }
    pub fn media(art: usize) -> Self {
        if TAKES.contains(&art) {
            Self::Video
        } else if art == NOTE {
            Self::Text
        } else {
            Self::Image
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Self::Image => "描述画面、光线与构图，输入 @ 引用素材",
            Self::Video => "描述主体动作、镜头运动和声音，输入 @ 引用参考",
            Self::Actor => "描述角色外形、服装、气质，或添加参考图",
            Self::Place => "描述地点、空间、时间和氛围",
            Self::Audio => "写下对白或描述需要的声音",
            Self::Note | Self::Text => "输入文本…",
        }
    }
}

#[derive(Clone)]
pub struct Node {
    pub name: String,
    pub tag: Option<usize>,
    pub art: usize,
    pub kind: Kind,
    pub pos: [f32; 2],
    pub width: f32,
    pub group: Option<usize>,
    pub versions: Vec<usize>,
    pub main: usize,
    pub strokes: Vec<Vec<[f32; 2]>>,
    pub request: String,
    pub prompt: TextEdit,
    pub cells: Vec<TextEdit>,
    pub refs: Vec<usize>,
    pub ratio: usize,
    pub quality: usize,
    pub amount: usize,
    pub length: usize,
    pub style: usize,
    pub motion: usize,
    pub hidden: bool,
    pub provider: usize,
}
impl Node {
    pub fn new(art: usize, x: f32, y: f32, w: f32, group: Option<usize>) -> Self {
        let kind = Kind::media(art);
        let mut n = Self::blank(kind, scene_name(art).into(), [x, y]);
        n.art = art;
        n.width = w;
        n.group = group;
        n.versions = if TAKES.contains(&art) {
            std::iter::once(art)
                .chain(TAKES.into_iter().filter(|a| *a != art))
                .collect()
        } else if !(NOTE..=EMPTY).contains(&art) {
            vec![art]
        } else {
            vec![]
        };
        n
    }
    pub fn blank(kind: Kind, name: String, pos: [f32; 2]) -> Self {
        Self {
            name,
            tag: None,
            art: if kind.text() { NOTE } else { EMPTY },
            kind,
            pos,
            width: kind.dimensions()[0],
            group: None,
            versions: vec![],
            main: 0,
            strokes: vec![],
            request: String::new(),
            cells: vec![],
            prompt: TextEdit::new("").with_return_inserts_newline(true),
            refs: vec![],
            ratio: 0,
            quality: 1,
            amount: 2,
            length: 0,
            style: 0,
            motion: 0,
            hidden: false,
            provider: usize::from(kind == Kind::Video),
        }
    }
    pub fn height(&self) -> f32 {
        if self.kind.text() || self.art == EMPTY {
            let [w, h] = self.kind.dimensions();
            self.width * h / w
        } else {
            self.width * 0.5625
        }
    }
    pub fn filled(&self) -> bool {
        !matches!(self.art, EMPTY | NOTE)
    }
    pub fn choose(&mut self, i: usize) {
        if let Some(&art) = self.versions.get(i) {
            self.main = i;
            self.art = art;
        }
    }
    pub fn centre(&self) -> [f32; 2] {
        [
            self.pos[0] + self.width / 2.,
            self.pos[1] + self.height() / 2.,
        ]
    }
    pub fn serial_name(&self) -> String {
        if self.kind.text() && !self.prompt.text.trim().is_empty() {
            trim(self.prompt.text.lines().next().unwrap_or_default(), 20)
        } else {
            self.name.clone()
        }
    }
}

pub struct Board {
    pub title: String,
    pub owner: Option<usize>,
    pub nodes: Vec<Node>,
    pub layers: Vec<usize>,
    pub wires: Vec<(usize, usize)>,
    pub history: editing::History,
    pub folder: Option<std::path::PathBuf>,
    pub stored_view: Option<SavedView>,
}
impl Board {
    pub fn empty(title: String) -> Self {
        Self {
            title,
            owner: None,
            nodes: vec![],
            layers: vec![],
            wires: vec![],
            history: Default::default(),
            folder: None,
            stored_view: None,
        }
    }
    pub fn count(&self) -> usize {
        self.nodes.iter().filter(|n| !n.hidden).count()
    }
    pub fn is_empty(&self) -> bool {
        !self.nodes.iter().any(|n| !n.hidden)
    }
    pub fn alive(&self, i: usize) -> bool {
        self.nodes.get(i).is_some_and(|n| !n.hidden)
    }
    pub fn materials(&self) -> Vec<usize> {
        let mut result = vec![];
        for n in &self.nodes {
            if !n.hidden && n.filled() && !result.contains(&n.art) {
                result.push(n.art)
            }
        }
        result
    }
    pub fn preview(&self) -> usize {
        self.nodes
            .iter()
            .find(|n| !n.hidden && n.filled())
            .map_or(EMPTY, |n| n.art)
    }
    pub fn append(&mut self, n: Node) -> usize {
        let i = self.nodes.len();
        self.nodes.push(n);
        i
    }
    pub fn bounds(&self, group: Option<usize>) -> Option<[f32; 4]> {
        let mut x = f32::MAX;
        let mut y = f32::MAX;
        let mut right = f32::MIN;
        let mut bottom = f32::MIN;
        for n in &self.nodes {
            if n.hidden || group.is_some() && n.group != group {
                continue;
            }
            x = x.min(n.pos[0]);
            y = y.min(n.pos[1]);
            right = right.max(n.pos[0] + n.width);
            bottom = bottom.max(n.pos[1] + n.height());
        }
        (x <= right).then_some([x, y, right - x, bottom - y])
    }
    pub fn can_link(&self, start: usize, end: usize) -> bool {
        if start == end || !self.alive(start) || !self.alive(end) {
            return false;
        }
        let mut downstream = vec![end];
        let mut visited = std::collections::HashSet::new();
        while let Some(n) = downstream.pop() {
            if n == start {
                return false;
            }
            if visited.insert(n) {
                downstream.extend(
                    self.wires
                        .iter()
                        .filter(|p| p.0 == n && self.alive(p.1))
                        .map(|p| p.1),
                )
            }
        }
        true
    }
    pub fn toggle(&mut self, start: usize, end: usize) -> bool {
        if !self.can_link(start, end) {
            return false;
        }
        let pair = (start, end);
        if self.wires.contains(&pair) {
            self.wires.retain(|p| *p != pair)
        } else {
            self.wires.push(pair)
        }
        self.history.record(editing::Change::Wire(pair));
        true
    }
    pub fn input_ids(&self, i: usize) -> Vec<usize> {
        self.wires
            .iter()
            .filter_map(|(a, b)| (*b == i && self.alive(*a)).then_some(*a))
            .collect()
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
    for b in &mut result {
        b.owner = Some(0);
    }
    result
}
