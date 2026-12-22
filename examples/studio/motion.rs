//! Window-local transitions. A reversal starts at the value currently on screen.
//! The Rune clock also drives the interaction replays, independent of refresh rate.
use super::*;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default)]
pub struct Slide {
    from: f32,
    value: f32,
    to: f32,
    began: f64,
    initialized: bool,
}
impl Slide {
    pub fn read(self, target: bool) -> f32 {
        if self.initialized {
            self.value
        } else {
            f32::from(target)
        }
    }
    pub fn at(&self) -> f32 {
        self.value
    }
    pub fn snap(&mut self, to: f32) {
        self.value = to;
        self.from = to;
        self.to = to;
        self.initialized = true;
    }
    fn step(&mut self, t: f64, target: bool, duration: f32, reduce: bool) -> bool {
        let want = f32::from(target);
        if !self.initialized || reduce {
            let dirty = self.value != want;
            self.snap(want);
            return dirty;
        }
        if self.to != want {
            self.from = self.value;
            self.began = t;
            self.to = want;
        }
        if self.value == want {
            return false;
        }
        let travel = (self.from - want).abs();
        let x = (((t - self.began) as f32) / (duration * travel.max(0.48))).clamp(0., 1.);
        let factor = 1. - (1. - x).powi(3) * (1. + 1.75 * x);
        self.value = if x >= 1. {
            want
        } else {
            self.from + (want - self.from) * factor
        };
        true
    }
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
    pub tip: Option<Hint>,
    pub tip_alpha: Slide,
    pub resize: [Slide; 2],
    pub edge: Option<usize>,
    pub grab: Option<usize>,
    pub menu: Slide,
    pub menu_shown: bool,
    pub menu_key: Option<usize>,
    delay: f64,
    tick: f64,
    viewing: Option<Page>,
}
pub struct Hint {
    key: String,
    name: String,
    leaving: bool,
}
impl Motion {
    pub fn clock(&self) -> f64 {
        self.tick
    }
    pub fn clear_hover(&mut self) {
        self.hot_card = None;
        self.tool = None;
        self.edge = None;
        self.tip = None;
        self.grab = None;
        self.tip_alpha.snap(0.);
    }
    pub fn forget(&mut self) {
        self.tip = None;
        self.tip_alpha.snap(0.);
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
            changed |= edge.step(clock, m.edge == Some(i) || m.grab == Some(i), 0.14, reduce);
        }
        if let Some(hover) = &m.tip {
            let delay = if hover.leaving { 0. } else { m.delay - clock };
            if delay > 0. {
                tx.wake_after(Duration::from_secs_f64(delay.min(0.3)));
            } else {
                changed |= m
                    .tip_alpha
                    .step(clock, !hover.leaving, duration::TOOLTIP, reduce);
                if hover.leaving && m.tip_alpha.at() == 0. {
                    m.tip = None;
                }
            }
        }
        if changed {
            tx.instant();
            tx.wake_after(Duration::from_millis(12));
        }
        changed
    }
    fn enter(&mut self, key: &str, name: &str, inside: bool) {
        if inside {
            let immediate = self.tip_alpha.at() > 0.15;
            self.delay = self.tick + if immediate { 0.022 } else { duration::WAIT };
            self.tip = Some(Hint {
                key: key.to_owned(),
                name: name.to_owned(),
                leaving: false,
            });
            self.tip_alpha.snap(0.);
        } else if let Some(h) = &mut self.tip
            && h.key == key
        {
            h.leaving = true;
        }
    }
}

// Accessible button labels remain attached to controls. The overlay is the
// visible pointer hint and uses the real target rect, including its local offset.
pub fn hint(control: El, key: &str, label: &str) -> El {
    let name = label.to_owned();
    let key = key.to_owned();
    control.on_hover_change(move |s: &mut Desk, over, tx| {
        s.motion.enter(&key, &name, over);
        if over {
            tx.wake_after(Duration::from_millis(320));
        }
        tx.instant();
    })
}
pub fn hint_layer(s: &Desk, cx: &mut Cx<Desk>, page: El, w: f32, h: f32) -> El {
    let Some(t) = &s.motion.tip else {
        return page;
    };
    let a = s.motion.tip_alpha.at();
    if a <= 0. || s.motion.grab.is_some() {
        return page;
    }
    let Some([x, y, tw, th]) = cx.layout(&t.key) else {
        return page;
    };
    let message = &t.name;
    let width = (message
        .chars()
        .map(|ch| if ch.is_ascii() { 6.7 } else { 12.3 })
        .sum::<f32>()
        + 31.)
        .clamp(51., w - 24.);
    let above = y > BAR + 52.;
    let top = if above {
        y - 44. + (1. - a) * 3.
    } else {
        y + th + 8. - (1. - a) * 3.
    };
    let left = (x + tw * 0.5 - width * 0.5).clamp(8., w - width - 8.);
    let tip = rect(left, top.clamp(4., h - 40.), width, 36., 8., HINT_BG)
        .key("action-hint")
        .role("tooltip")
        .label(message.clone())
        .center()
        .shadow(6., 20., c(SHADE).alpha(0.42))
        .child(caption(message, font::CAPTION, 445., HINT_LABEL))
        .layer_opacity(a);
    page.child(tip)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reverse_without_jumping_and_settle() {
        let mut tween = Slide::default();
        tween.snap(0.);
        tween.step(6., true, 0.25, false);
        tween.step(6.12, true, 0.25, false);
        let x = tween.value;
        assert!(x > 0.4 && x < 1.);
        tween.step(6.12, false, 0.25, false);
        assert_eq!(x, tween.value);
        tween.step(6.5, false, 0.25, false);
        assert_eq!(tween.value, 0.);
        assert!(!tween.step(7., false, 0.25, false));
        tween.step(7., true, 0.25, true);
        assert_eq!(tween.value, 1.);
    }
}
