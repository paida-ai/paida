//! A native-window measurement on the isolated sample project. Read back
//! just the movie card, never the desktop, a user project, or other windows.
use super::*;

#[derive(Default)]
pub(super) struct Transition {
    pending: bool,
    samples: Vec<Value>,
}

impl Probe {
    pub(super) fn check_color(&mut self, s: &mut Studio, tx: &mut Tx) -> bool {
        if self.began.elapsed() > Duration::from_secs(75) {
            let stage = self.color.as_ref().unwrap();
            let message = format!(
                "timed out after {} samples, pending={}, state={:?}, pts={:?}",
                stage.samples.len(),
                stage.pending,
                s.playback_state(),
                s.shown_time()
            );
            self.inspection = json!({"samples": stage.samples});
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
        if state.pending {
            return false;
        }
        match index {
            0 if self.began.elapsed() < Duration::from_millis(600) => return false,
            1 if pts.is_none() => return false,
            2 if pts.is_none_or(|v| v < 0.8) => return false,
            _ => (),
        }
        let color = s
            .player
            .as_ref()
            .and_then(|(_, p)| p.surface().latest())
            .map(|f| format!("{:?} {:?}", f.format, f.color));
        state.pending = true;
        let [x, y] = s.location(3);
        let [w, h] = s.board.nodes[&3].size;
        let z = s.board.view.zoom;
        tx.capture_frame_rect([x, y, w * z, h * z], move |s: &mut Studio, capture, tx| {
            let Some(mut probe) = s.probe.take() else {
                return;
            };
            if !probe.finished {
                match capture {
                    Err(e) => probe.finish(tx, Some(e.to_string())),
                    Ok(pixels) => {
                        let state = probe.color.as_mut().unwrap();
                        let rgb = swatches(&pixels);
                        state.samples.push(json!({
                            "pts": pts,
                            "color": color,
                            "rgb": rgb,
                            "size": [pixels.width, pixels.height]
                        }));
                        state.pending = false;
                        if index == 0 {
                            s.play(Target { node: 3, take: 1 });
                        } else if index == 2 {
                            probe.inspection = json!({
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

fn swatches(picture: &rune::FramePixels) -> Vec<[u8; 3]> {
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
