//! Short drama is its own workspace over the current board. List and canvas
//! share IDs, asset roles and project history, never a copied media library.
use super::*;
use crate::canvas::{AssetRole, Id, Kind, Node, Point};
use crate::studio::services::SettingsSection;
use paida_service::{
    Operation,
    operations::{Create, Text, Type},
};
use paida_ui::{appearance::Elevation, menu};
use rune::{Phase, TextEdit};

mod board;
mod canvases;
mod catalog;
mod continuity;
mod drawer;
mod local;
mod menus;
mod viewport;
pub(super) use local::Local;
mod picker;
mod placement;
pub(in crate::studio) mod storyboard;
mod voices;
mod welcome;
use menus::Menu;
pub(super) use menus::popover;
pub(super) use welcome::start;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum DrawerTab {
    #[default]
    Assets,
    Folders,
    Continuity,
    Voices,
}

#[derive(Default)]
pub(super) struct State {
    pub active: bool,
    stories: storyboard::Stories,
    snap_to_grid: bool,
    mouse_mode: bool,
    drafts: std::collections::BTreeMap<Id, canvases::CanvasDraft>,
    pub list: bool,
    pub open: bool,
    slide: Slide,
    drawer_width: f32,
    resizing: bool,
    over_edge: bool,
    grip: Slide,
    tab: DrawerTab,
    continuity: continuity::PackPanelState,
    unplayed: bool,
    local_page: bool,
    grid: bool,
    category: Category,
    group: Option<Id>,
    query: TextEdit,
    pub(super) local: Shelf,
    search: bool,
    catalog_page: usize,
    page: usize,
    menu: Option<(Menu, Point)>,
    picker: picker::Picker,
    hot: Option<usize>,
    transition: Slide,
    tools: usize,
}

impl Studio {
    pub(in crate::studio) fn drama_grid_enabled(&self) -> bool {
        self.drama_canvas() && self.shell.work.production.snap_to_grid
    }

    pub(in crate::studio) fn drama_mouse_mode(&self) -> bool {
        self.drama_canvas() && self.shell.work.production.mouse_mode
    }

    pub(in crate::studio) fn drama_canvas(&self) -> bool {
        self.board.project_kind() == ProjectKind::Drama && self.shell.work.stage.on_canvas()
    }
}

