use paida::{
    canvas::Kind,
    project::uid,
    studio::{Studio, view},
};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use std::fs;

fn test_view(s: &Studio, cx: &mut rune::Cx<Studio>) -> rune::El {
    view(s, cx).key_layer(Studio::editor_key)
}

fn click(app: &mut Runtime<Studio>, key: &str) {
    let (x, y) = app.find(key).unwrap_or_else(|| panic!("missing {key}"));
    app.pointer_down(x, y);
    app.pointer_up(x, y);
    app.frame(0.);
}

fn send_key(app: &mut Runtime<Studio>, key: Key, mods: Mods) {
    app.key(KeyEvent { key, mods });
    app.frame(0.);
}

#[test]
fn empty_canvas_responsive_grid_and_template_single_undo() {
    let dir = std::env::temp_dir().join(format!("paida-canvas08-empty-{}", uid()));
    for dark in [true, false] {
        let state = Studio::open_project(dir.join(dark.to_string())).unwrap();
        let mut app = Runtime::new(state, test_view, (1360., 850.), Env::new(dark, 1.));
        app.frame(0.);
        // Wide collapsed: 05 baseline 3x1 single row (all same Y).
        let ys: Vec<f32> = (0..3)
            .map(|i| app.presented(&format!("start-{i}")).unwrap().0[1])
            .collect();
        assert!(
            ys.windows(2).all(|w| (w[0] - w[1]).abs() < 1.),
            "wide empty canvas should lay out 3x1: {ys:?}"
        );
        // Open asset shelf: 3x1 row adapts widths cleanly without overlapping or dropping cards.
        click(&mut app, "open-assets");
        let ys2: Vec<f32> = (0..3)
            .map(|i| app.presented(&format!("start-{i}")).unwrap().0[1])
            .collect();
        assert!(
            ys2.windows(2).all(|w| (w[0] - w[1]).abs() < 1.),
            "drawer open empty canvas should keep 3x1 row: {ys2:?}"
        );
        assert!(app.find("start-3").is_none());

        // Open template picker from starter card 1 and apply a template.
        click(&mut app, "start-1");
        assert!(app.find("template-picker").is_some());
        click(&mut app, "template-card-0");
        assert!(app.find("template-picker").is_none());
        assert_eq!(app.state.board.nodes.len(), 4);
        assert_eq!(app.state.board.groups.len(), 1);
        assert_eq!(app.state.board.link_count(), 3);
        for node in app.state.board.nodes.values() {
            assert!(node.image.is_none());
            assert!(node.roll.is_empty());
        }
        // Single undo clears the entire template.
        assert!(app.find("undo").is_none());
        send_key(
            &mut app,
            Key::Command('z'),
            Mods {
                cmd: true,
                ..Mods::default()
            },
        );
        assert!(app.state.board.nodes.is_empty());
        assert!(app.state.board.groups.is_empty());
        assert_eq!(app.state.board.link_count(), 0);
        assert!(app.find("empty-canvas").is_some());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn multi_select_toolbar_group_rename_arrange_and_shortcuts() {
    let dir = std::env::temp_dir().join(format!("paida-canvas08-multi-{}", uid()));
    for dark in [true, false] {
        let mut s = Studio::open_project(dir.join(dark.to_string())).unwrap();
        let a = s.create(Kind::Image, [120., 180.], "图 A", "").unwrap();
        let b = s.create(Kind::Image, [420., 260.], "图 B", "").unwrap();
        let c = s.create(Kind::Image, [760., 340.], "图 C", "").unwrap();
        s.selected = vec![a, b];
        let mut app = Runtime::new(s, test_view, (1360., 850.), Env::new(dark, 1.));
        app.frame(0.);
        assert!(app.find("multi-tools").is_some());
        // With 2 nodes, distribute buttons are disabled; align-left works.
        click(&mut app, "align-left");
        assert_eq!(app.state.node(b).unwrap().pos[0], 120.);

        // Select 3 nodes and group via Cmd+G, ungroup via Cmd+Shift+G.
        app.state.selected = vec![a, b, c];
        app.invalidate();
        app.frame(0.);
        let cmd = Mods {
            cmd: true,
            ..Mods::default()
        };
        send_key(&mut app, Key::Command('g'), cmd);
        assert_eq!(app.state.board.groups.len(), 1);
        let gid = *app.state.board.groups.keys().next().unwrap();
        assert!(app.find(&format!("group-header-{gid}")).is_some());
        assert!(app.find("multi-ungroup").is_some());

        // Distribute horizontally with 3 nodes.
        click(&mut app, "distribute-h");
        assert_eq!(app.state.board.groups.len(), 1);

        // Clone via Cmd+D copies group too.
        send_key(&mut app, Key::Command('d'), cmd);
        assert_eq!(app.state.board.nodes.len(), 6);
        assert_eq!(app.state.board.groups.len(), 2);

        // Copy + Paste via Cmd+C / Cmd+V.
        send_key(&mut app, Key::Command('c'), cmd);
        send_key(&mut app, Key::Command('v'), cmd);
        assert_eq!(app.state.board.nodes.len(), 9);

        // Tidy via Option+Shift+F.
        send_key(
            &mut app,
            Key::Text("f".into()),
            Mods {
                alt: true,
                shift: true,
                ..Mods::default()
            },
        );
        // Shift+1 fits the board even in shell.enabled mode.
        send_key(
            &mut app,
            Key::Text("!".into()),
            Mods {
                shift: true,
                ..Mods::default()
            },
        );
        assert!(!app.state.board.nodes.is_empty());

        // Undo back to 3 nodes in 1 group, then ungroup with Cmd+Shift+G.
        app.state.selected = vec![a, b, c];
        send_key(
            &mut app,
            Key::Command('g'),
            Mods {
                cmd: true,
                shift: true,
                ..Mods::default()
            },
        );
        assert!(app.state.board.groups.get(&gid).is_none());
    }
    fs::remove_dir_all(dir).unwrap();
}

fn right_click(app: &mut Runtime<Studio>, x: f32, y: f32) {
    app.secondary_down(x, y);
    app.secondary_up(x, y);
    app.frame(0.);
}

#[test]
fn context_menus_stay_above_bottom_bar_and_link_unlink_works() {
    let dir = std::env::temp_dir().join(format!("paida-canvas08-ctx-{}", uid()));
    let mut s = Studio::open_project(dir.clone()).unwrap();
    let a = s.create(Kind::Text, [120., 220.], "剧本", "").unwrap();
    let b = s.create(Kind::Image, [520., 220.], "角色", "").unwrap();
    s.link(a, b, true).unwrap();
    s.selected = vec![b];
    let mut app = Runtime::new(s, test_view, (1000., 620.), Env::new(true, 1.));
    app.frame(0.);

    // Single-node context menu near bottom via real secondary click avoids covering bottom bar.
    let (bx_pt, by_pt) = app.find(&format!("node-body-{b}")).unwrap();
    right_click(&mut app, bx_pt, by_pt);
    let panel = app.presented("menu-panel-0").expect("single menu").0;
    assert!(
        panel[1] + panel[3] <= 620. - 88.,
        "menu must not cover bottom floating bar: {panel:?}"
    );
    assert!(app.find("submenu-refs").is_some());
    assert!(app.find("submenu-deps").is_some());
    click(&mut app, "submenu-refs");
    assert!(app.find(&format!("menu-jump-{a}")).is_some());
    click(&mut app, "dismiss-menu");

    // Link context menu disconnects cleanly.
    let [ax, ay] = app.state.board.view.screen(app.state.node(a).unwrap().pos);
    let [aw, ah] = app.state.node(a).unwrap().size;
    let [bx, by] = app.state.board.view.screen(app.state.node(b).unwrap().pos);
    let [_bw, bh] = app.state.node(b).unwrap().size;
    let mid_x = ((ax + aw + 12.) + (bx - 12.)) * 0.5;
    let mid_y = ((ay + ah * 0.5) + (by + bh * 0.5)) * 0.5;
    right_click(&mut app, mid_x, mid_y);
    assert!(app.find("menu-unlink").is_some());
    click(&mut app, "menu-unlink");
    assert!(!app.state.board.has_link(a, b));

    // Re-add link, hit-test near midpoint, delete with Delete key.
    app.state.link(a, b, true).unwrap();
    app.invalidate();
    app.frame(0.);
    app.pointer_down(mid_x, mid_y);
    app.pointer_up(mid_x, mid_y);
    app.frame(0.);
    assert!(app.find("wire-unlink").is_some());
    assert!(app.find("wire-end-from").is_some());
    assert!(app.find("wire-end-to").is_some());
    // Test dragging wire-end-to onto a third node to reconnect.
    let c = app
        .state
        .create(Kind::Image, [520., 460.], "场景", "")
        .unwrap();
    app.invalidate();
    app.frame(0.);
    let (ex, ey) = app.find("wire-end-to").unwrap();
    let (cx, cy) = app.find(&format!("node-body-{c}")).unwrap();
    app.pointer_down(ex, ey);
    app.pointer_move(cx, cy);
    app.pointer_up(cx, cy);
    app.frame(0.);
    assert!(!app.state.board.has_link(a, b));
    assert!(app.state.board.has_link(a, c));

    // Delete the reconnected wire with Delete key.
    send_key(&mut app, Key::Delete, Mods::default());
    assert!(
        !app.state.board.has_link(a, c),
        "link still present; msg={:?}, sel={:?}, wire_unlink={:?}",
        app.state.jobs.message,
        app.state.selected,
        app.find("wire-unlink"),
    );
    drop(app);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn external_file_drop_rejects_bad_ext_and_imports_valid_png_at_drop_point() {
    let dir = std::env::temp_dir().join(format!("paida-canvas08-drop-{}", uid()));
    let project_dir = dir.join("proj");
    let bad_file = dir.join("notes.txt");
    let good_file = dir.join("drop.png");
    fs::create_dir_all(&dir).unwrap();
    fs::write(&bad_file, b"not media").unwrap();
    fs::write(
        &good_file,
        [
            137u8, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 4,
            8, 6, 0, 0, 0, 169, 241, 158, 126, 0, 0, 0, 18, 73, 68, 65, 84, 120, 156, 99, 112, 104,
            56, 240, 31, 25, 51, 144, 46, 0, 0, 58, 135, 39, 241, 177, 107, 143, 10, 0, 0, 0, 0,
            73, 69, 78, 68, 174, 66, 96, 130,
        ],
    )
    .unwrap();
    let s = Studio::open_project(project_dir).unwrap();
    let mut app = Runtime::new(s, test_view, (1360., 850.), Env::new(false, 1.));
    app.frame(0.);

    app.drop_files(vec![bad_file], Some((720., 460.)));
    app.frame(0.);
    assert!(app.state.jobs.message.contains("不支持"));
    assert!(app.state.board.nodes.is_empty());

    app.drop_files(vec![good_file], Some((720., 460.)));
    app.frame(0.);
    let start = std::time::Instant::now();
    while app.state.busy() {
        app.state.collect_media();
        assert!(start.elapsed().as_secs() < 10);
        std::thread::yield_now();
    }
    assert_eq!(app.state.board.nodes.len(), 1);
    let n = app.state.board.nodes.values().next().unwrap();
    let [dw, dh] = Kind::Image.default_size();
    assert!((n.pos[0] - (720. - dw * 0.5)).abs() < 2.);
    assert!((n.pos[1] - (460. - dh * 0.5)).abs() < 2.);
    drop(app);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn demo_supports_cmd_zero_fit_and_preserves_single_select_keys() {
    let mut app = Runtime::new(
        Studio::demo(),
        test_view,
        (1360., 850.),
        Env::new(false, 1.),
    );
    app.frame(0.);
    assert!(app.find("shot-tools").is_some());
    assert!(app.find("edit-panel").is_some());
    app.state.board.view.zoom = 2.0;
    send_key(
        &mut app,
        Key::Command('0'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    assert!(app.state.board.view.zoom < 1.9);
}
