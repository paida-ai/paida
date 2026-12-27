//! Tab-local workspaces share the open project and selection. Entering a room
//! does not duplicate an episode, clip, or service configuration.
use super::*;
use crate::{
    canvas::{Id, Kind},
    studio::{playback, services::SettingsSection},
};
use rune::TextEdit;
use std::collections::VecDeque;
mod project;
mod script;
mod shots;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(in crate::studio) enum Stage {
    #[default]
    Canvas,
    Assets,
    AssetList,
    Script,
    Shots,
    Edit,
}
impl Stage {
    pub(in crate::studio) fn on_canvas(self) -> bool {
        matches!(self, Self::Canvas | Self::Assets)
    }
    pub(in crate::studio) fn in_assets(self) -> bool {
        matches!(self, Self::Assets | Self::AssetList)
    }
}
#[derive(Default)]
pub(in crate::studio) struct Workspace {
    pub stage: Stage,
    pub(super) window_width: std::cell::Cell<f32>,
    pub(super) production: production::State,
    pub message: TextEdit,
    // Session-only prompts stay within their tab and canvas.
    pub(in crate::studio) instructions: std::collections::HashMap<(Id, Id), TextEdit>,
    pub refs: Vec<Id>,
    pub assistant: bool,
    pub(in crate::studio) viewed: std::collections::HashSet<crate::video::Target>,
    pub(super) floating: director::Float,
    pub(super) slots: paida_kernel::StateSlots,
    pub panel: Slide,
    pub offset: usize,
    pub script_id: Option<Id>,
    pub shot_id: Option<Id>,
    pub(in crate::studio) storyboards: bool,
    media_bin: bool,
    pub(in crate::studio::shell) incoming: VecDeque<(Id, hub::Arrival)>,
}
impl Workspace {
    pub(super) fn canvas(&self) -> Stage {
        if self.production.active {
            Stage::Assets
        } else {
            Stage::Canvas
        }
    }
    pub fn suspend(&mut self) {
        self.production.suspend();
        self.message.focused = false;
        for input in self.instructions.values_mut() {
            input.focused = false;
        }
        self.floating.suspend(&mut self.slots);
    }
    pub(super) fn tick(&mut self, clock: f64, reduce: bool) -> bool {
        let main = self
            .panel
            .step(clock, self.assistant, duration::PANEL, reduce);
        main | self.floating.tick(clock, reduce) | self.production.tick(clock, reduce)
    }
}
impl Studio {
    pub(in crate::studio) fn enter_stage(&mut self, next: Stage) {
        self.show_stage(next, false);
    }

    pub(super) fn enter_home_stage(&mut self, next: Stage) {
        self.show_stage(next, true);
    }

