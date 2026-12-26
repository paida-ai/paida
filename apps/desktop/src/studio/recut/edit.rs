use super::*;

impl Editor {
    pub(super) fn frame(&self, s: &Studio) -> u32 {
        if self.pending_seek {
            return self.cursor;
        }
        if let Some(line) = &self.timeline
            && let Some(player) = s.player_for(self.target)
        {
            if let Some(at) = s.scrub {
                return line.draft.timing.nearest_frame(at);
            }
            if !player.is_seeking()
                && let Some(at) = player.presented_time()
            {
                return line.draft.timing.nearest_frame(at);
            }
        }
        self.cursor
    }

    fn active_frame(&self) -> u32 {
        self.timeline
            .as_ref()
            .and_then(|line| line.draft.timing.current())
            .map_or(self.cursor, |m| m.source)
    }
}

impl Studio {
    pub(super) fn recut_seek(&mut self, frame: u32, rough: bool) {
        let Some(ed) = self.recut.as_mut().filter(|e| e.editable()) else {
            return;
        };
        let Some(line) = &ed.timeline else { return };
        let t = ed.target;
        ed.cursor = frame.min(line.source.frames - 1);
        let seconds = line.draft.timing.seconds(ed.cursor);
        self.stop_audio_playback();
        self.deck.pause(t);
        self.reconcile();
        // The screen proxy may still be warming up. Apply the exact seek on
        // the first tick with a decoder rather than silently showing frame 0.
        let ready = self.player_for(t).is_some();
        if let Some(ed) = &mut self.recut {
            ed.pending_seek = !ready;
        }
        if ready {
            self.seek_media(t, seconds, rough);
        }
    }

    pub(super) fn recut_step(&mut self, amount: i32) {
        if let Some(ed) = self.recut.as_ref().filter(|e| e.editable()) {
            self.recut_seek(ed.frame(self).saturating_add_signed(amount), false);
        }
    }

    pub(super) fn recut_mark(&mut self, index: usize) {
        if let Some(ed) = self.recut.as_mut().filter(|e| e.editable())
            && let Some(line) = &mut ed.timeline
            && let Some(mark) = line.draft.timing.marks.get(index).copied()
        {
            line.draft.timing.selected = index;
            ed.error = None;
            self.recut_seek(mark.source, false);
        }
    }

    pub(super) fn recut_change(&mut self, edit: impl FnOnce(&mut Timing)) {
        let Some(ed) = self.recut.as_mut().filter(|e| e.editable()) else {
            return;
        };
        let Some(line) = &mut ed.timeline else { return };
        ed.error = None;
        line.change(|draft| edit(&mut draft.timing));
        if line.draft.timing.marks.is_empty() {
            ed.splice = false;
        }
        let frame = ed.active_frame();
        self.recut_seek(frame, false);
    }

    pub(super) fn recut_nudge(&mut self, field: Field, amount: i32) {
        if let Some(line) = self.recut.as_ref().and_then(|ed| ed.timeline.as_ref())
            && let Some(m) = line.draft.timing.current()
        {
            self.recut_set(field, m.value(field).saturating_add_signed(amount), None);
        }
    }

    pub(super) fn recut_set(&mut self, field: Field, value: u32, drag: Option<&rune::Drag>) {
        let Some(ed) = self.recut.as_mut().filter(|e| e.editable()) else {
            return;
        };
        let Some(line) = &mut ed.timeline else { return };
        ed.error = None;
        if drag.is_some_and(|d| d.phase == Phase::Down) {
            line.history.starting_drag(&line.draft);
        }
        line.change(|draft| draft.timing.set(field, value));
        if let Some(d) = drag
            && d.phase == Phase::Up
        {
            line.history.finish_drag(&mut line.draft, d.cancelled());
        }
        if let Some(m) = line.draft.timing.current() {
            let frame = match field {
                Field::Source | Field::Output => m.source,
                Field::Skip | Field::Bridge => m.source + m.skip + 1,
            };
            let rough = line.history.dragging();
            if frame != ed.cursor || !rough {
                self.recut_seek(frame, rough);
            }
        }
    }

    pub(super) fn recut_history(&mut self, redo: bool) {
        let Some(ed) = self.recut.as_mut().filter(|e| e.editable()) else {
            return;
        };
        let Some(line) = &mut ed.timeline else { return };
        if line.history.available(redo) {
            line.history.step(&mut line.draft, redo);
            ed.error = None;
            ed.splice &= !line.draft.timing.marks.is_empty();
            let frame = ed.active_frame();
            self.recut_reveal_sound();
            self.recut_seek(frame, false);
        }
    }

    pub(in crate::studio) fn recut_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(ed) = &self.recut else { return false };
        let target = ed.target;
        if self.deck.expanded() {
            return playback::player_key(self, e) || !matches!(e.key, Key::Enter | Key::Tab);
        }
        if matches!(e.key, Key::Enter | Key::Tab) {
            return false;
        }
        tx.instant();
        if e.key == Key::Escape {
            if ed.discard {
                self.resume_recut(tx);
            } else {
                self.back_from_recut(tx);
            }
            return true;
        }
        if !ed.editable() {
            return true;
        }
        if e.is_command('z') || e.is_command('y') {
            self.recut_history(e.mods.shift || e.is_command('y'));
            return true;
        }
        match &e.key {
            Key::Left | Key::Right => {
                let step = if e.key == Key::Left { -1 } else { 1 };
                let field = tx.focused().and_then(|key| match key {
                    "recut-source-slider" => Some(Field::Source),
                    "recut-output-slider" | "recut-mapped-track" => Some(Field::Output),
                    "recut-skip-slider" => Some(Field::Skip),
                    "recut-bridge-slider" => Some(Field::Bridge),
                    _ => None,
                });
                if let Some(field) = field {
                    self.recut_nudge(field, step);
                } else if e.mods.shift {
                    self.recut_nudge(Field::Output, step);
                } else {
                    self.recut_step(step);
                }
            }
            Key::Text(k) if k == " " && self.audio.engine.is_any_playing() => {
                self.audio.engine.pause();
            }
            Key::Text(k) if k == " " => self.play(target),
            Key::Text(k) if k == "m" => {
                let frame = ed.frame(self);
                self.recut_change(|timing| timing.add(frame));
            }
            _ => {}
        }
        true
    }
}
