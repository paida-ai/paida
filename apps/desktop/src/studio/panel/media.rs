//! A materialised source should be easy to inspect without covering its neighbours.
//! Editing, reading and expanding the prompt are distinct, selection-local states.
use super::*;

/// Grow by whole lines on the already chosen side. Rune still shapes
/// and wraps the actual text. Bound this estimate even for very long drafts.
pub(super) fn prompt_height(text: &str, width: f32, available: f32) -> f32 {
    use tone::{font, metrics, space};
    let base = metrics::NODE_PROMPT[1];
    let usable = (width - 2. * space::MD).max(font::CONTROL);
    let mut lines = 1;
    let mut line_width = 0.;
    for ch in text.chars() {
        let advance = if ch.is_ascii() {
            font::CONTROL * 0.6
        } else {
            font::CONTROL
        };
        if ch == '\n' || line_width + advance > usable {
            lines += 1;
            line_width = 0.;
            if lines == 10 {
                break;
            }
        }
        if ch != '\n' && ch != '\r' {
            line_width += advance;
        }
    }
    let extra = (lines - 3).max(0) as f32 * metrics::MEDIA_PROMPT_LINE;
    (base + extra).min(available.floor()).max(base)
}

impl Studio {
    pub(in crate::studio) fn ordinary_media(&self, n: &Node) -> bool {
        self.shell.enabled
            && (self.shell.work.stage == shell::Stage::Canvas || self.drama_canvas())
            && matches!(n.kind, Kind::Image | Kind::Video)
            && n.camera().is_none()
    }

    /// A generation has editable context even with an empty prompt. Use the
    /// adopted take, never a transient hover/preview, to decide the layout.
    pub(in crate::studio) fn media_prompt_open(&self, n: &Node) -> bool {
        if !self.ordinary_media(n) {
            return true;
        }
        if self.draft.owner == Some(n.id) {
            if self.draft.expanded {
                return true;
            }
            if let Some(open) = self.draft.media_prompt {
                return open;
            }
        }
        // In a short drama the selected asset remains ready for a prompt,
        // including a plain import. Respect a manual fold for this selection.
        if self.drama_canvas() {
            return true;
        }
        let authored = match n.kind {
            Kind::Image => n.image.is_none() || n.generation.is_some() || n.recipe.is_some(),
            Kind::Video => n.roll.main().is_none_or(|clip| {
                clip.generation.is_some()
                    || clip.prompt.as_ref().is_some_and(|p| !p.trim().is_empty())
            }),
            _ => true,
        };
        authored
            || !n.prompt.trim().is_empty()
            || !self.board.inputs(n.id).is_empty()
            || self.session.jobs.pending_count(n.id) != 0
            || !self.session.jobs.recoverable_for(n.id).is_empty()
    }

    pub(in crate::studio) fn fold_selection_prompt(&mut self, tx: &mut Tx) -> bool {
        if let Some(id) = self.current()
            && self.active_media(id)
            && !self.manipulating_canvas()
            && !self.deck.expanded()
            && self.compare.is_none()
            && !self.draft.input.is_composing()
            && self.media_prompt_open(&self.board.nodes[&id])
        {
            self.fold_prompt(id, tx);
            true
        } else {
            false
        }
    }

    fn active_media(&self, id: Id) -> bool {
        self.current() == Some(id)
            && self.editor.selected_link.is_none()
            && !self.project_transition_pending()
            && self.board.get(id).is_some_and(|n| self.ordinary_media(n))
    }

    pub(in crate::studio) fn inspect_prompt(&mut self, id: Id, tx: &mut Tx) {
        if !self.active_media(id) {
            return;
        }
        self.sync_text();
        self.draft.close_popover();
        self.draft.media_prompt = Some(true);
        self.draft.expanded = false;
        tx.focus("node-prompt", false);
        tx.instant();
    }

    pub(in crate::studio) fn fold_prompt(&mut self, id: Id, tx: &mut Tx) {
        if !self.active_media(id) || self.draft.input.is_composing() {
            return;
        }
        self.sync_text();
        self.draft.close_popover();
        self.draft.media_prompt = Some(false);
        self.draft.expanded = false;
        self.draft.group = None;
        tx.blur();
        tx.instant();
    }

    pub(in crate::studio) fn preview_media(&mut self, id: Id, tx: &mut Tx) {
        if !self.active_media(id) {
            return;
        }
        self.sync_text();
        self.draft.close_popover();
        let n = &self.board.nodes[&id];
        if let Some(clip) = self.visible_clip(n) {
            let target = Target {
                node: id,
                take: clip.id,
            };
            self.deck.enlarge(target);
            self.reconcile();
        } else if n.image.is_some() {
            self.deck.stop();
            self.reconcile();
            self.draft.preview = true;
            tx.focus("close-still-preview", false);
        }
        tx.instant();
    }

    pub(in crate::studio) fn export_media(&mut self, id: Id, tx: &mut Tx) {
        if self.active_media(id) {
            self.download(id, tx);
        }
    }
}
