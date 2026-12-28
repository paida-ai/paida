mod dialogue_mix;
pub(crate) mod packet_verify;
mod recut;
mod retake;
mod timeline;
pub(crate) use dialogue_mix::DialogueMixResult;
pub use dialogue_mix::{
    DIALOGUE_MIX_SAMPLE_RATE, DialogueMix, DialogueMixLineRecord, DialogueMixRecord,
};
pub(crate) use recut::RecutResult;
pub use recut::{Recut, RecutRecord, RecutSource, RecutSpan, probe_recut_source};
pub(crate) use retake::RetakeResult;
pub use retake::{
    Retake, RetakeAudioMode, RetakeFit, RetakeRecord, RetakeSource, probe_retake_cached,
    probe_retake_source,
};
pub(crate) use timeline::TimelineResult;
pub use timeline::{TimelineAspect, TimelineExport, timeline_export_available};

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A materialised file belongs to a take. Selection and playback are separate.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Clip {
    pub id: u64,
    #[serde(with = "crate::project::paths")]
    pub file: PathBuf,
    pub width: u32,
    pub height: u32,
    pub duration: f64,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<crate::render::Origin>,
    /// An optional project-side edit list. Old projects and camera originals have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recut: Option<Box<RecutRecord>>,
    /// Relative frame bounds and original/insert references for a non-destructive retake.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retake: Option<Box<RetakeRecord>>,
    /// Immutable record for a local 48 kHz sample-accurate dialogue mix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialogue_mix: Option<Box<DialogueMixRecord>>,
}
impl Clip {
    pub fn poster(&self) -> PathBuf {
        self.file.with_extension("poster.png")
    }
    pub fn new(id: u64, file: PathBuf, [width, height]: [u32; 2], duration: f64) -> Self {
        Self {
            id,
            file,
            width,
            height,
            duration,
            prompt: None,
            generation: None,
            recut: None,
            retake: None,
            dialogue_mix: None,
        }
    }
}

#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Roll {
    selected: Option<u64>,
    clips: Vec<Clip>,
}
impl Roll {
    pub fn main(&self) -> Option<&Clip> {
        self.selected.and_then(|id| self.clip(id))
    }
    pub fn clip(&self, id: u64) -> Option<&Clip> {
        self.clips.iter().find(|c| c.id == id)
    }
    pub fn iter(&self) -> impl Iterator<Item = &Clip> {
        self.clips.iter()
    }
    pub fn len(&self) -> usize {
        self.clips.len()
    }
    pub fn is_empty(&self) -> bool {
        self.clips.is_empty()
    }
    pub fn choose(&mut self, id: u64) -> bool {
        if self.clip(id).is_none() {
            return false;
        }
        self.selected = Some(id);
        true
    }
    pub fn receive(&mut self, clip: Clip) -> bool {
        if self.clip(clip.id).is_some() {
            return false;
        }
        self.selected.get_or_insert(clip.id);
        self.clips.push(clip);
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Target {
    pub node: u64,
    pub take: u64,
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Idle,
    Preview,
    Playing,
    Paused,
    Ended,
}

/// Input intent. Only the active target can own a decoder and an audio channel.
#[derive(Default, Debug)]
pub struct Deck {
    active: Option<Target>,
    pending: Option<(Target, u64)>,
    mode: Mode,
    expanded: bool,
    silent: bool,
}
impl Deck {
    pub fn active(&self) -> Option<Target> {
        self.active
    }
    pub fn mode(&self) -> Mode {
        self.mode
    }
    pub fn expanded(&self) -> bool {
        self.expanded
    }
    pub fn muted(&self) -> bool {
        self.mode == Mode::Preview || self.silent
    }
    pub fn hover(&mut self, t: Target, now_ms: u64) {
        if self.mode == Mode::Idle || self.mode == Mode::Preview && self.active != Some(t) {
            self.pending = Some((t, now_ms + 165));
        }
    }
    pub fn leave(&mut self, t: Target) {
        if self.pending.is_some_and(|(target, _)| target == t) {
            self.pending = None;
        }
        if self.mode == Mode::Preview && self.active == Some(t) && !self.expanded {
            self.active = None;
            self.mode = Mode::Idle;
        }
    }
    pub fn clock(&mut self, now_ms: u64) {
        if let Some((t, when)) = self.pending
            && now_ms >= when
        {
            self.active = Some(t);
            self.mode = Mode::Preview;
            self.pending = None;
        }
    }
    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }
    pub fn cancel_pending(&mut self) {
        self.pending = None;
    }
    pub fn toggle(&mut self, t: Target) {
        self.pending = None;
        self.mode = if self.active == Some(t) && self.mode == Mode::Playing {
            Mode::Paused
        } else {
            Mode::Playing
        };
        self.active = Some(t);
    }
    pub fn enlarge(&mut self, t: Target) {
        self.pending = None;
        if self.active != Some(t) || self.mode == Mode::Preview {
            self.toggle(t);
        }
        self.expanded = true;
    }
    pub fn collapse(&mut self) {
        self.expanded = false;
    }
    pub fn silence(&mut self, t: Target) {
        if self.active != Some(t) || self.mode == Mode::Preview {
            self.toggle(t);
            self.silent = false;
        } else {
            self.silent = !self.silent;
        }
    }
    pub fn pause(&mut self, t: Target) {
        self.pending = None;
        self.active = Some(t);
        self.mode = Mode::Paused;
    }
    pub fn ended(&mut self, t: Target) {
        if self.active == Some(t) && self.mode == Mode::Playing {
            self.mode = Mode::Ended;
        }
    }
    pub fn stop(&mut self) {
        self.pending = None;
        self.active = None;
        self.mode = Mode::Idle;
        self.expanded = false;
    }
}
