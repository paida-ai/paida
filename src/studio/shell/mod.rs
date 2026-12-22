//! Production navigation state. The project belongs to Session, not to a tab.
mod assets;
mod context;
mod device;
mod home;
mod preferences;
mod start;
pub(super) use start::empty;

use super::Studio;
use paida_ui::{
    Hints, Window, appearance,
    controls::{self, Style},
    glyph::icon,
    motion::Slide,
    paint::*,
    tabs,
    tokens::*,
    welcome,
};
use rune::{Cx, El, Key, KeyEvent, Pixels, Tx, el};
use std::{cell::OnceCell, path::PathBuf};

#[derive(Default)]
pub(super) struct Shell {
    pub enabled: bool,
    pub home_visible: bool,
    pub library: PathBuf,
    pub appearance: Appearance,
    pub preferences: bool,
    waiting: Option<std::time::Instant>,
    show_notice: bool,
    launch: Slide,
    launch_hover: bool,
    shelf: assets::Shelf,
    popup: Option<context::Popup>,
    recent: Vec<PathBuf>,
    device: Option<PathBuf>,
    save_error: bool,
    reduce: bool,
    hints: Hints,
    settings: Slide,
    cards: [Slide; 3],
    hot: Option<usize>,
    pub tool: Option<usize>,
    pub palette: Slide,
    over_tab: bool,
    ready: bool,
    art: OnceCell<(Pixels, Pixels)>,
    cue_start: Option<f64>,
    elapsed: f32,
}
impl Window for Studio {
    fn hints(&mut self) -> &mut Hints {
        &mut self.shell.hints
    }
    fn before_action(&mut self) {
        self.shell.over_tab = false;
        self.shell.hot = None;
    }
}

