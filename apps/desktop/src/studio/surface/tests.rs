use super::*;
use crate::{canvas::Kind, project::uid, video::Mode};
use rune::{
    Env, GesturePhase, Key, KeyEvent, MagnifyEvent, Mods, PointerButton, Runtime, WheelEvent,
};
use std::path::PathBuf;

struct Scene {
    dir: PathBuf,
    rt: Runtime<Studio>,
    a: Id,
    b: Id,
    gid: Id,
}

impl Scene {
    fn open() -> Self {
        let dir = std::env::temp_dir().join(format!("paida-surface-controls-{}", uid()));
        let mut s = Studio::open_project(dir.clone()).unwrap();
        let a = s.create(Kind::Text, [180., 220.], "剧本", "").unwrap();
        let b = s.create(Kind::Image, [580., 220.], "角色", "").unwrap();
        s.link(a, b, true).unwrap();
        let gid = s
            .session
            .group_nodes(&[a], Some("第一场".into()), None)
            .unwrap();
        s.session.selected = vec![b];
        let mut rt = Runtime::new(s, crate::studio::view, (1360., 850.), Env::new(true, 1.));
        rt.frame(0.);
        Self { dir, rt, a, b, gid }
    }

    fn close(self) {
        drop(self.rt);
        let _ = std::fs::remove_dir_all(&self.dir);
    }

    fn blank_point(&self) -> Point {
        [1180., 620.]
    }

    fn group_interior_point(&self) -> Point {
        let rect = groups::group_screen_rect(&self.rt.state, self.gid).unwrap();
        [rect[0] + 10., rect[1] + rect[3] - 10.]
    }

    fn link_midpoint(&self) -> Point {
        let start = wires::port_pos(&self.rt.state, self.a, true);
        let end = wires::port_pos(&self.rt.state, self.b, false);
        wires::curve_midpoint(start, end)
    }

    fn dismiss_menu(&mut self) {
        self.rt.pointer_down(10., 10.);
        self.rt.pointer_up(10., 10.);
        self.rt.frame(0.);
        assert!(self.rt.find("canvas-popover").is_none());
    }
}

fn assert_point_close(actual: Point, expected: Point, msg: &str) {
    assert!(
        (actual[0] - expected[0]).abs() < 0.05 && (actual[1] - expected[1]).abs() < 0.05,
        "{msg}: actual={actual:?}, expected={expected:?}"
    );
}

#[test]
fn plain_wheel_pans_vertically_without_zooming() {
    let mut scene = Scene::open();
    let before = scene.rt.state.board.view;
    let rev = scene.rt.state.revision;
    scene
        .rt
        .wheel_event(WheelEvent::new(45., -120.).at(640., 400.).precise(false));
    scene.rt.frame(0.);
    assert_eq!(scene.rt.state.board.view.zoom, before.zoom);
    assert_point_close(
        scene.rt.state.board.view.offset,
        [before.offset[0], before.offset[1] - 120.],
        "plain wheel must pan vertically only",
    );
    assert!(scene.rt.state.revision > rev);
    scene.close();
}

#[test]
fn precise_wheel_pans_on_both_axes_without_zooming() {
    let mut scene = Scene::open();
    let before = scene.rt.state.board.view;
    scene
        .rt
        .wheel_event(WheelEvent::new(-32., 48.).at(640., 400.).precise(true));
    scene.rt.frame(0.);
    assert_eq!(scene.rt.state.board.view.zoom, before.zoom);
    assert_point_close(
        scene.rt.state.board.view.offset,
        [before.offset[0] - 32., before.offset[1] + 48.],
        "precise wheel must pan on both axes",
    );
    scene.close();
}

