//! Real Rune input sequences, not direct calls to action handlers.
use super::*;
use crate::canvas::AssetRole;
use rune::{MagnifyEvent, WheelEvent};
use std::time::{Duration, Instant};

type Ui = Runtime<Studio>;
const WINDOWS: &[(f32, f32)] = &[
    (840., 560.),
    (900., 600.),
    (932., 620.),
    (1110., 680.),
    (1370., 932.),
    (1440., 900.),
    (1920., 1080.),
];

fn run(size: (f32, f32), night: bool, case: impl FnOnce(&mut Ui)) {
    let root = std::env::temp_dir().join(format!("paida-interaction-{}", uid()));
    let mut ui = Ui::new(
        Studio::home(root.clone()),
        key_view,
        size,
        Env::new(night, 1.),
    );
    step(&mut ui);
    case(&mut ui);
    assert_eq!(ui.state.session.jobs.receipts().count(), 0);
    drop(ui);
    if root.exists() {
        std::fs::remove_dir_all(root).unwrap();
    }
}
fn click(ui: &mut Ui, id: &str) {
    step(ui);
    let (x, y) = ui
        .find(id)
        .unwrap_or_else(|| panic!("missing {id} at {:?}", ui.state.shell.work.stage));
    ui.pointer_move(x, y);
    ui.pointer_down(x, y);
    ui.pointer_up(x, y);
    step(ui);
    let start = Instant::now();
    while ui.state.project_transition_pending() {
        ui.state.poll_project_transition();
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::yield_now();
    }
    step(ui);
}
fn rect(ui: &Ui, k: &str) -> [f32; 4] {
    ui.presented(k)
        .unwrap_or_else(|| panic!("missing rectangle {k}"))
        .0
}
fn within(ui: &Ui, keys: &[&str], (w, h): (f32, f32)) {
    for name in keys {
        let [x, y, width, height] = rect(ui, name);
        assert!(
            x >= 0.
                && y >= 44.
                && width > 0.
                && height > 0.
                && x + width <= w + 0.5
                && y + height <= h + 0.5,
            "{name} outside {w}×{h} at {x} {y} {width} {height}"
        );
    }
}
fn separate(ui: &Ui, a: &str, b: &str) {
    let [x, y, w, h] = rect(ui, a);
    let [u, v, i, j] = rect(ui, b);
    assert!(
        x + w <= u || u + i <= x || y + h <= v || v + j <= y,
        "overlap {a} and {b} {:?} {:?}",
        rect(ui, a),
        rect(ui, b)
    );
}
fn drag(ui: &mut Ui, id: &str, dx: f32, dy: f32) {
    let (x, y) = ui
        .find(id)
        .unwrap_or_else(|| panic!("missing drag target {id}"));
    ui.pointer_move(x, y);
    ui.pointer_down(x, y);
    ui.pointer_move(x + dx * 0.4, y + dy * 0.4);
    step(ui);
    ui.pointer_move(x + dx, y + dy);
    step(ui);
    ui.pointer_up(x + dx, y + dy);
    step(ui);
}
fn open_current_in_studio(ui: &mut Ui) {
    let path = ui.state.session.root.clone();
    let nodes = ui.state.board.nodes.clone();
    assert!(ui.find("join-screen").is_none());
    click(ui, "fixed-home");
    click(ui, "nav-studio");
    // The recent project tile sits below the fold in shorter windows.
    ui.wheel_event(WheelEvent::new(0., -170.).at(390., 117.));
    step(ui);
    for _ in 0..3 {
        ui.frame(0.25);
    }
    click(ui, "latest-drama");
    assert_eq!(ui.state.session.root, path);
    assert_eq!(ui.state.board.nodes, nodes);
    assert_eq!(ui.state.shell.work.stage, Stage::Script);
    assert!(ui.find("production-rail").is_some());
}

