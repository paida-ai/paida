use super::*;

#[test]
fn crossing_wire_survives_offscreen_endpoints_and_hides_with_its_hit_area() {
    let mut scene = Scene::open();
    let (a, b) = (scene.a, scene.b);
    let s = &mut scene.rt.state;
    for (id, x) in [(a, -560.), (b, 1650.)] {
        let mut node = s.board.get(id).unwrap().clone();
        node.pos = [x, 350. - node.size[1] * 0.5];
        s.board.put(node);
    }
    assert!(s.board.visible([1360., 850.]).is_empty());
    assert_eq!(wires::hit_test_wire(s, [680., 350.]), Some((a, b)));
    assert!(wires::hit_test_wire(s, [680., 362.]).is_none());
    assert!(s.has_highlighted_wire());
    s.editor.selected_link = Some((a, b));
    s.editor.toggle_wires();
    assert!(!s.has_highlighted_wire());
    assert!(s.editor.selected_link.is_none());
    assert!(wires::hit_test_wire(s, [680., 350.]).is_none());
    assert!(s.board.has_link(a, b));
    s.editor.toggle_wires();
    s.board.view.pan([0., 900.]);
    assert!(!s.has_highlighted_wire());
    s.board.view.pan([0., -900.]);
    assert!(s.has_highlighted_wire());
    scene.close();
}

#[test]
fn reverse_and_short_wires_are_continuous_and_share_their_midpoint() {
    for (a, b) in [
        ([56., 30.], [63., 210.]),
        ([302., 18.], [18., 18.]),
        ([302., 96.], [18., 224.]),
        ([88., 20.], [88., 20.]),
    ] {
        let pts = wires::curve_points(a, b);
        assert_eq!(pts.first(), Some(&a));
        assert_eq!(pts.last(), Some(&b));
        assert_eq!(pts[pts.len() / 2], wires::curve_midpoint(a, b));
        assert!(pts.iter().flatten().all(|v| v.is_finite()));
        if b[0] > a[0] {
            assert!(pts.iter().all(|p| (a[0]..=b[0]).contains(&p[0])));
        } else if b[0] < a[0] {
            assert!(pts[1][0] > a[0]);
            assert!(pts[pts.len() - 2][0] < b[0]);
        }
    }
}

#[test]
fn zoom_retains_cards_and_fixed_size_writing_controls_at_overview_scale() {
    let mut scene = Scene::open();
    let rt = &mut scene.rt;
    let page = rt
        .state
        .session
        .create_writing_card([600., 460.], "文本 1", "", None)
        .unwrap();
    rt.state.sync_text();
    for zoom in [0.14, 0.21, 0.22, 0.26, 0.5, 1., 2.] {
        let node = rt.state.node(page).unwrap();
        let center = [
            node.pos[0] + node.size[0] * 0.5,
            node.pos[1] + node.size[1] * 0.5,
        ];
        rt.state.board.view = Viewport {
            zoom,
            offset: [680. - zoom * center[0], 390. - zoom * center[1]],
        };
        rt.invalidate();
        rt.frame(0.);
        // Programmatic viewport replacement has no gesture's tx.instant().
        // Sample only once Rune has presented the settled layout.
        for _ in 0..4 {
            rt.frame(0.25);
        }
        let rect = |k: &str| {
            rt.presented(k)
                .unwrap_or_else(|| panic!("missing {k} at {zoom}"))
                .0
        };
        let body = rect(&format!("node-body-{}", page));
        let icon = rect(&format!("kind-{}", page));
        let title = rect(&format!("node-title-{}", page));
        assert!(
            (body[2] - 336. * zoom).abs() < 0.1,
            "body {body:?}, zoom {zoom}"
        );
        assert!((icon[1] + icon[3] * 0.5 - title[1] - title[3] * 0.5).abs() < 0.55);
        assert!(title[1] + title[3] < body[1]);
        assert!(rt.find("active-wires").is_some());
        assert!(rt.find("node-prompt").is_some());
        if zoom <= 1. {
            let editor = rect("edit-panel");
            assert_eq!(editor[2], tone::metrics::NODE_PROMPT[0]);
            assert!(editor[1] > body[1] + body[3]);
            assert_eq!(rect("shot-tools")[3], tone::metrics::COMMAND);
        }
    }
    scene.close();
}

