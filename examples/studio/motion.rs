//! The review owns its navigation state. Timing and hints are shared with the app.
use super::*;
use paida_ui::{Hints, Window, motion::Slide};
use std::time::Duration;

impl Window for Desk {
    fn hints(&mut self) -> &mut Hints {
        &mut self.motion.hints
    }
    fn before_action(&mut self) {
        self.tabs.over = None;
        self.toast = None;
    }
}

pub fn hint(control: El, key: &str, label: &str) -> El {
    paida_ui::hint::<Desk>(control, key, label)
}

#[derive(Default)]
pub struct Motion {
    pub collapsed: Slide,
    pub chat: Slide,
    pub library: Slide,
    pub settings: Slide,
    pub last_settings: usize,
    pub cards: [Slide; 3],
    pub hot_card: Option<usize>,
    pub tool: Option<usize>,
    pub palette: Slide,
    pub tucked: bool,
    pub history: Slide,
    pub slow: bool,
    pub hints: Hints,
    pub resize: [Slide; 2],
    pub edge: Option<usize>,
    pub grab: Option<usize>,
    pub menu: Slide,
    pub menu_shown: bool,
    pub menu_key: Option<usize>,
    tick: f64,
    viewing: Option<Page>,
}
impl Motion {
    pub fn clock(&self) -> f64 {
        self.tick
    }
    pub fn clear_hover(&mut self) {
        self.hot_card = None;
        self.tool = None;
        self.edge = None;
        self.hints.clear();
        self.grab = None;
    }
    pub fn forget(&mut self) {
        self.hints.clear();
    }
    pub fn poll(s: &mut Desk, clock: f64, tx: &mut Tx) -> bool {
        let w = s.window.get()[0];
        let active = s.tabs.active;
        let ui = s.state();
        let chat = if w < 1110. { ui.drawer } else { ui.agent };
        let library = matches!(active, Page::Canvas(_)) && ui.library.open;
        let cascade = s.is_canvas() && s.step_menus(clock);
        let menu = if s.is_canvas() {
            s.stage_ui().menu.map(|m| m.panel as usize)
        } else {
            None
        };
        let m = &mut s.motion;
        m.tick = clock;
        let reduce = m.slow;
        let mut changed = cascade;
        if m.viewing != Some(active) {
            m.viewing = Some(active);
            m.clear_hover();
            m.chat.snap(f32::from(chat));
            m.library.snap(f32::from(library));
            m.palette.snap(0.);
            for card in &mut m.cards {
                card.snap(0.);
            }
        }
        changed |= m
            .collapsed
            .step(clock, s.home.collapsed, duration::RAIL, reduce);
        changed |= m.chat.step(clock, chat, duration::PANEL, reduce);
        changed |= m.library.step(clock, library, duration::PANEL, reduce);
        changed |= m.history.step(clock, m.tucked, duration::HOVER, reduce);
        let settings = if let Dialog::Settings(n) = s.dialog {
            m.last_settings = n;
            true
        } else {
            false
        };
        changed |= m.settings.step(clock, settings, duration::DIALOG, reduce);
        if m.menu_key != menu {
            m.menu_key = menu;
            m.menu.snap(0.);
        }
        m.menu_shown = menu.is_some();
        changed |= m.menu.step(clock, m.menu_shown, duration::MENU, reduce);
        if s.dialog != Dialog::None || menu.is_some() {
            m.hot_card = None;
            m.tool = None;
        }
        for (i, slide) in m.cards.iter_mut().enumerate() {
            changed |= slide.step(clock, m.hot_card == Some(i), duration::HOVER, reduce);
        }
        changed |= m
            .palette
            .step(clock, m.tool.is_some(), duration::TOOL, reduce);
        for (i, edge) in m.resize.iter_mut().enumerate() {
            changed |= edge.step(
                clock,
                m.edge == Some(i) || m.grab == Some(i),
                duration::GRIP,
                reduce,
            );
        }
        changed |= m.hints.poll(clock, reduce, tx);
        if changed {
            tx.instant();
            tx.wake_after(Duration::from_millis(12));
        }
        changed
    }
}