fn blank(ui: &mut Ui) {
    click(ui, "nav-studio");
    click(ui, "intake-2");
    click(ui, "open-drama");
    assert_eq!(ui.state.shell.work.stage, Stage::Assets);
    assert!(ui.state.board.nodes.is_empty());
}
#[test]
fn drama_is_a_distinct_workspace_and_keeps_its_own_navigation() {
    for &size in WINDOWS {
        for dark in [true, false] {
            run(size, dark, |ui| {
                blank(ui);
                within(
                    ui,
                    &[
                        "production-views",
                        "production-welcome",
                        "stage-1",
                        "stage-2",
                        "production-step-6",
                        "production-dock",
                        "agent-on",
                        "production-library",
                        "production-start-0",
                        "production-start-1",
                        "production-add",
                        "view-controls",
                    ],
                    size,
                );
                separate(ui, "production-views", "tasks-menu");
                separate(ui, "production-dock", "view-controls");
                separate(ui, "production-dock", "agent-on");
                separate(ui, "production-step-6", "production-dock");
                assert!(ui.find("canvas-tools").is_none() && ui.find("join-screen").is_none());
                click(ui, "production-library");
                within(
                    ui,
                    &[
                        "production-drawer",
                        "production-search",
                        "production-tab-0",
                        "production-tab-1",
                        "production-grid",
                        "production-hide",
                        "production-step-6",
                    ],
                    size,
                );
                separate(ui, "production-drawer", "view-controls");
                separate(ui, "production-drawer", "production-start-0");
                separate(ui, "production-dock", "production-step-6");
                click(ui, "production-tab-1");
                within(ui, &["library-folder-empty", "library-folder-pick"], size);
                click(ui, "production-tab-0");
                click(ui, "production-hide");
                click(ui, "production-list");
                assert!(ui.find("surface").is_none());
                assert_eq!(rect(ui, "production-catalog"), [0., 0., size.0, size.1]);
                within(
                    ui,
                    &[
                        "catalog-shots",
                        "catalog-find",
                        "catalog-add",
                        "catalog-board",
                        "catalog-script",
                        "production-empty-list",
                    ],
                    size,
                );
                click(ui, "catalog-board");
                click(ui, "production-switch");
                within(
                    ui,
                    &[
                        "production-canvas-0",
                        "production-canvas-new",
                        "production-canvas-search",
                        "canvas-more-0",
                    ],
                    size,
                );
                assert!(ui.find("production-choice-1").is_none());
                click(ui, "production-canvas-0");
                assert_eq!(ui.state.shell.work.stage, Stage::Assets);
                assert!(ui.find("production-rail").is_some());
                open_current_in_studio(ui);
                click(ui, "stage-1");
                assert_eq!(ui.state.shell.work.stage, Stage::Assets);
                assert!(
                    ui.find("production-canvas").is_some() && ui.find("project-assets").is_none()
                );
            });
        }
    }
}
#[test]
fn assets_use_the_original_ids_and_role_changes_are_real_edits() {
    run((1370., 932.), true, |ui| {
        blank(ui);
        let path = ui.state.root.clone();
        click(ui, "start-asset-0-1");
        assert_eq!(ui.state.node(1).unwrap().role(), AssetRole::Character);
        assert!(!ui.state.node(1).unwrap().prompt.is_empty());
        click(ui, "production-add");
        click(ui, "production-choice-3");
        assert_eq!(ui.state.node(2).unwrap().role(), AssetRole::Scene);
        click(ui, "production-list");
        click(ui, "production-type-1");
        assert!(ui.find("production-asset-1").is_some() && ui.find("production-asset-2").is_none());
        click(ui, "production-type-0");
        click(ui, "catalog-find");
        click(ui, "production-search");
        ui.ime(Ime::Commit("场景".into()));
        step(ui);
        assert!(ui.find("production-asset-1").is_none() && ui.find("production-asset-2").is_some());
        key(ui, Key::Backspace);
        assert_eq!(ui.state.board.nodes.len(), 2);
        key(ui, Key::Escape);
        assert_eq!(ui.state.shell.work.stage, Stage::AssetList);
        click(ui, "production-asset-menu-1");
        click(ui, "production-choice-3");
        assert_eq!(ui.state.node(1).unwrap().role(), AssetRole::Prop);
        ui.state.undo();
        step(ui);
        assert_eq!(ui.state.node(1).unwrap().role(), AssetRole::Character);
        ui.state.redo();
        step(ui);
        assert_eq!(ui.state.node(1).unwrap().role(), AssetRole::Prop);
        click(ui, "production-asset-1");
        assert_eq!(ui.state.shell.work.stage, Stage::Assets);
        assert_eq!(ui.state.session.selected, vec![1]);
        click(ui, "production-library");
        drag(ui, "production-resize", 66., 0.);
        assert_eq!(rect(ui, "production-drawer")[2], 406.);
        click(ui, "production-grid");
        click(ui, "production-filter-1");
        click(ui, "production-choice-2");
        assert!(ui.find("production-asset-2").is_some() && ui.find("production-asset-1").is_none());
        click(ui, "production-asset-2");
        assert_eq!(ui.state.session.selected, vec![2]);
        click(ui, "stage-0");
        click(ui, "stage-1");
        assert_eq!(ui.state.shell.work.stage, Stage::Assets);
        click(ui, "production-list");
        click(ui, "catalog-shots");
        click(ui, "stage-1");
        assert_eq!(ui.state.shell.work.stage, Stage::AssetList);
        assert_eq!(ui.state.root, path);
        assert_eq!(ui.state.board.nodes.len(), 2);
        ui.state.flush().unwrap();
        let reloaded = ui
            .state
            .session
            .storage
            .project
            .as_ref()
            .unwrap()
            .load()
            .unwrap()
            .unwrap();
        assert_eq!(reloaded.get(1).unwrap().role(), AssetRole::Prop);
        assert_eq!(reloaded.get(2).unwrap().role(), AssetRole::Scene);
    });
}
#[test]
fn assistant_floats_moves_and_resizes_without_reflow_or_event_leaks() {
    for &size in WINDOWS {
        run(size, size.0 > 932., |ui| {
            click(ui, "new-canvas");
            let cards = rect(ui, "start-0");
            let screen = rect(ui, "surface");
            let view = ui.state.board.view;
            let rev = ui.state.session.revision;
            click(ui, "agent-on");
            assert_eq!(rect(ui, "surface"), screen);
            assert_eq!(rect(ui, "start-0"), cards);
            within(
                ui,
                &[
                    "assistant",
                    "agent-splitter",
                    "agent-east",
                    "agent-north",
                    "agent-south",
                    "agent-move",
                    "director-input",
                    "director-send",
                    "agent-close",
                ],
                size,
            );
            let original = rect(ui, "assistant");
            assert_eq!(original[2], 400.);
            assert!(original[3] <= 640.);
            assert!(ui.find("list-conversations").is_none());
            let [x, y, _, _] = rect(ui, "director-empty");
            ui.pointer_down(x + 6., y + 6.);
            ui.pointer_up(x + 6., y + 6.);
            step(ui);
            assert!(!ui.state.shell.home_visible);
            drag(ui, "agent-move", -96., -32.);
            let moved = rect(ui, "assistant");
            assert_eq!(moved[0], original[0] - 96.);
            drag(ui, "agent-splitter", -40., 0.);
            let wider = rect(ui, "assistant");
            assert_eq!(wider[2], 440.);
            assert_eq!(wider[0] + wider[2], moved[0] + moved[2]);
            drag(ui, "agent-east", 24., 0.);
            assert_eq!(rect(ui, "assistant")[2], 464.);
            drag(ui, "agent-south", 0., -30.);
            assert_eq!(rect(ui, "assistant")[3], original[3] - 30.);
            drag(ui, "agent-north", 0., 20.);
            let [x, y, w, h] = rect(ui, "assistant");
            assert_eq!(h, original[3] - 50.);
            let anchor = (x + w / 2., y + h / 2.);
            ui.wheel_event(WheelEvent::new(0., -115.).at(anchor.0, anchor.1));
            ui.magnify_event(MagnifyEvent::new(0.3).at(anchor.0, anchor.1));
            ui.secondary_down(anchor.0, anchor.1);
            ui.pointer_move(anchor.0 - 68., anchor.1 + 17.);
            ui.secondary_up(anchor.0 - 68., anchor.1 + 17.);
            step(ui);
            assert!(ui.find("canvas-popover").is_none());
            assert_eq!(ui.state.board.view, view);
            assert_eq!(ui.state.session.revision, rev);
            assert_eq!(rect(ui, "start-0"), cards);
            click(ui, "agent-close");
            assert_eq!(rect(ui, "start-0"), cards);
            click(ui, "agent-on");
            assert_eq!(rect(ui, "assistant"), [x, y, w, h]);
            click(ui, "agent-more");
            click(ui, "agent-width");
            assert_eq!(rect(ui, "assistant"), original);
            ui.set_viewport((840., 560.), 1.);
            // Rune presents the preceding scene before committing a native resize.
            for _ in 0..3 {
                ui.frame(1. / 60.);
            }
            step(ui);
            assert_eq!(rect(ui, "surface"), [0., 0., 840., 560.]);
            within(
                ui,
                &[
                    "assistant",
                    "agent-close",
                    "director-input",
                    "agent-splitter",
                ],
                (840., 560.),
            );
            ui.pointer_move(170., 202.);
            ui.wheel_event(
                WheelEvent::new(0., -92.)
                    .at(170., 202.)
                    .phase(rune::GesturePhase::Began),
            );
            ui.frame(0.);

            assert_ne!(ui.state.board.view, view);
            assert_eq!(ui.state.board.view.zoom, view.zoom);
        });
    }
}
#[test]
fn director_draft_and_refs_stay_isolated_from_canvas_view_selection_and_project() {
    run((1370., 932.), false, |ui| {
        blank(ui);
        click(ui, "start-asset-1-0");
        click(ui, "agent-on");
        click(ui, "agent-prefs");
        click(ui, "agent-options");
        click(ui, "director-input");
        ui.ime(Ime::Commit("草稿🚃".into()));
        step(ui);
        let refs = ui.state.shell.work.refs.clone();
        assert_eq!(refs, vec![1]);
        let view = ui.state.board.view;
        let selected = ui.state.session.selected.clone();
        let root = ui.state.root.clone();
        assert_eq!(ui.state.root, root);
        assert_eq!(ui.state.shell.work.stage, Stage::Assets);
        assert!(!ui.state.shell.home_visible);
        assert_eq!(ui.state.board.view, view);
        assert_eq!(ui.state.session.selected, selected);
        click(ui, "agent-close");
        click(ui, "agent-on");
        assert_eq!(ui.state.shell.work.message.text, "草稿🚃");
        assert_eq!(ui.state.shell.work.refs, refs);
        assert_eq!(ui.state.board.nodes.len(), 1);
    });
}

