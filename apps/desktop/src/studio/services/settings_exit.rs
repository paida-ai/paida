//! A model row can appear before the background device write finishes.
//! Keep the owning window alive through the last queued save. Never wait on
//! a network probe alone, block the UI thread or start a new generation.
use super::{Services, Studio};
use rune::{CloseResponse, Tx};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Exit {
    Window,
    App,
}

impl Services {
    pub(in crate::studio) fn device_write_pending(&self) -> bool {
        self.saving.is_some()
            && (self.needs_resave || self.saving_meta.as_ref().is_some_and(|m| m.is_save))
    }

    /// The catalogue belongs to this device. Switching projects replaces
    /// Studio but must not drop its receiver or a second queued model edit.
    pub(super) fn handoff_device_write(&mut self, next: &mut Self) {
        if !self.device_write_pending() {
            return;
        }
        next.active_kind = self.active_kind;
        next.editor = self.editor.take();
        next.saving = self.saving.take();
        next.saving_meta = self.saving_meta.take();
        next.needs_resave = std::mem::take(&mut self.needs_resave);
        next.needs_resave_message = self.needs_resave_message.take();
        next.pending_after_save = self.pending_after_save.take();
        next.pending_exit = self.pending_exit.take();
        next.toasts = std::mem::take(&mut self.toasts);
    }

    fn exit_after_write(&mut self, committed: bool) -> Option<Exit> {
        if self.device_write_pending() {
            return None;
        }
        let intent = self.pending_exit.take()?;
        // finish_change may have rejected a subsequent draft. Keep the
        // window open with its existing error message and retry action.
        let dirty = self.editor.as_ref().is_some_and(|e| e.is_dirty());
        (committed && !dirty).then_some(intent)
    }
}

impl Studio {
    pub(in crate::studio) fn defer_settings_exit(&mut self, quit: bool, tx: &mut Tx) -> bool {
        if !self.gen_ui.device_write_pending() {
            return false;
        }
        if quit || self.gen_ui.pending_exit.is_none() {
            self.gen_ui.pending_exit = Some(if quit { Exit::App } else { Exit::Window });
        }
        tx.wake_after(Duration::from_millis(50));
        true
    }

    pub(super) fn finish_settings_exit(&mut self, committed: bool, tx: &mut Tx) {
        let Some(intent) = self.gen_ui.pending_exit else {
            return;
        };
        match self.gen_ui.exit_after_write(committed) {
            Some(Exit::Window) => {
                // close_window bypasses the close hook. Recheck unsaved
                // recuts and the 3D stage before completing a window close.
                if self.on_close_request(tx) == CloseResponse::Close {
                    tx.close_window();
                }
            }
            Some(Exit::App) => tx.request_quit(),
            None if self.gen_ui.pending_exit.is_none() && intent == Exit::App => tx.cancel_quit(),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::services::SavingMeta;

    #[test]
    fn only_the_final_success_consumes_the_requested_exit_once() {
        for intent in [Exit::Window, Exit::App] {
            let mut ui = Services::default();
            let (_send, rx) = std::sync::mpsc::channel();
            ui.saving = Some(rx);
            ui.saving_meta = Some(SavingMeta {
                is_save: true,
                ..SavingMeta::non_save("tela".into())
            });
            ui.pending_exit = Some(intent);
            assert_eq!(ui.exit_after_write(true), None);
            assert_eq!(ui.pending_exit, Some(intent));
            ui.saving = None;
            ui.saving_meta = None;
            assert_eq!(ui.exit_after_write(true), Some(intent));
            assert_eq!(ui.exit_after_write(true), None);
            ui.pending_exit = Some(intent);
            assert_eq!(ui.exit_after_write(false), None);
            assert_eq!(ui.pending_exit, None);
        }
    }
}
