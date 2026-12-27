use paida::{
    project::{Project, uid},
    studio::{Studio, view},
};
use paida_service::{
    Access,
    dispatch::{self, Request},
};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::json;
use std::fs;

#[test]
fn a_real_project_starts_empty_and_an_edit_is_visible_to_a_read_only_tool() {
    let dir = std::env::temp_dir().join(format!("拍嗒工作台-{}", uid()));
    {
        let state = Studio::open_project(dir.clone()).unwrap();
        assert!(
            state.board.nodes.is_empty(),
            "a production project must not include review fixtures"
        );
        assert!(
            Project::exists_at(&dir),
            "even a blank project can be reopened"
        );
        assert!(!dir.join("samples").exists());
        let mut app = Runtime::new(state, view, (1370., 932.), Env::new(false, 1.));
        app.frame(0.);
        let (x, y) = app.find("add-text").expect("real toolbar action");
        app.pointer_down(x, y);
        app.pointer_up(x, y);
        app.frame(0.);
        let read = Request::parse(Access::default(), "canvas_state", json!({})).unwrap();
        let state = dispatch::execute(&mut app.state.session, read).unwrap();
        assert_eq!(state["total"], 1);
        assert_eq!(state["nodes"][0]["kind"], "text");
        assert_eq!(state["selected"], json!([1]));
        assert_eq!(state["undo"], true);
        app.state.flush().unwrap();
    }
    let reopened = Studio::open_project(dir.clone()).unwrap();
    assert_eq!(reopened.board.nodes.len(), 1);
    assert!(reopened.selected.is_empty());
    drop(reopened);
    fs::remove_dir_all(dir).unwrap();
}

fn click(app: &mut Runtime<Studio>, key: &str) {
    let (x, y) = app.find(key).unwrap_or_else(|| panic!("missing {key}"));
    app.pointer_down(x, y);
    app.pointer_up(x, y);
    app.frame(0.);
    if matches!(key, "new-canvas" | "close-project") {
        assert!(app.state.project_transition_pending());
        let began = std::time::Instant::now();
        while app.state.project_transition_pending() {
            app.state.poll_project_transition();
            assert!(began.elapsed().as_secs() < 10, "project switch timed out");
            std::thread::yield_now();
        }
        app.invalidate();
    }
    app.frame(0.);
}

