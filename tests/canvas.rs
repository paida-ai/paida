use paida::canvas::Viewport;

#[test]
fn zoom_keeps_the_content_under_the_pointer_still() {
    let mut eye = Viewport::default();
    eye.pan([200., -40.]);
    let cursor = [350., 200.];
    assert_eq!(eye.world(cursor), [150., 240.]);
    eye.zoom_at(cursor, 2.);
    assert_eq!(eye.world(cursor), [150., 240.]);
    assert_eq!(eye.screen([160., 240.]), [370., 200.]);
}

use paida::canvas::{Board, Kind};

#[test]
fn dragging_at_two_hundred_percent_moves_only_the_target_and_keeps_its_reference() {
    let mut board = Board::default();
    let src = board.add(Kind::Image, [0., 5.], "定妆照");
    let dst = board.add(Kind::Video, [360., 5.], "窗边来电");
    assert!(board.connect(src, dst));
    board.view.zoom_at([0., 0.], 2.);
    board.move_by(&[src], [100., 80.]);
    assert_eq!(board.get(src).unwrap().pos, [50., 45.]);
    assert_eq!(board.get(dst).unwrap().pos, [360., 5.]);
    assert_eq!(board.inputs(dst), vec![src]);
    assert_eq!(board.visible([400., 200.]), vec![src]);
}

#[test]
fn link_cycle_and_duplicate_are_rejected_and_media_is_portable() {
    use paida::video::Clip;
    let mut b = Board::default();
    let a = b.add(Kind::Image, [-40., 30.], "女主");
    let v = b.add(Kind::Video, [300., 35.], "窗边");
    assert!(b.connect(a, v));
    assert!(!b.connect(v, a));
    assert!(!b.connect(a, v));
    let sample = Clip::new(81, "media/0302.mp4".into(), [1280, 720], 4.);
    assert!(b.receive(v, sample.clone()));
    b.view.pan([90., 27.]);
    let restored = Board::from_json(&b.to_json().unwrap()).unwrap();
    assert_eq!(restored.inputs(v), vec![a]);
    assert_eq!(restored.view, b.view);
    assert_eq!(restored.get(v).unwrap().roll.main(), Some(&sample));
    assert_eq!(restored.visible([1000., 700.]), vec![a, v]);
}

#[test]
fn a_saved_cycle_cannot_be_reintroduced_by_opening_a_canvas() {
    let mut b = Board::default();
    let a = b.add(Kind::Image, [0., 0.], "灯光");
    let v = b.add(Kind::Video, [350., 0.], "视频");
    assert!(b.connect(a, v));
    let mut json: serde_json::Value = serde_json::from_slice(&b.to_json().unwrap()).unwrap();
    json["links"] = serde_json::json!([[1, 2], [2, 1]]);
    assert!(Board::from_json(&serde_json::to_vec(&json).unwrap()).is_err());
}

#[test]
fn removing_a_middle_node_drops_only_its_incident_links_even_after_reopening() {
    let mut b = Board::default();
    for name in ["甲", "乙", "丙", "丁"] {
        b.add(Kind::Image, [0., 0.], name);
    }
    for (a, v) in [(1, 2), (1, 3), (2, 3), (2, 4), (3, 4)] {
        assert!(b.connect(a, v));
    }
    let mut restored = Board::from_json(&b.to_json().unwrap()).unwrap();
    let visible = std::collections::BTreeSet::from([2, 3]);
    assert_eq!(restored.touching(&visible).count(), 5);
    restored.remove(2);
    assert_eq!(restored.touching(&visible).count(), 2);
    assert_eq!(restored.inputs(3), vec![1]);
    assert_eq!(restored.inputs(4), vec![3]);
    assert!(restored.inputs(2).is_empty());
}
