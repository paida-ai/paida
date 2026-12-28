//! Carry edit decisions across auditions without changing what the user chose as the base.
use super::*;
use paida_core::video::RetakeRecord;

/// No media or paths. Each hint must pass a fresh, project-scoped content check.
#[derive(Default)]
pub(in crate::studio) struct SourceCache(Vec<(Target, RetakeSource)>);
impl SourceCache {
    pub(super) fn hint(&self, t: Target) -> Option<RetakeSource> {
        self.0.iter().find(|q| q.0 == t).map(|q| q.1.clone())
    }
    pub(super) fn remember(&mut self, take: &Take) {
        if let Some(source) = &take.info {
            self.0.retain(|q| q.0 != take.target);
            self.0.insert(0, (take.target, source.clone()));
            self.0.truncate(12);
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Range {
    start: u32,
    end: u32,
    previous: bool,
    next: bool,
    guide: Guide,
}
impl Range {
    fn from_record(r: &RetakeRecord) -> Self {
        Self {
            start: r.start,
            end: r.end,
            previous: false,
            next: false,
            guide: Guide::Pair,
        }
    }
    fn from_link(s: &Studio, child: Option<u64>, link: &RetakeLink) -> Self {
        let references = child
            .and_then(|id| s.board.get(id))
            .and_then(|n| n.shot.as_deref())
            .is_some_and(|shot| shot.video_mode == paida_core::render::VideoMode::Reference);
        Self {
            start: link.start,
            end: link.end,
            previous: link.first_frame.checked_add(1) == Some(link.start),
            next: link.last_frame == Some(link.end),
            guide: if link.last_frame.is_none() {
                Guide::First
            } else if references {
                Guide::Reference
            } else {
                Guide::Pair
            },
        }
    }
    pub(super) fn apply(self, ed: &mut Editor) {
        ed.base.marks = Ends::new(self.start, self.end);
        ed.use_previous = self.previous;
        ed.use_next = self.next;
        ed.guide = self.guide;
        ed.initial_range = Some((self.start, self.end));
    }
    fn matches(&self, r: &RetakeRecord) -> bool {
        self.start == r.start && self.end == r.end
    }
}

/// A direct link must never silently fall back to a different range. For
/// subsequent attempts on an original, prefer the cut currently being judged.
/// A local re-edit may also reuse its own range, but never its parent's take.
pub(super) fn recall(s: &Studio, ed: &Editor, source: &RetakeSource) -> Result<Range, String> {
    if let Some(link) = &ed.link {
        if !link.matches(source) {
            return Err("原片内容已变化，无法按旧区间补拍。请从当前原片重新开始。".into());
        }
        return Ok(Range::from_link(
            s,
            ed.patch.as_ref().map(|v| v.target.node),
            link,
        ));
    }
    let t = ed.base.target;
    let latest = s
        .board
        .nodes
        .values()
        .filter_map(|n| {
            let l = n.retake_plan.as_deref()?;
            (n.kind == Kind::Video
                && l.node_id == t.node
                && l.take_id == t.take
                && l.matches(source))
            .then_some((n.id, Range::from_link(s, Some(n.id), l)))
        })
        .max_by_key(|(id, _)| *id);
    if let Some(other) = ed.reviewed
        && other.node == t.node
        && let Some(clip) = s.board.get(t.node).and_then(|n| n.roll.clip(other.take))
        && clip.is_local_retake()
        && let Some(record) = clip.retake.as_deref()
        && record.matches(source)
        && record.end - record.start >= 2
    {
        if let Some(link) = s
            .board
            .get(record.patch_node_id)
            .and_then(|n| n.retake_plan.as_deref())
            && link.node_id == t.node
            && link.take_id == t.take
            && link.matches(source)
        {
            let range = Range::from_link(s, Some(record.patch_node_id), link);
            if range.matches(record) {
                return Ok(range);
            }
        }
        return Ok(Range::from_record(record));
    }
    if let Some((_, range)) = latest {
        return Ok(range);
    }
    let base = &ed.base.clip;
    if base.is_local_retake()
        && let Some(r) = base.retake.as_deref()
        && r.valid()
        && r.fps == source.fps
        && r.source_frames == source.frames
        && r.end - r.start >= 2
    {
        return Ok(Range::from_record(r));
    }
    Ok(Range {
        start: 0,
        end: source.frames.min(source.fps * 3),
        previous: false,
        next: false,
        guide: Guide::Pair,
    })
}