#[test]
fn dense_titles_fit_between_cards_without_shrinking_roomy_neighbors() {
    let mut scene = Scene::open();
    let rt = &mut scene.rt;
    let mut create = |x, y| {
        rt.state
            .session
            .create_writing_card([x, y], "文本", "", None)
            .unwrap()
    };
    let above = create(5000., 5000.);
    let lower = create(5000., 5392.);
    let free = create(5460., 5392.);
    rt.state.selected.clear();
    rt.state.sync_text();
    for zoom in [0.14, 0.18, 0.26, 0.5] {
        rt.state.board.view = Viewport {
            zoom,
            offset: [500. - 5000. * zoom, 180. - 5000. * zoom],
        };
        rt.invalidate();
        rt.frame(0.);
        for _ in 0..4 {
            rt.frame(0.25);
        }
        let rect = |key: &str, id: Id| rt.presented(&format!("{key}-{id}")).unwrap().0;
        let upper = rect("node-body", above);
        let title = rect("handle", lower);
        let other = rect("handle", free);
        assert!(
            title[1] >= upper[1] + upper[3],
            "{zoom}: {upper:?} {title:?}"
        );
        assert!(title[1] + title[3] < rect("node-body", lower)[1]);
        assert!(other[3] >= 9.99);
        if zoom < 0.25 {
            assert!(title[3] < other[3]);
        } else {
            assert_eq!(title[3], other[3]);
        }
    }
    scene.close();
}

#[test]
fn stacked_cards_keep_a_selectable_body_without_a_hidden_title_target() {
    let mut scene = Scene::open();
    let rt = &mut scene.rt;
    let mut create = |y| {
        rt.state
            .session
            .create_writing_card([5100., y], "文本", "", None)
            .unwrap()
    };
    let above = create(5100.);
    let next = create(5440.);
    rt.state.selected.clear();
    rt.state.sync_text();
    rt.state.board.view = Viewport {
        zoom: 0.18,
        offset: [-290., -640.],
    };
    rt.invalidate();
    rt.frame(0.);
    assert!(rt.find(&format!("handle-{above}")).is_some());
    assert!(rt.find(&format!("node-body-{next}")).is_some());
    assert!(rt.find(&format!("handle-{next}")).is_none());
    rt.state.selected = vec![next];
    rt.state.sync_text();
    rt.invalidate();
    rt.frame(0.1);
    assert!(rt.find(&format!("handle-{next}")).is_some());
    assert!(rt.find(&format!("node-tag-{next}")).is_some());
    scene.close();
}

#[test]
fn dense_overview_ports_ignore_clicks_and_prioritize_the_card_under_the_pointer() {
    let mut scene = Scene::open();
    let (a, b) = (scene.a, scene.b);
    let rt = &mut scene.rt;
    let mut node = rt.state.node(b).unwrap().clone();
    node.pos = [478., 207.];
    rt.state.board.put(node.clone());
    let neighbor = rt
        .state
        .create(Kind::Image, [744., 207.], "远景", "")
        .unwrap();
    rt.state.selected = vec![a];
    rt.state.board.view = Viewport {
        zoom: 0.26,
        offset: [320., 200.],
    };
    rt.invalidate();
    for _ in 0..5 {
        rt.frame(0.25);
    }
    let [x, y] = wires::port_pos(&rt.state, a, true);
    let rev = rt.state.revision;
    rt.pointer_down(x, y);
    rt.frame(0.);
    assert!(rt.state.editor.wire.is_some());
    rt.pointer_up(x + 1., y);
    rt.frame(0.);
    assert!(rt.state.editor.wire.is_none());
    assert!(rt.state.board.has_link(a, b));
    assert_eq!(rt.state.revision, rev);
    assert!(rt.find("create-video").is_some());
    scene.dismiss_menu();
    let rt = &mut scene.rt;
    let world_at = |x| rt.state.board.view.screen([x, 280.]);
    assert_eq!(rt.state.find_drop_node(world_at(717.), a), Some(b));
    assert_eq!(rt.state.find_drop_node(world_at(721.), a), Some(b));
    assert_eq!(rt.state.find_drop_node(world_at(739.), a), Some(neighbor));
    assert_eq!(rt.state.find_drop_node(world_at(1180.), a), None);
    let [tx, ty] = world_at(800.);
    rt.pointer_down(x, y);
    rt.pointer_move(tx, ty);
    rt.frame(0.);
    rt.pointer_up(tx, ty);
    rt.frame(0.);
    assert!(rt.state.board.has_link(a, neighbor));
    assert!(rt.state.board.has_link(a, b));
    scene.close();
}

