//! Live short-drama edit. This card and the full-screen editor share the
//! project cut. Independent audio inputs belong to the card on its canvas.
use super::{Studio, Target, shell};
use crate::canvas::{Id, Kind, Node, TimelineInfo};
use paida_service::{
    Operation,
    operations::{Link, ProjectCut},
};
use paida_ui::{
    glyph::icon,
    paint::*,
    tokens::{self as tone, drama as ink},
};
use rune::{Cursor, El, Key, KeyEvent, Phase, Tx, el};
use std::{collections::BTreeSet, path::PathBuf};

mod card;
mod export;
mod full;
mod picker;
mod transport;
use transport::Playback;

#[cfg(test)]
mod tests;

pub(super) use card::view;
pub(super) use full::{expanded, full_key, screen};
pub(super) use picker::overlay;
pub(super) use transport::tick;

#[derive(Clone, Copy, PartialEq)]
enum Choice {
    Video,
    Audio,
    Replace(Id),
}
#[derive(Clone, Copy)]
struct Picker {
    tab: Choice,
    page: usize,
}

#[derive(Default)]
pub(super) struct State {
    screen: full::Editor,
    export: export::Export,
    owner: Option<Id>,
    project: PathBuf,
    snapshot: TimelineInfo,
    selected: Option<Id>,
    picker: Option<Picker>,
    cursor: f64,
    scale: Option<f32>,
    offset: f64,
    picture_hidden: bool,
    silent: bool,
    muted: BTreeSet<Id>,
    playback: Option<Playback>,
    // Freeze the ruler while pointer capture spans multiple layout frames.
    drag_window: Option<Window>,
}

#[derive(Clone, Copy, Debug)]
struct Window {
    start: f64,
    span: f64,
}
impl Window {
    fn time(self, fraction: f32) -> f64 {
        self.start + self.span * f64::from(fraction.clamp(0., 1.))
    }
    fn fraction(self, time: f64) -> f32 {
        ((time - self.start) / self.span) as f32
    }
}
const DEFAULT_ZOOM: f32 = 0.86;
fn span(duration: f64, scale: f32) -> f64 {
    let ratio = 2_f64.powf(f64::from((DEFAULT_ZOOM - scale) * 8.));
    (duration.max(10.) * ratio).max(0.5)
}

