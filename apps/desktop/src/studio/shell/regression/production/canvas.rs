//! Narrow-window, director dock, color label and connection interactions.
use super::*;

fn history_key(ui: &mut Ui, redo: bool) {
    ui.key(KeyEvent {
        key: Key::Command('z'),
        mods: Mods {
            cmd: true,
            shift: redo,
            ..Mods::default()
        },
    });
    step(ui);
}

#[test]
fn pinned_director_reflows_the_editor_and_remembers_each_placement() {
    for &size in WINDOWS {
        run(size, size.0 > 932., |ui| {
            click(ui, "new-canvas");
            click(ui, "agent-on");
            drag(ui, "agent-move", -60., -12.);
            click(ui, "director-input");
            ui.ime(Ime::Commit("保留草稿".to_owned()));
            step(ui);
            let floating = rect(ui, "assistant");
            let view = ui.state.board.view;
            let revision = ui.state.session.revision;
            click(ui, "agent-dock");
            let panel = rect(ui, "assistant");
            assert_eq!(panel[1], metrics::TITLE_BAR + space::SM);
            assert_eq!(panel[1] + panel[3], size.1 - space::SM);
            assert!(panel[2] >= metrics::DIRECTOR_MIN[0]);
            assert!(ui.find("agent-move").is_none());
            for key in ["agent-north", "agent-south", "agent-east"] {
                assert!(ui.find(key).is_none());
            }
            for key in [
                "surface",
                "tasks-menu",
                "service-settings",
                "tasks-menu",
                "mcp-menu",
                "preferences",
            ] {
                separate(ui, "assistant", key);
            }
            assert!(ui.find("join-screen").is_none());
            separate(ui, "canvas-heading", "tasks-menu");
            separate(ui, "agent-dock", "agent-more");
            within(
                ui,
                &[
                    "assistant",
                    "agent-dock",
                    "agent-close",
                    "agent-splitter",
                    "director-input",
                ],
                size,
            );
            assert_eq!(ui.state.director_draft_text(), "保留草稿");
            drag(ui, "agent-splitter", -32., 0.);
            let widened = rect(ui, "assistant");
            assert!(widened[2] >= panel[2]);
            if size.0 >= 1110. {
                assert_eq!(widened[2], panel[2] + 32.);
            }
            assert_eq!(widened[0] + widened[2], panel[0] + panel[2]);
            click(ui, "agent-close");
            assert_eq!(rect(ui, "surface")[2], size.0);
            click(ui, "agent-on");
            assert_eq!(rect(ui, "assistant"), widened);
            click(ui, "agent-dock");
            assert_eq!(rect(ui, "assistant"), floating);
            assert_eq!(ui.state.director_draft_text(), "保留草稿");
            assert_eq!(ui.state.board.view, view);
            assert_eq!(ui.state.session.revision, revision);
        });
    }
}

#[test]
fn regular_canvas_tools_do_not_enter_the_drama_workspace() {
    for size in [(840., 560.), (1370., 932.)] {
        run(size, true, |ui| {
            click(ui, "new-canvas");
            let project = ui.state.session.root.clone();
            assert!(ui.find("join-screen").is_none());
            click(ui, "add-video");
            separate(ui, "canvas-heading", "tasks-menu");
            click(ui, "project-actions");
            assert!(ui.find("project-save").is_some());
            assert!(ui.find("join-screen").is_none());
            key(ui, Key::Escape);
            click(ui, "timeline");
            assert!(ui.find("cut-desk").is_some());
            assert!(ui.find("production-rail").is_none());
            click(ui, "shot-mode");
            assert!(ui.find("shots-desk").is_some());
            assert!(ui.find("production-rail").is_none());
            click(ui, "return-canvas");
            assert!(ui.find("canvas-tools").is_some());
            click(ui, "add-sound");
            assert!(ui.find("manuscript").is_some());
            assert!(ui.find("production-rail").is_none());
            click(ui, "return-canvas");
            assert_eq!(ui.state.shell.work.stage, Stage::Canvas);
            assert!(!ui.state.shell.production_views.contains_key(&project));
            assert!(ui.find("join-screen").is_none());
            let prior = ui.state.board.nodes.clone();
            click(ui, "fixed-home");
            blank(ui);
            assert_eq!(ui.state.shell.work.stage, Stage::Assets);
            assert_ne!(ui.state.session.root, project);
            assert_eq!(ui.state.recent_indices(true).count(), 1);
            assert_eq!(ui.state.recent_indices(false).count(), 1);
            click(ui, "project-tab-0");
            assert_eq!(ui.state.session.root, project);
            assert_eq!(ui.state.board.nodes, prior);
            assert_eq!(ui.state.shell.work.stage, Stage::Canvas);
        });
    }
}