#[test]
fn ctrl_wheel_and_pinch_zoom_around_cursor() {
    let mut scene = Scene::open();
    let cursor = [740., 360.];
    let pivot = scene.rt.state.board.view.world(cursor);
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };

    // Direct Ctrl+wheel (macOS / Ctrl+Alt / synthetic path).
    let z0 = scene.rt.state.board.view.zoom;
    scene.rt.wheel_event(
        WheelEvent::new(0., 120.)
            .at(cursor[0], cursor[1])
            .mods(ctrl),
    );
    scene.rt.frame(0.);
    assert!(scene.rt.state.board.view.zoom > z0);
    assert_point_close(
        scene.rt.state.board.view.world(cursor),
        pivot,
        "ctrl+wheel zoom in keeps cursor world point fixed",
    );

    let z1 = scene.rt.state.board.view.zoom;
    scene.rt.wheel_event(
        WheelEvent::new(20., -120.)
            .at(cursor[0], cursor[1])
            .mods(ctrl)
            .precise(true),
    );
    scene.rt.frame(0.);
    assert!(scene.rt.state.board.view.zoom < z1);
    assert_point_close(
        scene.rt.state.board.view.world(cursor),
        pivot,
        "ctrl+precise wheel zoom out keeps cursor world point fixed",
    );

    // Non-macOS Ctrl+wheel pinch_wheel shape (notched ticks and large pixel-precise delta).
    let z2 = scene.rt.state.board.view.zoom;
    scene.rt.magnify_event(
        MagnifyEvent::new(0.2)
            .at(cursor[0], cursor[1])
            .wheel(true)
            .ticks(Some(1.)),
    );
    scene.rt.frame(0.);
    assert!((scene.rt.state.board.view.zoom / z2 - 1.2).abs() < 0.01);
    assert_point_close(
        scene.rt.state.board.view.world(cursor),
        pivot,
        "notched pinch_wheel keeps cursor world point fixed",
    );

    let z3 = scene.rt.state.board.view.zoom;
    scene.rt.magnify_event(
        MagnifyEvent::new(-1.25)
            .at(cursor[0], cursor[1])
            .wheel(true),
    );
    scene.rt.frame(0.);
    assert!(scene.rt.state.board.view.zoom < z3);
    assert_point_close(
        scene.rt.state.board.view.world(cursor),
        pivot,
        "large negative pixel pinch_wheel still zooms out smoothly",
    );

    // Native trackpad pinch gesture.
    let z4 = scene.rt.state.board.view.zoom;
    scene.rt.magnify_event(
        MagnifyEvent::new(0.)
            .at(cursor[0], cursor[1])
            .phase(GesturePhase::Began),
    );
    scene.rt.magnify_event(
        MagnifyEvent::new(0.25)
            .at(cursor[0], cursor[1])
            .phase(GesturePhase::Moved),
    );
    scene.rt.magnify_event(
        MagnifyEvent::new(0.)
            .at(cursor[0], cursor[1])
            .phase(GesturePhase::Ended),
    );
    scene.rt.frame(0.);
    assert!((scene.rt.state.board.view.zoom / z4 - 1.25).abs() < 0.01);
    assert_point_close(
        scene.rt.state.board.view.world(cursor),
        pivot,
        "pinch zoom keeps cursor world point fixed",
    );
    scene.close();
}

#[test]
fn wheel_and_magnify_ignore_cancelled_and_zero_deltas() {
    let mut scene = Scene::open();
    let before = scene.rt.state.board.view;
    let rev = scene.rt.state.revision;
    let ctrl = Mods {
        ctrl: true,
        ..Mods::default()
    };

    scene
        .rt
        .wheel_event(WheelEvent::new(0., 0.).at(640., 400.).precise(true));
    scene
        .rt
        .wheel_event(WheelEvent::new(30., 0.).at(640., 400.).precise(false));
    scene
        .rt
        .wheel_event(WheelEvent::new(0., 0.).at(640., 400.).mods(ctrl));
    scene.rt.wheel_event(
        WheelEvent::new(10., 80.)
            .at(640., 400.)
            .phase(GesturePhase::Ended)
            .cancelled(true),
    );
    scene.rt.magnify_event(
        MagnifyEvent::new(0.3)
            .at(640., 400.)
            .phase(GesturePhase::Ended)
            .cancelled(true),
    );
    scene.rt.frame(0.);

    assert_eq!(scene.rt.state.board.view, before);
    assert_eq!(scene.rt.state.revision, rev);
    scene.close();
}

