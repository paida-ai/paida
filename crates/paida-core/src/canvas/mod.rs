use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

mod arrange;
mod groups;
mod library;
mod pages;
pub use pages::{CanvasInfo, ProjectKind, validate_canvas_name};
mod role;
mod timeline;
pub use arrange::{ArrangeMode, compute_arrangement};
pub use groups::{Group, validate_group_color, validate_group_title};
pub use role::AssetRole;
pub use timeline::{TIMELINE_AUDIO_TRACKS, TimelineInfo, TimelineItem};

use crate::video::{Clip, Roll};

pub type Point = [f32; 2];
const MIN_ZOOM: f32 = 0.00001;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Viewport {
    pub offset: Point,
    pub zoom: f32,
}

/// Drawable region in logical coordinates. The desktop supplies the unobscured
/// rectangle. A headless project has no knowledge of platform window chrome.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub origin: Point,
    pub size: Point,
}
impl Frame {
    pub fn full(size: Point) -> Self {
        Self {
            origin: [0., 0.],
            size,
        }
    }
    pub fn center(self) -> Point {
        [
            self.origin[0] + self.size[0] * 0.5,
            self.origin[1] + self.size[1] * 0.5,
        ]
    }
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            offset: [0.; 2],
            zoom: 1.,
        }
    }
}

impl Viewport {
    pub fn world(self, p: Point) -> Point {
        [
            (p[0] - self.offset[0]) / self.zoom,
            (p[1] - self.offset[1]) / self.zoom,
        ]
    }
    pub fn screen(self, p: Point) -> Point {
        [
            p[0] * self.zoom + self.offset[0],
            p[1] * self.zoom + self.offset[1],
        ]
    }
    pub fn pan(&mut self, d: Point) {
        self.offset[0] += d[0];
        self.offset[1] += d[1];
    }
    pub fn zoom_at(&mut self, pointer: Point, factor: f32) {
        if !factor.is_finite() || factor <= 0. {
            return;
        }
        let pivot = self.world(pointer);
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, 4.);
        let after = self.screen(pivot);
        self.pan([pointer[0] - after[0], pointer[1] - after[1]]);
    }
}

pub type Id = u64;

#[derive(Debug, Clone, PartialEq, Eq, Copy, Serialize, Deserialize)]
pub enum Kind {
    Image,
    Video,
    Text,
    Audio,
    Stage3D,
    Timeline,
}

/// Store the choice, never a theme's resolved RGB value.
#[derive(
    Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TextPaper {
    #[default]
    Default,
    Yellow,
    Blue,
    Green,
    Red,
}

impl TextPaper {
    fn is_default(&self) -> bool {
        *self == Self::Default
    }
}

/// Color label on the node title, independent of the text background.
#[derive(
    Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum NodeTag {
    #[default]
    None,
    Teal,
    Indigo,
    Purple,
    Orange,
    Yellow,
}

