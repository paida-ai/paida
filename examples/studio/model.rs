//! State for design review only. Tabs own the viewport and draft, while paired views share the story.
use super::*;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dialog {
    ChatReference,
    Approval,
    None,
    New(f32),
    Tab(Page, f32, f32),
    AllTabs,
    Skills,
    Folder,
    Settings(usize),
    Tasks,
    Search,
    Project,
    Help,
    Reference,
    Asset(usize),
    BoardList,
    BoardName,
    Templates,
    Work(usize),
    Compare,
    Plan(Target),
    Delivery,
    Export,
    AddShot,
    Batch,
    Trim,
    Shot,
    Dialogue,
    Zoom,
    Mask,
    Panorama,
    Memory,
    Scene,
    Layers,
    CreateTrial,
}
pub struct Home {
    pub section: Section,
    pub collapsed: bool,
    pub recents: usize,
    pub shelf: usize,
    pub class: usize,
    pub writing: usize,
    pub idea: TextEdit,
    pub script: TextEdit,
    pub reference: Option<usize>,
    pub scroll: f32,
    pub filter: TextEdit,
    pub reverse: bool,
    pub folders: Vec<PathBuf>,
}
impl Default for Home {
    fn default() -> Self {
        Self {
            section: Section::Create,
            collapsed: false,
            recents: 0,
            shelf: 0,
            class: 0,
            writing: 1,
            idea: TextEdit::new(""),
            script: TextEdit::new(""),
            reference: None,
            scroll: 0.,
            filter: TextEdit::new(""),
            reverse: false,
            folders: vec![],
        }
    }
}
pub struct Desk {
    #[cfg(feature = "verify")]
    pub review_sheet: Option<review_sheets::Sheet>,
    pub motion: motion::Motion,
    pub window: std::cell::Cell<[f32; 2]>,
    pub paste: Option<editing::CopySet>,
    pub space: bool,
    pub tap_media: bool,
    pub intro: f64,
    pub cue: Timer,
    pub pics: Pictures,
    pub tv: transport::PlayerView,
    pub tabs: tabs::Tabs,
    pub home: Home,
    pub work: HashMap<Page, ViewState>,
    pub projects: Vec<Drama>,
    pub boards: Vec<graph::Board>,
    pub jobs: Vec<Job>,
    pub dialog: Dialog,
    pub chat_no: usize,
    pub agent_w: f32,
    pub appearance: Appearance,
    pub render_dark: std::cell::Cell<bool>,

