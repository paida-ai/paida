//! Keep tentative edits out of the project undo stack until a take is written.
use super::timing::Timing;
use paida_core::video::RecutSource;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Sound {
    pub node: u64,
    pub asset: u64,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Draft {
    pub timing: Timing,
    pub sound: Option<Sound>,
}

impl Draft {
    pub fn new(frames: u32, fps: u32) -> Self {
        Self {
            timing: Timing::new(frames, fps),
            sound: None,
        }
    }
}

#[derive(Default)]
pub(super) struct History {
    undo: Vec<Draft>,
    redo: Vec<Draft>,
    gesture: Option<Draft>,
}

impl History {
    pub fn starting_drag(&mut self, current: &Draft) {
        self.gesture = Some(current.clone());
    }

    pub fn dragging(&self) -> bool {
        self.gesture.is_some()
    }

    pub fn finish_drag(&mut self, current: &mut Draft, cancelled: bool) {
        if let Some(previous) = self.gesture.take() {
            if cancelled {
                *current = previous;
            } else if *current != previous {
                self.record(previous);
            }
        }
    }

    fn record(&mut self, previous: Draft) {
        if self.undo.len() == 80 {
            self.undo.remove(0);
        }
        self.undo.push(previous);
        self.redo.clear();
    }

    pub fn available(&self, redo: bool) -> bool {
        !self.dragging() && !(if redo { &self.redo } else { &self.undo }).is_empty()
    }

    pub fn step(&mut self, current: &mut Draft, redo: bool) {
        if self.dragging() {
            return;
        }
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(previous) = from.pop() {
            to.push(std::mem::replace(current, previous));
        }
    }
}

pub(super) struct Timeline {
    pub source: RecutSource,
    pub draft: Draft,
    pub history: History,
}

impl Timeline {
    pub fn new(source: RecutSource) -> Self {
        Self {
            draft: Draft::new(source.frames, source.fps),
            source,
            history: History::default(),
        }
    }

    pub fn edited(&self) -> bool {
        self.draft.sound.is_some()
            || self.draft.timing.marks != Timing::new(self.source.frames, self.source.fps).marks
    }

    pub fn change(&mut self, edit: impl FnOnce(&mut Draft)) {
        let previous = self.draft.clone();
        edit(&mut self.draft);
        if self.draft != previous && !self.history.dragging() {
            self.history.record(previous);
        }
    }
}
