//! Production window state. Each live project retains one Session.
mod assets;
pub(super) use assets::Shelf;
mod context;
mod device;
mod director;
pub(in crate::studio) use director::writing_level_label;
mod gallery;
mod home;
pub(super) mod hub;
mod production;
pub(in crate::studio) use production::storyboard::storyboard_card;
mod room;
pub(in crate::studio) use room::{Stage, Workspace};
mod preferences;
mod projects;
#[cfg(test)]
mod regression;
mod rename;
mod start;
mod strip;
pub(super) use start::empty;

use super::Studio;
use crate::canvas::ProjectKind;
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
    pub work: Workspace,
    production_views: std::collections::BTreeMap<PathBuf, bool>,
    drama_choices: std::collections::BTreeMap<PathBuf, production::Local>,
    hub: hub::Hub,
    illustrations: paida_ui::illustrations::Atlas,
    pub appearance: Appearance,
    pub preferences: bool,
    pub(super) home_collapsed: bool,
    pub(super) history_collapsed: bool,
    pub(super) home_rail: Slide,
    pub(super) history_rail: Slide,
    pub(in crate::studio) settings_section: super::services::SettingsSection,
    name: rename::Rename,
    waiting: Option<std::time::Instant>,
    show_notice: bool,
    launch: Slide,
    launch_hover: bool,
    pub shelf: Shelf,
    pub desk: super::storage::Documents,
    pub index: super::storage::Index,
    pub copies: super::storage::Copies,
    popup: Option<context::Popup>,
    recent: Vec<PathBuf>,
    favorites: std::collections::BTreeSet<PathBuf>,
    skip_restore: bool,
    device: Option<PathBuf>,
    writer: Option<device::DeviceWriter>,
    save_error: bool,
    reduce: bool,
    hints: Hints,
    settings: Slide,
    cards: [Slide; 3],
    hot: Option<usize>,
    pub tool: Option<usize>,
    pub palette: Slide,
    strip: strip::Strip,
    gallery: gallery::Gallery,
    projects: Option<projects::Panel>,
    ready: bool,
    art: OnceCell<(Pixels, Pixels)>,
    cue_start: Option<f64>,
    elapsed: f32,
}
/// Rune's hit flag marks native overlay input, but does not consume pointer
/// events in dead space. A backing below the panel controls keeps the hidden
/// canvas from responding to clicks, context menus, wheel and pinch.
fn panel_backing(w: f32, h: f32) -> El {
    scrim(w, h).on_drag(|_: &mut Studio, _, _| {})
}
pub(super) fn scrim(w: f32, h: f32) -> El {
    box_at(0., 0., w, h)
        .on_secondary_press_local(|_: &mut Studio, _, _| {})
        .on_wheel(|_: &mut Studio, _, _| true)
        .on_magnify(|_: &mut Studio, _, _| true)
}
impl Window for Studio {
    fn hints(&mut self) -> &mut Hints {
        &mut self.shell.hints
    }
    fn before_action(&mut self) {
        self.shell.strip.over = None;
        self.shell.hot = None;
    }
}

