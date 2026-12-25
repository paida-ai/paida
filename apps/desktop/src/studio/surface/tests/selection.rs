use super::*;

fn select_area(rt: &mut Runtime<Studio>, [x, y]: Point, [u, v]: Point) {
    rt.pointer_down(x, y);
    rt.pointer_move(u, v);
    rt.frame(0.);
    assert!(
        rt.find("canvas-marquee").is_some(),
        "missing selection box at {x},{y} → {u},{v}, view {:?}, selected {:?}",
        rt.state.board.view,
        rt.state.selected
    );
    assert!(!rt.state.editor.panning);
    rt.pointer_up(u, v);
    rt.frame(0.);
    assert!(rt.find("canvas-marquee").is_none());
}

#[test]
fn marquee_is_the_default_in_both_directions_and_moves_no_content() {
    let mut scene = Scene::open();
    let rt = &mut scene.rt;
    let nodes = rt.state.board.nodes.clone();
    let revision = rt.state.session.revision;
    for zoom in [1., 0.26, 1.25] {
        rt.state.board.view = Viewport {
            offset: [64., 108.],
            zoom,
        };
        let view = rt.state.board.view;
        rt.state.selected.clear();
        rt.invalidate();
        rt.frame(0.);
        for _ in 0..4 {
            rt.frame(0.25);
        }
        let a = view.screen([118., 163.]);
        let b = view.screen([949., 475.]);
        for (from, to) in [(a, b), (b, a)] {
            select_area(rt, from, to);
            assert_eq!(rt.state.selected, vec![scene.a, scene.b]);
            assert!(rt.find("multi-tools").is_some());
            assert_eq!(rt.state.board.view, view);
            assert_eq!(rt.state.board.nodes, nodes);
            assert_eq!(rt.state.session.revision, revision);
        }
    }
    scene.close();
}

#[test]
fn marquee_preserves_the_previous_selection_on_cancel_and_shift_adds_to_it() {
    let mut scene = Scene::open();
    let rt = &mut scene.rt;
    let before = rt.state.board.view;
    for escape in [true, false] {
        rt.pointer_down(130., 155.);
        rt.pointer_move(365., 310.);
        rt.frame(0.);
        assert!(rt.find("canvas-marquee").is_some());
        assert!(rt.find("edit-panel").is_none());
        if escape {
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            });
        } else {
            rt.cancel_pointer();
        }
        rt.pointer_up(365., 310.);
        rt.frame(0.);
        assert!(rt.find("canvas-marquee").is_none());
        assert_eq!(rt.state.selected, vec![scene.b]);
        assert_eq!(rt.state.board.view, before);
    }
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods {
        shift: true,
        ..Mods::default()
    }));
    select_area(rt, [130., 155.], [365., 310.]);
    rt.physical_input(rune::PhysicalInput::Modifiers(Mods::default()));
    assert_eq!(rt.state.selected.len(), 2);
    assert!(rt.state.selected.contains(&scene.a) && rt.state.selected.contains(&scene.b));
    select_area(rt, [130., 155.], [365., 310.]);
    assert_eq!(rt.state.selected, vec![scene.a]);
    assert_eq!(rt.state.board.view, before);
    scene.close();
}

#[test]
fn temporary_pan_ends_on_release_and_does_not_change_the_active_tool() {
    let mut scene = Scene::open();
    let rt = &mut scene.rt;
    let nodes = rt.state.board.nodes.clone();
    let revision = rt.state.session.revision;
    for point in [None, Some(scene.b)] {
        let (x, y) = point.map_or((1150., 630.), |id| {
            rt.find(&format!("node-body-{id}")).unwrap()
        });
        let [left, top] = rt.state.board.view.offset;
        rt.state.lab.space = true;
        rt.pointer_down(x, y);
        rt.frame(0.);
        rt.state.lab.space = false;
        rt.pointer_move(x + 29., y - 6.);
        rt.frame(0.);
        assert!(rt.state.editor.panning);
        rt.pointer_up(x + 29., y - 6.);
        rt.frame(0.);
        assert_eq!(rt.state.board.view.offset, [left + 29., top - 6.]);
        assert!(!rt.state.editor.panning);
        assert_eq!(rt.state.selected, vec![scene.b]);
        assert!(rt.state.editor.select_tool);
    }
    assert_eq!(rt.state.board.nodes, nodes);
    assert_eq!(rt.state.session.revision, revision + 2);
    let before = rt.state.board.view;
    select_area(rt, [1150., 650.], [1090., 580.]);
    assert!(rt.state.selected.is_empty());
    assert_eq!(rt.state.board.view, before);
    scene.close();
}
