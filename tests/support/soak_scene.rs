//! Shared 500-node fixture and the exact same two-take interaction for
//! long-running latency and retained-memory diagnostics.
use paida::{canvas::Kind, studio::Studio};
use rune::Runtime;

pub fn hit(rt: &mut Runtime<Studio>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1. / 60.);
}

pub fn zoom_round_trip(rt: &mut Runtime<Studio>, shell: bool) {
    let before = rt.state.board.view.zoom;
    if shell {
        assert!(rt.find("zoom-in").is_none());
        assert!(rt.find("zoom-out").is_none());
        hit(rt, "zoom-reset");
        hit(rt, "zoom-larger");
        assert!(rt.state.board.view.zoom > before);
        hit(rt, "zoom-reset");
        hit(rt, "zoom-smaller");
    } else {
        hit(rt, "zoom-in");
        assert!(rt.state.board.view.zoom > before);
        hit(rt, "zoom-out");
    }
    assert!((rt.state.board.view.zoom - before).abs() < 0.001);
}
pub fn project(path: Option<&std::path::Path>) -> Studio {
    let mut s = if let Some(dir) = path {
        drop(Studio::open_sample(dir.to_owned()).unwrap());
        Studio::open_project(dir.to_owned()).unwrap()
    } else {
        Studio::demo()
    };
    for i in 3..500_u64 {
        let x = if i < 22 {
            1200. + (i % 4) as f32 * 214.
        } else {
            150. + (i % 20) as f32 * 220.
        };
        let y = if i < 22 {
            76. + ((i - 3) / 4) as f32 * 165.
        } else {
            780. + ((i - 22) / 20) as f32 * 168.
        };
        let id = s.board.add(
            if i % 6 == 0 { Kind::Video } else { Kind::Image },
            [x, y],
            &format!("节点 {i}"),
        );
        let mut n = s.board.get(id).unwrap().clone();
        n.size = [188., 106.];
        if i % 6 == 0 {
            n.roll = s.board.get(3).unwrap().roll.clone();
        } else {
            n.image = s
                .board
                .get(if i % 2 == 0 { 1 } else { 2 })
                .unwrap()
                .image
                .clone();
        }
        s.board.put(n);
        s.board.connect(id - 1, id);
        if id.is_multiple_of(2) && id > 10 {
            s.board.connect(id - 10, id);
        }
    }
    s.board.view.zoom = 0.735;
    s
}

pub fn switch_takes(rt: &mut Runtime<Studio>, loops: u64) {
    hit(rt, "play-3");
    for _ in 0..6 {
        rt.frame(1. / 12.);
    }
    assert!(
        rt.state.shown_time().is_some_and(|pts| pts > 0.),
        "first candidate did not advance on loop {loops}: {:?} {:?} {:?}",
        rt.state.deck.active(),
        rt.state.playback_state(),
        rt.state.shown_time()
    );
    hit(rt, "expand-3");
    hit(rt, "collapse");
    hit(rt, "open-history-3");
    hit(rt, "play-3-2");
    for _ in 0..6 {
        rt.frame(1. / 12.);
    }
    assert!(
        rt.state.shown_time().is_some_and(|pts| pts > 0.),
        "alternate did not advance on loop {loops}: {:?} {:?} {:?}",
        rt.state.deck.active(),
        rt.state.playback_state(),
        rt.state.shown_time()
    );
    hit(rt, "close-history");
    assert_eq!(rt.state.deck.active(), None);
    assert_eq!(rt.state.board.get(3).unwrap().roll.main().unwrap().id, 1);
}
