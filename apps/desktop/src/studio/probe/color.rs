//! A native-window measurement on the isolated sample project. Read back
//! just the movie card, never the desktop, a user project, or other windows.
use super::*;

#[derive(Default)]
pub(super) struct Transition {
    pub(super) bounds: Option<[f32; 4]>,
    pending: Option<Instant>,
    opening_pending: bool,
    cover_attempts: usize,
    cover_paints: u8,
    previewed: bool,
    opening: Vec<Value>,
    samples: Vec<Value>,
}

impl Probe {
    pub(in crate::studio) fn measuring(&self) -> bool {
        self.color.is_some()
    }

    pub(in crate::studio) fn card_bounds(&mut self, rect: [f32; 4]) {
        if let Some(state) = self.color.as_mut() {
            state.bounds = Some(rect);
        }
    }

    pub(super) fn check_color(&mut self, s: &mut Studio, tx: &mut Tx) -> bool {
        if self.began.elapsed() > Duration::from_secs(75) {
            let stage = self.color.as_ref().unwrap();
            let message = format!(
                "timed out after {} samples, pending={}, state={:?}, pts={:?}",
                stage.samples.len(),
                stage.pending.is_some() || stage.opening_pending,
                s.playback_state(),
                s.shown_time()
            );
            self.inspection =
                json!({"samples": stage.samples, "opening": stage.opening, "bounds": stage.bounds});
            self.finish(tx, Some(message));
            return false;
        }
        if let Some(PlayerState::Failed(message)) = s.playback_state() {
            self.finish(tx, Some(message));
            return false;
        }
        let state = self.color.as_mut().unwrap();
        let index = state.samples.len();
        let pts = s.shown_time();
        let Some(bounds) = state.bounds else {
            return false;
        };
        if index == 0 {
            let clip = s.session.board.nodes[&3].roll.clip(1).unwrap();
            if self.began.elapsed() < Duration::from_millis(600)
                || !s.posters.ready.contains(&clip.file)
                || !s
                    .pictures
                    .file(s.session.root.join(clip.poster()), 768., 1.)
                    .is_ready()
            {
                return false;
            }
            // Decoding completion can precede GPU upload. Establish a visible
            // still before measuring its transition, especially on a first
            // project open. No such gate applies after the play request.
            if state.cover_paints < 2 {
                tx.after_presented(|s: &mut Studio, result, tx| {
                    if result.is_presented()
                        && let Some(state) = s.probe.as_mut().and_then(|p| p.color.as_mut())
                    {
                        state.cover_paints = state.cover_paints.saturating_add(1);
                    }
                    tx.instant();
                });
                tx.instant();
                return true;
            }
        }
        if let Some(at) = state.pending {
            // An occluded macOS window can miss its first readback. Reissue
            // only a still request, before playback has been started.
            if index > 0 || at.elapsed() < Duration::from_secs(2) {
                tx.instant();
                return true;
            }
        }
        // The asynchronous readback of a loading paint can arrive *after*
        // preroll is released on a slow compositor. Give the PTS-zero frame
        // a separate slot so its request is made on that same presentation.
        // Retain both responses, and drain all opening samples before finish.
        if state.opening_pending && !(index == 1 && pts.is_some()) {
            tx.instant();
            return true;
        }
        if index == 1 && s.deck.pending() {
            return false;
        }
        // Sample through the hand-off, including paints without a PTS and
        // the first few decoded textures. Bound readbacks on slow hosts.
        let intermediate = match index {
            1 => pts.is_none(),
            2 => pts.is_none_or(|v| v < 0.8),
            _ => false,
        };
        if intermediate && state.opening.len() >= if index == 1 { 5 } else { 24 } {
            return false;
        }
        // A fast CPU compositor can spend all 24 slots reading the same
        // PTS-zero picture. Keep the first repaints, then reserve the rest
        // for real frame changes up to the 0.8s checkpoint.
        if intermediate
            && index == 2
            && state.opening.len() >= 6
            && state
                .opening
                .last()
                .is_some_and(|v| v["pts"].as_f64() == pts)
        {
            return false;
        }
        let frame = s.player.as_ref().and_then(|(_, p)| p.surface().latest());
        let frame_id = frame.as_ref().map(|f| f.id);
        let color = frame.map(|f| format!("{:?} {:?}", f.format, f.color));
        let requested = Instant::now();
        let preroll = s.preroll.is_some();
        if intermediate {
            state.opening_pending = true;
        } else {
            state.pending = Some(requested);
        }
        if index == 0 {
            state.cover_attempts += 1;
        }
        tx.instant();
        tx.capture_frame_rect(bounds, move |s: &mut Studio, capture, tx| {
            let Some(mut probe) = s.probe.take() else {
                return;
            };
            if !probe.finished
                && probe.color.as_ref().is_some_and(|v| {
                    if intermediate {
                        v.opening_pending
                    } else {
                        v.pending == Some(requested)
                    }
                })
            {
                match capture {
                    Err(e) => probe.finish(tx, Some(e.to_string())),
                    Ok(pixels) => {
                        let state = probe.color.as_mut().unwrap();
                        let rgb = swatches(&pixels);
                        let sample = json!({
                            "pts": pts,
                            "readback_pts": s.shown_time(),
                            "request_frame_id": frame_id,
                            "readback_frame_id": s.player.as_ref()
                                .and_then(|(_, p)| p.surface().latest()).map(|f| f.id),
                            "readback_preroll": s.preroll.is_some(),
                            "preroll": preroll,
                            "color": color,
                            "rgb": rgb,
                            "bounds": bounds,
                            "scale": pixels.scale,
                            "size": [pixels.width, pixels.height]
                        });
                        if intermediate {
                            state.opening_pending = false;
                            state.opening.push(sample);
                        } else {
                            state.pending = None;
                            state.samples.push(sample);
                        }
                        if index == 0 {
                            let target = Target { node: 3, take: 1 };
                            if std::env::var_os("PAIDA_COLOR_CHECK").is_some_and(|v| v == "hover") {
                                s.deck.hover(target, s.now());
                            } else {
                                s.play(target);
                            }
                        } else if index == 1 && !intermediate && s.deck.mode() == Mode::Preview {
                            state.previewed = s.deck.muted();
                            s.play(Target { node: 3, take: 1 });
                        } else if index == 2 && !intermediate {
                            probe.inspection = json!({
                                "previewed": state.previewed,
                                "opening": state.opening,
                                "bounds": bounds,
                                "cover_attempts": state.cover_attempts,
                                "cover_paints": state.cover_paints,
                                "samples": state.samples,
                                "cpu_pictures": s.software_presentations()
                            });
                            probe.finish(tx, None);
                        }
                    }
                }
            }
            s.probe = Some(probe);
            tx.instant();
        });
        true
    }
}

pub(super) fn swatches(picture: &rune::FramePixels) -> Vec<[u8; 3]> {
    let (w, h) = (picture.width, picture.height);
    let rgba = &picture.rgba;
    let sample = |x: u32, y: u32| {
        let i = 4 * ((h * y / 324) * w + (w * x / 576)) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    let mut result = Vec::new();
    for y in [78, 202] {
        for i in 0..8 {
            result.push(sample(36 + 72 * i, y));
        }
    }
    result.push(sample(288, 153));
    result
}
