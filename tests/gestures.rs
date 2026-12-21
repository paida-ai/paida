use paida::{
    studio::{Studio, view},
    video::Mode,
};
use rune::{Env, Runtime};

#[test]
fn scrubbing_does_not_move_the_card_or_change_the_view_and_enlarge_preserves_time() {
    let mut rt = Runtime::new(Studio::demo(), view, (1360., 850.), Env::new(true, 1.));
    rt.frame(0.);
    let before = rt.state.board.view;
    let (x, y) = rt.find("play-3").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
    let lane = rt.presented("scrub-3").unwrap().0;
    let y = lane[1] + 6.;
    rt.pointer_down(lane[0] + 40., y);
    rt.pointer_move(lane[0] + lane[2] * 0.65, y);
    rt.pointer_up(lane[0] + lane[2] * 0.65, y);
    rt.frame(0.);
    let pos = rt.state.shown_time().unwrap();
    assert!((pos - 1.30).abs() < 0.055, "got {pos}");
    for name in ["expand-3", "collapse"] {
        let (x, y) = rt.find(name).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.);
        assert!((rt.state.shown_time().unwrap() - pos).abs() < 0.06);
    }
    assert_eq!(rt.state.board.view, before);
    assert_ne!(rt.state.deck.mode(), Mode::Idle);
}

#[test]
fn hovering_a_video_does_not_autostart_all_visible_nodes() {
    let mut rt = Runtime::new(Studio::demo(), view, (1360., 850.), Env::new(true, 1.));
    rt.frame(0.);
    let (x, y) = rt.find("play-3").unwrap();
    rt.pointer_move(x, y);
    rt.frame(0.);
    assert!(rt.state.deck.pending());
    assert!(rt.state.deck.active().is_none());
    rt.pointer_move(42., 66.);
    rt.frame(0.);
    rt.state.deck.clock(99999);
    assert!(rt.state.deck.active().is_none());
}

#[test]
fn missing_movie_shows_a_recovery_action_in_the_card() {
    let mut app = Studio::demo();
    app.board.receive(
        3,
        paida::video::Clip::new(17, "samples/missing.mp4".into(), [512, 288], 2.),
    );
    app.choose(3, 17);
    let mut rt = Runtime::new(app, view, (1360., 850.), Env::new(true, 1.));
    for _ in 0..3 {
        rt.frame(0.);
    }
    assert!(rt.find("missing-3").is_some());
    assert!(rt.find("relink-3").is_some());
}
