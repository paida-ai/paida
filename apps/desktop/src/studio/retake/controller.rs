use super::*;
use paida_service::operations::Task;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Field {
    First,
    Last,
    PatchFirst,
    PatchLast,
    Prompt,
}

impl Field {
    pub(super) fn field<'a>(self, ed: &'a mut Editor) -> Option<&'a mut TextEdit> {
        if ed.task.is_some() || ed.discard {
            return None;
        }
        ed.error = None;
        Some(match self {
            Self::First => &mut ed.base.marks.first,
            Self::Last => &mut ed.base.marks.last,
            Self::PatchFirst => &mut ed.patch.as_mut()?.marks.first,
            Self::PatchLast => &mut ed.patch.as_mut()?.marks.last,
            Self::Prompt => &mut ed.prompt,
        })
    }
    pub(super) fn key(self) -> &'static str {
        match self {
            Field::First => "retake-start",
            Field::Last => "retake-last",
            Field::PatchFirst => "retake-patch-start",
            Field::PatchLast => "retake-patch-last",
            Field::Prompt => "retake-prompt",
        }
    }
    pub(super) fn title(self) -> &'static str {
        match self {
            Field::First => "原片起帧",
            Field::Last => "原片末帧",
            Field::PatchFirst => "素材起帧",
            Field::PatchLast => "素材末帧",
            Field::Prompt => "补拍要求",
        }
    }
}