#[test]
fn drama_context_click_drag_and_double_click_keep_distinct_intents() {
    for &size in &[(840., 560.), (1370., 932.)] {
        run(size, true, |ui| {
            blank(ui);
            let (x, y) = (size.0 - 40., size.1 - 140.);
            let before = ui.state.board.view;
            ui.secondary_down(x, y);
            ui.pointer_move(x - 42., y - 17.);
            ui.secondary_up(x - 42., y - 17.);
            step(ui);
            let eye = ui.state.board.view;
            assert!(ui.find("canvas-popover").is_none());
            assert_eq!(eye.offset, [before.offset[0] - 42., before.offset[1] - 17.]);
            ui.secondary_down(x, y);
            ui.secondary_up(x, y);
            step(ui);
            assert!(ui.find("submenu-create").is_some());
            assert!(ui.find("drama-create-character").is_none());
            click(ui, "submenu-create");
            within(
                ui,
                &["drama-create-scene", "drama-create-prop", "create-video"],
                size,
            );
            click(ui, "drama-create-character");
            assert!(ui.find("canvas-popover").is_none());
            let n = ui.state.node(1).unwrap();
            assert_eq!(n.role(), AssetRole::Character);
            let origin = eye.screen([n.pos[0] + n.size[0] / 2., n.pos[1] + n.size[1] / 2.]);
            assert!((origin[0] - x).abs() < 1. && (origin[1] - y).abs() < 1.);
            let p = n.pos;
            let (a, b) = (x - 35., y - 48.);
            ui.secondary_down(a, b);
            ui.pointer_move(a - 72., b - 64.);
            ui.secondary_up(a - 72., b - 64.);
            step(ui);
            assert_eq!(ui.state.node(1).unwrap().pos, p);
            assert_eq!(ui.state.session.selected, vec![1]);
            assert!(ui.find("canvas-popover").is_none());
            for _ in 0..2 {
                ui.pointer_down(191., 208.);
                ui.pointer_up(191., 208.);
                step(ui);
            }
            assert!(ui.find("submenu-create").is_none());
            click(ui, "drama-create-scene");
            assert_eq!(ui.state.node(2).unwrap().role(), AssetRole::Scene);
            click(ui, "production-library");
            let before = ui.state.board.view;
            ui.wheel_event(
                WheelEvent::new(0., -83.)
                    .at(185., 340.)
                    .phase(rune::GesturePhase::Began),
            );
            ui.frame(0.);
            assert_eq!(before, ui.state.board.view);
            ui.secondary_down(168., 335.);
            ui.pointer_move(150., 399.);
            ui.secondary_up(150., 399.);
            step(ui);
            assert_eq!(before, ui.state.board.view);
            assert!(ui.find("canvas-popover").is_none());
        });
    }
}

