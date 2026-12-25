//! Keyboard navigation follows the same filtered rows and available levels as the picker.
use super::*;

impl Target {
    fn active(s: &Studio) -> Option<Self> {
        if s.shell.home_visible || s.gen_ui.page().is_some() || s.editor_blocking() {
            return None;
        }
        if s.shell.work.assistant
            && s.shell
                .work
                .slots
                .get(&DIRECTOR_COMPOSER)
                .is_some_and(|c| c.picker_open() && !c.confirm_open())
            && active_mode(s) == ComposerMode::Chat
        {
            return Some(Self::Director);
        }
        let id = s.draft.owner?;
        (s.draft.popover == Some(NodePopover::Model)
            && s.board
                .get(id)
                .is_some_and(|n| n.kind == crate::canvas::Kind::Text))
        .then_some(Self::Node(id))
    }

    fn trigger_key(self) -> &'static str {
        match self {
            Self::Director => "director-model-picker",
            Self::Node(_) => "pick-provider",
        }
    }

    fn main_keys(self, s: &Studio) -> Vec<String> {
        let mut keys = vec![];
        let (count, manage) = match self {
            Self::Director => {
                let count = s
                    .shell
                    .work
                    .slots
                    .get(&DIRECTOR_COMPOSER)
                    .map_or(0, |c| c.models().len());
                (count, "director-open-settings")
            }
            Self::Node(id) => {
                let (models, _) = s.writing_models(id);
                let search = models.len() > 1;
                if search {
                    keys.push("node-model-search".into());
                }
                (
                    filtered_models(s, &models, search).len(),
                    "node-open-text-settings",
                )
            }
        };
        keys.extend((0..count).map(|i| self.key(&format!("model-opt-{i}"))));
        keys.push(manage.into());
        if self
            .current(s)
            .is_some_and(|(m, _)| !m.reasoning_levels.is_empty())
        {
            keys.push(self.key("strength"));
        }
        keys
    }

    fn focus_option(self, s: &mut Studio, tx: &mut Tx, index: usize) {
        self.show(s, true, tx);
        let focus = self.key(&format!("strength-opt-{index}"));
        tx.focus(focus.clone(), true);
        tx.scroll_into_view(focus);
        tx.instant();
    }
}

impl Studio {
    pub(in crate::studio) fn thinking_menu_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(
            e.key,
            Key::Escape | Key::Left | Key::Right | Key::Up | Key::Down | Key::Enter | Key::Tab
        ) {
            return false;
        }
        let Some(target) = Target::active(self) else {
            return false;
        };
        if tx.focused() == Some("node-model-search")
            && (self.draft.model_search.is_composing()
                || matches!(e.key, Key::Left | Key::Right | Key::Enter))
        {
            return false;
        }
        let open = target.is_open(self);
        let trigger = target.key("strength");
        if open && matches!(e.key, Key::Escape | Key::Left) {
            target.show(self, false, tx);
            tx.focus(trigger, true);
            return true;
        }
        if e.key == Key::Escape {
            target.close(self, tx);
            tx.focus(target.trigger_key(), true);
            return true;
        }
        if e.mods.ctrl || e.mods.cmd || e.mods.alt {
            return false;
        }
        let up = e.key == Key::Up || (e.key == Key::Tab && e.mods.shift);
        if !open {
            if matches!(e.key, Key::Up | Key::Down | Key::Tab) {
                let keys = target.main_keys(self);
                let focused = keys.iter().position(|k| Some(k.as_str()) == tx.focused());
                if let Some(next) = paida_ui::menu::advance(focused, keys.len(), up, |_| true) {
                    tx.focus(keys[next].clone(), true);
                    tx.scroll_into_view(keys[next].clone());
                    tx.instant();
                }
                return true;
            }
            if tx.focused() != Some(trigger.as_str()) || !matches!(e.key, Key::Right | Key::Enter) {
                return false;
            }
        }
        let Some((model, level)) = target.current(self) else {
            return false;
        };
        let levels = &model.reasoning_levels;
        if levels.is_empty() {
            return false;
        }
        let marked = levels
            .iter()
            .position(|v| Some(v) == level.as_ref())
            .unwrap_or_default();
        let prefix = target.key("strength-opt-");
        let focused = tx
            .focused()
            .and_then(|k| k.strip_prefix(&prefix))
            .and_then(|i| i.parse::<usize>().ok())
            .filter(|&i| i < levels.len());
        if e.key == Key::Enter
            && let Some(i) = focused
        {
            let choice = (Some(&levels[i]) != level.as_ref()).then(|| levels[i].clone());
            target.choose(self, &model.service_id, &model.model_id, choice, tx);
            tx.focus(target.trigger_key(), true);
            return true;
        }
        let next = if matches!(e.key, Key::Tab | Key::Up | Key::Down) && focused.is_some() {
            paida_ui::menu::advance(focused, levels.len(), up, |_| true).unwrap_or(marked)
        } else {
            marked
        };
        target.focus_option(self, tx, next);
        true
    }
}