impl Shell {
    pub fn home(library: PathBuf) -> Self {
        Self {
            enabled: true,
            home_visible: true,
            library,
            ..Default::default()
        }
    }
    pub fn project(library: PathBuf) -> Self {
        Self {
            enabled: true,
            library,
            ..Default::default()
        }
    }
    pub fn bind(&mut self, path: Option<PathBuf>) {
        self.home_visible = path.is_none();
        if let Some(path) = path {
            self.recent.retain(|p| p != &path);
            self.recent.insert(0, path);
            self.recent.truncate(12);
            self.save_device();
        }
        self.reset_hover();
        self.preferences = false;
        self.popup = None;
        self.settings.snap(0.);
        self.cards = Default::default();
        self.shelf = Default::default();
        self.cue_start = None;
        self.elapsed = 0.;
    }
    pub fn blocking(&self) -> bool {
        self.preferences || self.popup.is_some()
    }
    pub fn hide_intro(&self) -> bool {
        self.popup.is_some_and(|popup| popup.hide_intro())
    }
    pub fn clear_hints(&mut self) {
        self.hints.clear();
    }
    pub fn loading(&mut self, pending: bool) -> bool {
        if !pending {
            self.waiting = None;
        }
        let visible = pending
            && self
                .waiting
                .get_or_insert_with(std::time::Instant::now)
                .elapsed()
                >= duration::LOADING_NOTICE;
        std::mem::replace(&mut self.show_notice, visible) != visible
    }
    pub fn reset_hover(&mut self) {
        self.hot = None;
        self.launch_hover = false;
        self.tool = None;
        self.over_tab = false;
        self.hints.clear();
    }
    pub fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        if !self.ready {
            self.ready = true;
            if self.appearance != Appearance::System {
                tx.set_color_scheme(appearance::native(self.appearance));
            }
        }
        let mut changed = self.hints.poll(clock, self.reduce, tx);
        changed |= self
            .palette
            .step(clock, self.tool.is_some(), duration::TOOL, self.reduce);
        changed |= self.launch.step(
            clock,
            self.launch_hover && self.home_visible,
            duration::HOVER,
            self.reduce,
        );
        changed |= self.shelf.poll(clock, self.reduce);
        if let Some(menu) = &mut self.popup {
            changed |= menu.poll(clock, self.reduce);
        }
        changed |= self
            .settings
            .step(clock, self.preferences, duration::DIALOG, self.reduce);
        for (i, card) in self.cards.iter_mut().enumerate() {
            changed |= card.step(clock, self.hot == Some(i), duration::HOVER, self.reduce);
        }
        if self.enabled && !self.home_visible && !self.reduce && self.elapsed < 1.32 {
            self.elapsed = (clock - *self.cue_start.get_or_insert(clock)) as f32;
            changed = true;
        }
        if changed {
            tx.instant();
            tx.wake_after(duration::FRAME);
        }
        changed
    }
}
impl Studio {
    pub(super) fn project_title(&self) -> String {
        self.session
            .root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
    fn go_home(&mut self) {
        self.sync_text();
        self.deck.stop();
        self.reconcile();
        self.compare = None;
        self.bridge.menu = false;
        self.shell.home_visible = true;
        self.shell.reset_hover();
    }
    fn create_workspace(&mut self) {
        if let Err(e) = self.new_canvas() {
            self.session.jobs.note(e)
        }
    }
    pub(super) fn shell_key(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if !self.shell.enabled {
            return false;
        }
        if self.shell.popup.is_some() {
            return self.popup_key(key, tx);
        }
        if self.shell.preferences {
            if key.key == Key::Escape {
                self.shell.preferences = false;
                self.shell.reset_hover();
                tx.instant();
            }
            return !matches!(key.key, Key::Tab | Key::Enter);
        }
        if !self.shell.home_visible
            && let Some(handled) = self.shell.shelf.key(key)
        {
            if handled {
                tx.instant();
            }
            return handled;
        }
        if key.is_command(',') {
            self.shell.preferences = true;
        } else if key.is_command('n') {
            self.create_workspace();
        } else if self.shell.home_visible && key.is_command('o') {
            self.choose_folder(tx);
        } else if self.shell.home_visible {
            return matches!(key.key, Key::Text(_) | Key::Backspace | Key::Delete);
        } else {
            return false;
        }
        tx.instant();
        true
    }
}

pub(super) fn window(s: &Studio, cx: &mut Cx<Studio>) -> El {
    let (w, h) = cx.window_size();
    let insets = cx.chrome_insets();
    let solo = s.gen_ui.visible() || s.lab.expanded || s.deck.expanded() || s.compare.is_some();
    let mut page = if !s.shell.enabled || solo {
        super::workspace(s, w, h)
    } else {
        let mut body = if s.shell.home_visible {
            home::view(s, w, h)
        } else {
            let content = super::workspace(s, w, h);
            assets::show(s, w, h, content)
        };
        let x = insets.leading.max(if cfg!(target_os = "macos") {
            90.
        } else {
            space::SM
        });
        body = body.child(home::strip(s, w, x));
        if !s.shell.home_visible {
            body = super::bridge::menu(s, w, h, body);
        }
        if let Some(menu) = s.shell.popup {
            body = body.child(context::overlay(s, menu, w, h));
        }
        if s.shell.preferences || s.shell.settings.at() > 0. {
            body = preferences::overlay(s, body, w, h);
        }
        body
    };
    if s.project_transition_pending() {
        let mut shield = box_at(0., 0., w, h)
            .key("project-opening")
            .role("status")
            .label("正在切换项目")
            .hit()
            .center();
        if s.shell.show_notice {
            shield = shield.child(
                center(
                    "正在切换项目…",
                    font::BODY,
                    HINT_LABEL,
                    155.,
                    metrics::COMMAND,
                )
                .fill(c(HINT_BG))
                .radius(radius::MENU),
            );
        }
        return el().size(w, h).child(page.inert()).child(shield);
    }
    page = s.shell.hints.layer(cx, page);
    page
}