#[test]
fn home_creates_real_projects_without_overwriting_a_directory_or_leaking_a_grant() {
    let root = std::env::temp_dir().join(format!("拍嗒目录-{}", uid()));
    let occupied = root.join("未命名项目");
    fs::create_dir_all(&occupied).unwrap();
    let mut app = Runtime::new(
        Studio::home(root.clone()),
        view,
        (980., 688.),
        Env::new(true, 1.),
    );
    app.frame(0.);
    assert!(app.find("mcp-menu").is_none());
    assert!(app.find("surface").is_none());
    click(&mut app, "new-canvas");
    assert!(app.find("empty-canvas").is_some());
    click(&mut app, "add-image");
    let first = app.state.root.clone();
    assert_ne!(first, occupied);
    assert!(app.find("empty-canvas").is_none());
    click(&mut app, "fixed-home");
    click(&mut app, "current-project");
    assert_eq!(app.state.board.nodes.len(), 1);
    click(&mut app, "mcp-menu");
    click(&mut app, "mcp-right-0");
    click(&mut app, "mcp-close");
    click(&mut app, "fixed-home");
    click(&mut app, "new-canvas");
    assert!(app.state.board.nodes.is_empty());
    assert_ne!(first, app.state.root);
    assert!(Studio::open_project(first.clone()).is_err());
    drop(app);
    let original = Studio::open_project(first).unwrap();
    assert_eq!(original.board.nodes.len(), 1);
    assert!(occupied.read_dir().unwrap().next().is_none());
    drop(original);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_smallest_window_keeps_prompt_and_generation_controls_reachable() {
    let root = std::env::temp_dir().join(format!("拍嗒小窗口-{}", uid()));
    for daylight in [true, false] {
        let mut app = Runtime::new(
            Studio::open_project(root.join(daylight.to_string())).unwrap(),
            view,
            (840., 560.),
            Env::new(!daylight, 1.),
        );
        app.frame(0.);
        click(&mut app, "add-video");
        for id in [
            "edit-panel",
            "generate",
            "shot-tools",
            "add-ref",
            "node-prompt",
            "canvas-tools",
            "view-controls",
            "mcp-menu",
        ] {
            let [x, y, w, h] = app
                .presented(id)
                .unwrap_or_else(|| panic!("missing {id}"))
                .0;
            assert!(
                x >= 0. && y >= 44. && x + w <= 840. && y + h <= 560.,
                "{id} at {x} {y} {w} {h}"
            );
        }
        click(&mut app, "open-assets");
        assert!(app.find("project-assets").is_some());
        let [left, top, width, height] = app.presented("view-controls").unwrap().0;
        for id in ["pick-provider", "generate", "edit-panel", "canvas-tools"] {
            let [x, y, w, h] = app.presented(id).unwrap().0;
            assert!(
                left + width <= x || x + w <= left || top + height <= y || y + h <= top,
                "overlap between view-controls and {id}"
            );
        }
        let [left, top, width, height] = app.presented("agent-on").unwrap().0;
        for id in ["pick-provider", "generate", "edit-panel"] {
            let [x, y, w, h] = app.presented(id).unwrap().0;
            assert!(
                left + width <= x || x + w <= left || top + height <= y || y + h <= top,
                "director covers {id}"
            );
        }
        // A blank card and a card with no model cannot submit. Neither opens an approval dialog.
        click(&mut app, "generate");
        assert!(app.find("generation-options").is_none());
        assert_eq!(app.state.selected, vec![1]);
        assert!(app.find("node-prompt").is_some());
        assert!(!app.state.busy());
        click(&mut app, "node-prompt");
        app.key(KeyEvent {
            key: Key::Text("画面轻轻前推".into()),
            mods: Mods::default(),
        });
        app.frame(0.);
        click(&mut app, "generate");
        assert!(app.find("generation-options").is_none());
        assert_eq!(app.state.jobs.receipts().count(), 0);
        assert!(app.find("node-prompt").is_some());
        assert!(!app.state.busy());
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn failed_open_does_not_swap_the_board_or_create_a_project_in_an_arbitrary_directory() {
    let root = std::env::temp_dir().join(format!("拍嗒切换-{}", uid()));
    let mut state = Studio::open_project(root.join("第一个项目")).unwrap();
    let live = state.root.clone();
    let revision = state.revision;
    let missing = root.join("离线硬盘").join("找不到的项目");
    state.begin_open(missing.clone()).unwrap();
    assert!(state.project_transition_pending());
    assert!(state.begin_open(root.join("重复点击")).is_err());
    let start = std::time::Instant::now();
    while state.project_transition_pending() {
        state.poll_project_transition();
        assert!(start.elapsed().as_secs() < 10);
        std::thread::yield_now();
    }
    assert_eq!(state.root, live);
    assert_eq!(state.revision, revision);
    assert!(!missing.exists());
    assert!(!state.jobs.message.is_empty());
    drop(state);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn fit_keeps_titles_and_tools_clear_of_the_header_and_open_asset_shelf() {
    let dir = std::env::temp_dir().join(format!("拍嗒视野-{}", uid()));
    let mut state = Studio::open_project(dir.clone()).unwrap();
    for (x, y) in [(150., 125.), (150., 446.), (624., 246.)] {
        state
            .create(paida::canvas::Kind::Image, [x, y], "角色", "")
            .unwrap();
    }
    let mut app = Runtime::new(state, view, (1360., 850.), Env::new(true, 1.));
    app.frame(0.);
    for (action, left) in [("fit", 72.), ("open-assets", 392.)] {
        if action != "fit" {
            click(&mut app, action);
        }
        click(&mut app, "zoom-reset");
        click(&mut app, "zoom-all");
        for id in 1..=3 {
            let [x, y, _, _] = app.presented(&format!("handle-{id}")).unwrap().0;
            assert!(
                x >= left && y >= 97.,
                "{action}: title {id} covered at {x}x{y}"
            );
        }
    }
    drop(app);
    fs::remove_dir_all(dir).unwrap();
}
