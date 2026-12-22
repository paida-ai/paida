//! Transient canvas view, insertion logic and reversible edits in the review project.
//! Group gestures record only the affected slots. Slot indices never change while a job is in flight.
use super::*;
use graph::{Board, Eye, Kind, Node};
use rune::{Drag, Phase};
#[derive(Default)]
pub struct Interaction {
    pub previous_view: Option<graph::SavedView>,
    pub hovered: Option<usize>,
    pub additional: Vec<usize>,
    pub editing: Option<usize>,
    pub placement: Option<[f32; 2]>,
    pub source: Option<usize>,
    pub wire: Option<[f32; 2]>,
    pub moving: Vec<(usize, [f32; 2])>,
    pub drag: bool,
    pub hand: bool,
    pub map: bool,
    pub hide_edges: bool,
    pub rubber: Option<([f32; 2], [f32; 2])>,
    pub menu: Option<popover::Menu>,
    pub pending_ref: Option<usize>,
    pub target: Option<usize>,
    pub ghost: Option<(Kind, [f32; 2])>,
    pub tools_page: usize,
    pub layer_scroll: f32,
    pub hover_template: Option<usize>,
    pub focus_name: Option<usize>,
    pub rename: TextEdit,
}
#[derive(Clone)]
pub struct CopySet {
    nodes: Vec<Node>,
    wires: Vec<(usize, usize)>,
}
pub enum Change {
    Visible(Vec<usize>),
    Move(Vec<(usize, [f32; 2])>),
    Wire((usize, usize)),
    Reorder(usize, usize),
    Title(usize, String),
    Tag(usize, Option<usize>),
    References(usize, Vec<usize>),
    SelectedTake(usize, usize),
    Imported(usize, usize, String),
}
#[derive(Default)]
pub struct History {
    previous: Vec<Change>,
    next: Vec<Change>,
}
impl History {
    pub fn record(&mut self, edit: Change) {
        if self.previous.len() >= 80 {
            self.previous.remove(0);
        }
        self.previous.push(edit);
        self.next.clear();
    }
    pub fn can_undo(&self) -> bool {
        !self.previous.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.next.is_empty()
    }
}
impl Board {
    pub fn remember_refs(&mut self, i: usize) {
        self.history
            .record(Change::References(i, self.nodes[i].refs.clone()));
    }
    pub fn fill_empty(&mut self, i: usize, art: usize, name: String) {
        let n = &mut self.nodes[i];
        debug_assert!(n.versions.is_empty());
        let old = std::mem::replace(&mut n.name, name);
        n.versions.push(art);
        n.choose(0);
        self.history.record(Change::Imported(i, art, old));
    }
    pub fn undo(&mut self, redo: bool) -> bool {
        let change = if redo {
            self.history.next.pop()
        } else {
            self.history.previous.pop()
        };
        let Some(mut change) = change else {
            return false;
        };
        match &mut change {
            Change::Visible(ids) => {
                for &i in ids.iter() {
                    self.nodes[i].hidden = !self.nodes[i].hidden
                }
            }
            Change::Move(moves) => {
                for (i, xy) in moves.iter_mut() {
                    std::mem::swap(&mut self.nodes[*i].pos, xy)
                }
            }
            // Results arrive asynchronously. Restore only the field that was edited.
            Change::Tag(i, saved) => std::mem::swap(&mut self.nodes[*i].tag, saved),
            Change::Title(i, s) => std::mem::swap(&mut self.nodes[*i].name, s),
            Change::References(i, r) => std::mem::swap(&mut self.nodes[*i].refs, r),
            Change::SelectedTake(i, previous) => {
                let n = &mut self.nodes[*i];
                let current = n.main;
                n.choose(*previous);
                *previous = current;
            }
            Change::Imported(i, art, saved) => {
                let n = &mut self.nodes[*i];
                std::mem::swap(&mut n.name, saved);
                if redo {
                    n.versions.insert(0, *art);
                } else {
                    n.versions.remove(0);
                }
                n.main = 0;
                n.art = n.versions.first().copied().unwrap_or(graph::EMPTY);
            }
            Change::Reorder(i, j) => self.layers.swap(*i, *j),
            Change::Wire(pair) => {
                if let Some(i) = self.wires.iter().position(|e| *e == *pair) {
                    self.wires.remove(i);
                } else {
                    self.wires.push(*pair)
                }
            }
        }
        if redo {
            self.history.previous.push(change)
        } else {
            self.history.next.push(change)
        }
        true
    }
}
impl Desk {
    pub fn stage_ui(&self) -> &Interaction {
        &self.state().canvas
    }
    pub fn edit_ui(&mut self) -> &mut Interaction {
        &mut self.active().canvas
    }
    pub fn board_mut(&mut self) -> &mut Board {
        let i = self.board_id();
        &mut self.boards[i]
    }
    pub fn selected_nodes(&self) -> Vec<usize> {
        self.state()
            .selected
            .into_iter()
            .chain(self.stage_ui().additional.iter().copied())
            .filter(|i| self.board().alive(*i))
            .collect()
    }
    pub fn cancel_board_action(&mut self) {
        if !self.is_canvas() {
            return;
        }
        self.end_name();
        if self.stage_ui().drag {
            self.rollback_move();
        }
        let ui = self.edit_ui();
        ui.source = None;
        ui.wire = None;
        ui.menu = None;
        ui.moving.clear();
        ui.drag = false;
        ui.placement = None;
        ui.pending_ref = None;
        ui.target = None;
        ui.rubber = None;
        ui.hovered = None;
        ui.focus_name = None;
        ui.ghost = None;
        self.space = false;
    }
    pub fn clear_selection(&mut self) {
        self.end_name();
        self.active().selected = None;
        let ui = self.edit_ui();
        ui.additional.clear();
        ui.editing = None;
        ui.focus_name = None;
    }
    pub fn focus_node(&mut self, i: usize) {
        if !self.board().alive(i) {
            return;
        }
        self.end_name();
        self.active().selected = Some(i);
        let ui = self.edit_ui();
        ui.additional.clear();
        ui.editing = Some(i);
        ui.menu = None;
        ui.focus_name = None;
    }
    pub fn node_name(&mut self, i: usize, tx: &mut Tx) {
        self.focus_node(i);
        self.edit_ui().rename = TextEdit::new(self.board().nodes[i].name.clone());
        self.edit_ui().focus_name = Some(i);
        tx.focus("editing-title", false);
    }
    pub fn end_name(&mut self) {
        let Some(i) = self.edit_ui().focus_name.take() else {
            return;
        };
        let name = trim(self.stage_ui().rename.text.trim(), 50);
        if !name.is_empty() && self.board().alive(i) && self.board().nodes[i].name != name {
            let b = self.board_mut();
            let old = std::mem::replace(&mut b.nodes[i].name, name);
            b.history.record(Change::Title(i, old));
        }
    }
    pub fn fit(&mut self) {
        let v = self.active();
        v.frame = None;
        v.zoom = 1.;
        v.pan = [0., 0.];
    }
    pub fn freeze(&mut self) {
        if self.state().frame.is_none() {
            self.active().frame = Some(self.board().bounds(None).unwrap_or([0.; 4]));
        }
    }
    pub fn zoom(&mut self, ratio: f32, dx: f32, dy: f32) {
        self.freeze();
        let base = self.current_eye().z / self.state().zoom;
        let v = self.active();
        let old = v.zoom;
        v.zoom = (ratio * old * base).clamp(0.05, 4.) / base;
        v.pan = [
            dx + (v.pan[0] - dx) * v.zoom / old,
            dy + (v.pan[1] - dy) * v.zoom / old,
        ];
    }
    pub fn set_zoom(&mut self, amount: f32) {
        let ratio = amount / self.current_eye().z;
        self.zoom(ratio, 0., 0.);
    }
    pub fn blank_view(&mut self) {
        let last = self.state();
        self.edit_ui().previous_view = Some((last.zoom, last.pan, last.frame));
        self.fit()
    }
    pub fn undo_board(&mut self, redo: bool) {
        self.cancel_board_action();
        let empty = self.board().is_empty();
        self.freeze();
        if self.board_mut().undo(redo) {
            self.sync_assets(self.board_id());
            self.stop_media();
            self.clear_selection();
            if self.board().is_empty() {
                self.blank_view()
            } else if empty && let Some((zoom, pan, frame)) = self.edit_ui().previous_view.take() {
                let page = self.active();
                page.pan = pan;
                page.zoom = zoom;
                page.frame = frame;
            }
        }
    }
    pub fn draft(&self, kind: Kind, name: String) -> Node {
        let mut n = Node::blank(kind, name, [0., 0.]);
        n.provider = self.providers.defaults[usize::from(kind == Kind::Video)];
        let eye = self.current_eye();
        let available = (eye.size[1] - 337.).max(152.);
        if n.height() * eye.z > available && eye.z <= 1.05 {
            n.width *= available / (n.height() * eye.z);
        }
        n
    }
    pub fn make_node(&mut self, kind: Kind, tx: &mut Tx) {
        let b = self.board_id();
        let k = self.boards[b]
            .nodes
            .iter()
            .filter(|n| n.kind == kind)
            .count()
            + 1;
        let name = format!("{} {k}", kind.label());
        let node = self.draft(kind, name);
        let index = self.insert(node);
        let field = if kind.text() {
            format!("edit-text-{index}")
        } else {
            format!("node-prompt-{index}")
        };
        tx.focus(field, false);
    }
    pub fn add_node(&mut self, art: usize, name: &str) {
        let kind = match art {
            graph::EMPTY if name.contains("视频") => Kind::Video,
            _ => Kind::media(art),
        };
        let mut n = Node::new(art, 0., 0., kind.dimensions()[0], None);
        n.kind = kind;
        if kind.text() {
            n.prompt = TextEdit::new(name).with_return_inserts_newline(true);
            n.name = "文本".to_owned()
        } else {
            n.name = name.into();
        }
        self.insert(n);
    }
    pub fn free_position(&self, n: &Node, eye: Eye) -> [f32; 2] {
        let xy = self.stage_ui().placement;
        let mut centre =
            xy.unwrap_or_else(|| eye.world([eye.centre[0], (eye.size[1] * 0.41).max(210.)]));
        if xy.is_none() {
            if let Some(a) = self.stage_ui().source.filter(|i| self.board().alive(*i)) {
                let source = &self.board().nodes[a];
                centre = [
                    source.pos[0] + source.width + n.width * 0.5 + 108.,
                    source.centre()[1],
                ];
            }
            let dx = n.width + 85.;
            let dy = n.height() + 110.;
            let targets = [
                [0., 0.],
                [1., 0.],
                [-1., 0.],
                [0., 1.],
                [1., 1.],
                [-1., 1.],
                [0., -1.],
                [1., -1.],
                [-1., -1.],
            ];
            if let Some(p) = targets
                .iter()
                .map(|[x, y]| [centre[0] + x * dx, centre[1] + y * dy])
                .find(|p| {
                    let q = eye.map(*p);
                    q[0] > 80.
                        && q[0] < eye.size[0] - 60.
                        && q[1] > 68.
                        && q[1] < eye.size[1] - 65.
                        && self.board().nodes.iter().filter(|k| !k.hidden).all(|k| {
                            let m = k.centre();
                            (m[0] - p[0]).abs() > (n.width + k.width) * 0.5 + 22.
                                || (m[1] - p[1]).abs() > (n.height() + k.height()) * 0.5 + 35.
                        })
                })
            {
                centre = p
            } else {
                while self
                    .board()
                    .nodes
                    .iter()
                    .any(|k| !k.hidden && dist(k.centre(), centre) < 24.)
                {
                    centre[0] += 47.;
                    centre[1] += 35.;
                }
            }
        }
        // Keep the pointer as anchor wherever possible, but don't cut off the first
        // node or its upper actions when the user double clicks near a window edge.
        self.guarded_position(n, eye, centre)
    }
    pub fn guarded_position(&self, n: &Node, eye: Eye, mut centre: [f32; 2]) -> [f32; 2] {
        let [screen_x, screen_y] = eye.map(centre);
        let hw = n.width * eye.z * 0.5;
        let hh = n.height() * eye.z * 0.5;
        let reserve = if matches!(self.tabs.active, Page::Canvas(_)) {
            85.
        } else {
            31.
        };
        let guarded = |v: f32, lo: f32, hi: f32| {
            if hi < lo {
                (lo + hi) * 0.5
            } else {
                v.clamp(lo, hi)
            }
        };
        centre = eye.world([
            guarded(screen_x, reserve + hw, eye.size[0] - hw - 30.),
            guarded(screen_y, hh + 147., eye.size[1] - hh - 74.),
        ]);
        [centre[0] - n.width / 2., centre[1] - n.height() / 2.]
    }
    pub fn insert(&mut self, mut n: Node) -> usize {
        self.freeze();
        let eye = self.current_eye();
        n.pos = self.free_position(&n, eye);
        let source = self.edit_ui().source.take();
        let board = self.board_id();
        let doc = &mut self.boards[board];
        let id = doc.append(n);
        if let Some(from) = source
            && doc.can_link(from, id)
        {
            doc.wires.push((from, id));
        }
        doc.history.record(Change::Visible(vec![id]));
        self.edit_ui().placement = None;
        self.edit_ui().previous_view = None;
        self.edit_ui().wire = None;
        self.dialog = Dialog::None;
        self.focus_node(id);
        self.sync_assets(board);
        id
    }
    pub fn pick_node(&mut self, i: usize) {
        if let Some(from) = self.edit_ui().source.take() {
            self.link(from, i)
        } else {
            self.focus_node(i)
        }
    }
    pub fn link(&mut self, from: usize, to: usize) {
        self.edit_ui().source = None;
        self.edit_ui().wire = None;
        if self.board_mut().toggle(from, to) {
            self.focus_node(to)
        } else {
            self.alert("这次连线会形成循环，已取消")
        }
    }
    pub fn node_ref(&mut self, i: usize) {
        self.focus_node(i);
        self.quote(self.board().nodes[i].art);
    }
    pub fn main_take(&mut self, index: usize) {
        self.stop_media();
        if let Some(i) = self.state().selected
            && self.board().alive(i)
        {
            let b = self.board_mut();
            let node = &mut b.nodes[i];
            if index >= node.versions.len() || index == node.main {
                return;
            }
            b.history.record(Change::SelectedTake(i, node.main));
            node.choose(index);
            let video = node.kind == Kind::Video;
            self.dialog = Dialog::None;
            self.alert(if video {
                "已切换画布主视频，分镜选用保持不变"
            } else {
                "已切换主图，分镜选用保持不变"
            });
        }
    }
    pub fn delete_nodes(&mut self) {
        let ids = self.selected_nodes();
        if ids.is_empty() {
            return;
        }
        self.stop_media();
        self.cancel_board_action();
        self.clear_selection();
        self.freeze();
        let b = self.board_mut();
        for i in &ids {
            b.nodes[*i].hidden = true
        }
        b.history.record(Change::Visible(ids));
        if b.is_empty() {
            self.blank_view()
        }
        self.dialog = Dialog::None;
    }
    pub fn copy_nodes(&mut self) {
        let ids = self.selected_nodes();
        if ids.is_empty() {
            return;
        }
        let b = self.board();
        let wires = b
            .wires
            .iter()
            .filter_map(|(a, z)| {
                Some((
                    ids.iter().position(|i| i == a)?,
                    ids.iter().position(|i| i == z)?,
                ))
            })
            .collect();
        let nodes = ids.iter().map(|i| b.nodes[*i].clone()).collect();
        self.paste = Some(CopySet { nodes, wires });
    }
    pub fn paste_nodes(&mut self) {
        let Some(mut clip) = self.paste.clone() else {
            return;
        };
        let first = clip.nodes[0].centre();
        let target = self
            .edit_ui()
            .placement
            .take()
            .unwrap_or([first[0] + 46., first[1] + 42.]);
        let mut ids = vec![];
        self.freeze();
        let b = self.board_mut();
        for n in &mut clip.nodes {
            n.pos[0] += target[0] - first[0];
            n.pos[1] += target[1] - first[1];
            n.group = None;
            n.prompt.focused = false;
            ids.push(b.append(n.clone()));
        }
        for &(a, z) in &clip.wires {
            b.wires.push((ids[a], ids[z]));
        }
        b.history.record(Change::Visible(ids.clone()));
        self.focus_node(ids[0]);
        self.edit_ui().additional = ids[1..].to_vec();
        self.paste = Some(clip);
        self.dialog = Dialog::None;
    }
    pub fn graph_drag(&mut self, eye: Eye, i: usize, group: bool, d: &mut Drag, tx: &mut Tx) {
        tx.instant();
        match d.phase {
            Phase::Down => {
                self.tabs.over = None;
                self.tv.pending = None;
                if self.space || self.stage_ui().hand {
                    d.data = 1.;
                    d.data_xy = self.state().pan;
                    return;
                }
                let existing = self.selected_nodes();
                let ids = if group {
                    self.board()
                        .nodes
                        .iter()
                        .enumerate()
                        .filter_map(|(k, n)| (!n.hidden && n.group == Some(i)).then_some(k))
                        .collect::<Vec<_>>()
                } else if existing.contains(&i) {
                    existing
                } else {
                    vec![i]
                };
                self.edit_ui().moving = ids
                    .iter()
                    .map(|k| (*k, self.board().nodes[*k].pos))
                    .collect();
            }
            Phase::Move | Phase::Up => {
                if d.data > 0. {
                    if d.dx.hypot(d.dy) >= 3. {
                        self.tap_media = false;
                    }
                    self.active().pan = if d.cancelled() {
                        d.data_xy
                    } else {
                        [d.data_xy[0] + d.dx, d.data_xy[1] + d.dy]
                    };
                    return;
                }
                if d.cancelled() {
                    self.rollback_move();
                    return;
                }
                if !self.stage_ui().drag && d.dx.hypot(d.dy) < 4. {
                    if d.phase == Phase::Up {
                        self.edit_ui().moving.clear();
                        if !group && let Some(target) = self.edit_ui().target.take() {
                            self.link(i, target);
                        } else if !group && tx.mods().shift {
                            self.toggle_selection(i)
                        } else if !group {
                            let prev = self.state().selected;
                            let connecting = self.stage_ui().source.is_some();
                            self.pick_node(i);
                            if connecting {
                                return;
                            }
                            let n = &self.board().nodes[i];
                            if n.kind.text() {
                                tx.focus(format!("edit-text-{i}"), false);
                            } else if TAKES.contains(&n.art) && (prev == Some(i) || self.tv.hover) {
                                self.toggle_node(i)
                            }
                        }
                    }
                    return;
                }
                self.freeze();
                self.edit_ui().drag = true;
                let b = self.board_id();
                let origin = &self.work[&self.tabs.active].canvas.moving;
                for &(index, [x, y]) in origin {
                    self.boards[b].nodes[index].pos = [x + d.dx / eye.z, y + d.dy / eye.z];
                }
                if d.phase == Phase::Up {
                    let moves = std::mem::take(&mut self.edit_ui().moving);
                    self.edit_ui().drag = false;
                    if !group && !self.selected_nodes().contains(&i) {
                        self.focus_node(i);
                    }
                    if !moves.is_empty() {
                        self.board_mut().history.record(Change::Move(moves));
                    }
                }
            }
        }
    }
    pub fn toggle_selection(&mut self, i: usize) {
        let mut ids = self.selected_nodes();
        if ids.contains(&i) {
            ids.retain(|v| *v != i)
        } else {
            ids.insert(0, i)
        }
        self.set_selection(ids)
    }
    pub fn set_selection(&mut self, mut ids: Vec<usize>) {
        self.clear_selection();
        if !ids.is_empty() {
            self.active().selected = Some(ids.remove(0));
            self.edit_ui().additional = ids;
        }
    }
    fn rollback_move(&mut self) {
        let moved = std::mem::take(&mut self.edit_ui().moving);
        for (id, xy) in moved {
            self.board_mut().nodes[id].pos = xy
        }
        self.edit_ui().drag = false;
    }
}
pub fn dist(p: [f32; 2], q: [f32; 2]) -> f32 {
    (p[0] - q[0]).hypot(p[1] - q[1])
}
