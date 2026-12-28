pub use paida_core::video::*;

// A precise seek can clip a sample's PTS to the requested instant inside
// its frame. Round *down* to find the displayed picture. Allow the same
// sub-tick tolerance as stepping over a rounded native timestamp.
fn frame_number(ticks: f64) -> f64 {
    (ticks + 0.0001).floor()
}

pub(crate) fn cfr_frame(pts: f64, fps: u32) -> u32 {
    frame_number(pts * f64::from(fps)) as u32
}

pub(crate) fn cfr_seek(frame: u32, fps: u32) -> f64 {
    (f64::from(frame) + 0.2) / f64::from(fps)
}

/// Seek inside the desired frame, away from a rounded PTS boundary. Native time
/// bases (notably Media Foundation's 100 ns units) need not divide evenly by fps.
pub fn step_frame(player: &rune::Player, delta: i32) {
    player.pause();
    if let Some(desired) = step_position(player, delta) {
        player.seek(desired);
    } else {
        player.step(delta);
    }
}
pub fn step_position(player: &rune::Player, delta: i32) -> Option<f64> {
    if let (Some(dt), Some(pts)) = (player.frame_duration(), player.presented_time()) {
        let index = (frame_number(pts / dt) + f64::from(delta)).max(0.);
        let desired = (index + 0.2) * dt;
        let last = player
            .duration()
            .map_or(desired, |end| (end - 0.5 * dt).max(0.));
        Some(desired.min(last))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipped_timestamps_name_the_picture_containing_the_instant() {
        for fps in 12..=60 {
            for frame in [0, 1, 4, 47, 48, 95, 131, 569, 618, 899] {
                let start = f64::from(frame) / f64::from(fps);
                let seconds = |fraction: f64| (f64::from(frame) + fraction) / f64::from(fps);
                // Media Foundation reports integer units of 100 ns.
                let mf = (start * 10_000_000.).floor() / 10_000_000.;
                for pts in [
                    mf,
                    start,
                    cfr_seek(frame, fps),
                    seconds(0.5),
                    seconds(0.999),
                ] {
                    assert_eq!(cfr_frame(pts, fps), frame, "fps {fps} time {pts}");
                }
                assert_eq!(cfr_frame(seconds(1.), fps), frame + 1);
            }
        }
    }
}
