//! No decoder or missing-codec skipped success on Linux. Each tested platform must present real frames.
use rune::{Cx, El, Env, Player, PlayerState, Runtime, SurfaceFit, el};
use std::path::Path;

fn view(player: &Player, _: &mut Cx<Player>) -> El {
    el().size(384., 216.)
        .key("screen")
        .video(player, SurfaceFit::Fit)
}

#[test]
fn native_player_decodes_and_seeks_the_sync_clip() {
    let clip = Player::file(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/sync.mp4"));
    let mut rt = Runtime::new(clip.clone(), view, (384., 216.), Env::new(true, 1.));
    rt.frame(0.);
    rt.frame(0.);
    assert_eq!(
        clip.state(),
        PlayerState::Ready,
        "No actual H.264 playback on {}",
        std::env::consts::OS
    );
    let length = clip.duration().expect("actual clip duration");
    assert!((length - 3.).abs() < 0.06, "{length}");
    clip.seek(1.25);
    rt.frame(0.);
    let pos = clip.presented_time().expect("decoder presented a frame");
    // GStreamer can report a clipped timestamp inside a frame after an accurate seek.
    // Require the *same* source frames on every backend, not a time-delta tolerance.
    let index = |time: f64| ((time * 24.) + 1e-5).floor() as i64;
    assert_eq!(index(pos), 30, "seek {pos}");
    paida::video::step_frame(&clip, 1);
    rt.frame(0.);
    let next = clip.presented_time().unwrap();
    assert_eq!(index(next), 31, "step {pos} -> {next}");
    paida::video::step_frame(&clip, 1);
    rt.frame(0.);
    let p32 = clip.presented_time().unwrap();
    println!("forward: {pos:.8} {next:.8} {p32:.8}");
    assert_eq!(index(p32), 32);
    paida::video::step_frame(&clip, -1);
    rt.frame(0.);
    assert_eq!(index(clip.presented_time().unwrap()), 31);
    assert_eq!(clip.has_sound(), Some(true));
    println!(
        "{} H264 duration={length:.3}, PTS={pos:.4} next={next:.4}, audio={:?}",
        std::env::consts::OS,
        clip.has_sound()
    );
}
