//! Guard a local GStreamer preroll which never publishes its first frame.
//! No provider calls, seeks, writes, or changes to the selected take.
use super::*;
use serde_json::{Value, json};

const REOPEN_AFTER: Duration = Duration::from_secs(4);
const FAIL_AFTER: Duration = Duration::from_secs(8);
pub(super) const MESSAGE: &str = "首帧加载超时，重开本地视频后仍未收到画面";

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(super) enum Attempt {
    #[default]
    Initial,
    Reopened,
    TimedOut(Target),
}

impl Attempt {
    pub(super) fn timed_out(self, target: Target) -> bool {
        self == Self::TimedOut(target)
    }

    fn due(self, elapsed: Duration) -> bool {
        match self {
            Self::Initial => elapsed >= REOPEN_AFTER,
            Self::Reopened => elapsed >= FAIL_AFTER,
            Self::TimedOut(_) => false,
        }
    }
}

impl Studio {
    pub(super) fn recover_linux_start(&mut self, now: Instant) -> bool {
        let Some(began) = self.preroll else {
            return false;
        };
        if self.covered.is_some()
            || self.waiting_for_draw
            || !self.linux_start.due(now.saturating_duration_since(began))
            || !matches!(self.deck.mode(), Mode::Playing | Mode::Preview)
        {
            return false;
        }
        let Some((target, player)) = self.player.as_ref() else {
            return false;
        };
        let target = *target;
        if self.deck.active() != Some(target)
            || player.presented_time().is_some()
            || self.scrub.is_some()
            || matches!(player.state(), PlayerState::Failed(_) | PlayerState::Ended)
        {
            return false;
        }

        // Release the stalled reader. The next paint still has the same
        // poster. A late callback from this reader cannot unlock its successor.
        player.pause();
        self.player = None;
        self.preroll = None;
        self.waiting_for_draw = false;
        self.last_state = None;
        if self.linux_start == Attempt::Initial {
            self.reconcile();
            if self.player_for(target).is_some() {
                self.linux_start = Attempt::Reopened;
            }
        } else {
            self.deck.pause(target);
            self.linux_start = Attempt::TimedOut(target);
        }
        if std::env::var_os("RUNE_GPU_LOG").is_some() {
            eprintln!("paida: local video first frame {:?}", self.linux_start);
        }
        true
    }

