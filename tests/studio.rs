use paida::studio::{Studio, view};
use rune::{Env, PointerButton, Runtime};

#[test]
fn a_high_reference_toolbar_does_not_cover_the_project_name() {
    let mut s = Studio::demo();
    s.board.view.pan([-38., -15.]);
    let mut rt = Runtime::new(s, view, (1360., 850.), Env::new(true, 1.));
    rt.frame(0.);
    let (x, y) = rt.find("node-body-1").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
    let [tx, ty, tw, th] = rt.presented("shot-tools").unwrap().0;
    assert!(
        tx >= 300. || ty >= 66. || tx + tw <= 10. || ty + th <= 15.,
        "toolbar obscured title at {tx}x{ty}"
    );
}

#[test]
fn a_compact_window_opens_on_the_whole_shot_and_resize_keeps_a_manual_pan() {
    let mut rt = Runtime::new(Studio::demo(), view, (840., 560.), Env::new(true, 1.));
    for _ in 0..4 {
        rt.frame(0.);
    }
    for key in [
        "movie-3-1",
        "open-history-3",
        "shot-tools",
        "edit-panel",
        "generate",
        "node-body-1",
        "node-body-2",
    ] {
        let [x, y, w, h] = rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .0;
        assert!(
            x >= 0. && y >= 0. && x + w <= 840. && y + h <= 560.,
            "clipped {key}: {x}, {y}, {w}, {h}"
        );
    }
    rt.button_down(790., 420., PointerButton::Middle);
    rt.pointer_move(748., 443.);
    rt.button_up(748., 443., PointerButton::Middle);
    rt.frame(0.);
    let eye = rt.state.board.view;
    rt.set_viewport((1240., 820.), 1.);
    for _ in 0..4 {
        rt.frame(0.);
    }
    assert_eq!(rt.state.board.view, eye);
}

#[test]
fn a_click_on_video_plays_inside_the_canvas_and_enlarge_retains_the_position() {
    let mut app = Runtime::new(Studio::demo(), view, (1440., 900.), Env::new(true, 1.));
    app.frame(0.);
    let before = app.state.board.view;
    let (x, y) = app.find("play-3").expect("visible movie");
    app.pointer_down(x, y);
    app.pointer_up(x, y);
    app.frame(0.);
    app.frame(0.);
    assert_eq!(app.state.deck.active().unwrap().node, 3);
    let (u, v) = app.find("expand-3").expect("expand control");
    app.pointer_down(u, v);
    app.pointer_up(u, v);
    app.frame(0.);
    assert!(app.state.deck.expanded());
    let (u, v) = app.find("collapse").expect("return to canvas");
    app.pointer_down(u, v);
    app.pointer_up(u, v);
    app.frame(0.);
    assert_eq!(app.state.board.view, before);
    assert!(!app.state.deck.expanded());
    assert_eq!(app.state.deck.active().unwrap().node, 3);
}

#[test]
fn compare_displays_a_second_playable_take_and_requires_selecting_it() {
    let mut rt = Runtime::new(Studio::demo(), view, (1440., 900.), Env::new(true, 1.));
    rt.frame(0.);
    for name in ["open-history-3", "play-3-2"] {
        let (x, y) = rt.find(name).unwrap_or_else(|| panic!("missing {name}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.);
    }
    assert_eq!(rt.state.deck.active().unwrap().take, 2);
    assert_eq!(rt.state.board.get(3).unwrap().roll.main().unwrap().id, 1);
    let (x, y) = rt.find("choose-3-2").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert_eq!(rt.state.board.get(3).unwrap().roll.main().unwrap().id, 2);
}

#[test]
fn pan_an_empty_area_drag_a_card_and_undo_only_the_edit() {
    let mut rt = Runtime::new(Studio::demo(), view, (1360., 850.), Env::new(true, 1.));
    rt.frame(0.);
    let start = rt.state.board.view;
    rt.button_down(1200., 655., PointerButton::Middle);
    rt.pointer_move(1240., 671.);
    rt.button_up(1240., 671., PointerButton::Middle);
    rt.frame(0.);
    assert_eq!(
        rt.state.board.view.offset,
        [start.offset[0] + 40., start.offset[1] + 16.]
    );
    let before = rt.state.board.get(1).unwrap().pos;
    let (x, y) = rt.find("node-body-1").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x + 15., y + 40.);
    rt.pointer_up(x + 15., y + 40.);
    rt.frame(0.);
    assert_eq!(
        rt.state.board.get(1).unwrap().pos,
        [before[0] + 15., before[1] + 40.]
    );
    let (x, y) = rt.find("undo").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert_eq!(rt.state.board.get(1).unwrap().pos, before);
    assert_eq!(rt.state.board.inputs(3), vec![1, 2]);
}

#[test]
fn quick_tools_add_video_fit_zoom_and_restore_the_same_frame() {
    let mut rt = Runtime::new(Studio::demo(), view, (1360., 850.), Env::new(true, 1.));
    rt.frame(0.);
    for name in ["add-video", "fit", "zoom-in", "undo"] {
        let before = rt.state.board.view.zoom;
        let (x, y) = rt.find(name).unwrap_or_else(|| panic!("missing {name}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.);
        match name {
            "add-video" => assert_eq!(rt.state.board.nodes.len(), 4),
            "fit" => assert_eq!(rt.state.board.visible([1360., 850.]).len(), 4),
            "zoom-in" => assert!(rt.state.board.view.zoom > before),
            _ => assert_eq!(rt.state.board.nodes.len(), 3),
        }
    }
}

#[test]
fn selected_video_keeps_reference_prompt_and_compare_out_of_the_frame() {
    let mut rt = Runtime::new(Studio::demo(), view, (1360., 850.), Env::new(true, 1.));
    rt.frame(0.);
    let card = rt.presented("movie-3-1").unwrap().0;
    let prompt = rt.presented("node-prompt").expect("editable in place").0;
    let bar = rt.presented("shot-tools").expect("selection tools").0;
    assert!(prompt[1] >= card[1] + card[3] && bar[1] + bar[3] < card[1]);
    assert!(rt.find("generate").is_some());
    assert!(rt.find("ref-1").is_some());
    assert!(rt.find("ref-2").is_some());
    assert!(rt.find("import").is_some());
    let (x, y) = rt.find("clone").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert_eq!(rt.state.board.nodes.len(), 4);
    assert_eq!(rt.state.board.inputs(4), vec![1, 2]);
}

#[test]
fn ime_completion_updates_only_the_selected_prompt() {
    let mut rt = Runtime::new(Studio::demo(), view, (1360., 850.), Env::new(true, 1.));
    rt.frame(0.);
    let (x, y) = rt.find("node-prompt").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
    rt.ime(rune::Ime::Preedit(
        "yujing".into(),
        Some((0, 6)),
        Vec::new(),
    ));
    rt.ime(rune::Ime::Commit("雨景".into()));
    rt.frame(0.);
    let (x, y) = rt.find("node-body-1").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert!(rt.state.board.get(3).unwrap().prompt.contains("雨景"));
    assert!(rt.state.board.get(1).unwrap().prompt.is_empty());
    assert!(!rt.state.busy());
}