    fn show_stage(&mut self, next: Stage, from_home: bool) {
        if !self.leave_stage_editor() {
            return;
        }
        self.sync_text();
        self.editor.view_menu = None;
        self.editor.tag_picker = None;
        self.dismiss_hub();
        self.shell.reset_hover();
        self.shell.popup = None;
        self.bridge.menu = false;
        self.tasks_menu = false;
        self.tasks_filter_node = None;
        self.recut = None;
        self.compare_reference = None;
        self.compare = None;
        self.compare_grid = false;
        self.deck.stop();
        self.over = None;
        self.reconcile();
        // The project decides which canvas chrome it owns. A document or
        // timeline opened on a regular canvas never converts the project.
        let drama = self.board.project_kind() == ProjectKind::Drama;
        let next = match next {
            Stage::Canvas if drama => Stage::Assets,
            stage if stage.in_assets() && !drama => Stage::Canvas,
            stage => stage,
        };
        if from_home || next == Stage::Canvas || next.in_assets() {
            self.set_production_mode(next);
        }
        let work = &mut self.shell.work;
        work.stage = next;
        work.production.suspend();
        work.floating.suspend(&mut work.slots);
        if next != Stage::Canvas {
            self.shell.shelf.hide();
        }
        if drama && !next.in_assets() {
            self.prepare_project_stage(next);
            return;
        }
        let selected = self.session.selected.first().copied();
        let kind = match next {
            Stage::Script => Kind::Text,
            Stage::Shots | Stage::Edit => Kind::Video,
            Stage::Canvas | Stage::Assets | Stage::AssetList => return,
        };
        let remembered = if kind == Kind::Text {
            work.script_id
        } else {
            work.shot_id
        };
        let valid = |id: &Id| self.session.board.get(*id).is_some_and(|n| n.kind == kind);
        let id = selected
            .filter(valid)
            .or(remembered.filter(valid))
            .or_else(|| {
                self.board
                    .nodes
                    .values()
                    .find(|n| n.kind == kind && (kind == Kind::Text || n.roll.main().is_some()))
                    .map(|n| n.id)
            })
            .or_else(|| {
                self.board
                    .nodes
                    .values()
                    .find(|n| n.kind == kind)
                    .map(|n| n.id)
            });
        if let Some(id) = id {
            self.focus_document(id);
        }
    }
    fn focus_document(&mut self, id: Id) {
        self.sync_text();
        if !self.activate_origin(id) {
            return;
        }
        self.deck.stop();
        self.reconcile();
        let Some(node) = self.board.get(id) else {
            return;
        };
        match node.kind {
            Kind::Text => self.shell.work.script_id = Some(id),
            Kind::Video => self.shell.work.shot_id = Some(id),
            Kind::Image | Kind::Audio | Kind::Stage3D | Kind::Timeline => {}
        }
        self.session.selected = vec![id];
        self.sync_text();
    }
    pub(in crate::studio::shell) fn return_board(&mut self) {
        let from = self.shell.work.stage;
        let id = if from == Stage::Script || (from == Stage::Shots && self.shell.work.storyboards) {
            self.shell.work.script_id
        } else {
            self.shell.work.shot_id
        };
        self.enter_stage(self.shell.work.canvas());
        if let Some(id) = id.filter(|v| self.board.get(*v).is_some()) {
            self.session.selected = vec![id];
            self.sync_text();
        }
    }
    pub(in crate::studio::shell) fn work_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> Option<bool> {
        if self.gen_ui.page().is_some() || self.compare.is_some() || self.deck.expanded() {
            return None;
        }
        if let Some(result) = self.director_key(e, tx) {
            return Some(result);
        }
        let field = tx.focused();
        if self.writing_field(tx) {
            if e.is_command('s') {
                self.sync_text();
                if !self.shell.home_visible
                    && let Err(err) = self.flush()
                {
                    self.session.jobs.note(err.to_string());
                }
                tx.instant();
                return Some(true);
            }
            if !e.mods.cmd
                && !e.mods.ctrl
                && let Key::Text(value) = &e.key
            {
                let active = match field {
                    Some("director-input") => {
                        if self.shell.work.message.text.is_empty()
                            && matches!(value.as_str(), "/" | "／")
                        {
                            self.open_director_skills(tx);
                            return Some(true);
                        }
                        None
                    }
                    Some("drama-idea") => Some((hub::Source::Drama, &self.shell.hub.script)),
                    Some("idea") => Some((hub::Source::Home, &self.shell.hub.idea)),
                    _ => None,
                };
                if let Some((source, input)) = active
                    && input.text.is_empty()
                {
                    let command = match value.as_str() {
                        "/" | "／" => Some(hub::Dialog::Skills(source)),
                        "@" | "＠" => Some(hub::Dialog::Pick(source)),
                        _ => None,
                    };
                    if let Some(command) = command {
                        self.show_dialog(command);
                        tx.instant();
                        return Some(true);
                    }
                }
            }
            if e.key == Key::Enter && (e.mods.ctrl || e.mods.cmd) {
                match field {
                    Some("drama-idea") => self.start_idea(hub::Source::Drama),
                    Some("director-input") => self.submit_director_chat(tx),
                    Some("idea") => self.start_idea(hub::Source::Home),
                    _ => return Some(false),
                }
                tx.instant();
                return Some(true);
            }
            if e.key == Key::Escape {
                tx.blur();
                tx.instant();
                return Some(true);
            }
            return Some(false);
        }
        if self.shell.home_visible {
            return None;
        }
        if e.key == Key::Escape && self.shell.work.assistant {
            self.hide_director();
            tx.instant();
            return Some(true);
        }
        if self.shell.work.stage == Stage::AssetList && e.key == Key::Escape {
            self.enter_stage(Stage::Assets);
            tx.instant();
            return Some(true);
        }
        if self.shell.work.stage.on_canvas() {
            return None;
        }
        if e.key == Key::Escape {
            self.return_board();
            tx.instant();
            return Some(true);
        }
        if e.is_command('n') || e.is_command(',') || e.is_command('s') || e.is_command('z') {
            return None;
        }
        if e.is_command('o') {
            if e.mods.shift {
                self.choose_folder(tx);
            } else {
                self.pick(None, tx);
            }
            return Some(true);
        }
        if matches!(self.shell.work.stage, Stage::Shots | Stage::Edit)
            && playback::player_key(self, e)
        {
            tx.instant();
            return Some(true);
        }
        Some(matches!(e.key, Key::Delete | Key::Backspace | Key::Text(_)))
    }
}

