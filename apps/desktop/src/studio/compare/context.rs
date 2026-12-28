//! Compare the same cut in a source and a published retake, or in two
//! retakes of that source. Media for both is already local to the roll.
use super::*;
use crate::canvas::Node;

#[cfg(test)]
mod tests;
mod transport;
mod view;

pub(super) use transport::handoff;
pub(in crate::studio) use transport::{ReviewRun, tick};
pub(super) use view::controls;

const HANDLE_SECONDS: f64 = 1.5;
pub(super) const ROW_H: f32 = tone::metrics::COMMAND + tone::space::XS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cut {
    fps: u32,
    frames: u32,
    start: u32,
    end: u32,
}

impl Cut {
    fn time(self, frame: u32) -> f64 {
        f64::from(frame) / f64::from(self.fps)
    }

    fn lead(self) -> u32 {
        self.start.saturating_sub(self.handle_frames())
    }

    fn tail(self) -> u32 {
        self.end
            .saturating_add(self.handle_frames())
            .min(self.frames)
    }

    fn handle_frames(self) -> u32 {
        (f64::from(self.fps) * HANDLE_SECONDS).round() as u32
    }

    fn includes(self, time: f64) -> bool {
        time >= self.time(self.lead()) && time < self.time(self.tail())
    }

    fn caption(self) -> String {
        format!(
            "补拍 {:.3}–{:.3} 秒  ·  连播 {:.3}–{:.3} 秒",
            self.time(self.start),
            self.time(self.end),
            self.time(self.lead()),
            self.time(self.tail())
        )
    }

    // Seek inside the first display interval of the frame. This avoids
    // landing on the preceding picture due to rounding by a media backend.
    fn frame_seek(self, frame: u32) -> f64 {
        crate::video::cfr_seek(frame.min(self.frames - 1), self.fps)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Edit {
    source: Target,
    take: Target,
    cut: Cut,
}

fn edit(node: &Node, clip: &Clip) -> Option<Edit> {
    if !clip.is_local_retake() {
        return None;
    }
    let record = clip.retake.as_ref()?;
    let source = node.roll.clip(record.source_take_id)?;
    if !record.valid()
        || source.id == clip.id
        || source.width != clip.width
        || source.height != clip.height
    {
        return None;
    }
    let cut = Cut {
        fps: record.fps,
        frames: record.source_frames,
        start: record.start,
        end: record.end,
    };
    // Clip duration covers the whole MP4. A copied soundtrack can extend
    // past the last picture on both versions. Never use that extra audio
    // as visual context or accept a movie too short for the recorded cut.
    let movie = cut.time(cut.frames);
    let tick = cut.time(1);
    if (source.duration - clip.duration).abs() > tick
        || [source, clip].iter().any(|c| {
            !c.duration.is_finite()
                || c.duration < movie - tick
                || (!record.kept_audio && c.duration > movie + tick)
        })
    {
        return None;
    }
    let target = |take| Target {
        node: node.id,
        take,
    };
    Some(Edit {
        source: target(source.id),
        take: target(clip.id),
        cut,
    })
}

/// The current pair can be in either order after adoption or pinning.
/// Two independent edits are only siblings for a shared source AND range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Pair {
    left: Target,
    right: Target,
    source: Target,
    cut: Cut,
}

impl Pair {
    fn holds(self, t: Target) -> bool {
        t == self.left || t == self.right
    }

    fn name(self, t: Target) -> &'static str {
        if t == self.source {
            "原片"
        } else if self.holds(self.source) {
            "补拍"
        } else if t == self.left {
            "左侧"
        } else {
            "右侧"
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Panel {
    Playback(Pair),
    Restore([Option<Edit>; 2]),
}

impl Panel {
    pub(super) fn from_clips(node: &Node, left: &Clip, right: &Clip) -> Option<Self> {
        let a = edit(node, left);
        let b = edit(node, right);
        let link = match (a, b) {
            (None, None) => return None,
            (_, Some(t)) if left.id == t.source.take => t,
            (Some(t), _) if right.id == t.source.take => t,
            (Some(t), Some(u)) if t.source == u.source && t.cut == u.cut => t,
            _ => return Some(Self::Restore([a, b])),
        };
        Some(Self::Playback(Pair {
            left: Target {
                node: node.id,
                take: left.id,
            },
            right: Target {
                node: node.id,
                take: right.id,
            },
            source: link.source,
            cut: link.cut,
        }))
    }
}

/// Callbacks outlive an individual paint. Resolve both positions again so
/// a click cannot start or pin a clip no longer shown in either pane.
fn current(s: &Studio) -> Option<Panel> {
    let (id, index) = s.compare?;
    if s.compare_grid || s.recut.is_some() || s.retake.is_some() {
        return None;
    }
    let node = s.board.get(id)?;
    let left = left_clip(s, node)?;
    let count = node.roll.len().saturating_sub(1);
    let right = node
        .roll
        .iter()
        .filter(|clip| clip.id != left.id)
        .nth(index % count.max(1))?;
    Panel::from_clips(node, left, right)
}

// Only a verified retake pair has a shared, constant frame grid. Show the
// start of the actual picture and seek inside that same interval on the
// other side, including after automatic stop has disarmed the transport.
pub(super) fn picture_times(s: &Studio, from: Target, to: Target, pts: f64) -> (f64, f64) {
    if let Some(Panel::Playback(pair)) = current(s)
        && pair.holds(from)
        && pair.holds(to)
        && from != to
        && pts.is_finite()
        && pts >= 0.
    {
        let frame = crate::video::cfr_frame(pts, pair.cut.fps);
        if frame < pair.cut.frames {
            return (pair.cut.time(frame), pair.cut.frame_seek(frame));
        }
    }
    (pts, pts)
}

/// Return the *other* take only for an explicit source/retake comparison.
/// This is a hint for editor prefill, not a new base or a trusted range.
/// The editor must still check RetakeRecord::matches against its probe.
pub(in crate::studio) fn reviewed_retake(s: &Studio, base: Target) -> Option<Target> {
    let Panel::Playback(pair) = current(s)? else {
        return None;
    };
    if base != pair.source || !pair.holds(base) {
        return None;
    }
    Some(if pair.left == base {
        pair.right
    } else {
        pair.left
    })
}
