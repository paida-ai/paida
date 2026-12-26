use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Exit {
    Window,
    App,
}

impl Studio {
    pub(super) fn back_from_recut(&mut self, tx: &mut Tx) {
        self.close_recut(false);
        if self.recut.as_ref().is_some_and(|e| e.discard) {
            tx.focus("recut-continue", true);
        }
    }

    pub(super) fn resume_recut(&mut self, tx: &mut Tx) {
        if let Some(ed) = self.recut.as_mut().filter(|e| e.discard) {
            if ed.exit == Some(Exit::App) {
                tx.cancel_quit();
            }
            ed.discard = false;
            ed.exit = None;
            tx.focus("recut-back", true);
        }
    }

    pub(super) fn discard_recut(&mut self, tx: &mut Tx) {
        let Some(ed) = self
            .recut
            .as_ref()
            .filter(|e| e.discard && e.pending.is_none())
        else {
            return;
        };
        let exit = ed.exit;
        self.close_recut(true);
        match exit {
            Some(Exit::Window) => tx.close_window(),
            Some(Exit::App) => tx.quit(),
            None => tx.blur(),
        }
    }

    pub(in crate::studio) fn defer_recut_exit(&mut self, quit: bool, tx: &mut Tx) -> bool {
        let Some(ed) = &mut self.recut else {
            return false;
        };
        let pending = ed.pending.is_some();
        if !pending && !ed.timeline.as_ref().is_some_and(Timeline::edited) {
            return false;
        }
        if ed.exit != Some(Exit::App) {
            ed.exit = Some(if quit { Exit::App } else { Exit::Window });
        }
        self.deck.collapse();
        if pending {
            // Never interpret dismissal as a request to cancel a media job.
            // When it finishes the user can inspect the result and close again.
            if quit {
                tx.cancel_quit();
            }
            tx.blur();
        } else {
            self.back_from_recut(tx);
        }
        true
    }
}