#[test]
fn right_drag_from_blank_node_group_and_overview_pans_cleanly() {
    let mut scene = Scene::open();
    let a_pos = scene.rt.state.board.get(scene.a).unwrap().pos;
    let b_pos = scene.rt.state.board.get(scene.b).unwrap().pos;
    let selected = scene.rt.state.session.selected.clone();

    let a = scene.a;
    let gid = scene.gid;
    for (label, delta) in [
        ("blank", [42., -18.]),
        ("node-body", [-36., 24.]),
        ("node-handle", [28., 15.]),
        ("group-header", [30., -20.]),
        ("group-interior", [-24., -16.]),
    ] {
        let start = match label {
            "blank" => scene.blank_point(),
            "node-body" => {
                let (x, y) = scene.rt.find(&format!("node-body-{a}")).unwrap();
                [x, y]
            }
            "node-handle" => {
                let (x, y) = scene.rt.find(&format!("handle-{a}")).unwrap();
                [x, y]
            }
            "group-header" => {
                let (x, y) = scene.rt.find(&format!("group-header-{gid}")).unwrap();
                [x, y]
            }
            _ => scene.group_interior_point(),
        };
        let before = scene.rt.state.board.view.offset;
        scene.rt.secondary_down(start[0], start[1]);
        scene
            .rt
            .pointer_move(start[0] + delta[0], start[1] + delta[1]);
        scene.rt.frame(0.);
        assert!(scene.rt.state.editor.right_pan.is_some(), "{label} down");
        scene
            .rt
            .secondary_up(start[0] + delta[0], start[1] + delta[1]);
        scene.rt.frame(0.);

        assert!(scene.rt.state.editor.right_pan.is_none(), "{label} cleared");
        assert!(
            scene.rt.find("canvas-popover").is_none(),
            "{label} must not open context menu"
        );
        assert_point_close(
            scene.rt.state.board.view.offset,
            [before[0] + delta[0], before[1] + delta[1]],
            label,
        );
        assert_eq!(
            scene.rt.state.session.selected, selected,
            "{label} selection"
        );
        assert_eq!(
            scene.rt.state.board.get(scene.a).unwrap().pos,
            a_pos,
            "{label} a"
        );
        assert_eq!(
            scene.rt.state.board.get(scene.b).unwrap().pos,
            b_pos,
            "{label} b"
        );
    }

    // Dragging past slop and returning inside slop still suppresses the context menu.
    let before = scene.rt.state.board.view.offset;
    let (ax, ay) = scene.rt.find(&format!("node-body-{}", scene.a)).unwrap();
    scene.rt.secondary_down(ax, ay);
    scene.rt.pointer_move(ax + 18., ay);
    scene.rt.pointer_move(ax + 1., ay + 1.);
    scene.rt.secondary_up(ax + 1., ay + 1.);
    scene.rt.frame(0.);
    assert!(scene.rt.state.editor.right_pan.is_none());
    assert!(scene.rt.find("canvas-popover").is_none());
    assert_point_close(
        scene.rt.state.board.view.offset,
        [before[0] + 1., before[1] + 1.],
        "drag-and-return offset",
    );
    assert_eq!(scene.rt.state.session.selected, selected);

    // Overview mode (zoom < 0.22) also supports right-drag panning.
    scene.rt.state.board.view.zoom = 0.15;
    scene.rt.invalidate();
    scene.rt.frame(0.);
    let before = scene.rt.state.board.view.offset;
    scene.rt.secondary_down(500., 400.);
    scene.rt.pointer_move(540., 425.);
    scene.rt.secondary_up(540., 425.);
    scene.rt.frame(0.);
    assert!(scene.rt.state.editor.right_pan.is_none());
    assert_point_close(
        scene.rt.state.board.view.offset,
        [before[0] + 40., before[1] + 25.],
        "overview right-drag pan",
    );
    scene.close();
}

#[test]
fn right_click_with_small_jitter_opens_expected_context_menus() {
    let mut scene = Scene::open();
    let origin = scene.rt.state.board.view.offset;
    let [bx, by] = scene.blank_point();
    scene.rt.secondary_down(bx, by);
    scene.rt.pointer_move(bx + 3., by - 3.);
    scene.rt.secondary_up(bx + 3., by - 3.);
    scene.rt.frame(0.);
    assert!(scene.rt.find("submenu-create").is_some());
    assert!(scene.rt.state.editor.right_pan.is_none());
    assert_eq!(scene.rt.state.board.view.offset, origin);
    scene.dismiss_menu();

    // Exact 4pt per-axis Rune click slop boundary still opens node menu.
    let (ax, ay) = scene.rt.find(&format!("node-body-{}", scene.a)).unwrap();
    scene.rt.secondary_down(ax, ay);
    scene.rt.pointer_move(ax + 4., ay - 4.);
    scene.rt.secondary_up(ax + 4., ay - 4.);
    scene.rt.frame(0.);
    assert!(scene.rt.find("menu-copy").is_some());
    assert!(scene.rt.state.editor.right_pan.is_none());
    assert_eq!(scene.rt.state.board.view.offset, origin);
    scene.dismiss_menu();

    let (gx, gy) = scene
        .rt
        .find(&format!("group-header-{}", scene.gid))
        .unwrap();
    scene.rt.secondary_down(gx, gy);
    scene.rt.pointer_move(gx + 2., gy + 2.);
    scene.rt.secondary_up(gx + 2., gy + 2.);
    scene.rt.frame(0.);
    assert!(scene.rt.find("menu-group-rename").is_some());
    assert_eq!(scene.rt.state.board.view.offset, origin);
    scene.dismiss_menu();

    let [lx, ly] = scene.link_midpoint();
    scene.rt.secondary_down(lx, ly);
    scene.rt.pointer_move(lx + 1., ly - 1.);
    scene.rt.secondary_up(lx + 1., ly - 1.);
    scene.rt.frame(0.);
    assert!(scene.rt.find("menu-unlink").is_some());
    assert_eq!(scene.rt.state.board.view.offset, origin);
    scene.close();
}