    pub(super) fn linux_start_status(&self, mut status: Value) -> Value {
        // Diagnostic codes only. Native errors may contain private paths.
        if self.linux_start != Attempt::Initial {
            status["local_reopens"] = json!(1);
        }
        if self
            .deck
            .active()
            .is_some_and(|t| self.linux_start.timed_out(t))
        {
            status["playback_error"] = json!("first_frame_timeout");
        } else if matches!(self.playback_state(), Some(PlayerState::Failed(_))) {
            status["playback_error"] = json!("decoder_failed");
        }
        status
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paida_service::PlayerAction;

    fn request(s: &mut Studio, t: Target, a: PlayerAction) -> Value {
        s.external_player(paida_service::Player {
            action: a,
            node_id: Some(t.node),
            take_id: Some(t.take),
            seconds: None,
        })
        .unwrap()
    }

    #[test]
    fn stalled_preview_reopens_once_and_releases_the_reader_on_timeout() {
        let mut s = Studio::demo();
        let t = Target { node: 3, take: 2 };
        let original = s.revision;
        let now = Instant::now();
        request(&mut s, t, PlayerAction::Preview);
        // Without a window no real clock drives the reader. Supply the
        // two missing presentations explicitly, never sleep in the test.
        s.preroll = Some(now);
        assert!(!s.recover_linux_start(now + REOPEN_AFTER - Duration::from_millis(1)));
        assert!(s.recover_linux_start(now + REOPEN_AFTER));
        let status = request(&mut s, t, PlayerAction::Status);
        assert_eq!(status["local_reopens"], 1);
        assert_eq!(status["mode"], "Preview");
        assert_eq!(status["muted"], true);
        assert_eq!(status["take_id"], 2);
        assert_eq!(status["playback_error"], Value::Null);
        s.preroll = Some(now + REOPEN_AFTER);
        assert!(!s.recover_linux_start(now + REOPEN_AFTER + REOPEN_AFTER));
        assert!(s.recover_linux_start(now + REOPEN_AFTER + FAIL_AFTER));
        assert!(s.player.is_none());
        s.reconcile();
        assert!(s.player.is_none());
        assert!(!s.recover_linux_start(now + Duration::from_secs(45)));
        let failed = request(&mut s, t, PlayerAction::Status);
        assert_eq!(failed["playback_error"], "first_frame_timeout");
        assert_eq!(failed["mode"], "Paused");
        assert!(matches!(s.playback_state(), Some(PlayerState::Failed(_))));
        assert_eq!(s.board.get(3).unwrap().roll.main().unwrap().id, 1);
        assert_eq!(s.revision, original);
        assert!(!s.busy());
        request(&mut s, t, PlayerAction::Stop);
        assert_eq!(s.linux_start, Attempt::Initial);
        assert!(s.playback_state().is_none());
    }

    #[test]
    fn switching_take_resets_the_startup_budget_and_does_not_move_the_selection() {
        let mut s = Studio::demo();
        let t = Target { node: 3, take: 1 };
        let other = Target { node: 3, take: 2 };
        let now = Instant::now();
        request(&mut s, t, PlayerAction::Preview);
        s.preroll = Some(now);
        assert!(s.recover_linux_start(now + REOPEN_AFTER));
        let status = request(&mut s, other, PlayerAction::Preview);
        assert!(status.get("local_reopens").is_none());
        assert_eq!(status["take_id"], 2);
        assert_eq!(s.linux_start, Attempt::Initial);
        assert_eq!(s.board.get(3).unwrap().roll.main().unwrap().id, 1);
        assert!(s.preroll.is_none());
        assert!(!s.recover_linux_start(now + Duration::from_secs(35)));
    }

    #[test]
    fn pausing_preserves_the_remaining_startup_budget_for_play_and_preview() {
        for resume in [PlayerAction::Play, PlayerAction::Preview] {
            let mut s = Studio::demo();
            let t = Target { node: 3, take: 1 };
            request(&mut s, t, PlayerAction::Play);
            s.linux_start = Attempt::Reopened;
            let spent = Duration::from_millis(950);
            s.preroll = Some(Instant::now() - spent);
            s.waiting_for_draw = true;
            request(&mut s, t, PlayerAction::Pause);
            assert!(!s.waiting_for_draw);
            assert!(s.preroll.is_none());
            assert!(s.paused_preroll.unwrap() >= spent);
            assert!(!s.recover_linux_start(Instant::now() + Duration::from_secs(35)));
            request(&mut s, t, resume);
            let start = s
                .preroll
                .expect("the resumed reader still needs its first frame");
            assert!(start.elapsed() >= spent);
            assert!(s.paused_preroll.is_none());
            assert!(s.recover_linux_start(start + FAIL_AFTER));
            assert!(s.linux_start.timed_out(t));
        }
    }

    #[test]
    fn presentation_for_a_covered_window_cannot_unlock_a_later_frame() {
        let mut s = Studio::demo();
        let t = Target { node: 3, take: 1 };
        request(&mut s, t, PlayerAction::Play);
        let began = Instant::now() - Duration::from_secs(2);
        s.preroll = Some(began);
        s.waiting_for_draw = true;
        s.set_covered(true);
        assert!(!s.finish_preroll(began, true));
        assert_eq!(s.preroll, Some(began));
        s.covered = Some(Instant::now() - Duration::from_secs(1));
        s.set_covered(false);
        let resumed = s.preroll.unwrap();
        assert!(resumed > began);
        assert!(!s.waiting_for_draw);
        s.waiting_for_draw = true;
        assert!(!s.finish_preroll(began, true));
        assert!(s.waiting_for_draw);
        assert!(s.finish_preroll(resumed, false));
        assert!(!s.waiting_for_draw);
        assert_eq!(s.preroll, Some(resumed));
        s.waiting_for_draw = true;
        assert!(s.finish_preroll(resumed, true));
        assert!(s.preroll.is_none());
    }

    #[test]
    fn removing_a_take_clears_the_decoder_and_startup_diagnostics() {
        let mut s = Studio::demo();
        let t = Target { node: 3, take: 2 };
        request(&mut s, t, PlayerAction::Preview);
        s.linux_start = Attempt::Reopened;
        s.preroll = Some(Instant::now());
        s.waiting_for_draw = true;
        s.board.remove(t.node).unwrap();
        s.reconcile();
        let status = request(&mut s, t, PlayerAction::Status);
        assert_eq!(status["mode"], "Idle");
        assert!(status.get("local_reopens").is_none());
        assert!(s.preroll.is_none());
        assert!(s.player.is_none());
        assert!(!s.waiting_for_draw);
        assert!(s.last_state.is_none());
    }

    #[test]
    fn covered_or_awaiting_display_is_not_a_decoder_timeout() {
        let mut s = Studio::demo();
        let t = Target { node: 3, take: 1 };
        let now = Instant::now();
        request(&mut s, t, PlayerAction::Play);
        s.preroll = Some(now);
        s.covered = Some(now);
        assert!(!s.recover_linux_start(now + Duration::from_secs(30)));
        s.covered = None;
        s.waiting_for_draw = true;
        assert!(!s.recover_linux_start(now + Duration::from_secs(30)));
        s.waiting_for_draw = false;
        s.scrub = Some(0.4);
        assert!(!s.recover_linux_start(now + Duration::from_secs(30)));
        s.scrub = None;
        request(&mut s, t, PlayerAction::Pause);
        assert!(!s.recover_linux_start(now + Duration::from_secs(30)));
        assert_eq!(s.linux_start, Attempt::Initial);
    }
}