#[test]
fn new_canvas_left_drag_selects_and_the_hand_tool_is_explicit() {
    run((1370., 932.), true, |ui| {
        click(ui, "new-canvas");
        click(ui, "add-text");
        assert!(ui.state.editor.select_tool);
        let original = ui.state.board.view;
        let before = ui.state.board.nodes.clone();
        let revision = ui.state.session.revision;
        ui.pointer_down(150., 154.);
        ui.pointer_move(151., 155.);
        step(ui);
        assert!(ui.find("canvas-marquee").is_none());
        ui.pointer_up(151., 155.);
        step(ui);
        assert!(ui.state.selected.is_empty());

        let [x, y, w, h] = rect(ui, "node-body-1");
        ui.pointer_down(142., 140.);
        ui.pointer_move(x + w * 0.25, y + h * 0.25);
        step(ui);
        assert!(ui.find("canvas-marquee").is_some());
        ui.pointer_up(x + w * 0.25, y + h * 0.25);
        step(ui);
        assert_eq!(ui.state.selected, vec![1]);
        assert!(ui.find("edit-panel").is_some());
        assert_eq!(ui.state.board.view, original);
        assert_eq!(ui.state.session.revision, revision);
        assert_eq!(ui.state.board.nodes, before);

        key(ui, Key::Text("h".into()));
        assert!(!ui.state.editor.select_tool);
        ui.pointer_down(180., 160.);
        ui.pointer_move(213., 174.);
        step(ui);
        assert!(ui.find("canvas-marquee").is_none());
        ui.pointer_up(213., 174.);
        step(ui);
        let [dx, dy] = original.offset;
        assert_eq!(ui.state.board.view.offset, [dx + 33., dy + 14.]);
        assert_eq!(ui.state.selected, vec![1]);
        key(ui, Key::Text("v".into()));
        assert!(ui.state.editor.select_tool);
        click(ui, "pointer-options");
        click(ui, "pointer-pan");
        assert!(!ui.state.editor.select_tool);
        click(ui, "pointer-options");
        click(ui, "pointer-select");
        assert!(ui.state.editor.select_tool);
    });
}

#[test]
fn viewport_menu_minimap_and_wire_visibility_use_real_canvas_coordinates() {
    run((1370., 932.), true, |ui| {
        click(ui, "new-canvas");
        click(ui, "add-text");
        let nodes = ui.state.board.nodes.clone();
        let original = ui.state.board.view;
        let pivot = original.world([685., 466.]);
        click(ui, "zoom-reset");
        click(ui, "zoom-50");
        assert_eq!(ui.state.board.view.zoom, 0.5);
        assert_eq!(ui.state.board.view.world([685., 466.]), pivot);
        click(ui, "zoom-reset");
        key(ui, Key::Escape);
        assert!(ui.find("zoom-options").is_none());
        click(ui, "zoom-reset");
        click(ui, "zoom-200");
        assert_eq!(ui.state.board.view.zoom, 2.);
        click(ui, "zoom-reset");
        click(ui, "zoom-selected");
        let [x, y, width, height] = rect(ui, "node-body-1");
        assert!(x > 60. && y > 92. && x + width < 1370. && y + height < 932.);
        let revision = ui.state.session.revision;
        click(ui, "view-wires");
        assert!(ui.state.editor.hide_wires);
        click(ui, "view-wires");
        assert!(!ui.state.editor.hide_wires);
        click(ui, "pointer-options");
        click(ui, "pointer-select");
        assert!(ui.state.editor.select_tool);
        click(ui, "view-map");
        assert_eq!(ui.state.session.revision, revision);
        let eye = ui.state.board.view;
        drag(ui, "map-pan", 16., 10.);
        assert_ne!(ui.state.board.view.offset, eye.offset);
        assert_eq!(ui.state.board.view.zoom, eye.zoom);
        click(ui, "view-map");
        assert!(ui.find("minimap").is_none());
        assert_eq!(ui.state.session.revision, revision + 1);
        assert_eq!(ui.state.board.nodes, nodes);
    });
}

#[test]
fn temporarily_floating_director_restores_the_dock_and_keeps_header_popovers_on_canvas() {
    run((1370., 932.), true, |ui| {
        click(ui, "new-canvas");
        click(ui, "agent-on");
        click(ui, "agent-dock");
        let default = rect(ui, "assistant");
        drag(ui, "agent-splitter", -40., 0.);
        let wider = rect(ui, "assistant");
        assert!(wider[2] > default[2]);
        click(ui, "agent-more");
        click(ui, "agent-width");
        assert_eq!(rect(ui, "assistant"), default);
        for size in [(1370., 932.), (840., 560.)] {
            ui.set_viewport(size, 1.);
            // Flush the preceding scene before measuring the resized window.
            for _ in 0..3 {
                ui.frame(1. / 60.);
            }
            step(ui);
            let before = rect(ui, "assistant");
            assert_eq!(before[0] + before[2], size.0 - space::SM);
            click(ui, "tasks-menu");
            separate(ui, "tasks-panel", "assistant");
            click(ui, "tasks-close");
            click(ui, "mcp-menu");
            separate(ui, "bridge-settings", "assistant");
            click(ui, "mcp-close");
            click(ui, "open-assets");
            let temporary =
                size.0 < metrics::DIRECTOR_ROOM_MIN + metrics::DIRECTOR_MIN[0] + space::XL;
            assert_eq!(ui.find("agent-east").is_some(), temporary);
            if temporary {
                assert_eq!(rect(ui, "surface")[2], size.0);
            } else {
                separate(ui, "assistant", "surface");
                separate(ui, "assistant", "project-assets");
            }
            click(ui, "library-close");
            assert_eq!(rect(ui, "assistant"), before);
            assert!(ui.find("agent-east").is_none());
        }
    });
}