#[test]
fn right_drag_escape_and_cancel_restore_view_and_clear_state() {
    let mut scene = Scene::open();
    let origin = scene.rt.state.board.view.offset;
    let [bx, by] = scene.blank_point();

    // Escape cancels an active right-drag and restores the original offset.
    scene.rt.secondary_down(bx, by);
    scene.rt.pointer_move(bx + 60., by + 40.);
    scene.rt.frame(0.);
    assert_point_close(
        scene.rt.state.board.view.offset,
        [origin[0] + 60., origin[1] + 40.],
        "active right-drag moved view",
    );
    scene.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    scene.rt.frame(0.);
    scene.rt.secondary_up(bx + 60., by + 40.);
    scene.rt.frame(0.);
    assert!(scene.rt.state.editor.right_pan.is_none());
    assert!(scene.rt.find("canvas-popover").is_none());
    assert_point_close(
        scene.rt.state.board.view.offset,
        origin,
        "escape restored view",
    );

    // cancel_pointer() cancels cleanly as well.
    let (ax, ay) = scene.rt.find(&format!("node-body-{}", scene.a)).unwrap();
    scene.rt.secondary_down(ax, ay);
    scene.rt.pointer_move(ax - 50., ay + 35.);
    scene.rt.frame(0.);
    scene.rt.cancel_pointer();
    scene.rt.frame(0.);
    scene.rt.secondary_up(ax - 50., ay + 35.);
    scene.rt.frame(0.);
    assert!(scene.rt.state.editor.right_pan.is_none());
    assert!(scene.rt.find("canvas-popover").is_none());
    assert_point_close(
        scene.rt.state.board.view.offset,
        origin,
        "cancel_pointer restored view",
    );

    // Escape while held within slop suppresses the menu on subsequent release.
    scene.rt.secondary_down(ax, ay);
    scene.rt.pointer_move(ax + 2., ay);
    scene.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    scene.rt.frame(0.);
    scene.rt.secondary_up(ax + 2., ay);
    scene.rt.frame(0.);
    assert!(scene.rt.state.editor.right_pan.is_none());
    assert!(scene.rt.find("canvas-popover").is_none());

    // Subsequent right-click works cleanly with no stale state.
    scene.rt.secondary_down(ax, ay);
    scene.rt.secondary_up(ax, ay);
    scene.rt.frame(0.);
    assert!(scene.rt.find("menu-copy").is_some());
    scene.close();
}

#[test]
fn right_drag_with_mid_drag_zoom_keeps_zoom_pivot() {
    let mut scene = Scene::open();
    let [bx, by] = scene.blank_point();
    scene.rt.secondary_down(bx, by);
    scene.rt.pointer_move(bx + 20., by + 10.);
    scene.rt.frame(0.);
    scene
        .rt
        .wheel_event(WheelEvent::new(0., 120.).at(bx + 20., by + 10.).mods(Mods {
            ctrl: true,
            ..Mods::default()
        }));
    scene.rt.frame(0.);
    let after_zoom = scene.rt.state.board.view.offset;
    scene.rt.pointer_move(bx + 35., by + 20.);
    scene.rt.secondary_up(bx + 35., by + 20.);
    scene.rt.frame(0.);
    assert!(scene.rt.state.editor.right_pan.is_none());
    assert!(scene.rt.find("canvas-popover").is_none());
    assert_point_close(
        scene.rt.state.board.view.offset,
        [after_zoom[0] + 15., after_zoom[1] + 10.],
        "post-zoom right-drag applies incremental delta",
    );
    scene.close();
}

