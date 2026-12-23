use paida::{
    studio::{Studio, view},
    video::Mode,
};
use rune::{Env, Runtime};

#[test]
fn dragging_the_movie_moves_the_node_without_starting_audio_and_clicking_still_plays() {
    let mut rt = Runtime::new(Studio::demo(), view, (1360., 850.), Env::new(true, 1.));
    rt.frame(0.);
    let start = rt.state.board.get(3).unwrap().pos;
    let (x, y) = rt.find("play-3").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 48., y - 27.);
    rt.frame(0.);
    rt.pointer_up(x + 48., y - 27.);
    rt.frame(0.);
    rt.state.deck.clock(u64::MAX);
    assert_eq!(
        rt.state.board.get(3).unwrap().pos,
        [start[0] + 48., start[1] - 27.]
    );
    assert_eq!(rt.state.deck.mode(), Mode::Idle);
    assert_eq!(rt.state.board.inputs(3), vec![1, 2]);
    rt.state.undo();
    rt.frame(0.);
    assert_eq!(rt.state.board.get(3).unwrap().pos, start);
    let (x, y) = rt.find("play-3").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x + 1., y + 1.);
    rt.frame(0.);
    assert_eq!(rt.state.deck.mode(), Mode::Playing);
    assert_eq!(rt.state.board.get(3).unwrap().pos, start);
}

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
    assert_eq!(rt.state.deck.mode(), Mode::Paused);
    rt.frame(0.3);
    assert!((rt.state.shown_time().unwrap() - pos).abs() < 0.043);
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

#[test]
fn importing_a_take_marks_only_the_target_as_waiting() {
    let path = std::env::temp_dir().join(format!("paida-waiting-{}", std::process::id()));
    let mut s = Studio::open_sample(path.clone()).unwrap();
    s.import_media(
        Some(3),
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/sync.mp4"),
    )
    .unwrap();
    let mut rt = Runtime::new(s, view, (1360., 850.), Env::new(true, 1.));
    rt.frame(0.);
    assert!(rt.find("working-3").is_some());
    assert!(rt.find("play-3").is_some());
    let limit = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while rt.state.busy() && std::time::Instant::now() < limit {
        rt.state.collect_media();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!rt.state.busy());
    drop(rt);
    std::fs::remove_dir_all(path).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires an isolated process with an empty GStreamer registry"]
fn without_plugins_the_video_offers_recovery_and_other_nodes_still_move() {
    assert_eq!(
        std::env::var("GST_PLUGIN_SYSTEM_PATH_1_0").as_deref(),
        Ok("")
    );
    let mut rt = Runtime::new(Studio::demo(), view, (1360., 850.), Env::new(true, 1.));
    rt.frame(0.);
    let (x, y) = rt.find("play-3").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..5 {
        rt.frame(0.1);
    }
    assert!(rt.state.shown_time().is_none());
    assert!(rt.find("missing-3").is_some());
    assert!(rt.find("relink-3").is_some());
    let (x, y) = rt.find("node-body-2").unwrap();
    let start = rt.state.board.get(2).unwrap().pos;
    rt.pointer_down(x, y);
    rt.pointer_move(x + 50., y + 20.);
    rt.pointer_up(x + 50., y + 20.);
    rt.frame(0.);
    assert_eq!(
        rt.state.board.get(2).unwrap().pos,
        [start[0] + 50., start[1] + 20.]
    );
    assert_eq!(rt.state.board.get(3).unwrap().roll.len(), 2);
    assert!(!rt.state.busy());
}
