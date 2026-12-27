//! A timeline is a live view of the short-drama project's existing edit.
//! Video order belongs to the project. Same-page input wires are projected
//! from that order. Sound layers use normal, independently removable wires.
use super::{Board, Id, Kind, ProjectKind};
use serde::Serialize;

/// A pair of parallel audio lanes, e.g. speech and ambience, starts at zero.
pub const TIMELINE_AUDIO_TRACKS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct TimelineItem {
    pub node_id: Id,
    pub media_id: Option<Id>,
    pub start: f64,
    pub duration: f64,
}
impl TimelineItem {
    pub fn end(&self) -> f64 {
        self.start + self.duration
    }
}

/// IDs, timing and chosen takes only. Never expose paths or original bytes.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TimelineInfo {
    pub videos: Vec<TimelineItem>,
    pub audio: Vec<TimelineItem>,
    pub duration: f64,
}

impl TimelineInfo {
    /// Half-open intervals at cuts. The last frame remains inspectable at
    /// the exact end. A longer soundtrack can continue after the last image.
    pub fn at(&self, at: f64) -> Option<TimelineItem> {
        if !at.is_finite() || at < 0. || at > self.duration {
            return None;
        }
        self.videos
            .iter()
            .find(|cue| {
                cue.duration > 0.
                    && cue.start <= at
                    && (at < cue.end() || (at == self.duration && cue.end() == at))
            })
            .copied()
    }
}

impl Board {
    pub fn timeline(&self, id: Id) -> Option<TimelineInfo> {
        if self.get(id)?.kind != Kind::Timeline || self.project_kind() != ProjectKind::Drama {
            return None;
        }
        let mut result = TimelineInfo::default();
        for node in self.cut_nodes() {
            let clip = node.roll.main();
            let duration = clip.map_or(0., |c| c.duration).max(0.);
            result.videos.push(TimelineItem {
                node_id: node.id,
                media_id: clip.map(|c| c.id),
                start: result.duration,
                duration,
            });
            result.duration += duration;
        }
        for (_, source) in self.incoming.range((id, 0)..=(id, Id::MAX)) {
            let node = self.get(*source)?;
            if node.kind != Kind::Audio {
                continue;
            }
            let asset = node.audio.as_ref();
            let duration = asset.map_or(0., |a| a.duration_ms as f64 / 1000.);
            result.audio.push(TimelineItem {
                node_id: node.id,
                media_id: asset.map(|a| a.id),
                start: 0.,
                duration,
            });
            result.duration = result.duration.max(duration);
        }
        Some(result)
    }

    pub(crate) fn cut_endpoint(&self, from: Id, to: Id) -> bool {
        self.timeline_ids.contains(&to) && self.get(from).is_some_and(|n| n.kind == Kind::Video)
    }
    pub(super) fn timeline_wires(&self) -> impl Iterator<Item = (Id, Id)> + '_ {
        self.timeline_ids.iter().flat_map(move |&id| {
            self.cut.iter().copied().filter_map(move |src| {
                self.get(src)
                    .filter(|n| n.kind == Kind::Video)
                    .map(|_| (src, id))
            })
        })
    }
    pub(super) fn timeline_input_allowed(&self, from: Id, to: Id) -> bool {
        if self.timeline_ids.contains(&from) {
            return false;
        }
        if !self.timeline_ids.contains(&to) {
            return true;
        }
        match self.get(from).map(|n| n.kind) {
            Some(Kind::Video) => self.project_kind() == ProjectKind::Drama,
            Some(Kind::Audio) => {
                self.incoming.range((to, 0)..=(to, Id::MAX)).count() < TIMELINE_AUDIO_TRACKS
            }
            _ => false,
        }
    }
    pub(super) fn valid_timeline_edges(&self) -> bool {
        if self.timeline_ids.is_empty() {
            return true;
        }
        self.project_kind() == ProjectKind::Drama
            && self.timeline_ids.iter().all(|&id| {
                self.links.range((id, 0)..=(id, Id::MAX)).next().is_none()
                    && self.incoming.range((id, 0)..=(id, Id::MAX)).count() <= TIMELINE_AUDIO_TRACKS
                    && self
                        .incoming
                        .range((id, 0)..=(id, Id::MAX))
                        .all(|(_, source)| self.get(*source).is_some_and(|n| n.kind == Kind::Audio))
            })
    }
}