#[test]
fn left_space_middle_and_select_tool_gestures_remain_intact() {
    let mut scene = Scene::open();
    let [bx, by] = scene.blank_point();

    // Middle-drag pans blank canvas.
    let before = scene.rt.state.board.view.offset;
    scene.rt.button_down(bx, by, PointerButton::Middle);
    scene.rt.pointer_move(bx + 30., by + 12.);
    scene
        .rt
        .button_up(bx + 30., by + 12., PointerButton::Middle);
    scene.rt.frame(0.);
    assert_point_close(
        scene.rt.state.board.view.offset,
        [before[0] + 30., before[1] + 12.],
        "middle drag pans",
    );

    // Space + left-drag starting on a node pans instead of moving the node.
    let b_pos = scene.rt.state.board.get(scene.b).unwrap().pos;
    let before = scene.rt.state.board.view.offset;
    scene.rt.state.lab.space = true;
    scene.rt.invalidate();
    scene.rt.frame(0.);
    let (nx, ny) = scene.rt.find(&format!("node-body-{}", scene.b)).unwrap();
    scene.rt.pointer_down(nx, ny);
    scene.rt.pointer_move(nx + 40., ny - 10.);
    scene.rt.pointer_up(nx + 40., ny - 10.);
    scene.rt.frame(0.);
    scene.rt.state.lab.space = false;
    assert_point_close(
        scene.rt.state.board.view.offset,
        [before[0] + 40., before[1] - 10.],
        "space+left drag pans",
    );
    assert_eq!(scene.rt.state.board.get(scene.b).unwrap().pos, b_pos);

    // Right-drag in select tool mode still pans without starting a marquee or changing selection.
    scene.rt.state.editor.select_tool = true;
    scene.rt.invalidate();
    scene.rt.frame(0.);
    let selected = scene.rt.state.session.selected.clone();
    let before = scene.rt.state.board.view.offset;
    scene.rt.secondary_down(bx, by);
    scene.rt.pointer_move(bx - 25., by + 20.);
    scene.rt.secondary_up(bx - 25., by + 20.);
    scene.rt.frame(0.);
    assert!(scene.rt.state.editor.marquee.is_none());
    assert_eq!(scene.rt.state.session.selected, selected);
    assert_point_close(
        scene.rt.state.board.view.offset,
        [before[0] - 25., before[1] + 20.],
        "right-drag pans in select tool mode",
    );

    // A left-drag directly on a node moves it even in the default select mode.
    scene.rt.invalidate();
    scene.rt.frame(0.);
    let (nx, ny) = scene.rt.find(&format!("node-body-{}", scene.b)).unwrap();
    scene.rt.pointer_down(nx, ny);
    scene.rt.pointer_move(nx + 24., ny + 14.);
    scene.rt.pointer_up(nx + 24., ny + 14.);
    scene.rt.frame(0.);
    assert_point_close(
        scene.rt.state.board.get(scene.b).unwrap().pos,
        [b_pos[0] + 24., b_pos[1] + 14.],
        "left-drag moves node",
    );
    scene.close();
}