#[test]
fn hidden_connections_remove_ports_handles_and_hotspots_at_every_zoom() {
    let mut scene = Scene::open();
    let rt = &mut scene.rt;
    for zoom in [0.14, 0.26, 0.5, 1., 2.] {
        rt.state.board.view.zoom = zoom;
        rt.state.editor.selected_link = Some((scene.a, scene.b));
        rt.state.editor.toggle_wires();
        rt.invalidate();
        rt.frame(0.);
        for key in ["wire-end-from", "wire-end-to", "wire-unlink"] {
            assert!(rt.find(key).is_none());
        }
        for id in [scene.a, scene.b] {
            for output in [true, false] {
                assert!(rt.find(&format!("port-{id}-{output}")).is_none());
            }
        }
        rt.state.editor.toggle_wires();
        rt.invalidate();
        rt.frame(0.);
        assert!(rt.find(&format!("port-{}-false", scene.b)).is_some());
    }
    scene.close();
}

#[test]
fn visible_crossing_wire_wins_over_an_unrelated_card_only_on_the_stroke() {
    let mut scene = Scene::open();
    let (a, b) = (scene.a, scene.b);
    let rt = &mut scene.rt;
    let c = rt
        .state
        .create(Kind::Text, [446., 226.], "前景", "")
        .unwrap();
    rt.state.session.selected = vec![a];
    rt.state.sync_text();
    rt.invalidate();
    rt.frame(0.);
    let before = rt.state.revision;
    let curve = wires::curve_points([432., 289.], [580., 302.]);
    let [x, y] = curve[9];
    assert!(x > 446. && x < 580.);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 18., y + 7.);
    rt.pointer_up(x + 18., y + 7.);
    rt.frame(0.);
    assert_eq!(rt.state.editor.selected_link, Some((a, b)));
    assert_eq!(rt.state.revision, before);
    assert!(rt.state.session.selected.is_empty());
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.);
    assert!(rt.find("menu-unlink").is_some());
    scene.dismiss_menu();
    let rt = &mut scene.rt;
    rt.pointer_down(x, y + 14.);
    rt.pointer_up(x, y + 14.);
    rt.frame(0.);
    assert_eq!(rt.state.session.selected, vec![c]);
    assert!(rt.state.editor.selected_link.is_none());
    // A quiet wire is behind the same card and cannot steal its click.
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert_eq!(rt.state.session.selected, vec![c]);
    scene.close();
}

#[test]
fn extreme_fit_batches_subpixel_cards_without_discarding_readable_media() {
    let mut scene = Scene::open();
    let rt = &mut scene.rt;
    let far = rt
        .state
        .create(Kind::Video, [700., 890.], "长镜头", "")
        .unwrap();
    rt.state.session.selected = vec![scene.b];
    for (z, body, video, tiny) in [
        (0.00001, false, false, true),
        (0.04, false, true, true),
        (0.14, true, true, false),
    ] {
        rt.state.board.view.zoom = z;
        rt.state.board.view.offset = [350., 280.];
        rt.invalidate();
        rt.frame(0.);
        assert_eq!(rt.find("distant-cards").is_some(), tiny);
        assert_eq!(rt.find(&format!("node-body-{}", scene.b)).is_some(), body);
        assert_eq!(rt.find(&format!("node-body-{far}")).is_some(), video);
        assert_eq!(rt.state.has_highlighted_wire(), !tiny);
    }
    scene.close();
}

