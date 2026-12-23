//! Opt-in native-window regression on the same two-take sample project.
//! Run the desktop transport, then read the movie rectangle after presenting.
//! The harness compares each paused image with both decoded source takes.
use super::*;
use paida_service::PlayerAction;

const TAKES: [u64; 3] = [1, 2, 1];
const FRAMES: [u64; 3] = [24, 25, 24];

#[derive(Default)]
pub(super) struct Audition {
    round: usize,
    phase: Phase,
    pending: bool,
    samples: Vec<Value>,
    started_at: usize,
    preview_pts: f64,
    ready_at: Option<Instant>,
}

#[derive(Default, Clone, Copy, Debug)]
enum Phase {
    #[default]
    Start,
    Preview,
    Read(usize),
}

fn control(
    s: &mut Studio,
    take: u64,
    action: PlayerAction,
    at: Option<f64>,
) -> paida_service::Output {
    s.external_player(paida_service::Player {
        action,
        node_id: Some(3),
        take_id: Some(take),
        seconds: at,
    })
}

impl Probe {
    pub(super) fn check_audition(&mut self, s: &mut Studio, tx: &mut Tx) -> bool {
        match self.advance_audition(s, tx) {
            Ok(redraw) => redraw,
            Err(error) => {
                if let Some(a) = &self.audition {
                    self.inspection = json!({
                        "steps": a.samples,
                        "round": a.round,
                        "action": format!("{:?}", a.phase),
                        "pts": s.shown_time(),
                    });
                }
                self.finish(tx, Some(error));
                false
            }
        }
    }

    fn advance_audition(&mut self, s: &mut Studio, tx: &mut Tx) -> Result<bool, String> {
        let cycle = self.audition.as_mut().unwrap();
        if self.began.elapsed() > Duration::from_secs(76) {
            return Err("audition exceeded deadline".into());
        }
        if cycle.pending {
            return Ok(false);
        }
        let node = s.board.get(3).ok_or("missing sample node")?;
        if node.roll.main().map(|c| c.id) != Some(1) || node.roll.len() != 2 {
            return Err("unexpected sample or primary take changed".into());
        }
        let Some(&take) = TAKES.get(cycle.round) else {
            self.inspection = json!({"steps":cycle.samples,"main_take":1});
            self.finish(tx, None);
            return Ok(false);
        };
        let Some(bounds) = self.color.as_ref().and_then(|c| c.bounds) else {
            return Ok(false);
        };
        if matches!(cycle.phase, Phase::Start) {
            for clip in node.roll.iter() {
                s.warm_candidate(clip);
            }
            if self.began.elapsed() < Duration::from_millis(600) {
                return Ok(false);
            }
            cycle.started_at = s.software_presentations().unwrap_or(0);
            let preview = control(s, take, PlayerAction::Preview, None)?;
            if preview["take_id"] != take || preview["muted"] != true {
                return Err("expected a muted preview of the requested take".into());
            }
            cycle.phase = Phase::Preview;
            tx.instant();
            return Ok(true);
        }
        let target = Target { node: 3, take };
        let player = s.player_for(target).ok_or("wrong player attached")?;
        if let PlayerState::Failed(error) = player.state() {
            return Err(error);
        }
        let Some(at) = player.presented_time() else {
            return Ok(false);
        };
        if matches!(cycle.phase, Phase::Preview) {
            if at < 0.24 {
                return Ok(false);
            }
            cycle.preview_pts = at;
            control(s, take, PlayerAction::Pause, None)?;
            control(s, take, PlayerAction::Seek, Some(1. + 0.2 / 24.))?;
            cycle.phase = Phase::Read(0);
            tx.instant();
            return Ok(true);
        }
        let Phase::Read(step) = cycle.phase else {
            unreachable!()
        };
        let frame = (at * 24. + 0.0001).floor() as u64;
        if player.is_seeking() || player.is_playing() || frame != FRAMES[step] {
            cycle.ready_at = None;
            return Ok(false);
        }
        // PTS publication can precede the texture by one presentation.
        let stable = cycle.ready_at.get_or_insert_with(Instant::now);
        if stable.elapsed() < Duration::from_millis(110) {
            return Ok(true);
        }
        cycle.pending = true;
        tx.capture_frame_rect(bounds, move |s: &mut Studio, captured, tx| {
            let Some(mut probe) = s.probe.take() else {
                return;
            };
            if !probe.finished {
                let result = captured.map_err(|e| e.to_string()).and_then(|pixels| {
                    let a = probe.audition.as_mut().unwrap();
                    if s.deck.active() != Some(target) || s.shown_time() != Some(at) {
                        return Err("paused frame drifted during capture".to_owned());
                    }
                    let count = s
                        .software_presentations()
                        .map(|n| n.saturating_sub(a.started_at));
                    a.samples.push(json!({
                        "take":take, "frame":frame, "pts":at,
                        "preview_pts":a.preview_pts,
                        "cpu_pictures":count,
                        "bounds":bounds,
                        "scale":pixels.scale,
                        "size":[pixels.width, pixels.height],
                        "rgb":color::swatches(&pixels),
                    }));
                    a.pending = false;
                    a.ready_at = None;
                    if step + 1 == FRAMES.len() {
                        a.round += 1;
                        a.phase = Phase::Start;
                    } else {
                        let action = if step == 0 {
                            PlayerAction::NextFrame
                        } else {
                            PlayerAction::PreviousFrame
                        };
                        control(s, take, action, None)?;
                        a.phase = Phase::Read(step + 1);
                    }
                    Ok(())
                });
                if let Err(error) = result {
                    probe.finish(tx, Some(error));
                }
            }
            s.probe = Some(probe);
            tx.instant();
        });
        Ok(true)
    }
}