    pub search: TextEdit,
    pub settings: [bool; 6],
    pub generators: [creation::Generator; 2],
    pub pending_creation: Option<creation::Intent>,
    pub providers: providers::Registry,
    pub chrome_ready: bool,
    pub observe_only: bool,
    pub paper: TextEdit,
    pub delivery: [bool; 3],
    pub batch: Vec<usize>,
    pub job_scroll: f32,
    pub drawing: Vec<Vec<[f32; 2]>>,
    pub yaw: f32,
    pub compare_offset: usize,
    pub toast: Option<(Timer, String)>,
}
impl Desk {
    pub fn new() -> Self {
        let mut work = HashMap::new();
        work.insert(Page::Home, ViewState::new(Page::Home));
        Self {
            #[cfg(feature = "verify")]
            review_sheet: None,
            motion: Default::default(),
            pics: Pictures::new(),
            window: std::cell::Cell::new([1370., 900.]),
            paste: None,
            space: false,
            tap_media: false,
            intro: 0.,
            cue: Timer::default(),
            tv: Default::default(),
            tabs: tabs::Tabs::default(),
            home: Home::default(),
            work,
            projects: vec![Drama::rain()],
            boards: graph::sample(),
            jobs: vec![],
            dialog: Dialog::None,
            chat_no: 0,
            agent_w: metrics::AGENT,
            appearance: appearance::load(),
            render_dark: std::cell::Cell::new(true),

            search: TextEdit::new(""),
            settings: [true, true, false, false, false, false],
            generators: [
                creation::Generator::new(Mode::Image),
                creation::Generator::new(Mode::Video),
            ],
            pending_creation: None,
            providers: Default::default(),
            chrome_ready: false,
            observe_only: false,
            paper: TextEdit::new(""),
            delivery: [true, true, false],
            batch: vec![],
            job_scroll: 0.,
            drawing: vec![],
            yaw: 0.,
            compare_offset: 0,
            toast: None,
        }
    }
    pub fn state(&self) -> &ViewState {
        &self.work[&self.tabs.active]
    }
    pub fn active(&mut self) -> &mut ViewState {
        self.work.get_mut(&self.tabs.active).unwrap()
    }
    pub fn visit(&mut self, key: Page) {
        self.toast = None;
        self.dialog = Dialog::None;
        self.pending_creation = None;
        if let Some(mode) = self.creation() {
            self.generator_mut(mode).popup = None;
        }
        if key != self.tabs.active {
            self.motion.clear_hover();
            self.cancel_board_action();
            self.stop_media();
            self.settings[2..5].fill(false);
        }
        self.work.entry(key).or_insert_with(|| ViewState::new(key));
        self.tabs.visit(key);
    }
    pub fn alert(&mut self, msg: impl Into<String>) {
        self.toast = Some((Timer::default(), msg.into()))
    }
    pub fn close_page(&mut self, key: Page) {
        if key == self.tabs.active {
            self.cancel_board_action();
            self.stop_media();
            self.settings[2..5].fill(false);
        }
        self.dialog = Dialog::None;
        self.tabs.close(key)
    }
    pub fn tab_name(&self, key: Page) -> String {
        match key {
            Page::Home => "首页".into(),
            Page::Generate(mode) => mode.title().into(),
            Page::Drama(i) => format!("{} - 拍嗒短剧", self.projects[i].title),
            Page::Canvas(i) => self.boards[i].title.clone(),
            Page::Chat(_) => {
                let t = &self.work[&key].thread.sent;
                if t.is_empty() {
                    "未命名对话".to_owned()
                } else {
                    trim(t, 18)
                }
            }
        }
    }
    pub fn book_id(&self) -> usize {
        match self.tabs.active {
            Page::Drama(i) => i,
            _ => 0,
        }
    }
    pub fn book(&self) -> &Drama {
        &self.projects[self.book_id()]
    }
    pub fn sequence(&self) -> &Sequence {
        let p = self.book();
        &p.episodes[p.episode]
    }
    pub fn seq(&mut self) -> &mut Sequence {
        let id = self.book_id();
        let p = &mut self.projects[id];
        &mut p.episodes[p.episode]
    }
    pub fn shot(&self) -> &Shot {
        let ep = self.sequence();
        &ep.shots[ep.active]
    }
    pub fn shot_mut(&mut self) -> &mut Shot {
        let ep = self.seq();
        &mut ep.shots[ep.active]
    }
    pub fn sequence_id(&self) -> Target {
        Target::Shot(self.book_id(), self.book().episode, self.shot().id)
    }
    pub fn board_id(&self) -> usize {
        match self.tabs.active {
            Page::Canvas(i) => i,
            _ => self.book().board,
        }
    }
    pub fn board(&self) -> &graph::Board {
        &self.boards[self.board_id()]
    }
    pub fn change_stage(&mut self, stage: Stage) {
        if matches!(self.tabs.active, Page::Canvas(_)) {
            self.join_drama();
        }
        self.toast = None;
        if !matches!(self.tabs.active, Page::Drama(_)) {
            self.visit(Page::Drama(0))
        }
        self.dialog = Dialog::None;
        self.stop_media();
        self.cancel_board_action();
        let page = self.active();
        page.drawer = false;
        page.stage = stage;
        page.cursor = 0.;
        page.list_scroll = 0.;
        page.compare = false;
    }
    pub fn section(&mut self, page: Section) {
        self.toast = None;
        if self.tabs.active != Page::Home {
            self.visit(Page::Home)
        }
        self.dialog = Dialog::None;
        self.home.section = page;
        self.home.scroll = 0.;
    }
    pub fn shelf(&mut self, n: usize) {
        self.section(Section::Shelf);
        self.home.shelf = n;
        self.home.filter = TextEdit::new("");
        self.home.class = 0;
    }
    pub fn new_chat(&mut self, draft: &str) {
        let id = self.chat_no;
        self.chat_no += 1;
        self.visit(Page::Chat(id));
        self.active().thread.input = TextEdit::new(draft);
    }
    pub fn stage(&self) -> Stage {
        self.state().stage
    }
    pub fn quote(&mut self, art: usize) {
        let target = self.current_target();
        self.active().thread.bound = Some(target);
        self.dismiss();
        self.active().agent = true;
        self.active().drawer = true;
        self.active().thread.quoted = Some(art);
    }
    pub fn current_target(&self) -> Target {
        if let Page::Drama(_) = self.tabs.active
            && matches!(self.stage(), Stage::Shot | Stage::Board | Stage::Cut)
            && !self.sequence().shots.is_empty()
        {
            return self.sequence_id();
        }
        if (matches!(self.tabs.active, Page::Canvas(_)) || self.stage() == Stage::Graph)
            && let Some(index) = self.state().selected
        {
            return Target::Node(self.board_id(), index);
        }
        Target::Chat
    }
    pub fn kick_off(&mut self) {
        if self.home.idea.text.trim().is_empty() {
            return;
        }
        let msg = self.home.idea.text.clone();
        self.home.idea = TextEdit::new("");
        self.new_chat(&msg);
        let reference = self.home.reference.take();
        self.active().thread.quoted = reference;
        self.send();
    }
    pub fn send(&mut self) {
        let target = self.current_target();
        let t = &mut self.active().thread;
        if t.input.text.trim().is_empty() {
            return;
        }
        t.sent = t.input.text.trim().to_string();
        t.input = TextEdit::new("");
        t.sent_ref = t.quoted.take();
        t.target = t.bound.take().unwrap_or(target);
        t.response = true;
    }
    pub fn set_draft(&mut self, v: &str) {
        if self.tabs.active != Page::Home {
            self.active().agent = true;
            self.active().thread.input = TextEdit::new(v);
        } else if self.home.section == Section::Studio {
            self.home.script = TextEdit::new(v);
        } else {
            self.section(Section::Create);
            self.home.idea = TextEdit::new(v);
        }
        self.dialog = Dialog::None;
    }
}