#[test]
fn right_drag_on_video_and_toolbar_behave_correctly() {
    let mut rt = Runtime::new(
        Studio::demo(),
        crate::studio::view,
        (1360., 850.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    let start = rt.state.board.view.offset;
    let video_start = rt.state.board.get(3).unwrap().pos;

    // Right-drag starting on a video card pans canvas without moving or playing it.
    let (px, py) = rt.find("play-3").unwrap();
    rt.secondary_down(px, py);
    rt.pointer_move(px + 32., py - 20.);
    rt.secondary_up(px + 32., py - 20.);
    rt.frame(0.);
    assert!(rt.state.editor.right_pan.is_none());
    assert_eq!(rt.state.deck.mode(), Mode::Idle);
    assert_eq!(rt.state.board.get(3).unwrap().pos, video_start);
    assert_point_close(
        rt.state.board.view.offset,
        [start[0] + 32., start[1] - 20.],
        "right-drag on video pans canvas",
    );

    // Right-drag starting on floating toolbar chrome must not pan the canvas.
    let before = rt.state.board.view.offset;
    let (zx, zy) = rt.find("zoom-in").unwrap();
    rt.secondary_down(zx, zy);
    rt.pointer_move(zx + 40., zy + 20.);
    rt.secondary_up(zx + 40., zy + 20.);
    rt.frame(0.);
    assert!(rt.state.editor.right_pan.is_none());
    assert_eq!(rt.state.board.view.offset, before);
}

#[test]
fn wheel_pinch_dispatch_keeps_notches_consistent_and_survives_pan_cancel() {
    let mut scene = Scene::open();
    let [x, y] = scene.blank_point();
    let initial = scene.rt.state.board.view;
    let pivot = initial.world([x, y]);
    let ctrl = Mods {
        ctrl: true,
        ..Default::default()
    };
    scene
        .rt
        .wheel_event(WheelEvent::new(0., 40.).ticks(Some(1.)).at(x, y).mods(ctrl));
    scene.rt.frame(0.);
    assert!((scene.rt.state.board.view.zoom / initial.zoom - 1.2).abs() < 0.001);
    assert_point_close(
        scene.rt.state.board.view.world([x, y]),
        pivot,
        "notched ctrl wheel",
    );
    assert!(scene.rt.pinch_wheel(x, y, -120., Some(-1.)));
    scene.rt.frame(0.);
    assert!((scene.rt.state.board.view.zoom - initial.zoom).abs() < 0.001);
    assert_point_close(
        scene.rt.state.board.view.world([x, y]),
        pivot,
        "Windows and Linux wheel",
    );
    if cfg!(target_os = "macos") {
        scene.rt.wheel_event(
            WheelEvent::new(0., 40.)
                .ticks(Some(1.))
                .at(x, y)
                .mods(Mods {
                    cmd: true,
                    ..Default::default()
                }),
        );
        scene.rt.frame(0.);
        assert!((scene.rt.state.board.view.zoom / initial.zoom - 1.2).abs() < 0.001);
        assert_point_close(
            scene.rt.state.board.view.world([x, y]),
            pivot,
            "Command wheel",
        );
    }
    let zoom = scene.rt.state.board.view.zoom;
    scene.rt.secondary_down(x, y);
    scene.rt.pointer_move(x + 42., y - 36.);
    scene.rt.frame(0.);
    assert!(scene.rt.pinch_wheel(x, y, 48., None));
    scene.rt.frame(0.);
    scene.rt.cancel_pointer();
    scene.rt.frame(0.);
    assert!(scene.rt.state.board.view.zoom > zoom);
    assert_point_close(
        scene.rt.state.board.view.world([x, y]),
        pivot,
        "cancel only right drag",
    );
    scene.close();
}

#[test]
fn right_drag_shows_grabbing_hand_cursor_and_selected_wire_animates_flow() {
    let mut scene = Scene::open();
    // 1. Right-drag on blank canvas AND on a node switches cursor to Grabbing immediately and restores on release.
    let blank = scene.blank_point();
    scene.rt.pointer_move(blank[0], blank[1]);
    scene.rt.frame(0.);
    assert_eq!(scene.rt.cursor(), rune::Cursor::Default);

    scene.rt.secondary_down(blank[0], blank[1]);
    scene.rt.frame(0.);
    assert_eq!(scene.rt.cursor(), rune::Cursor::Grabbing);
    scene.rt.pointer_move(blank[0] + 24., blank[1] - 12.);
    scene.rt.frame(0.);
    assert_eq!(scene.rt.cursor(), rune::Cursor::Grabbing);
    scene.rt.secondary_up(blank[0] + 24., blank[1] - 12.);
    scene.rt.frame(0.);
    assert_eq!(scene.rt.cursor(), rune::Cursor::Default);

    let (nx, ny) = scene.rt.find(&format!("node-body-{}", scene.a)).unwrap();
    scene.rt.secondary_down(nx, ny);
    scene.rt.pointer_move(nx + 18., ny + 10.);
    scene.rt.frame(0.);
    assert_eq!(scene.rt.cursor(), rune::Cursor::Grabbing);
    scene.rt.secondary_up(nx + 18., ny + 10.);
    scene.rt.frame(0.);
    assert_eq!(scene.rt.cursor(), rune::Cursor::Default);

    // 2. Selecting a connected node advances wire_phase during runtime polling.
    scene.rt.poll = Some(crate::studio::poll);
    assert!(scene.rt.state.has_highlighted_wire());
    let phase0 = scene.rt.state.editor.wire_phase;
    scene.rt.frame(0.25);
    assert!(
        (scene.rt.state.editor.wire_phase - phase0).abs() > 0.01,
        "wire_phase must advance while a connected node is selected"
    );
    scene.close();
}

mod overview;
mod selection;
