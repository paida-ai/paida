//! Card and storyboard shortcuts route to existing studio editors. Always
//! resolve the selected media first, never edit a guessed or missing target.
use super::*;
use paida_core::render::VideoMode;

impl Studio {
    pub(in crate::studio) fn insert_card_suggestion(&mut self, id: Id, text: &str, tx: &mut Tx) {
        if !self.activate_card_editor(id) {
            return;
        }
        let for_writing = self
            .board
            .get(id)
            .is_some_and(|n| self.separate_instruction(n));
        let field = if for_writing {
            self.instruction_mut(id)
        } else {
            &mut self.draft.input
        };
        let words = text.trim();
        if !words.is_empty() && !field.text.contains(words) && !field.is_composing() {
            field.set_caret(field.text.len());
            if !field.text.trim().is_empty() && !field.text.ends_with('\n') {
                field.insert("\n");
            }
            field.insert(words);
            if !for_writing {
                self.sync_text();
            }
        }
        tx.focus("node-prompt", false);
        tx.instant();
    }

    fn switch_video_role(&mut self, id: Id, mode: VideoMode, tx: &mut Tx) -> bool {
        if !self.board.get(id).is_some_and(|n| n.kind == Kind::Video)
            || !self.activate_card_editor(id)
        {
            return false;
        }
        let n = &self.board.nodes[&id];
        if !super::footer::supports_mode(self, n, &composer::resolve_media(self, n), mode) {
            self.session
                .jobs
                .note(format!("请先选择支持{}的视频模型", mode.label()));
            self.draft.toggle_popover(NodePopover::Model);
            tx.instant();
            return false;
        }
        self.node_mode(id, mode);
        self.draft
            .prefs_for(id)
            .map(|p| p.video_mode)
            .unwrap_or_default()
            == mode
    }
    pub(in crate::studio) fn open_card_first_frame(&mut self, id: Id, tx: &mut Tx) {
        if self.switch_video_role(id, VideoMode::FirstLastFrame, tx) {
            self.draft.toggle_popover(NodePopover::FrameSlot(true));
            tx.blur();
            tx.instant();
        }
    }
    pub(in crate::studio) fn open_card_video_reference(&mut self, id: Id, tx: &mut Tx) {
        if !self.switch_video_role(id, VideoMode::Reference, tx) {
            return;
        }
        if composer::shot::slot_available(self, id, Kind::Video) == 0 {
            self.session
                .jobs
                .note("当前模型不支持视频参考，请切换到支持视频画面的模型");
            self.draft.toggle_popover(NodePopover::Model);
        } else {
            self.draft.toggle_popover(NodePopover::AddReference);
            self.draft.video_references_only = true;
        }
        tx.blur();
        tx.instant();
    }

    fn locate_story_video(&mut self, id: Id, tx: &mut Tx) -> bool {
        if !self.drama_canvas()
            || !self.board.get(id).is_some_and(|n| n.kind == Kind::Video)
            || self.project_transition_pending()
            || self.draft.input.is_composing()
        {
            self.session.jobs.note("请先选择此画布中的关联视频");
            return false;
        }
        self.sync_text();
        let [w, h] = self.editor.viewport.get();
        if w > 0. && h > 0. {
            self.locate_node(id, w, h);
        }
        if !self.activate_card_editor(id) {
            return false;
        }
        tx.instant();
        true
    }
    pub(crate) fn focus_story_video(&mut self, id: Id, tx: &mut Tx) {
        if self.locate_story_video(id, tx) {
            tx.focus("node-prompt", false);
        }
    }
    pub(crate) fn story_video_options(&mut self, id: Id, tx: &mut Tx) {
        if self.locate_story_video(id, tx) {
            draw::toggle(self, NodePopover::Params, tx);
        }
    }
    pub(crate) fn story_video_spec(&self, n: &Node) -> String {
        if n.kind != Kind::Video {
            return "选择视频".into();
        }
        super::footer::format_label(self, n.id, &composer::resolve_media(self, n))
    }
    pub(crate) fn story_video_review(&mut self, id: Id, tx: &mut Tx) {
        if self.locate_story_video(id, tx) {
            self.open_generation_options(id);
        }
    }
    pub(crate) fn story_video_mode(&mut self, id: Id, tx: &mut Tx) {
        if self.locate_story_video(id, tx) {
            draw::toggle(self, NodePopover::VideoMode, tx);
        }
    }
    pub(crate) fn story_video_audio(&mut self, id: Id, tx: &mut Tx) {
        if self.locate_story_video(id, tx) {
            draw::toggle(self, NodePopover::Drama(Menu::Sound), tx);
        }
    }
    pub(crate) fn story_video_model_name(&self, n: &Node) -> String {
        if n.kind != Kind::Video {
            return "选择模型".into();
        }
        let rm = composer::resolve_media(self, n);
        let name = rm
            .model
            .as_ref()
            .map(|m| m.display_name())
            .unwrap_or("选择模型");
        crate::studio::services::shot_ui::model_caption(name, 144.)
    }
    fn story_video_tool(&mut self, id: Id, which: Menu, minimum: f32, tx: &mut Tx) {
        if !self.locate_story_video(id, tx) {
            return;
        }
        let [w, h] = self.editor.viewport.get();
        let center =
            self.location(id)[0] + self.board.nodes[&id].size[0] * self.board.view.zoom * 0.5;
        let width = super::placement::Lane::for_node(self, w, h, center).width();
        draw::toggle(self, NodePopover::Drama(which), tx);
        if width < minimum {
            self.draft.drama_origin = Some(Menu::Extra);
        }
    }
    pub(crate) fn story_video_style(&mut self, id: Id, tx: &mut Tx) {
        self.story_video_tool(id, Menu::Style, 580., tx);
    }
    pub(crate) fn story_video_motion(&mut self, id: Id, tx: &mut Tx) {
        self.story_video_tool(id, Menu::Camera, 788., tx);
    }
    pub(crate) fn story_video_frame(&mut self, id: Id, start: bool, tx: &mut Tx) {
        if self.locate_story_video(id, tx) {
            draw::toggle(self, NodePopover::FrameSlot(start), tx);
        }
    }

    pub(crate) fn story_video_references(&mut self, id: Id, tx: &mut Tx) {
        if self.locate_story_video(id, tx) {
            self.open_card_references(id, tx);
        }
    }
    pub(crate) fn story_video_model(&mut self, id: Id, tx: &mut Tx) {
        if self.locate_story_video(id, tx) {
            draw::toggle(self, NodePopover::Model, tx);
        }
    }
}
