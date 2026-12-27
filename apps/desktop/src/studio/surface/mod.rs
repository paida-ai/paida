use super::*;
use crate::canvas::{Id, Point, Viewport};
use paida_service::{
    Operation,
    operations::{Empty, Many},
};
use rune::Pixels;

mod draw;
mod drop;
mod groups;
mod interact;
mod keys;
mod resize;
mod send;
pub(in crate::studio) mod tags;
mod templates;
mod wires;

#[cfg(test)]
mod tests;

pub(in crate::studio) use draw::draw;
use groups::GroupRename;
use wires::{ReconnectDrag, hit_test_wire};

#[derive(Clone, Copy, Debug)]
struct RightPan {
    without_pan: Viewport,
    last: Point,
    active: bool,
}

pub(super) struct Editor {
    pub(super) drag: Option<Point>,
    resize: Option<resize::Preview>,
    transfer: Option<send::Dialog>,
    pub(super) marquee: Option<(Point, Point)>,
    right_pan: Option<RightPan>,
    pub(super) panning: bool,
    pub(super) wire_phase: f32,
    pub(super) hide_wires: bool,
    pub(super) map: bool,
    pub(super) view_menu: Option<controls::view::Menu>,
    pub(super) tag_picker: Option<tags::Picker>,
    pub wire: Option<(Id, bool, Point)>,
    pub(super) hovered_node: Option<Id>,
    reconnect: Option<ReconnectDrag>,
    pub(super) selected_link: Option<(Id, Id)>,
    pub(super) group_drag: Option<(Id, Point)>,
    group_rename: Option<GroupRename>,
    drop_hover: Option<drop::DropHover>,
    pub(super) clipboard: Vec<Id>,
    pub(super) clipboard_paste_count: usize,
    pub(super) template_open: bool,
    pub(super) template_hot: usize,
    pub select_tool: bool,
    pub grid: [Pixels; 2],
    pub viewport: std::cell::Cell<Point>,
    pub(super) initial_view: Option<Viewport>,
}

impl Editor {
    pub(super) fn reset_canvas(&mut self) {
        self.drag = None;
        self.resize = None;
        self.transfer = None;
        self.marquee = None;
        self.right_pan = None;
        self.panning = false;
        self.group_drag = None;
        self.group_rename = None;
        self.view_menu = None;
        self.tag_picker = None;
        self.wire = None;
        self.reconnect = None;
        self.selected_link = None;
        self.hovered_node = None;
        self.drop_hover = None;
        self.template_open = false;
        self.initial_view = None;
        self.clipboard.clear();
        self.clipboard_paste_count = 0;
    }
    pub(super) fn toggle_wires(&mut self) {
        self.hide_wires = !self.hide_wires;
        self.selected_link = None;
        self.reconnect = None;
        self.wire = None;
    }

    pub fn new() -> Self {
        Self {
            drag: None,
            resize: None,
            transfer: None,
            marquee: None,
            right_pan: None,
            panning: false,
            wire_phase: 0.35,
            hide_wires: false,
            map: false,
            view_menu: None,
            tag_picker: None,
            wire: None,
            hovered_node: None,
            reconnect: None,
            selected_link: None,
            group_drag: None,
            group_rename: None,
            drop_hover: None,
            clipboard: Vec::new(),
            clipboard_paste_count: 0,
            template_open: false,
            template_hot: 0,
            select_tool: true,
            grid: paida_ui::welcome::grid_tiles(),
            viewport: std::cell::Cell::new([1360., 850.]),
            initial_view: Some(Viewport::default()),
        }
    }
}

