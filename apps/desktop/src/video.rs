pub use paida_core::video::*;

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
        let index = ((pts / dt + 0.0001).floor() + f64::from(delta)).max(0.);
        let desired = (index + 0.2) * dt;
        let last = player
            .duration()
            .map_or(desired, |end| (end - 0.5 * dt).max(0.));
        Some(desired.min(last))
    } else {
        None
    }
}