impl NodeTag {
    fn is_empty(&self) -> bool {
        *self == Self::None
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: Id,
    pub pos: Point,
    pub size: Point,
    pub title: String,
    pub kind: Kind,
    pub roll: Roll,
    #[serde(default, with = "crate::project::paths::optional")]
    pub image: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<crate::audio::AudioAsset>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<crate::stage::StageRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipe: Option<crate::imagery::Recipe>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<crate::render::Origin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shot: Option<Box<crate::render::ShotSettings>>,
    /// Local edit destination. Never part of a provider's shot parameters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retake_plan: Option<Box<crate::retake_plan::RetakeLink>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_role: Option<AssetRole>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset_card: Option<Box<crate::continuity::AssetCard>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialogue: Option<Box<crate::dialogue::DialogueTrack>>,
    #[serde(default, skip_serializing_if = "TextPaper::is_default")]
    pub paper: TextPaper,
    #[serde(default, skip_serializing_if = "NodeTag::is_empty")]
    pub tag: NodeTag,
    pub prompt: String,
}

/// The project cursor and title are shared. Graph operations only address
/// the active canvas, whose indices stay with it when it is parked.
#[derive(Debug)]
pub struct Board {
    pub project_title: Option<String>,
    pub(crate) kind: Option<ProjectKind>,
    next: Id,
    current: Canvas,
    parked: BTreeMap<Id, Canvas>,
    /// Display order is independent of the stable page IDs used by workers.
    page_order: Vec<Id>,
    pub(crate) cut: Vec<Id>,
    pub continuity_packs: BTreeMap<Id, crate::continuity::ContinuityPack>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Canvas {
    id: Id,
    name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pinned: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    removed: bool,
    pub view: Viewport,
    pub nodes: BTreeMap<Id, Node>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub groups: BTreeMap<Id, Group>,
    links: BTreeSet<(Id, Id)>,
    #[serde(skip)]
    incoming: BTreeSet<(Id, Id)>,
    #[serde(skip)]
    timeline_ids: BTreeSet<Id>,
    #[serde(skip)]
    cells: HashMap<(i32, i32), BTreeSet<Id>>,
}

impl Kind {
    /// New blank writing cards have room for a page of text. Imported and
    /// precomposed nodes keep the dimensions used by their original layouts.
    pub fn blank_size(self) -> Point {
        match self {
            Self::Text => [336., 336.],
            _ => self.default_size(),
        }
    }
    pub fn default_size(self) -> Point {
        match self {
            Self::Text => [252., 138.],
            Self::Image => [240., 164.],
            Self::Video => [424., 238.5],
            Self::Audio => [300., 116.],
            Self::Stage3D => [280., 280.],
            Self::Timeline => [1200., 232.],
        }
    }
}

impl Node {
    pub fn role(&self) -> AssetRole {
        self.asset_role
            .unwrap_or_else(|| role::infer_role(self.kind, &self.title))
    }
    pub fn camera(&self) -> Option<crate::imagery::Lens> {
        self.recipe.as_ref().and_then(|r| r.lens())
    }
    pub fn asset_paths(&self) -> impl Iterator<Item = &PathBuf> {
        self.image
            .iter()
            .chain(self.roll.iter().map(|c| &c.file))
            .chain(self.audio.iter().map(|a| &a.file))
            .chain(self.stage.iter().flat_map(|s| s.poster.iter()))
            .chain(self.recipe.iter().flat_map(|r| r.paths()))
    }
}

const CELL: f32 = 384.;
fn tiles(p: Point, s: Point) -> impl Iterator<Item = (i32, i32)> {
    let x = (p[0] / CELL).floor() as i32..=((p[0] + s[0]) / CELL).floor() as i32;
    let y = (p[1] / CELL).floor() as i32..=((p[1] + s[1]) / CELL).floor() as i32;
    x.flat_map(move |a| y.clone().map(move |b| (a, b)))
}

impl Board {
    pub fn receive(&mut self, id: Id, clip: Clip) -> bool {
        self.nodes
            .get_mut(&id)
            .is_some_and(|node| node.kind == Kind::Video && node.roll.receive(clip))
    }
    pub fn to_json(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec_pretty(self)
    }
    pub fn from_json(raw: &[u8]) -> Result<Self, serde_json::Error> {
        serde_json::from_slice(raw)
    }

