//! Resolve a navigation intent exactly once, after the requested project
//! has opened. Failed opens keep the launcher draft and the current tab.
use super::*;
use paida_service::{
    Operation,
    operations::{Create, Link, Type},
};
use std::collections::VecDeque;

pub(in crate::studio::shell) enum Intent {
    Go(Stage),
    Read(Id),
    Locate(Id, f32, f32),
    Tool(Tool),
    PickImage(Tool),
    Media(PathBuf, Option<Tool>),
    Idea(Source, String, Option<PathBuf>),
}
pub(in crate::studio::shell) enum Arrival {
    Reference(Id),
    Mention,
    Character,
    Retouch(Tool),
    CardRetouch,
}
impl Studio {
    /// The same user-picked image opens in the existing local mask editor
    /// only if its project, canvas and selection are still current.
    pub(in crate::studio) fn retouch_after_upload(&mut self, task: Id) {
        self.shell
            .work
            .incoming
            .push_back((task, Arrival::CardRetouch));
    }

    pub(in crate::studio::shell) fn launch(&mut self, path: Option<PathBuf>, intent: Intent) {
        if self.project_transition_pending() {
            return;
        }
        self.dismiss_hub();
        self.gen_ui.close_page();
        let drama = matches!(
            intent,
            Intent::Idea(Source::Drama, ..)
                | Intent::Go(Stage::Script | Stage::Assets | Stage::AssetList)
        ) || (self.shell.home_visible
            && self.shell.hub.section == Section::Drama
            && matches!(
                intent,
                Intent::Tool(_) | Intent::PickImage(_) | Intent::Media(..)
            ));
        self.shell.hub.pending = Some(intent);
        let result = match path {
            Some(path) => self.begin_open(path),
            None if drama => self.new_document(ProjectKind::Drama),
            None => self.new_canvas(),
        };
        match result {
            Err(e) => {
                self.abort_intent();
                self.session.jobs.note(e);
            }
            Ok(()) if !self.project_transition_pending() => self.complete_intent(),
            _ => {}
        }
    }
    pub(in crate::studio) fn abort_intent(&mut self) {
        self.shell.hub.pending = None;
    }
    pub(in crate::studio) fn complete_intent(&mut self) {
        let Some(intent) = self.shell.hub.pending.take() else {
            return;
        };
        match intent {
            Intent::Go(stage) => self.enter_home_stage(stage),
            Intent::Locate(id, w, h) => {
                self.enter_stage(self.shell.work.canvas());
                self.locate_node(id, w, h);
            }
            Intent::Read(id) => {
                self.enter_stage(self.shell.work.canvas());
                self.select(id, false);
                self.show_director(Some(id));
            }
            Intent::Media(file, tool) => {
                self.enter_stage(self.shell.work.canvas());
                self.attach_intake(file, tool.map(Arrival::Retouch));
            }
            Intent::PickImage(tool) => {
                self.enter_stage(self.shell.work.canvas());
                self.show_dialog(Dialog::Images(tool));
            }
            Intent::Tool(tool) => self.tool_on_board(tool),
            Intent::Idea(source, text, media) => {
                let script = source == Source::Drama;
                let title = if script { "剧本" } else { "创作想法" };
                let Some(id) = self.save_writing(title, &text, vec![]) else {
                    return;
                };
                if let Some(path) = media {
                    self.attach_intake(path, Some(Arrival::Reference(id)));
                }
                if script {
                    self.shell.hub.script = files::multiline("");
                    self.shell.hub.script_asset = None;
                    self.enter_home_stage(if self.shell.hub.intake == 2 {
                        Stage::Assets
                    } else {
                        Stage::Script
                    });
                } else {
                    self.shell.hub.idea = TextEdit::default();
                    self.shell.hub.asset = None;
                    self.show_director(Some(id));
                }
            }
        }
    }
    pub(in crate::studio::shell) fn start_idea(&mut self, source: Source) {
        if source == Source::Director {
            self.save_director();
            return;
        }
        let hub = &self.shell.hub;
        let (mut text, file) = match source {
            Source::Home => (hub.idea.text.clone(), &hub.asset),
            Source::Drama => (drama::script_text(hub), &hub.script_asset),
            _ => return,
        };
        if text.trim().is_empty() && file.is_none() {
            return;
        }
        if text.len() > files::MAX_SCRIPT {
            self.session
                .jobs
                .note("内容超过 32 KiB，请分段保存".to_owned());
            return;
        }
        if text.trim().is_empty() {
            text.clear();
        }
        self.launch(
            None,
            Intent::Idea(source, text, file.as_ref().map(|f| f.path.clone())),
        );
    }
    pub(in crate::studio::shell) fn save_writing(
        &mut self,
        title: &str,
        text: &str,
        inputs: Vec<Id>,
    ) -> Option<Id> {
        let [w, h] = self.editor.viewport.get();
        let center = self
            .board
            .view
            .world([(w + self.shell.left(w)) * 0.5, h * 0.5]);
        use crate::canvas::AssetRole;
        let asset_role = match title {
            "导演手记" | "创作想法" => Some(AssetRole::Note),
            "剧本" => Some(AssetRole::Script),
            "分镜故事板" => Some(AssetRole::Storyboard),
            "对白与声音" => Some(AssetRole::Dialogue),
            _ => None,
        };
        let (position, title) = self.session.centered_placement(Kind::Text, center, title);
        let op = Operation::Create(Create {
            square_text: false,
            asset_role,
            kind: Type::Text,
            position,
            title: Some(title),
            prompt: Some(text.to_owned()),
            inputs,
        });
        if !self.edit(op) {
            return None;
        }
        self.session.selected.first().copied()
    }
    pub(in crate::studio) fn choose_tool(&mut self, tool: Tool, tx: &mut Tx) {
        self.dismiss_hub();
        match tool {
            Image => self.open_creation(CreateMode::Image),
            Video => self.open_creation(CreateMode::Video),
            Scene | Retouch => self.show_dialog(Dialog::Images(tool)),
            Board
                if self.shell.home_visible
                    && self
                        .recent_indices(self.shell.hub.section == Section::Drama)
                        .next()
                        .is_some() =>
            {
                self.show_dialog(Dialog::Projects(Stage::Shots))
            }
            _ if self.shell.home_visible => self.launch(None, Intent::Tool(tool)),
            _ => self.tool_on_board(tool),
        }
        tx.instant();
    }
    fn tool_on_board(&mut self, tool: Tool) {
        self.enter_stage(self.shell.work.canvas());
        match tool {
            Sound => {
                if self
                    .save_writing("对白与声音", "人物\n\n对白\n\n声音参考\n", vec![])
                    .is_some()
                {
                    self.enter_stage(Stage::Script);
                }
            }
            Role | Place => {
                let [w, h] = self.editor.viewport.get();
                let center = self
                    .board
                    .view
                    .world([(w + self.shell.left(w)) * 0.5, h * 0.5]);
                let name = if tool == Role { "角色" } else { "场景" };
                let (pos, title) = self.session.centered_placement(Kind::Image, center, name);
                self.create_node(Kind::Image, pos, title);
            }
            Board => self.enter_stage(Stage::Shots),
            Template => self.open_templates(),
            _ => {}
        }
    }
    pub(in crate::studio::shell) fn attach_intake(
        &mut self,
        path: PathBuf,
        after: Option<Arrival>,
    ) {
        match self.session.queue_import(None, path) {
            Ok(task) => {
                if let Some(after) = after {
                    self.shell.work.incoming.push_back((task, after));
                }
            }
            Err(e) => self.session.jobs.note(e),
        }
    }
    pub(in crate::studio) fn poll_intake(&mut self, tx: &mut Tx) -> bool {
        let mut changed = self.poll_links(tx);
        if self.shell.work.incoming.is_empty() || self.project_transition_pending() {
            return changed;
        }
        let tasks = std::mem::take(&mut self.shell.work.incoming);
        let mut pending = VecDeque::new();
        for (task, after) in tasks {
            let Some(receipt) = self.session.jobs.receipt(task) else {
                continue;
            };
            if matches!(receipt.status, "running" | "stopping") {
                pending.push_back((task, after));
                continue;
            }
            let Some(id) = receipt.node_id.filter(|_| receipt.status == "completed") else {
                continue;
            };
            if self
                .board
                .canvas_for_node(id)
                .is_some_and(|origin| origin != self.board.active_canvas_id())
            {
                pending.push_back((task, after));
                continue;
            }
            changed = true;
            match after {
                Arrival::Mention => self.add_reference(id),
                Arrival::Character => {
                    if self
                        .session
                        .board
                        .get(id)
                        .is_some_and(|n| n.kind == Kind::Image)
                    {
                        self.mark_asset(id, crate::canvas::AssetRole::Character);
                    }
                }
                Arrival::Reference(to) => {
                    if self.board.get(to).is_some() && self.board.get(id).is_some() {
                        self.edit(Operation::Connect(Link { from: id, to }));
                        if self.shell.work.stage == Stage::Script {
                            self.select(to, false);
                        }
                    }
                }
                Arrival::Retouch(_) | Arrival::CardRetouch => {
                    let active = !self.shell.home_visible
                        && !self.shell.blocking()
                        && self.shell.work.stage.on_canvas()
                        && self.gen_ui.page().is_none()
                        && self.session.selected.as_slice() == [id];
                    if !active {
                        self.session.jobs.note("参考图已导入，可在图片节点上继续");
                    } else if let Arrival::Retouch(tool) = after {
                        self.edit_image(id, tool);
                    } else {
                        self.open_sheet(id, lab::Entry::Inpaint, true);
                    }
                }
            }
        }
        self.shell.work.incoming = pending;
        changed
    }
    pub(in crate::studio::shell) fn edit_image(&mut self, id: Id, tool: Tool) {
        self.dismiss_hub();
        self.enter_stage(self.shell.work.canvas());
        self.select(id, false);
        self.open_sheet(
            id,
            if tool == Scene {
                lab::Entry::Scene
            } else {
                lab::Entry::Edit
            },
            true,
        );
    }
}
