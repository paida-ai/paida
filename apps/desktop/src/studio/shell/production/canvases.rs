//! Project tabs own the conversation history and panel position. Unsent
//! references and writing drafts stay with the canvas where they were made.
use super::*;
use paida_service::operations::CanvasSwitch;
use std::mem;

#[derive(Default)]
pub(super) struct CanvasDraft {
    message: TextEdit,
    refs: Vec<Id>,
    script_id: Option<Id>,
    shot_id: Option<Id>,
    offset: usize,
}

impl Studio {
    /// An asset, manuscript or shot is selected by its project-wide node
    /// ID. Switch through the regular host path before editing or playback.
    pub(in crate::studio::shell) fn activate_origin(&mut self, id: Id) -> bool {
        if self.board.get(id).is_some() {
            return true;
        }
        if !self.shell.work.production.active || self.project_transition_pending() {
            return false;
        }
        let Some(canvas_id) = self.board.canvas_for_node(id) else {
            return false;
        };
        let stage = self.shell.work.stage;
        let offset = self.shell.work.offset;
        if !self.edit(Operation::CanvasSwitch(CanvasSwitch { canvas_id })) {
            return false;
        }
        self.shell.work.stage = stage;
        if !stage.in_assets() {
            self.shell.work.offset = offset;
        }
        self.set_production_mode(stage);
        self.session.save_soon();
        self.board.get(id).is_some()
    }

    pub(super) fn switch_production_canvas(&mut self, canvas_id: Id, tx: &mut Tx) {
        if !self.shell.work.production.active || self.project_transition_pending() {
            return;
        }
        if self.board.active_canvas_id() == canvas_id
            || self.edit(Operation::CanvasSwitch(CanvasSwitch { canvas_id }))
        {
            if self.shell.work.stage != Stage::Assets {
                self.enter_stage(Stage::Assets);
            }
            self.session.save_soon();
            tx.focus("production-switch", false);
        }
        tx.instant();
    }

    /// Also run for an authorized desktop MCP switch. Session has already
    /// committed the page and its history. Do not change project or tab.
    pub(in crate::studio) fn after_canvas_switch(&mut self, previous: Id) {
        let target = self.board.active_canvas_id();
        self.stop_audio_playback();
        self.close_audio_draft();
        self.over = None;
        self.scrub = None;
        self.pointer_on_controls = false;
        self.recut = None;
        self.compare_reference = None;
        self.compare = None;
        self.compare_grid = false;
        self.tasks_menu = false;
        self.tasks_filter_node = None;
        self.shell.reset_hover();
        self.shell.popup = None;
        self.shell.projects = None;
        self.dismiss_hub();
        let source = self.copied_stage();
        self.editor.reset_canvas();
        if let Some(id) = source {
            self.editor.clipboard.push(id);
        }
        let work = &mut self.shell.work;
        work.suspend();
        let next = work.production.drafts.remove(&target).unwrap_or_default();
        let draft = CanvasDraft {
            message: mem::replace(&mut work.message, next.message),
            refs: mem::replace(&mut work.refs, next.refs),
            script_id: mem::replace(&mut work.script_id, next.script_id),
            shot_id: mem::replace(&mut work.shot_id, next.shot_id),
            offset: mem::replace(&mut work.offset, next.offset),
        };
        work.production.drafts.insert(previous, draft);
        work.message.set_return_inserts_newline(true);
        work.refs.retain(|id| self.session.board.get(*id).is_some());
        work.production.reset_filter();
        if work.production.active {
            work.stage = Stage::Assets;
            self.set_production_mode(Stage::Assets);
        }
    }
}