pub(super) fn view(s: &Studio, window_w: f32, h: f32, insets: rune::ChromeInsets) -> El {
    s.shell.work.window_width.set(window_w);
    let w = director::workspace_width(s, window_w);
    if !s.shell.work.stage.on_canvas() {
        // List, script and shot actions can place a node without a preceding canvas draw.
        s.editor.viewport.set([w, h]);
    }
    let mut room = if s.shell.work.stage.in_assets() {
        production::view(s, w, h, insets)
    } else if s.shell.work.stage == Stage::Canvas {
        let body = crate::studio::workspace(s, w, h, insets);
        assets::show(s, w, h, body)
    } else {
        crate::studio::panel::notice(s, w, h, production(s, w, h))
    };
    room = crate::studio::bridge::menu(s, w, h, room);
    let main = el()
        .size(window_w, h)
        .fill(c(CANVAS))
        .child(room.absolute(0., 0.));
    director::draw(s, main, window_w, h)
}
fn production(s: &Studio, w: f32, h: f32) -> El {
    let bar = metrics::TITLE_BAR;
    let top = bar + metrics::STUDIO_HEAD;
    let mut page = el().size(w, h).fill(c(BG));
    let x = if s.shell.work.production.active {
        page = page.child(rail(s, h - bar).absolute(0., bar));
        metrics::STUDIO_RAIL
    } else {
        0.
    };
    let room = w - x;
    let stage = s.shell.work.stage;
    // On narrow screens the dock, access menu and return button share one row.
    let title_w = (w - 724.).clamp(90., 228.);
    page = page
        .child(s.canvas_heading(title_w).absolute(x + 12., bar + 13.))
        .child(
            controls::button(
                "return-canvas",
                "返回画布",
                88.,
                metrics::HIT,
                false,
                true,
                |s: &mut Studio, _| s.return_board(),
            )
            .absolute(x + title_w + 46., bar + 14.),
        )
        .child(
            controls::tool(
                "preferences",
                "settings",
                "设置",
                metrics::ROW,
                metrics::ROW,
                Style::Plain,
                |s: &mut Studio, _| s.open_settings(SettingsSection::Appearance),
            )
            .absolute(w - 50., bar + 12.),
        );
    let core = match stage {
        Stage::Script => script::draw(s, room, h - top),
        _ => shots::draw(s, room, h - top, stage == Stage::Edit),
    };
    page.child(core.absolute(x, top))
}
pub(super) fn rail(s: &Studio, h: f32) -> El {
    let w = metrics::STUDIO_RAIL;
    let mut rail = el()
        .size(w, h)
        .key("production-rail")
        .fill(c(if s.shell.work.stage == Stage::Assets {
            drama::RAIL
        } else {
            BG
        }))
        .child(super::panel_backing(w, h))
        .child(border(w - 1., 0., 1., h).fill(c(EDGE_SOFT)));
    let home = controls::action(
        "project-home",
        "返回首页",
        40.,
        40.,
        |s: &mut Studio, _| s.go_home(),
    )
    .center()
    .radius(radius::CONTROL)
    .hover(c(ROW.hover))
    .press(c(ROW.pressed))
    .child(mark(22.));
    rail = rail.child(paida_ui::hint::<Studio>(home, "project-home", "返回首页").absolute(8., 12.));
    for (i, (ic, name, dest)) in [
        ("book", "剧本", Stage::Script),
        ("folder", "制作资产库", Stage::Assets),
        ("video", "分镜", Stage::Shots),
        ("filmstrip", "剪辑", Stage::Edit),
    ]
    .into_iter()
    .enumerate()
    {
        let active = s.shell.work.stage == dest
            || (dest == Stage::Assets && s.shell.work.stage == Stage::AssetList);
        let button = controls::tool(
            format!("stage-{i}"),
            ic,
            name,
            40.,
            40.,
            Style::Plain,
            move |s: &mut Studio, _| {
                if dest == Stage::Assets {
                    if !s.shell.work.stage.in_assets() {
                        s.enter_stage(if s.shell.work.production.list {
                            Stage::AssetList
                        } else {
                            Stage::Assets
                        });
                    }
                } else {
                    s.enter_stage(dest);
                }
            },
        )
        .a11y_selected(active)
        .fill(c(if active {
            drama::POPOVER
        } else if s.shell.work.stage == Stage::Assets {
            drama::RAIL
        } else {
            BG
        }));
        rail = rail.child(button.absolute(8., 75. + 52. * i as f32));
    }
    rail = rail.child(border(20., 285., 16., space::HAIR));
    if s.shell.work.stage == Stage::Assets {
        let first = if h < 530. { 292. } else { 303. };
        let pitch = ((h - first - 100.) / 2.).clamp(40., 52.);
        for (i, (key, ic, tip)) in [
            ("project-history", "clock", "生成历史"),
            ("project-memory", "memory", "项目记忆"),
            ("project-ideas", "spark-bulb", "灵感库"),
        ]
        .into_iter()
        .enumerate()
        {
            let button = controls::scaled_tool(
                key,
                ic,
                tip,
                [40., 40.],
                metrics::TOOL_ICON,
                Style::Plain,
                move |s: &mut Studio, tx| {
                    match i {
                        0 => s.toggle_task_menu(),
                        1 => s.show_dialog(hub::Dialog::ProjectMemory),
                        _ => s.show_dialog(hub::Dialog::Inspiration),
                    }
                    tx.instant();
                },
            );
            rail = rail.child(button.absolute(space::XS, first + i as f32 * pitch));
        }
    } else {
        rail = rail.child(
            controls::tool(
                "project-services",
                "sliders",
                "生成服务",
                40.,
                40.,
                Style::Plain,
                |s: &mut Studio, _| s.open_settings(SettingsSection::MediaModels),
            )
            .absolute(8., h - 99.),
        );
    }
    rail.child(
        controls::tool(
            "project-help",
            "help",
            "帮助与快捷键",
            40.,
            40.,
            Style::Plain,
            |s: &mut Studio, _| s.show_dialog(hub::Dialog::Help),
        )
        .absolute(8., h - 48.),
    )
}