#[test]
fn panels_are_local_to_a_tab_and_lookups_stay_inside_the_current_production() {
    run((1370., 932.), true, |ui| {
        blank(ui);
        let first = ui.state.root.clone();
        click(ui, "start-asset-1-2");
        click(ui, "production-library");
        click(ui, "agent-on");
        drag(ui, "agent-move", -200., -65.);
        let moved = rect(ui, "assistant");
        click(ui, "agent-prefs");
        click(ui, "agent-options");
        click(ui, "director-input");
        ui.ime(Ime::Commit("雨天".into()));
        step(ui);
        click(ui, "tab-create");
        assert!(ui.find("empty-canvas").is_some());
        assert!(ui.find("assistant").is_none());
        click(ui, "add-image");
        let ordinary = ui.state.root.clone();
        click(ui, "fixed-home");
        blank(ui);
        assert_ne!(ui.state.root, first);
        assert_ne!(ui.state.root, ordinary);
        click(ui, "start-asset-0-0");
        click(ui, "production-list");
        click(ui, "production-type-2");
        assert!(
            ui.find("production-asset-1").is_none(),
            "must not show assets from another project"
        );
        ui.state.begin_open(first.clone()).unwrap();
        let start = Instant::now();
        while ui.state.project_transition_pending() {
            ui.state.poll_project_transition();
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::yield_now();
        }
        step(ui);
        assert_eq!(ui.state.root, first);
        assert_eq!(ui.state.shell.work.stage, Stage::Assets);
        assert_eq!(rect(ui, "assistant"), moved);
        assert_eq!(ui.state.shell.work.message.text, "雨天");
        assert_eq!(ui.state.shell.work.refs, vec![1]);
        assert!(ui.find("production-drawer").is_some());
        assert_eq!(ui.state.node(1).unwrap().role(), AssetRole::Scene);
    });
}