impl Studio {
    pub(super) fn after_edit(&mut self) {
        if self.editor.resize.is_some_and(|p| !p.current(self)) {
            self.editor.resize = None;
        }
        self.retain_valid_audio();
        if self.deck.active().is_some_and(|t| {
            self.session
                .board
                .get(t.node)
                .is_none_or(|n| n.roll.clip(t.take).is_none())
        }) {
            self.deck.stop();
            self.reconcile()
        }
        if let Some((a, b)) = self.editor.selected_link
            && (!self.session.board.has_link(a, b)
                || (!self.session.selected.is_empty() && self.editor.reconnect.is_none()))
        {
            self.editor.selected_link = None;
        }
        if self
            .editor
            .wire
            .is_some_and(|(id, _, _)| self.board.get(id).is_none())
        {
            self.editor.wire = None;
        }
        if self
            .editor
            .reconnect
            .is_some_and(|d| !self.board.has_link(d.old_from, d.old_to))
        {
            self.editor.reconnect = None;
        }
        if let Some(rename) = &self.editor.group_rename
            && !self.session.board.groups.contains_key(&rename.group_id)
        {
            self.editor.group_rename = None;
        }
        if self
            .editor
            .tag_picker
            .is_some_and(|p| self.board.get(p.id).is_none())
        {
            self.editor.tag_picker = None;
        }
        self.draft
            .rebind(&self.session.board, self.session.selected.first().copied());
        self.configure_prompt_input();
    }
    pub fn undo(&mut self) {
        self.edit(Operation::Undo(Empty {}));
    }
    pub fn redo(&mut self) {
        self.edit(Operation::Redo(Empty {}));
    }
    pub fn delete_selection(&mut self) {
        if let Some((from, to)) = self.editor.selected_link.take() {
            self.edit(Operation::Disconnect(paida_service::operations::Link {
                from,
                to,
            }));
            return;
        }
        if !self.session.selected.is_empty() {
            self.edit(Operation::Delete(Many {
                node_ids: self.session.selected.clone(),
            }));
        }
    }
    pub(super) fn select(&mut self, id: Id, add: bool) {
        self.editor.selected_link = None;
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
        if let Some(p) = self.editor.resize.filter(|p| p.id == id) {
            return self.board.view.screen(p.pos);
        }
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
        } else if let Some((gid, d)) = self.editor.group_drag
            && self
                .session
                .board
                .groups
                .get(&gid)
                .is_some_and(|g| g.members.contains(&id))
        {
            xy[0] += d[0];
            xy[1] += d[1];
        }
        xy
    }
    pub(super) fn moving_nodes(&self) -> bool {
        self.editor.drag.is_some()
            || self.editor.group_drag.is_some()
            || self.editor.resize.is_some()
    }
    pub(super) fn manipulating_canvas(&self) -> bool {
        self.moving_nodes()
            || self.editor.marquee.is_some()
            || self.editor.wire.is_some()
            || self.editor.reconnect.is_some()
            || self.editor.panning
            || self.editor.right_pan.is_some()
    }

    pub(super) fn editor_blocking(&self) -> bool {
        self.editor.transfer.is_some()
            || self.editor.resize.is_some()
            || self.editor.template_open
            || self.editor.view_menu.is_some()
            || self.editor.tag_picker.is_some()
            || self.editor.group_rename.is_some()
            || self.audio_blocking()
    }
    pub(super) fn has_highlighted_wire(&self) -> bool {
        wires::animated_edge_visible(self)
    }
    pub(super) fn editor_poll(&mut self, clock: f64, reduce: bool, tx: &mut Tx) -> bool {
        if !self.snapshot
            && !reduce
            && self.covered.is_none()
            && !self.shell.home_visible
            && self.gen_ui.page().is_none()
            && self.shell.work.stage.on_canvas()
            && !self.shell.preferences
            && !self.gen_ui.visible()
            && !self.lab.expanded
            && !self.deck.expanded()
            && self.compare.is_none()
            && self.has_highlighted_wire()
        {
            let next = (clock / tone::duration::WIRE_SWEEP).rem_euclid(1.) as f32;
            self.editor.wire_phase = next;
            tx.wake_after(Duration::from_millis(16));
            return true;
        }
        false
    }
    pub(super) fn editor_overlay(&self, w: f32, h: f32) -> Option<El> {
        if let Some(dialog) = &self.editor.transfer {
            return Some(send::overlay(self, dialog, w, h));
        }
        if let Some(picker) = self.editor.tag_picker {
            return picker.overlay(self, w, h);
        }
        if let Some(menu) = self.editor.view_menu {
            return Some(controls::view::overlay(self, menu, w, h));
        }
        if self.editor.template_open {
            return Some(templates::overlay(self, w, h));
        }
        if let Some(rename) = &self.editor.group_rename {
            return Some(groups::rename_overlay(rename, w, h));
        }
        None
    }
    pub(crate) fn open_templates(&mut self) {
        self.sync_text();
        self.shell.reset_hover();
        self.editor.template_open = true;
        self.editor.template_hot = 0;
    }
    pub(crate) fn open_group_rename(&mut self, group_id: Id, tx: &mut Tx) {
        let Some((title, color)) = self
            .session
            .board
            .groups
            .get(&group_id)
            .map(|g| (g.title.clone(), g.color))
        else {
            return;
        };
        self.sync_text();
        self.shell.reset_hover();
        let mut input = rune::TextEdit::new(&title);
        input.set_selection(0, title.len());
        self.editor.group_rename = Some(GroupRename {
            group_id,
            input,
            color,
            error: None,
        });
        tx.focus("group-name", false);
        tx.instant();
    }
    pub(in crate::studio) fn copied_stage(&self) -> Option<Id> {
        let [id] = self.editor.clipboard.as_slice() else {
            return None;
        };
        self.board.project_node(*id)?.stage.as_ref().map(|_| *id)
    }

    pub(crate) fn paste_clipboard(&mut self) {
        if let Some(source) = self.copied_stage()
            && self.board.get(source).is_none()
        {
            let [w, h] = self.editor.viewport.get();
            let center = self
                .board
                .view
                .world([(w + self.shell.left(w)) * 0.5, h * 0.5]);
            let (position, _) = self.session.centered_placement(Kind::Stage3D, center, "");
            self.edit(Operation::StageCreate(
                paida_service::operations::StageCreate {
                    position,
                    source_node_id: Some(source),
                    title: None,
                    template: None,
                    inputs: Vec::new(),
                },
            ));
            return;
        }
        let live: Vec<Id> = self
            .editor
            .clipboard
            .iter()
            .copied()
            .filter(|id| self.session.board.get(*id).is_some())
            .collect();
        if live.is_empty() {
            self.session.jobs.note("剪贴板为空");
            return;
        }
        self.editor.clipboard_paste_count += 1;
        let step = 48. * self.editor.clipboard_paste_count as f32;
        self.edit(Operation::CloneNodes(
            paida_service::operations::CloneNodes {
                node_ids: live,
                offset: Some([step, step]),
                anchor: None,
                keep_external_inputs: false,
            },
        ));
    }
    pub(crate) fn copy_selection(&mut self) {
        if self.session.selected.is_empty() {
            return;
        }
        self.editor.clipboard = self.session.selected.clone();
        self.editor.clipboard_paste_count = 0;
        self.session
            .jobs
            .note(format!("已复制 {} 个节点", self.editor.clipboard.len()));
    }
    pub(crate) fn clone_ids(&mut self, node_ids: Vec<Id>) {
        if node_ids.is_empty() {
            return;
        }
        self.edit(Operation::CloneNodes(
            paida_service::operations::CloneNodes {
                node_ids,
                offset: Some([48., 48.]),
                anchor: None,
                keep_external_inputs: false,
            },
        ));
    }
}

pub(super) fn bounds(a: Point, b: Point) -> (Point, Point) {
    (
        [a[0].min(b[0]), a[1].min(b[1])],
        [a[0].max(b[0]), a[1].max(b[1])],
    )
}