impl Studio {
    pub(in crate::studio) fn retake_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> bool {
        if self.deck.expanded() {
            return playback::player_key(self, e) || !matches!(e.key, Key::Tab | Key::Enter);
        }
        if matches!(e.key, Key::Tab | Key::Enter) {
            return false;
        }
        if e.key == Key::Escape {
            if self.retake.as_ref().is_some_and(|e| e.discard) {
                self.resolve_retake_exit(false, tx);
            } else {
                self.retake_back(false);
            }
            tx.instant();
            return true;
        }
        if matches!(
            tx.focused(),
            Some(
                "retake-start"
                    | "retake-last"
                    | "retake-patch-start"
                    | "retake-patch-last"
                    | "retake-prompt"
            )
        ) {
            return false;
        }
        let Some(ed) = self.retake.as_ref().filter(|ed| ed.ready(self)) else {
            return true;
        };
        if ed.selected().info.is_none() {
            return true;
        }
        let t = ed.selected().target;
        match &e.key {
            Key::Left => self.retake_step(-1),
            Key::Right => self.retake_step(1),
            Key::Text(k) if k == " " => self.play(t),
            Key::Text(k) if k == "i" => self.retake_mark(true),
            Key::Text(k) if k == "o" => self.retake_mark(false),
            _ => return true,
        }
        tx.instant();
        true
    }
    pub(super) fn retake_seek(&mut self, frame: u32, rough: bool) {
        let Some(ed) = &mut self.retake else {
            return;
        };
        if ed.discard || ed.task.is_some() {
            return;
        }
        let t = ed.selected().target;
        let Some(info) = &ed.selected().info else {
            return;
        };
        let f = frame.min(info.frames - 1);
        let time = crate::video::cfr_seek(f, info.fps);
        ed.cursor = f;
        self.stop_audio_playback();
        self.deck.pause(t);
        self.reconcile();
        if self.player_for(t).is_some() {
            self.seek_media(t, time, rough);
            if let Some(ed) = &mut self.retake {
                ed.seek = false;
            }
        } else if let Some(ed) = &mut self.retake {
            ed.seek = true;
        }
    }
    pub(super) fn retake_step(&mut self, n: i32) {
        if let Some(ed) = &self.retake {
            self.retake_seek(ed.current(self).saturating_add_signed(n), false)
        }
    }
    pub(super) fn retake_mark(&mut self, first: bool) {
        let Some(ed) = self.retake.as_ref().filter(|ed| ed.ready(self)) else {
            return;
        };
        let at = ed.current(self);
        let field = match (ed.preview_patch, first) {
            (true, true) => Field::PatchFirst,
            (true, false) => Field::PatchLast,
            (false, true) => Field::First,
            (false, false) => Field::Last,
        };
        if let Some(ed) = &mut self.retake
            && let Some(v) = field.field(ed)
        {
            *v = TextEdit::new(&at.to_string());
            ed.dirty = true;
        }
        self.retake_seek(at, false);
    }
    pub(super) fn retake_show(&mut self, patch: bool, at: Option<u32>) {
        let Some(ed) = self.retake.as_ref().filter(|ed| ed.ready(self)) else {
            return;
        };
        if patch && (ed.patch.is_none() || ed.page != Page::Assemble) {
            return;
        }
        self.stop_retake_media();
        let ed = self.retake.as_mut().unwrap();
        ed.preview_patch = patch;
        ed.seek = false;
        ed.cursor = 0;
        let start = at
            .or_else(|| ed.selected().range().ok().map(|q| q.0))
            .unwrap_or(0);
        self.retake_seek(start, false);
    }
    pub(super) fn retake_switch(&mut self, page: Page) {
        let Some(ed) = self.retake.as_ref().filter(|ed| ed.ready(self)) else {
            return;
        };
        let pick = if page == Page::Assemble && ed.patch.is_none() {
            ed.available(self).first().and_then(|&t| Take::new(self, t))
        } else {
            None
        };
        let ed = self.retake.as_mut().unwrap();
        if let Some(p) = pick {
            ed.patch = Some(p);
        }
        ed.page = page;
        ed.error = None;
        let patch = page == Page::Assemble && ed.patch.is_some();
        self.retake_show(patch, None);
    }
    pub(super) fn retake_select_dialogue_line(&mut self, line_id: u64) {
        let start = if let Some(mut ed) = self.retake.take() {
            let s = ed.apply_dialogue_line(self, line_id);
            self.retake = Some(ed);
            s
        } else {
            None
        };
        if let Some(frame) = start {
            self.retake_seek(frame, false);
        }
    }
    pub(super) fn retake_cycle(&mut self, delta: i32) {
        let Some(ed) = self.retake.as_ref().filter(|ed| ed.ready(self)) else {
            return;
        };
        let choices = ed.available(self);
        if choices.is_empty() {
            return;
        }
        let current = ed
            .patch
            .as_ref()
            .and_then(|p| choices.iter().position(|&t| t == p.target));
        let index = current.map_or(0, |k| {
            (k as i32 + delta).rem_euclid(choices.len() as i32) as usize
        });
        let next = Take::new(self, choices[index]);
        let ed = self.retake.as_mut().unwrap();
        ed.patch = next;
        ed.error = None;
        ed.fit = RetakeFit::Stretch;
        ed.audio_mode = RetakeAudioMode::KeepOriginal;
        self.retake_show(true, None);
    }
    pub(super) fn retake_back(&mut self, discard: bool) {
        let Some(ed) = &mut self.retake else {
            return;
        };
        if ed.task.is_some() {
            return;
        }
        if !discard && ed.has_changes() {
            ed.discard = true;
            self.stop_retake_media();
            return;
        }
        self.retake = None;
        self.stop_retake_media();
    }
    pub(super) fn retake_submit(&mut self) {
        let Some(ed) = self
            .retake
            .as_ref()
            .filter(|ed| ed.ready(self) && ed.valid(self))
        else {
            return;
        };
        let result = match ed.page {
            Page::Prepare => ed.prepare().map(Operation::RetakePrepare),
            Page::Assemble => ed.recipe(self).map(Operation::Retake),
        };
        let job = result.and_then(|op| {
            self.stop_retake_media();
            self.enqueue(op, None)
        });
        if let Some(ed) = &mut self.retake {
            match job {
                Ok(task) => {
                    ed.task = Some(task);
                    ed.error = None;
                }
                Err(msg) => ed.error = Some(msg),
            }
        }
    }
    pub(super) fn retake_cancel(&mut self) {
        if let Some(task_id) = self.retake.as_ref().and_then(|ed| ed.task) {
            self.edit(Operation::Cancel(Task { task_id }));
        }
    }
}
