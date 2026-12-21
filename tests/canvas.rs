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