#[test]
fn top_edge_tools_leave_the_video_candidate_button_clickable() {
    for (size, y) in [
        ((1440., 900.), 142.59),
        ((840., 560.), 120.),
        ((840., 560.), 162.),
        ((1370., 932.), 95.),
    ] {
        let dir = std::env::temp_dir().join(format!("paida-card-edge-{}", uid()));
        drop(Studio::open_sample(dir.clone()).unwrap());
        let mut s = Studio::open_project(dir.clone()).unwrap();
        s.board.view = Viewport {
            zoom: 0.735,
            offset: [0., y - 0.735 * 194.],
        };
        s.session.selected = vec![3];
        s.after_edit();
        let mut rt = Runtime::new(s, crate::studio::view, size, Env::new(true, 1.));
        rt.frame(0.);
        for _ in 0..3 {
            rt.frame(0.25);
        }
        let r = |key: &str| rt.presented(key).unwrap().0;
        let bar = r("shot-tools");
        let takes = r("open-history-3");
        let field = r("edit-panel");
        let separate = |[x, y, w, h]: [f32; 4], [u, v, i, j]: [f32; 4]| {
            x + w <= u || u + i <= x || y + h <= v || v + j <= y
        };
        assert!(
            separate(bar, takes) && separate(field, takes),
            "size={size:?} y={y}, tools={bar:?}, takes={takes:?}, field={field:?}"
        );
        let (x, y) = rt.find("open-history-3").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1. / 60.);
        assert!(rt.find("play-3-2").is_some());
        drop(rt);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn near_bottom_the_prompt_moves_above_the_movie_instead_of_blocking_playback() {
    let dir = std::env::temp_dir().join(format!("paida-card-bottom-{}", uid()));
    drop(Studio::open_sample(dir.clone()).unwrap());
    let mut s = Studio::open_project(dir.clone()).unwrap();
    s.board.view = Viewport {
        zoom: 0.735,
        offset: [0., 435.],
    };
    s.session.selected = vec![3];
    s.after_edit();
    let mut rt = Runtime::new(s, crate::studio::view, (1440., 900.), Env::new(true, 1.));
    rt.frame(0.);
    let field = rt.presented("edit-panel").unwrap().0;
    let bar = rt.presented("shot-tools").unwrap().0;
    let controls = rt.presented("expand-3").unwrap().0;
    assert!(
        field[1] >= 96. && field[1] + field[3] < bar[1],
        "prompt={field:?}, tools={bar:?}, playback={controls:?}"
    );
    let (x, y) = rt.find("expand-3").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert!(rt.state.deck.expanded());
    drop(rt);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn wire_detail_tracks_the_screen_span_and_reverse_loops_stay_clickable() {
    let small = wires::curve_points([100., 100.], [136., 155.]);
    let big = wires::curve_points([0., 0.], [2350., 1050.]);
    assert!(small.len() < 33 && big.len() > 33);
    for line in [&small, &big] {
        assert_eq!(line.len() % 2, 1);
        assert_eq!(
            line[line.len() / 2],
            wires::curve_midpoint(line[0], *line.last().unwrap())
        );
    }
    let mut scene = Scene::open();
    let (a, b) = (scene.a, scene.b);
    let s = &mut scene.rt.state;
    for (id, x) in [(a, 710.), (b, 245.)] {
        let mut node = s.board.get(id).unwrap().clone();
        node.pos = [x, 250. - node.size[1] * 0.5];
        s.board.put(node);
    }
    let from = [710. + s.board.nodes[&a].size[0], 250.];
    let midpoint = wires::curve_midpoint(from, [245., 250.]);
    assert!(midpoint[1] > 380.);
    assert_eq!(wires::hit_test_wire(s, midpoint), Some((a, b)));
    assert_ne!(wires::hit_test_wire(s, [midpoint[0], 250.]), Some((a, b)));
    scene.close();
}