impl State {
    fn window(&self, id: Id, duration: f64) -> Window {
        let mine = self.owner == Some(id);
        let scale = if mine {
            self.scale.unwrap_or(DEFAULT_ZOOM)
        } else {
            DEFAULT_ZOOM
        };
        let span = span(duration, scale);
        let start = if mine {
            self.offset.min((duration - span).max(0.))
        } else {
            0.
        };
        Window { start, span }
    }
    fn reveal(&mut self) {
        let length = self.snapshot.duration;
        let window = self.window(self.owner.unwrap_or_default(), length);
        if self.cursor < window.start || self.cursor > window.start + window.span {
            self.offset =
                (self.cursor - window.span * 0.15).clamp(0., (length - window.span).max(0.));
        }
    }
    fn updated(&mut self, info: TimelineInfo) {
        if self.snapshot != info {
            self.playback = None;
            self.cursor = self.cursor.min(info.duration);
            self.selected = self.selected.filter(|id| {
                info.videos
                    .iter()
                    .chain(&info.audio)
                    .any(|v| v.node_id == *id)
            });
            self.muted
                .retain(|id| info.audio.iter().any(|v| v.node_id == *id));
            self.snapshot = info;
            self.reveal();
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Export(export::Command),
    Full(full::Command),
    Add(Choice),
    Page(usize),
    Close,
    Include(Id),
    Select(Id),
    Remove,
    Shift(bool),
    Take,
    Undo,
    Redo,
    Play,
    Sound,
    MuteLane(Id),
    Eye,
    Dismiss,
    Recut,
    Expand,
}

fn bind(s: &mut Studio, id: Id) -> bool {
    let Some(info) = s.board.timeline(id) else {
        return false;
    };
    if s.timeline.owner != Some(id) || s.timeline.project != s.root {
        s.timeline = State {
            owner: Some(id),
            project: s.root.clone(),
            snapshot: info,
            ..Default::default()
        };
    } else {
        s.timeline.updated(info);
    }
    if s.session.selected.as_slice() != [id] {
        s.sync_text();
        s.session.selected = vec![id];
        s.draft.rebind(&s.session.board, Some(id));
    }
    true
}

fn cut(s: &mut Studio, order: Vec<Id>) -> bool {
    let ok = s.edit(Operation::ProjectCut(ProjectCut { node_ids: order }));
    if ok {
        s.session.save_soon();
    }
    ok
}

fn include(s: &mut Studio, id: Id, src: Id) {
    let tab = if s.timeline.screen.open {
        s.timeline.screen.tab
    } else if let Some(picker) = s.timeline.picker {
        picker.tab
    } else {
        return;
    };
    let Some(node) = s.board.project_node(src) else {
        return;
    };
    let video = node.kind == Kind::Video && node.roll.main().is_some();
    let audio = node.kind == Kind::Audio && node.audio.is_some() && s.board.get(src).is_some();
    let changed = match tab {
        Choice::Audio if audio => {
            if s.board.has_link(src, id) {
                return;
            }
            s.edit(Operation::Connect(Link { from: src, to: id }))
        }
        Choice::Video | Choice::Replace(_) if video => {
            let mut order = s.board.cut_ids();
            if order.contains(&src) {
                return;
            }
            if let Choice::Replace(old) = tab {
                let Some(previous) = order.iter_mut().find(|v| **v == old) else {
                    return;
                };
                *previous = src;
            } else {
                order.push(src);
            }
            cut(s, order)
        }
        _ => false,
    };
    if changed {
        s.session.save_soon();
        s.timeline.picker = None;
        if bind(s, id) {
            s.timeline.selected = Some(src);
            if video {
                jump_to_selected(s);
                if s.timeline.screen.open {
                    s.timeline.screen.tab = Choice::Video;
                    transport::seek(s, id, s.timeline.cursor, false, false);
                }
            }
        }
    }
}

fn jump_to_selected(s: &mut Studio) {
    let t = &mut s.timeline;
    t.cursor = t
        .snapshot
        .videos
        .iter()
        .find(|v| Some(v.node_id) == t.selected)
        .map_or(0., |v| v.start);
    t.reveal();
}

fn act(s: &mut Studio, id: Id, action: Action, tx: &mut Tx) {
    tx.instant();
    s.shell.clear_hints();
    if !bind(s, id) {
        return;
    }
    let selected = s.timeline.selected;
    match action {
        Action::Export(cmd) => export::command(s, id, cmd, tx),
        Action::Full(cmd) => full::command(s, id, cmd, tx),
        Action::Add(tab) if s.timeline.screen.open => s.timeline.screen.switch(tab),
        Action::Page(page) if s.timeline.screen.open => s.timeline.screen.page = page,
        Action::Add(tab) => {
            s.timeline.playback = None;
            s.timeline.picker = Some(Picker { tab, page: 0 });
        }
        Action::Page(page) => {
            if let Some(p) = &mut s.timeline.picker {
                p.page = page;
            }
        }
        Action::Close => s.timeline.picker = None,
        Action::Include(src) => include(s, id, src),
        Action::Select(src) => {
            let Some(cue) = s
                .timeline
                .snapshot
                .videos
                .iter()
                .chain(&s.timeline.snapshot.audio)
                .find(|v| v.node_id == src)
                .copied()
            else {
                return;
            };
            s.timeline.selected = Some(src);
            if cue.duration > 0. {
                transport::seek(s, id, cue.start, false, false);
            }
        }
        Action::Remove => {
            if let Some(src) = selected {
                if s.timeline.snapshot.audio.iter().any(|v| v.node_id == src) {
                    s.edit(Operation::Disconnect(Link { from: src, to: id }));
                } else {
                    let mut order = s.board.cut_ids();
                    order.retain(|v| *v != src);
                    cut(s, order);
                }
                bind(s, id);
            }
        }
        Action::Shift(left) => {
            if let Some(src) = selected {
                let mut order = s.board.cut_ids();
                if let Some(i) = order.iter().position(|v| *v == src) {
                    let target = if left {
                        i.checked_sub(1)
                    } else {
                        (i + 1 < order.len()).then_some(i + 1)
                    };
                    if let Some(j) = target {
                        order.swap(i, j);
                        if cut(s, order) && bind(s, id) {
                            jump_to_selected(s);
                        }
                    }
                }
            }
        }
        Action::Take => {
            if let Some(src) = selected {
                let Some(roll) = s.board.get(src).map(|n| &n.roll) else {
                    return;
                };
                let choices = roll.iter().map(|clip| clip.id).collect::<Vec<_>>();
                let Some(index) = choices
                    .iter()
                    .position(|&take| roll.main().is_some_and(|m| m.id == take))
                else {
                    return;
                };
                if choices.len() > 1
                    && s.choose(src, choices[(index + 1) % choices.len()])
                    && bind(s, id)
                {
                    jump_to_selected(s);
                }
            }
        }
        Action::Undo if s.can_undo_timeline(id) => {
            s.undo();
            bind(s, id);
        }
        Action::Redo if s.can_redo_timeline(id) => {
            s.redo();
            bind(s, id);
        }
        Action::Play => transport::toggle(s, id),
        Action::Sound => {
            s.timeline.silent = !s.timeline.silent;
            s.timeline.apply_volume();
        }
        Action::MuteLane(src) => {
            if !s.timeline.muted.remove(&src) {
                s.timeline.muted.insert(src);
            }
            s.timeline.apply_volume();
        }
        Action::Eye => s.timeline.picture_hidden = !s.timeline.picture_hidden,
        Action::Dismiss => s.timeline.playback = None,
        Action::Recut => {
            if let Some(src) = selected {
                let Some(node) = s.board.get(src) else {
                    return;
                };
                let Some(take) = node.roll.main().map(|t| t.id) else {
                    return;
                };
                let Some(index) = node.roll.iter().position(|c| c.id == take) else {
                    return;
                };
                s.timeline.playback = None;
                s.start_comparison(src, index);
                s.open_recut(Target { node: src, take });
            }
        }
        Action::Expand => full::open(s, id, tx),
        _ => {}
    }
}

pub(super) fn key(s: &mut Studio, e: &KeyEvent, tx: &mut Tx) -> bool {
    let id = if s.timeline.screen.open {
        let Some(id) = s.timeline.owner else {
            return false;
        };
        id
    } else {
        let [id] = s.session.selected.as_slice() else {
            return false;
        };
        *id
    };
    if s.board
        .get(id)
        .is_none_or(|node| node.kind != Kind::Timeline)
    {
        return false;
    }
    if s.timeline.export.open {
        if e.key == Key::Escape {
            act(s, id, Action::Export(export::Command::Close), tx);
            return true;
        }
        return !matches!(e.key, Key::Tab | Key::Enter);
    }
    if s.timeline.picker.is_some() {
        if e.key == Key::Escape {
            act(s, id, Action::Close, tx);
            return true;
        }
        return !matches!(e.key, Key::Tab | Key::Enter);
    }
    if e.mods.cmd || e.mods.ctrl || e.mods.alt {
        return false;
    }
    match &e.key {
        Key::Text(text) if text == " " => act(s, id, Action::Play, tx),
        Key::Delete | Key::Backspace
            if s.timeline.owner == Some(id) && s.timeline.selected.is_some() =>
        {
            act(s, id, Action::Remove, tx)
        }
        Key::Left | Key::Right if s.timeline.owner == Some(id) => {
            if e.mods.shift {
                act(s, id, Action::Shift(e.key == Key::Left), tx);
            } else {
                let to = s.timeline.cursor
                    + if e.key == Key::Left {
                        -1. / 24.
                    } else {
                        1. / 24.
                    };
                transport::seek(s, id, to, false, false);
                tx.instant();
            }
        }
        Key::Escape if s.timeline.playback.is_some() => act(s, id, Action::Dismiss, tx),
        _ => return false,
    }
    true
}