#[test]
fn director_panel_popovers_close_cleanly_on_escape_and_outside_click() {
    run((932., 620.), true, |ui| {
        blank(ui);
        click(ui, "agent-on");
        click(ui, "agent-skill");
        assert!(ui.find("director-skills").is_some());
        key(ui, Key::Escape);
        assert!(ui.find("director-skills").is_none());
        click(ui, "agent-prefs");
        assert!(ui.find("director-prefs").is_some());
        key(ui, Key::Escape);
        assert!(ui.find("director-prefs").is_none());
        key(ui, Key::Escape);
        assert!(ui.find("assistant").is_none());
        assert!(ui.find("production-library").is_some());
    });
}

#[test]
fn drama_navigation_survives_home_list_and_project_tabs() {
    run((1370., 932.), false, |ui| {
        click(ui, "new-canvas");
        let ordinary = ui.state.root.clone();
        click(ui, "fixed-home");
        blank(ui);
        assert_ne!(ordinary, ui.state.root);
        open_current_in_studio(ui);
        click(ui, "stage-2");
        click(ui, "add-shot");
        assert_eq!(ui.state.shell.work.stage, Stage::Assets);
        assert!(ui.find("production-library").is_some());
        let root = ui.state.root.clone();
        click(ui, "production-list");
        click(ui, "project-home");
        click(ui, "nav-studio");
        click(ui, "latest-drama");
        click(ui, "stage-1");
        assert_eq!(ui.state.root, root);
        assert_eq!(ui.state.shell.work.stage, Stage::AssetList);
        click(ui, "production-canvas");
        click(ui, "stage-3");
        key(ui, Key::Escape);
        assert_eq!(ui.state.shell.work.stage, Stage::Assets);
        click(ui, "production-switch");
        click(ui, "production-canvas-0");
        assert_eq!(ui.state.shell.work.stage, Stage::Assets);
        assert!(ui.state.shell.production_views.contains_key(&root));
        assert_eq!(ui.state.board.nodes.len(), 1);
        click(ui, "project-tab-0");
        assert_eq!(ui.state.root, ordinary);
        assert_eq!(ui.state.shell.work.stage, Stage::Canvas);
        assert!(ui.state.board.nodes.is_empty());
        click(ui, "project-tab-1");
        assert_eq!(ui.state.root, root);
        assert_eq!(ui.state.board.nodes.len(), 1);
        assert!(ui.find("production-rail").is_some());
    });
}