impl Shell {
    pub fn home(library: PathBuf) -> Self {
        Self {
            enabled: true,
            hub: hub::Hub::init(),
            home_visible: true,
            library,
            ..Default::default()
        }
    }
    pub fn project(library: PathBuf) -> Self {
        Self {
            enabled: true,
            hub: hub::Hub::init(),
            library,
            ..Default::default()
        }
    }
    pub fn remember_project(&mut self, path: PathBuf) {
        self.recent.retain(|p| p != &path);
        self.index.ensure(&path);
        self.recent.insert(0, path);
    }
    pub fn reveal(&mut self, path: PathBuf) {
        self.home_visible = false;
        self.remember_project(path);
        self.reset_hover();
        self.save_device();
    }
    pub(in crate::studio) fn bind_document(&mut self, session: &mut paida_core::Session) {
        let path = session.storage.project.as_ref().map(|p| p.root.clone());
        if let Some(root) = &path {
            let remembered = self.production_views.get(root).copied();
            if remembered.is_some() {
                // An explicit directory may be opened in a fresh shell before
                // the device shell takes ownership. Leave unknown kinds alone.
                session.bind_legacy_kind(true);
            }
            if session.board.project_kind() == ProjectKind::Drama {
                self.production_views.entry(root.clone()).or_insert(false);
            } else {
                self.production_views.remove(root);
                self.drama_choices.remove(root);
            }
        }
        self.bind(path);
    }
    pub fn bind(&mut self, path: Option<PathBuf>) {
        self.home_visible = path.is_none();
        self.desk.bind(path.clone());
        if let Some(list) = path
            .as_ref()
            .and_then(|p| self.production_views.get(p))
            .copied()
            && self.work.stage == Stage::Canvas
        {
            self.work.production.active = true;
            self.work.production.list = list;
            self.work.stage = if list {
                Stage::AssetList
            } else {
                Stage::Assets
            };
        }
        if let Some(path) = path {
            self.reveal(path);
        } else {
            self.save_device();
        }
        self.reset_hover();
        self.preferences = false;
        self.popup = None;
        self.settings.snap(0.);
        self.cards = Default::default();
        self.cue_start = None;
        self.elapsed = 0.;
    }
    pub fn blocking(&self) -> bool {
        self.preferences
            || self.hub.dialog.is_some()
            || self.popup.is_some()
            || self.name.open()
            || self.projects.is_some()
            || self.work.production.busy()
    }
    pub fn reduce_motion(&self) -> bool {
        self.reduce
    }
    pub fn hide_intro(&self) -> bool {
        self.popup.is_some()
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
        self.hub.hover = None;
        self.launch_hover = false;
        self.tool = None;
        self.strip = Default::default();
        self.gallery.hover = None;
        self.hints.clear();
    }
    pub fn poll(&mut self, clock: f64, tx: &mut Tx, empty: bool) -> bool {
        if !self.ready {
            self.ready = true;
            if self.appearance != Appearance::System {
                tx.set_color_scheme(appearance::native(self.appearance));
            }
        }
        let mut changed = self.desk.tick(tx, &mut self.index, &mut self.copies);
        changed |= self.index.tick(tx);
        changed |= self.poll_preferences(tx);
        changed |= self.poll_name(clock);
        changed |= self.gallery.tick(clock, self.reduce);
        changed |= self.hub.tick(clock, self.reduce);
        changed |= self.work.tick(clock, self.reduce);
        if let Some(menu) = &mut self.projects {
            changed |= menu.poll(clock, self.reduce);
        }
        changed |= self.hints.poll(clock, self.reduce, tx);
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
        changed |= self
            .home_rail
            .step(clock, self.home_collapsed, duration::MENU, self.reduce);
        changed |=
            self.history_rail
                .step(clock, self.history_collapsed, duration::MENU, self.reduce);
        for (i, card) in self.cards.iter_mut().enumerate() {
            changed |= card.step(clock, self.hot == Some(i), duration::HOVER, self.reduce);
        }
        if empty && self.enabled && !self.home_visible && !self.reduce && self.elapsed < 1.32 {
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
    fn drama_project(&self, path: &std::path::Path) -> bool {
        self.opened(path)
            .and_then(|s| s.board.stored_kind())
            .or_else(|| self.shell.index.get(path).and_then(|summary| summary.kind))
            .map_or_else(
                || self.shell.production_views.contains_key(path),
                |kind| kind == ProjectKind::Drama,
            )
    }
    fn recent_indices(&self, drama: bool) -> impl Iterator<Item = usize> + '_ {
        self.shell
            .recent
            .iter()
            .enumerate()
            .filter_map(move |(i, path)| (self.drama_project(path) == drama).then_some(i))
    }
    pub(super) fn project_title(&self) -> String {
        self.title_for(&self.session.root)
    }
    pub(super) fn close_assets(&mut self) {
        self.shell.shelf.hide();
    }
    fn go_home(&mut self) {
        if !self.leave_stage_editor() {
            return;
        }
        self.sync_text();
        self.shell.work.suspend();
        self.shell.shelf.suspend();
        self.shell.popup = None;
        self.gen_ui.close_page();
        self.stop_audio_playback();
        self.close_audio_draft();
        self.deck.stop();
        self.reconcile();
        self.recut = None;
        self.retake = None;
        self.compare_context = None;
        self.compare_reference = None;
        self.compare = None;
        self.compare_grid = false;
        self.bridge.menu = false;
        self.tasks_menu = false;
        self.tasks_filter_node = None;
        self.shell.home_visible = true;
        self.shell.index.sync(&self.session);
        self.shell.save_device();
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
        if self.shell.hub.dialog.is_some() {
            return self.dialog_key(key, tx);
        }
        if self.shell.name.open() {
            return self.name_key(key, tx);
        }
        if self.shell.projects.is_some() {
            return self.project_key(key, tx);
        }
        if self.shell.popup.is_some() {
            return self.popup_key(key, tx);
        }
        if self.shell.preferences {
            return self.preferences_key(key, tx);
        }
        if !self.shell.home_visible && self.gen_ui.page().is_none() {
            if self.shell.work.stage.in_assets() {
                if let Some(result) = self.production_key(key, tx) {
                    return result;
                }
            }
            if self.shell.shelf.takes_priority(key)
                && let Some(handled) = self.shell.shelf.key(key)
            {
                if handled {
                    tx.instant();
                }
                return handled;
            }
            if key.key == Key::Escape && tx.focused() == Some("node-prompt") {
                if self.prompt_composing() {
                    return false;
                }
                // First Escape leaves text editing. A subsequent Escape can
                // fold the panel without clearing the node selection.
                self.sync_text();
                tx.blur();
                tx.instant();
                return true;
            }
        }
        if self.tab_key(key, tx) {
            return true;
        }
        if let Some(handled) = self.work_key(key, tx) {
            return handled;
        }
        if self.shell.home_visible
            && let Some(handled) = self.library_key(key, tx)
        {
            return handled;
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
    let mut page = if let Some(image) = s.still_preview(w, h) {
        image
    } else if !s.shell.enabled || solo {
        super::workspace(s, w, h, insets)
    } else if s.shell.preferences {
        preferences::view(s, w, h, insets)
    } else if s.stage3d.is_open() {
        let top = metrics::TITLE_BAR;
        el().size(w, h)
            .fill(c(BG))
            .child(super::stage3d::view::draw(s, w, (h - top).max(200.0)).absolute(0.0, top))
            .child(strip::view(s, w, insets))
    } else if super::timeline::expanded(s) {
        s.shell.work.window_width.set(w);
        let area = director::workspace_width(s, w);
        let body = super::timeline::screen(s, w, h, area, insets);
        director::draw(s, body, w, h)
    } else {
        let mut body = if s.gen_ui.page().is_some() {
            s.creation_page(w, h)
        } else if s.shell.home_visible {
            home::view(s, w, h)
        } else {
            room::view(s, w, h, insets)
        };
        body = body.child(strip::view(s, w, insets));
        if !s.shell.home_visible && s.gen_ui.page().is_none() {
            if s.shell.work.stage == Stage::Canvas {
                body = assets::popover(s, w, h, body);
            } else if s.shell.work.stage.in_assets() {
                body = s.story_screen(w, h, body);
                body = production::popover(s, w, h, body);
            }
            body = super::bridge::overlay(s, w, h, metrics::TITLE_BAR + space::MD - 2., body);
        } else if s.tasks_menu {
            let hy = metrics::TITLE_BAR + space::MD - 2.;
            body = super::tasks::overlay(s, w, h, hy, w, body);
        }
        if !s.shell.home_visible
            && s.gen_ui.page().is_none()
            && s.shell.work.stage.on_canvas()
            && let Some(overlay) = s.editor_overlay(w, h)
        {
            body = body.child(overlay);
        }
        if let Some(menu) = s.shell.popup {
            body = body.child(context::overlay(s, menu, w, h));
        }
        if let Some(menu) = &s.shell.projects {
            body = body.child(projects::overlay(s, menu, w, h, cx));
        }
        let body = rename::overlay(s, body, w, h);
        let body = super::audio::overlay(s, w, h, body);
        hub::overlay(s, body, w, h)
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
    if let Some(overlay) = s.writing_overlay(w, h) {
        page = el().size(w, h).child(page.inert()).child(overlay);
    }
    page = s.shell.hints.layer(cx, page);
    page
}
