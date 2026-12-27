//! One editable prompt per storyboard selection. An edit targets the actual
//! video node, and shares the canvas undo journal and the IME edit grouping.
use super::*;
use paida_service::{
    Access,
    dispatch::Request,
    operations::{Batch, ConnectCreated, ConnectCreatedTo, GraphEdit, Many},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(in crate::studio::shell::production) struct Stories {
    pub(super) selected: BTreeMap<Id, Id>,
    pub(in crate::studio::shell::production) tiled: BTreeSet<Id>,
    pub(super) screen: Option<Id>,
    pub(super) input: TextEdit,
    editing: Option<Target>,
}

struct Target {
    project: PathBuf,
    board: Id,
    video: Id,
    base: String,
    revision: Option<u64>,
}

impl Stories {
    pub(in crate::studio::shell::production) fn blocking(&self) -> bool {
        self.screen.is_some() || self.input.focused
    }
    pub(in crate::studio::shell::production) fn suspend(&mut self) {
        self.screen = None;
        self.editing = None;
        self.input = TextEdit::new("");
    }
    pub(super) fn editing(&self, story: Id, clip: Id) -> bool {
        self.editing
            .as_ref()
            .is_some_and(|e| e.board == story && e.video == clip)
    }
}

fn field(text: String) -> TextEdit {
    TextEdit::new(text).with_return_inserts_newline(true)
}

impl Studio {
    pub(super) fn valid_story(&self, story: Id) -> bool {
        self.drama_canvas()
            && self
                .board
                .get(story)
                .is_some_and(|n| n.role() == AssetRole::Storyboard)
    }

    pub(super) fn has_clip(&self, story: Id, video: Id) -> bool {
        self.valid_story(story)
            && self.board.get(video).is_some_and(|n| n.kind == Kind::Video)
            && self.board.inputs(story).contains(&video)
    }

    pub(in crate::studio) fn sync_story_prompt(&mut self) -> bool {
        if let Some(active) = self.shell.work.production.stories.screen
            && (!self.valid_story(active) || self.session.selected.as_slice() != [active])
        {
            // A second client can undo the card, select another one, or
            // change its role even when the screen owns keyboard focus.
            self.shell.work.production.stories.suspend();
            self.shell.work.production.close_menu();
            return true;
        }
        let Some(mut edit) = self.shell.work.production.stories.editing.take() else {
            return false;
        };
        let mut dirty = false;
        if self.session.root != edit.project
            || !self.has_clip(edit.board, edit.video)
            || self.board.nodes[&edit.video].prompt != edit.base
            || self.session.selected.as_slice() != [edit.board]
        {
            self.shell.work.production.stories.input = field(String::new());
            return true;
        }
        let input = &self.shell.work.production.stories.input;
        if !input.is_composing() && input.text != edit.base {
            let next = input.text.clone();
            match self
                .session
                .type_prompt(edit.video, next.clone(), edit.revision)
            {
                Ok(revision) => {
                    edit.revision = Some(revision);
                    edit.base = next;
                }
                Err(reason) => {
                    self.session.jobs.note(reason);
                    self.shell.work.production.stories.input = field(edit.base.clone());
                    edit.revision = None;
                }
            }
            dirty = true;
        }
        self.shell.work.production.stories.editing = Some(edit);
        dirty
    }

    pub(super) fn finish_story_edit(&mut self, tx: &mut Tx) {
        self.sync_story_prompt();
        let state = &mut self.shell.work.production.stories;
        if state.editing.take().is_some() {
            state.input = field(String::new());
            tx.blur();
        }
        tx.instant();
    }

    pub(super) fn pick_clip(&mut self, story: Id, video: Id, write: bool, tx: &mut Tx) {
        if !self.has_clip(story, video)
            || self.prompt_composing()
            || self.shell.work.production.stories.input.is_composing()
            || self.project_transition_pending()
        {
            return;
        }
        self.finish_story_edit(tx);
        if self.session.selected.as_slice() != [story]
            && !self.edit(Operation::Select(Many {
                node_ids: vec![story],
            }))
        {
            return;
        }
        let value = self.board.nodes[&video].prompt.clone();
        let state = &mut self.shell.work.production.stories;
        state.selected.insert(story, video);
        if write {
            state.input = field(value.clone());
            state.input.set_caret(value.len());
            state.editing = Some(Target {
                project: self.session.root.clone(),
                board: story,
                video,
                base: value,
                revision: None,
            });
            tx.focus("story-prompt", false);
        }
        tx.instant();
    }

    pub(in crate::studio::shell::production) fn story_keys(
        &mut self,
        key: &KeyEvent,
        tx: &mut Tx,
    ) -> Option<bool> {
        let stories = &self.shell.work.production.stories;
        if stories.editing.is_some()
            && (stories.input.focused || tx.focused() == Some("story-prompt"))
        {
            if !stories.input.is_composing()
                && (key.key == Key::Escape
                    || (key.key == Key::Enter && (key.mods.cmd || key.mods.ctrl)))
            {
                self.finish_story_edit(tx);
                return Some(true);
            }
            return Some(false);
        }
        if stories.screen.is_some() && key.key == Key::Escape {
            self.finish_story_edit(tx);
            self.shell.work.production.stories.screen = None;
            return Some(true);
        }
        None
    }

    fn story_batch(&mut self, edits: Vec<GraphEdit>) -> Option<Vec<Id>> {
        let access = Access {
            write: true,
            ..Access::default()
        };
        let out = Request::checked(access, Operation::Batch(Batch { edits }), None)
            .and_then(|req| self.commit_command(req));
        match out {
            Ok(value) => Some(
                value["results"]
                    .as_array()?
                    .iter()
                    .filter_map(|v| v["node_id"].as_u64())
                    .collect(),
            ),
            Err(e) => {
                self.session.jobs.note(e);
                None
            }
        }
    }

    /// Reserve both rectangles before writing anything. One undo removes the
    /// paired empty video and the storyboard, even on a non-empty canvas.
    pub(in crate::studio::shell::production) fn add_story(
        &mut self,
        center: Point,
        placement: Option<Point>,
        prompt: &str,
    ) {
        let [w, h] = self
            .session
            .creative_size(Kind::Text, Some(AssetRole::Storyboard));
        let [vw, vh] = self.session.creative_size(Kind::Video, None);
        let gap = 120.;
        // A point chosen in empty space can still leave the upstream
        // video on top of an existing card. Test the entire footprint.
        let anchor = placement
            .map(|[cx, cy]| [cx - (vw + gap) * 0.5, cy])
            .unwrap_or(center);
        let [x, y] = self.drama_position([w + vw + gap, h], anchor);
        let video = video_node([x, y + (h - vh) * 0.5], self.drama_title("视频", false));
        let story = GraphEdit::Create(Create {
            kind: Type::Text,
            position: [x + vw + gap, y],
            asset_role: Some(AssetRole::Storyboard),
            title: Some(self.drama_title("分镜故事板", false)),
            prompt: Some(prompt.into()),
            square_text: false,
            inputs: vec![],
        });
        let link = GraphEdit::ConnectCreated(ConnectCreated {
            from_edit: 0,
            to_edit: 1,
        });
        if let Some(ids) = self.story_batch(vec![video, story, link])
            && let [first, story, ..] = ids.as_slice()
        {
            self.shell.work.production.reset_filter();
            if self.shell.work.stage == Stage::AssetList {
                self.enter_stage(Stage::Assets);
            }
            self.shell
                .work
                .production
                .stories
                .selected
                .insert(*story, *first);
            self.edit(Operation::Select(Many {
                node_ids: vec![*story],
            }));
            self.reveal_drama_card(*story, Some(*first));
        }
    }

    pub(super) fn add_story_clip(&mut self, story: Id, tx: &mut Tx) {
        if !self.valid_story(story)
            || self.project_transition_pending()
            || self.shell.work.production.stories.input.is_composing()
        {
            return;
        }
        self.finish_story_edit(tx);
        let clips = clips(self, story);
        let n = &self.board.nodes[&story];
        let [vw, vh] = self.session.creative_size(Kind::Video, None);
        let previous = clips.len();
        let step = previous.div_ceil(2) as f32 * (vh + space::XL * 3. + space::XS);
        let shift = if previous.is_multiple_of(2) {
            -step
        } else {
            step
        };
        let anchor = [
            n.pos[0] - 120. - vw * 0.5,
            n.pos[1] + n.size[1] * 0.5 + shift,
        ];
        let position = self.session.centered_slot([vw, vh], anchor);
        let create = video_node(position, self.drama_title("视频", false));
        let link = GraphEdit::ConnectCreatedTo(ConnectCreatedTo {
            from_edit: 0,
            to: story,
        });
        let full = self.shell.work.production.stories.screen == Some(story);
        if let Some(ids) = self.story_batch(vec![create, link])
            && let Some(id) = ids.first()
        {
            self.pick_clip(story, *id, false, tx);
            if full && self.session.selected.as_slice() == [story] {
                self.shell.work.production.stories.screen = Some(story);
            } else {
                self.reveal_drama_card(story, Some(*id));
            }
        }
    }
}

fn video_node(position: Point, title: String) -> GraphEdit {
    GraphEdit::Create(Create {
        kind: Type::Video,
        position,
        title: Some(title),
        asset_role: None,
        prompt: None,
        square_text: false,
        inputs: vec![],
    })
}

pub(super) fn clips(s: &Studio, id: Id) -> Vec<&Node> {
    s.board
        .inputs(id)
        .into_iter()
        .filter_map(|id| s.board.get(id))
        .filter(|n| n.kind == Kind::Video)
        .collect()
}