    fn index_canvas(&mut self) -> Result<(), serde_json::Error> {
        use serde::de::Error;
        let doc = self;
        if !(MIN_ZOOM..=4.).contains(&doc.view.zoom) || doc.next >= u64::MAX - 1 {
            return Err(serde_json::Error::custom("invalid viewport or sequence"));
        }
        for (id, node) in std::mem::take(&mut doc.nodes) {
            if let Some(shot) = &node.shot {
                shot.validate(node.kind)
                    .map_err(serde_json::Error::custom)?;
            }
            if let Some(card) = &node.asset_card {
                card.validate(node.kind, node.role(), node.id)
                    .map_err(serde_json::Error::custom)?;
            }
            if let Some(dialogue) = &node.dialogue {
                if node.kind != Kind::Video {
                    return Err(serde_json::Error::custom("对白轨仅适用于视频节点"));
                }
                dialogue.validate().map_err(serde_json::Error::custom)?;
            }
            if node
                .recipe
                .as_ref()
                .is_some_and(|r| !r.valid() || node.image.is_none() || node.kind != Kind::Image)
                || node
                    .audio
                    .as_ref()
                    .is_some_and(|a| node.kind != Kind::Audio || !a.valid())
                || (node.kind == Kind::Audio
                    && (node.image.is_some() || !node.roll.is_empty() || node.generation.is_some()))
                || (node.kind == Kind::Timeline
                    && (node.image.is_some()
                        || !node.roll.is_empty()
                        || node.generation.is_some()
                        || node.shot.is_some()
                        || node.asset_role.is_some_and(|r| r != AssetRole::Plain)))
                || (node.kind == Kind::Stage3D
                    && (node.stage.as_ref().is_none_or(|s| !s.valid())
                        || node.image.is_some()
                        || !node.roll.is_empty()
                        || node.audio.is_some()
                        || node.recipe.is_some()
                        || node.generation.is_some()))
                || (node.kind != Kind::Stage3D && node.stage.is_some())
                || node.asset_role.is_some_and(|r| !r.allows(node.kind))
                || (!node.paper.is_default() && node.kind != Kind::Text)
                || id != node.id
                || id > doc.next
                || !node.size.iter().all(|d| (1.0..=8192.).contains(d))
                || node.pos.iter().any(|d| d.abs() > 10_000_000.)
            {
                return Err(serde_json::Error::custom("invalid canvas node"));
            }
            doc.put(node);
        }
        doc.validate_groups().map_err(serde_json::Error::custom)?;
        if doc
            .links
            .iter()
            .any(|(a, b)| a == b || doc.get(*a).is_none() || doc.get(*b).is_none())
        {
            return Err(serde_json::Error::custom("invalid reference"));
        }
        // Build the reverse index once. Check the graph for cycles without
        // recursing through an entire long chain of references.
        let mut indegrees = HashMap::<Id, usize>::new();
        for &(a, b) in &doc.current.links {
            doc.current.incoming.insert((b, a));
            *indegrees.entry(b).or_default() += 1;
        }
        if !doc.valid_timeline_edges() {
            return Err(serde_json::Error::custom("无效的剪辑器输入或项目类型"));
        }
        let mut roots: Vec<_> = doc
            .nodes
            .keys()
            .filter(|n| !indegrees.contains_key(n))
            .copied()
            .collect();
        let mut count = 0;
        while let Some(id) = roots.pop() {
            count += 1;
            for &(_, to) in doc.links.range((id, 0)..=(id, Id::MAX)) {
                let degree = indegrees.get_mut(&to).unwrap();
                *degree -= 1;
                if *degree == 0 {
                    roots.push(to);
                }
            }
        }
        if count != doc.nodes.len() {
            return Err(serde_json::Error::custom("cyclic canvas reference"));
        }
        Ok(())
    }
    pub fn get(&self, id: Id) -> Option<&Node> {
        self.nodes.get(&id)
    }
    pub(crate) fn alloc_id(&mut self) -> Id {
        self.next += 1;
        self.next
    }
    pub fn add(&mut self, kind: Kind, pos: Point, title: &str) -> Id {
        self.add_sized(kind, pos, title, kind.default_size())
    }
    pub(crate) fn add_sized(&mut self, kind: Kind, pos: Point, title: &str, size: Point) -> Id {
        let id = self.alloc_id();
        self.put(Node {
            id,
            kind,
            pos,
            title: title.into(),
            prompt: String::new(),
            image: None,
            audio: None,
            stage: None,
            recipe: None,
            generation: None,
            shot: None,
            retake_plan: None,
            asset_role: None,
            asset_card: None,
            dialogue: None,
            paper: TextPaper::Default,
            tag: NodeTag::None,
            roll: Roll::default(),
            size,
        });
        id
    }
    pub fn put(&mut self, node: Node) {
        if let Some(before) = self.nodes.get(&node.id) {
            for key in tiles(before.pos, before.size) {
                if let Some(ids) = self.cells.get_mut(&key) {
                    ids.remove(&node.id);
                    if ids.is_empty() {
                        self.cells.remove(&key);
                    }
                }
            }
        }
        self.next = self.next.max(node.id);
        for key in tiles(node.pos, node.size) {
            self.cells.entry(key).or_default().insert(node.id);
        }
        if node.kind == Kind::Timeline {
            self.timeline_ids.insert(node.id);
        } else {
            self.timeline_ids.remove(&node.id);
        }
        self.nodes.insert(node.id, node);
    }
    pub fn has_link(&self, from: Id, to: Id) -> bool {
        self.links.contains(&(from, to)) || self.cut_endpoint(from, to) && self.cut.contains(&from)
    }
    pub(crate) fn can_connect(&self, from: Id, to: Id) -> bool {
        if !self.nodes.contains_key(&from)
            || !self.nodes.contains_key(&to)
            || !self.timeline_input_allowed(from, to)
        {
            return false;
        }
        let mut reached = BTreeSet::new();
        let mut pending = vec![to];
        while let Some(cur) = pending.pop() {
            if cur == from {
                return false;
            }
            if reached.insert(cur) {
                pending.extend(self.links.range((cur, 0)..=(cur, Id::MAX)).map(|p| p.1))
            }
        }
        !self.has_link(from, to)
    }
    pub fn connect(&mut self, from: Id, to: Id) -> bool {
        if !self.can_connect(from, to) {
            return false;
        }
        if self.cut_endpoint(from, to) {
            self.cut.push(from);
            return true;
        }
        self.incoming.insert((to, from));
        self.links.insert((from, to))
    }
    pub fn disconnect(&mut self, from: Id, to: Id) -> bool {
        if self.cut_endpoint(from, to) && self.cut.contains(&from) {
            self.cut.retain(|&id| id != from);
            return true;
        }
        self.incoming.remove(&(to, from));
        self.links.remove(&(from, to))
    }
    pub fn link_count(&self) -> usize {
        self.links.len() + self.timeline_wires().count()
    }
    /// A long link can cross the viewport while both of its nodes are outside it.
    pub fn links(&self) -> impl Iterator<Item = (Id, Id)> + '_ {
        self.links.iter().copied().chain(self.timeline_wires())
    }
    /// Return each wire touching a visible node exactly once.
    pub fn touching<'a>(&'a self, ids: &'a BTreeSet<Id>) -> impl Iterator<Item = (Id, Id)> + 'a {
        self.stored_touching(ids).chain(
            self.timeline_wires()
                .filter(|(from, to)| ids.contains(from) || ids.contains(to)),
        )
    }
    pub(crate) fn stored_touching<'a>(
        &'a self,
        ids: &'a BTreeSet<Id>,
    ) -> impl Iterator<Item = (Id, Id)> + 'a {
        ids.iter().flat_map(move |&n| {
            self.links.range((n, 0)..=(n, Id::MAX)).copied().chain(
                self.incoming
                    .range((n, 0)..=(n, Id::MAX))
                    .filter(move |(_, a)| !ids.contains(a))
                    .map(|(b, a)| (*a, *b)),
            )
        })
    }
    pub fn outputs(&self, id: Id) -> Vec<Id> {
        self.links
            .range((id, 0)..=(id, Id::MAX))
            .map(|&(_, to)| to)
            .chain(
                self.timeline_ids
                    .iter()
                    .copied()
                    .filter(|&to| self.cut_endpoint(id, to) && self.has_link(id, to)),
            )
            .collect()
    }
    pub(crate) fn cursor(&self) -> Id {
        self.next
    }
    pub(crate) fn restore_cursor(&mut self, cursor: Id) {
        self.next = cursor;
    }
    pub fn inputs(&self, id: Id) -> Vec<Id> {
        let mut out = if self.timeline_ids.contains(&id) {
            self.cut
                .iter()
                .copied()
                .filter(|&src| self.cut_endpoint(src, id))
                .collect()
        } else {
            Vec::new()
        };
        out.extend(
            self.incoming
                .range((id, 0)..=(id, Id::MAX))
                .map(|&(_, a)| a),
        );
        out
    }
    pub fn move_by(&mut self, nodes: &[Id], delta: Point) {
        for &id in nodes {
            if let Some(node) = self.get(id) {
                let mut moved = node.clone();
                for (v, d) in moved.pos.iter_mut().zip(delta) {
                    *v += d / self.view.zoom;
                }
                self.put(moved);
            }
        }
    }
    pub fn visible(&self, size: Point) -> Vec<Id> {
        let p = self.view.world([0.; 2]);
        let q = self.view.world(size);
        self.in_rect(p, q)
    }
    pub fn in_rect(&self, p: Point, q: Point) -> Vec<Id> {
        let intersects = |n: &Node| {
            n.pos[0] < q[0]
                && n.pos[1] < q[1]
                && n.pos[0] + n.size[0] > p[0]
                && n.pos[1] + n.size[1] > p[1]
        };
        // A fit-to-board view can span millions of empty buckets. In that case
        // scanning each real node once is cheaper than enumerating empty space.
        if ((q[0] - p[0]) / CELL + 2.) * ((q[1] - p[1]) / CELL + 2.) > self.nodes.len() as f32 {
            return self
                .nodes
                .values()
                .filter(|n| intersects(n))
                .map(|n| n.id)
                .collect();
        }
        let mut seen = BTreeSet::new();
        for key in tiles(p, [q[0] - p[0], q[1] - p[1]]) {
            if let Some(ids) = self.cells.get(&key) {
                seen.extend(
                    ids.iter()
                        .filter(|id| intersects(&self.nodes[*id]))
                        .copied(),
                );
            }
        }
        seen.into_iter().collect()
    }
    pub fn remove(&mut self, id: Id) -> Option<Node> {
        let node = self.nodes.remove(&id)?;
        self.timeline_ids.remove(&id);
        for key in tiles(node.pos, node.size) {
            if let Some(ids) = self.cells.get_mut(&key) {
                ids.remove(&id);
                if ids.is_empty() {
                    self.cells.remove(&key);
                }
            }
        }
        let affected: Vec<_> = self.stored_touching(&BTreeSet::from([id])).collect();
        for (from, to) in affected {
            self.disconnect(from, to);
        }
        self.detach_from_group(id);
        Some(node)
    }
    pub fn fit(&mut self, size: Point) {
        self.fit_into(Frame::full(size));
    }
    pub fn fit_into(&mut self, frame: Frame) {
        if self.nodes.is_empty() {
            self.view = Viewport::default();
            return;
        }
        let mut l = f32::MAX;
        let mut t = f32::MAX;
        let mut r = f32::MIN;
        let mut b = f32::MIN;
        for n in self.nodes.values() {
            l = l.min(n.pos[0]);
            t = t.min(n.pos[1]);
            r = r.max(n.pos[0] + n.size[0]);
            b = b.max(n.pos[1] + n.size[1]);
        }
        let [w, h] = frame.size;
        let [cx, cy] = frame.center();
        let zoom = (w / (r - l)).min(h / (b - t)).clamp(MIN_ZOOM, 1.38);
        self.view = Viewport {
            zoom,
            offset: [cx - (l + r) * zoom * 0.5, cy - (t + b) * zoom * 0.5],
        };
    }
}