#[test]
fn unplayed_filter_tracks_the_current_take_and_regular_filters_are_separate() {
    run((1370., 932.), false, |ui| {
        use crate::video::{Clip, Target};
        click(ui, "new-canvas");
        click(ui, "open-assets");
        click(ui, "asset-filter-3");
        click(ui, "fixed-home");
        blank(ui);
        let v = ui
            .state
            .session
            .create(Kind::Video, [90., 200.], "测试视频", "")
            .unwrap();
        ui.state
            .session
            .create(Kind::Text, [400., 200.], "文本", "")
            .unwrap();
        for id in [1, 2] {
            ui.state.session.board.receive(
                v,
                Clip::new(id, format!("test-{id}.mp4").into(), [640, 360], 1.),
            );
        }
        click(ui, "production-library");
        click(ui, "production-unplayed");
        assert!(ui.find("production-asset-1").is_some() && ui.find("production-asset-2").is_none());
        ui.state
            .shell
            .work
            .viewed
            .insert(Target { node: v, take: 1 });
        step(ui);
        assert!(ui.find("production-asset-1").is_none());
        ui.state
            .session
            .board
            .nodes
            .get_mut(&v)
            .unwrap()
            .roll
            .choose(2);
        step(ui);
        assert!(ui.find("production-asset-1").is_some());
        click(ui, "production-tab-1");
        assert_eq!(ui.state.shell.active_shelf().active_filter_index(), 0);
        click(ui, "project-tab-0");
        if ui.find("project-assets").is_none() {
            click(ui, "open-assets");
        }
        assert_eq!(ui.state.shell.active_shelf().filter_summary(), "文本");
    });
}

#[test]
fn long_asset_prompts_scroll_inside_the_panel_with_two_complete_lines() {
    for &size in WINDOWS {
        run(size, size.0 < 1100., |ui| {
            blank(ui);
            click(ui, "start-asset-0-1");
            let field = rect(ui, "node-prompt-scroll-1");
            let lines = field[3] / metrics::MEDIA_PROMPT_LINE;
            assert!(
                lines >= 2. && (lines - lines.round()).abs() < 0.01,
                "expected at least two whole lines at {size:?}, got {field:?}"
            );
            separate(ui, "node-reference-strip", "node-prompt-scroll-1");
            separate(ui, "node-prompt-scroll-1", "generate");
            separate(ui, "edit-panel", "production-dock");
            separate(ui, "edit-panel", "node-body-1");
            let selection = ui.state.session.selected.clone();
            let eye = ui.state.board.view;
            ui.pointer_down(field[0] + 12., field[1] + 15.);
            ui.pointer_up(field[0] + 12., field[1] + 15.);
            ui.ime(Ime::Commit("雨天的车站。".repeat(45)));
            step(ui);
            assert_eq!(ui.state.session.selected, selection);
            assert_eq!(ui.state.board.view, eye);
            assert!(ui.state.draft.input.text.contains("雨天的车站。"));
            assert!(rect(ui, "node-prompt")[3] > field[3]);
            separate(ui, "node-prompt-scroll-1", "generate");
        });
    }
}

mod canvas;
mod canvases;
mod inspector;
mod media;
mod stage_lifecycle;
mod story;