impl State {
    pub(super) fn set_tab(&mut self, tab: DrawerTab) {
        self.tab = tab;
        if tab != DrawerTab::Continuity {
            self.continuity.editing = None;
        }
    }
    pub(super) fn busy(&self) -> bool {
        self.menu.is_some() || self.stories.blocking()
    }
    pub(super) fn suspend(&mut self) {
        self.close_menu();
        self.resizing = false;
        self.over_edge = false;
        self.query.focused = false;
        self.local.suspend();
        self.stories.suspend();
    }
    pub(super) fn tick(&mut self, clock: f64, reduce: bool) -> bool {
        let mut dirty = self.slide.step(clock, self.open, duration::PANEL, reduce);
        dirty |= self.grip.step(
            clock,
            self.open && (self.resizing || self.over_edge),
            duration::GRIP,
            reduce,
        );
        dirty |= self
            .transition
            .step(clock, self.menu.is_some(), duration::MENU, reduce);
        dirty
    }
    fn drawer_limit(w: f32) -> f32 {
        (w - 545.).clamp(288., 480.)
    }
    fn width(&self, w: f32) -> f32 {
        let target = if self.drawer_width == 0. {
            metrics::PRODUCTION_DRAWER
        } else {
            self.drawer_width
        };
        target.clamp(288., Self::drawer_limit(w))
    }
    pub(super) fn left(&self, w: f32) -> f32 {
        metrics::STUDIO_RAIL + (self.width(w) + space::MD) * self.slide.read(self.open)
    }
    fn show_menu(&mut self, which: Menu, at: Point) {
        self.picker = picker::Picker::default();
        self.transition.snap(0.);
        self.hot = None;
        self.menu = Some((which, at));
    }
    fn close_menu(&mut self) {
        self.picker = picker::Picker::default();
        self.hot = None;
        self.menu = None;
    }
    fn reset_filter(&mut self) {
        self.query = TextEdit::new("");
        self.search = false;
        self.category = Category::All;
        self.group = None;
        self.unplayed = false;
        self.local_page = false;
        self.first_page();
    }
    fn first_page(&mut self) {
        self.catalog_page = 0;
        self.page = 0;
    }
    fn set_category(&mut self, category: Category) {
        self.category = category;
        self.unplayed = false;
        self.first_page();
    }
    fn close(&mut self) {
        self.suspend();
        self.open = false;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
enum Category {
    #[default]
    All,
    Role(AssetRole),
    Image,
    Video,
    Audio,
    Text,
    Panorama,
    Stage3D,
    Timeline,
}
const CATEGORIES: &[Category] = &[
    Category::All,
    Category::Role(AssetRole::Character),
    Category::Role(AssetRole::Scene),
    Category::Role(AssetRole::Prop),
    Category::Text,
    Category::Image,
    Category::Video,
    Category::Audio,
    Category::Role(AssetRole::Script),
    Category::Role(AssetRole::Storyboard),
    Category::Role(AssetRole::Dialogue),
    Category::Panorama,
    Category::Stage3D,
    Category::Timeline,
];

impl Category {
    fn spec(self) -> (&'static str, &'static str) {
        match self {
            Self::All => ("全部", "grid"),
            Self::Image => ("图片", "image"),
            Self::Video => ("视频", "video"),
            Self::Audio => ("音频", "wave"),
            Self::Text => ("文本", "text"),
            Self::Panorama => ("全景", "pano"),
            Self::Stage3D => ("3D 导演台", "stage3d"),
            Self::Timeline => ("多轨剪辑器", "filmstrip"),
            Self::Role(AssetRole::Character) => ("角色", "person"),
            Self::Role(AssetRole::Scene) => ("场景", "panels"),
            Self::Role(AssetRole::Prop) => ("道具", "cube"),
            Self::Role(AssetRole::Script) => ("剧本", "book"),
            Self::Role(AssetRole::Dialogue) => ("对白", "audio"),
            Self::Role(AssetRole::Storyboard) => ("分镜故事板", "board"),
            Self::Role(AssetRole::Note) => ("手记", "note"),
            Self::Role(AssetRole::Plain) => ("普通素材", "assets"),
        }
    }
    fn of(n: &Node) -> Self {
        match (n.kind, n.role()) {
            (Kind::Video, _) => Self::Video,
            (Kind::Audio, _) => Self::Audio,
            (Kind::Stage3D, _) => Self::Stage3D,
            (Kind::Timeline, _) => Self::Timeline,
            (Kind::Image, AssetRole::Plain) if n.camera().is_some() => Self::Panorama,
            (Kind::Image, AssetRole::Plain) => Self::Image,
            (Kind::Text, AssetRole::Plain | AssetRole::Note) => Self::Text,
            (_, role) => Self::Role(role),
        }
    }
    fn matches(self, n: &Node) -> bool {
        self == Self::All || self == Self::of(n) || (self == Self::Panorama && n.camera().is_some())
    }
}

fn unplayed(s: &Studio, n: &Node) -> bool {
    n.roll.main().is_some_and(|clip| {
        !s.shell.work.viewed.contains(&crate::video::Target {
            node: n.id,
            take: clip.id,
        })
    })
}

fn matching(s: &Studio, drawer: bool) -> Vec<&Node> {
    let state = &s.shell.work.production;
    let query = state.query.text.trim().to_lowercase();
    let group = state
        .group
        .filter(|_| drawer)
        .and_then(|id| s.board.project_groups().find(|group| group.id == id));
    s.board
        .project_nodes()
        .filter(|n| {
            state.category.matches(n)
                && (drawer || !state.local_page || s.board.get(n.id).is_some())
                && (!drawer || !state.unplayed || unplayed(s, n))
                && group.is_none_or(|g| g.members.contains(&n.id))
                && (query.is_empty()
                    || n.title.to_lowercase().contains(&query)
                    || n.prompt.to_lowercase().contains(&query)
                    || s.board
                        .source_name(n.id)
                        .is_some_and(|name| name.to_lowercase().contains(&query)))
        })
        .collect()
}

impl Studio {
    /// Only record a local view preference for this project. Opening an asset
    /// catalogue must never write to the project or create another document.
    pub(super) fn set_production_mode(&mut self, next: Stage) {
        let active = self.board.project_kind() == ProjectKind::Drama;
        let work = &mut self.shell.work.production;
        let list = match next {
            Stage::AssetList => true,
            Stage::Canvas | Stage::Assets => false,
            _ => work.list,
        };
        if active == work.active && list == work.list {
            return;
        }
        work.active = active;
        work.list = list;
        let root = self.session.root.clone();
        let changed = if active {
            self.shell.production_views.insert(root, list) != Some(list)
        } else {
            self.shell.production_views.remove(&root).is_some()
        };
        if changed {
            self.shell.save_device();
        }
    }

    pub(super) fn add_asset(&mut self, role: AssetRole, at: Option<Point>, prompt: &str) {
        if !self.shell.work.stage.in_assets() {
            return;
        }
        let kind = if role.allows(Kind::Image) {
            Kind::Image
        } else {
            Kind::Text
        };
        let [w, h] = self.editor.viewport.get();
        let mut left = self.shell.left(w);
        if self.shell.work.stage == Stage::AssetList {
            left = metrics::STUDIO_RAIL;
        }
        let center = self
            .board
            .view
            .world([(w + left) * 0.5, (h * 0.48).min(h - 310.)]);
        if role == AssetRole::Storyboard && self.board.project_kind() == ProjectKind::Drama {
            self.add_story(center, at, prompt);
            return;
        }
        let size = self.session.creative_size(kind, Some(role));
        let (base, numbered) = match role {
            AssetRole::Character => ("未命名角色", true),
            AssetRole::Scene => ("未命名场景", true),
            _ => (Category::Role(role).spec().0, false),
        };
        let title = self.drama_title(base, numbered);
        let pos = match at {
            Some(anchor) => self.drama_position(size, anchor),
            None => self.drama_position(size, center),
        };
        if self.edit(Operation::Create(Create {
            square_text: false,
            kind: if kind == Kind::Image {
                Type::Image
            } else {
                Type::Text
            },
            asset_role: Some(role),
            position: pos,
            title: Some(title),
            prompt: Some(prompt.to_owned()),
            inputs: vec![],
        })) {
            let id = self.session.selected.first().copied();
            if self.shell.work.stage == Stage::AssetList {
                self.enter_stage(Stage::Assets);
                if let Some(id) = id {
                    self.locate_node(id, w, h);
                }
            }
            if let Some(id) = id
                && at.is_none()
            {
                self.reveal_drama_card(id, None);
            }
            self.shell.work.production.reset_filter();
        }
    }

    pub(super) fn mark_asset(&mut self, id: Id, role: AssetRole) {
        if !self.activate_origin(id) {
            return;
        }
        if self.edit(Operation::Text(Text {
            shot: None,
            node_id: id,
            asset_role: Some(role),
            paper: None,
            tag: None,
            title: None,
            prompt: None,
            ..Default::default()
        })) {
            self.session
                .jobs
                .note(format!("已归入{}", Category::Role(role).spec().0));
        }
    }

    fn locate_asset(&mut self, id: Id, w: f32, h: f32) {
        if !self.activate_origin(id) {
            return;
        }
        if self.shell.work.stage == Stage::AssetList {
            self.enter_stage(Stage::Assets);
        }
        self.locate_node(id, w, h);
    }

    pub(super) fn production_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> Option<bool> {
        if self.shell.work.production.menu.is_some() {
            return Some(self.production_menu_key(key, tx));
        }
        if let Some(handled) = self.story_keys(key, tx) {
            return Some(handled);
        }
        if tx.focused() == Some("production-search") {
            if matches!(key.key, Key::Escape | Key::Enter) {
                let state = &mut self.shell.work.production;
                if key.key == Key::Escape {
                    if state.tab == DrawerTab::Folders && !state.list {
                        state.local.clear_search();
                    } else {
                        state.query = TextEdit::new("");
                        state.search = false;
                    }
                }
                tx.blur();
                tx.instant();
                return Some(true);
            }
            return Some(false);
        }
        if !self.writing_field(tx) && tx.focused() != Some("node-prompt") && key.is_command('f') {
            let state = &mut self.shell.work.production;
            if self.shell.work.stage == Stage::Assets {
                state.open = true;
                state.set_tab(DrawerTab::Assets);
            }
            state.search = true;
            tx.focus("production-search", false);
            tx.instant();
            return Some(true);
        }
        if key.key == Key::Escape
            && !self.shell.work.assistant
            && !self.writing_field(tx)
            && tx.focused() != Some("node-prompt")
        {
            let state = &mut self.shell.work.production;
            if self.shell.work.stage == Stage::Assets && state.open {
                state.close();
            } else if self.shell.work.stage == Stage::AssetList && state.search {
                state.search = false;
                state.query = TextEdit::new("");
            } else {
                return None;
            }
            tx.instant();
            return Some(true);
        }
        None
    }
}

pub(super) fn view(s: &Studio, w: f32, h: f32, insets: rune::ChromeInsets) -> El {
    let top = metrics::TITLE_BAR;
    let list = s.shell.work.stage == Stage::AssetList;
    let mut root = if list {
        crate::studio::panel::notice(s, w, h, catalog::page(s, w, h))
    } else {
        let canvas = crate::studio::workspace(s, w, h, insets);
        let canvas = board::tools(s, w, h, canvas);
        drawer::draw(s, w, h, canvas)
    };
    root = root.child(room::rail(s, h - top).absolute(0., top));
    root.child(board::header(s, w, list))
}