#[test]
fn node_tag_color_round_trips_through_canvas_library_and_keyboard_filter() {
    use crate::canvas::NodeTag;
    for size in [(1370., 932.), (840., 560.)] {
        run(size, size.0 > 1000., |ui| {
            click(ui, "new-canvas");
            click(ui, "add-text");
            click(ui, "node-tag-1");
            within(ui, &["tag-picker", "tag-pick-0", "tag-pick-5"], size);
            key(ui, Key::Escape);
            assert!(ui.find("tag-picker").is_none());
            assert_eq!(ui.state.node(1).unwrap().tag, NodeTag::None);
            click(ui, "node-tag-1");
            key(ui, Key::Right);
            key(ui, Key::Enter);
            assert_eq!(ui.state.node(1).unwrap().tag, NodeTag::Teal);
            click(ui, "add-image");
            let before = ui.state.session.selected.clone();
            click(ui, "open-assets");
            click(ui, "library-action-1");
            within(
                ui,
                &["library-popover", "filter-tag-0", "filter-tag-5"],
                size,
            );
            click(ui, "filter-tag-0");
            key(ui, Key::Escape);
            assert!(ui.find("locate-node-1").is_some());
            assert!(ui.find("locate-node-2").is_none());
            click(ui, "library-tag-1");
            within(ui, &["tag-picker"], size);
            click(ui, "tag-pick-5");
            assert_eq!(ui.state.node(1).unwrap().tag, NodeTag::None);
            assert_eq!(ui.state.session.selected, before);
            assert!(ui.find("locate-node-1").is_none());
            history_key(ui, false);
            assert_eq!(ui.state.node(1).unwrap().tag, NodeTag::Teal);
            assert!(ui.find("locate-node-1").is_some());
            click(ui, "asset-filter-0");
            click(ui, "library-action-2");
            click(ui, "layout-grid");
            click(ui, "library-tag-2");
            click(ui, "tag-pick-4");
            assert_eq!(ui.state.node(2).unwrap().tag, NodeTag::Yellow);
            click(ui, "library-close");
            assert!(ui.find("node-tag-1").is_some());
            assert!(ui.find("node-tag-2").is_some());
        });
    }
}

#[test]
fn port_menus_commit_a_downstream_card_with_its_input_and_leave_cancel_side_effect_free() {
    run((1370., 932.), true, |ui| {
        click(ui, "new-canvas");
        click(ui, "add-text");
        let before = ui.state.revision;
        click(ui, "port-1-true");
        within(
            ui,
            &["menu-panel-0", "create-video", "create-audio"],
            (1370., 932.),
        );
        key(ui, Key::Escape);
        assert!(ui.find("canvas-popover").is_none());
        assert_eq!(ui.state.revision, before);
        click(ui, "port-1-true");
        click(ui, "create-image");
        assert_eq!(ui.state.node(2).unwrap().kind, Kind::Image);
        assert_eq!(ui.state.board.inputs(2), vec![1]);
        assert_eq!(ui.state.revision, before + 1);
        history_key(ui, false);
        assert_eq!(ui.state.board.nodes.len(), 1);
        assert_eq!(ui.state.board.link_count(), 0);
        history_key(ui, true);
        assert_eq!(ui.state.board.inputs(2), vec![1]);
        click(ui, "handle-2");
        click(ui, "port-2-false");
        within(ui, &["node-ref-popover", "node-ref-opt-1"], (1370., 932.));
        click(ui, "node-ref-opt-1");
        assert!(ui.state.board.inputs(2).is_empty());
        click(ui, "port-2-false");
        click(ui, "node-ref-opt-1");
        assert_eq!(ui.state.board.inputs(2), vec![1]);
        click(ui, "handle-1");
        let revision = ui.state.revision;
        drag(ui, "port-1-true", 188., -260.);
        assert!(ui.state.wire_preview().is_some());
        assert_eq!(ui.state.revision, revision);
        click(ui, "create-audio");
        assert_eq!(ui.state.node(3).unwrap().kind, Kind::Audio);
        assert_eq!(ui.state.board.inputs(3), vec![1]);
        assert!(ui.state.wire_preview().is_none());
        assert!(ui.state.node(3).unwrap().pos[1] < ui.state.node(2).unwrap().pos[1]);
    });
}
