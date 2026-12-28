//! Finish local writes before leaving. Uploads still require the canvas action.
use super::*;

impl Editor {
    pub(super) fn has_changes(&self) -> bool {
        if self.dirty || !self.prompt.text.trim().is_empty() {
            return true;
        }
        if let Some(initial) = self.initial_range
            && self.base.range().ok() != Some(initial)
        {
            return true;
        }
        if let Some(p) = &self.patch
            && let Some(info) = &p.info
            && p.range().ok() != Some((0, info.frames))
        {
            return true;
        }
        false
    }
}

impl Studio {
    pub(in crate::studio) fn defer_retake_exit(&mut self, quit: bool, tx: &mut Tx) -> bool {
        let Some(ed) = &mut self.retake else {
            return false;
        };
        if ed.task.is_some() {
            // Cancelling the quit does not cancel an active composition.
            if quit {
                tx.cancel_quit();
            }
            tx.blur();
            return true;
        }
        if !ed.has_changes() {
            return false;
        }
        if ed.exiting != Some(true) {
            ed.exiting = Some(quit);
        }
        self.deck.collapse();
        self.retake_back(false);
        tx.focus("retake-resume", true);
        true
    }

    pub(super) fn resolve_retake_exit(&mut self, drop_changes: bool, tx: &mut Tx) {
        let Some(ed) = self
            .retake
            .as_mut()
            .filter(|e| e.discard && e.task.is_none())
        else {
            return;
        };
        let exit = ed.exiting.take();
        if !drop_changes {
            ed.discard = false;
            if exit == Some(true) {
                tx.cancel_quit();
            }
            tx.focus("retake-back", true);
            return;
        }
        self.retake_back(true);
        match exit {
            Some(true) => tx.quit(),
            Some(false) => tx.close_window(),
            None => tx.blur(),
        }
    }
}
