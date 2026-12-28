//! Review transport borrows the existing deck. Only the visible side being
//! auditioned owns a player. No second decoder or detached sound track.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::studio) struct ReviewRun {
    pair: Pair,
    target: Target,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Command {
    Play(Target),
    In,
    Out,
}

impl Pair {
    pub(super) fn active(self, s: &Studio) -> Option<Target> {
        s.deck.active().filter(|t| self.holds(*t))
    }

    pub(super) fn selected(self, s: &Studio, t: Target) -> bool {
        s.compare_context
            == Some(ReviewRun {
                pair: self,
                target: t,
            })
            && s.deck.active() == Some(t)
            && matches!(s.deck.mode(), Mode::Paused | Mode::Playing)
    }

    pub(super) fn target(self, s: &Studio, cmd: Command) -> Target {
        match cmd {
            Command::Play(target) => target,
            // Before a side owns the deck, inspect the actual replacement.
            _ => self.active(s).unwrap_or(if self.right == self.source {
                self.left
            } else {
                self.right
            }),
        }
    }
}

pub(super) fn playable(s: &Studio, t: Target) -> Result<(), &'static str> {
    let clip = s
        .board
        .get(t.node)
        .and_then(|node| node.roll.clip(t.take))
        .ok_or("视频候选已移除")?;
    if s.missing.contains(&clip.file) {
        return Err("缺少视频，请先还原文件");
    }
    if s.preparing_preview(clip) {
        return Err("正在准备预览");
    }
    Ok(())
}

fn locate(s: &mut Studio, t: Target, at: f64) -> bool {
    s.stop_audio_playback();
    s.deck.pause(t);
    s.reconcile();
    if s.player_for(t).is_none() {
        return false;
    }
    s.seek_media(t, at, false);
    s.show_controls(false);
    true
}

pub(super) fn apply(s: &mut Studio, pair: Pair, cmd: Command) {
    if s.project_transition_pending()
        || s.deck.expanded()
        || Some(Panel::Playback(pair)) != current(s)
    {
        return;
    }
    let target = pair.target(s, cmd);
    if !pair.holds(target) || playable(s, target).is_err() {
        return;
    }
    let Some(clip) = s
        .board
        .get(target.node)
        .and_then(|n| n.roll.clip(target.take))
    else {
        return;
    };
    if !s.root.join(&clip.file).is_file() {
        let file = clip.file.clone();
        s.missing.insert(file);
        s.jobs.note("找不到对比视频，请还原文件后重试");
        return;
    }
    let cut = pair.cut;
    let action = ReviewRun { pair, target };
    if matches!(cmd, Command::Play(_)) && pair.selected(s, target) {
        // Resume only if the paused position still belongs to this review.
        if s.deck.mode() == Mode::Playing
            || s.player_for(target)
                .is_some_and(|p| p.is_seeking() || cut.includes(p.time()))
        {
            s.play(target);
            return;
        }
    }
    let at = match cmd {
        Command::Play(_) => cut.time(cut.lead()),
        Command::In => cut.frame_seek(cut.start),
        Command::Out => cut.frame_seek(cut.end),
    };
    if !locate(s, target, at) {
        return;
    }
    // Manual seeks normally discard bounded playback. Only arm a new
    // interval after the precise seek has been requested for our target.
    s.compare_context = Some(action);
    if matches!(cmd, Command::Play(_)) {
        s.play(target);
    }
}

/// Same-instant switches pause on the other picture. A subsequent resume
/// should finish the same comparison, not play the rest of the movie.
pub(in crate::studio::compare) fn handoff(
    s: &Studio,
    from: Target,
    to: Target,
    at: f64,
) -> Option<ReviewRun> {
    let run = s.compare_context?;
    (run.target == from
        && run.pair.holds(to)
        && run.pair.cut.includes(at)
        && Some(Panel::Playback(run.pair)) == current(s))
    .then_some(ReviewRun { target: to, ..run })
}

impl ReviewRun {
    pub(in crate::studio::compare) fn seek_shown_frame(self, pts: f64) -> f64 {
        let cut = self.pair.cut;
        let frame = (pts * f64::from(cut.fps)).round() as u32;
        cut.frame_seek(frame.min(cut.tail() - 1))
    }

    fn visible(self, s: &Studio) -> bool {
        s.deck.active() == Some(self.target)
            && matches!(s.deck.mode(), Mode::Playing | Mode::Paused)
            && current(s) == Some(Panel::Playback(self.pair))
    }
}

/// Use the player's media clock rather than a wall-clock timeout. Decoding,
/// a covered window and a paused comparison must not consume the handles.
pub(in crate::studio) fn tick(s: &mut Studio, tx: &mut Tx) -> bool {
    let Some(run) = s.compare_context else {
        return false;
    };
    let clear = !run.visible(s)
        || s.scrub.is_some()
        || s.player_for(run.target)
            .is_none_or(|p| matches!(p.state(), PlayerState::Failed(_)));
    if clear {
        s.compare_context = None;
        return false;
    }
    let Some(player) = s.player_for(run.target) else {
        return false;
    };
    if s.deck.mode() != Mode::Playing || player.is_seeking() {
        return false;
    }
    let cut = run.pair.cut;
    let remaining = cut.time(cut.tail()) - player.time();
    // An edit near the last shot may have no trailing handle. Some media
    // backends stop the clock on the last PTS, before the exclusive end.
    if !matches!(player.state(), PlayerState::Ended) && (remaining > 0. || !remaining.is_finite()) {
        if remaining < 0.1 {
            tx.wake_after(Duration::from_millis(10));
        }
        return false;
    }
    // Leave a stable picture to switch against, even if a slow display
    // crossed the boundary by several frames.
    s.compare_context = None;
    locate(s, run.target, cut.frame_seek(cut.tail() - 1));
    tx.instant();
    true
}
