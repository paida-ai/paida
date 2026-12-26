use super::*;
use crate::studio::services::CreateMode;
use paida_core::{canvas::Id, stage::stage_scene_rel, stage3d::StageScene};
use rune::{CloseResponse, QuitResponse};
use std::fs;

fn edit_view(ui: &mut Ui, id: Id) -> StageScene {
    ui.state.stage_open(id);
    let stage = &mut ui.state.stage3d;
    let scene = stage.scene.as_mut().unwrap();
    scene.director_view.target[0] += 1.25;
    stage.dirty_gesture = true;
    scene.clone()
}

fn create_stage(ui: &mut Ui) -> Id {
    ui.state
        .stage_create([20., 20.], None, Some("blank"))
        .unwrap()
}

#[test]
fn failed_scene_save_blocks_navigation_until_the_same_edit_can_be_retried() {
    run((1370., 932.), true, |ui| {
        click(ui, "new-canvas");
        let first = ui.state.root.clone();
        click(ui, "tab-create");
        let current = ui.state.root.clone();
        let id = create_stage(ui);
        ui.state.gen_ui.open_page(CreateMode::Image);
        ui.state.gen_ui.close_page();
        let pending = edit_view(ui, id);
        let scene = current.join(stage_scene_rel(&pending.id));
        let backup = scene.with_extension("bak");
        fs::rename(&scene, &backup).unwrap();
        for tab in [
            "fixed-home",
            "creation-tab-image",
            "project-tab-0",
            "tab-create",
        ] {
            ui.state.stage3d.ui.notice = None;
            click(ui, tab);
            assert_eq!(ui.state.root, current, "{tab}");
            assert!(!ui.state.shell.home_visible, "{tab}");
            assert!(ui.state.gen_ui.page().is_none(), "{tab}");
            assert!(ui.state.stage3d.ui.notice.is_some(), "{tab}");
            assert_eq!(ui.state.stage3d.scene.as_ref(), Some(&pending), "{tab}");
        }
        ui.state.enter_stage(Stage::Script);
        assert_eq!(ui.state.shell.work.stage, Stage::Canvas);
        assert!(ui.state.close_project().is_err());
        assert!(ui.state.switch_project(first.clone()).is_err());
        assert!(ui.state.flush().is_err());
        assert!(!ui.state.project_transition_pending());
        assert!(ui.state.stage3d.dirty_gesture);
        ui.update(|s, tx| {
            assert_eq!(s.on_close_request(tx), CloseResponse::Defer);
            assert_eq!(s.on_quit_request(tx), QuitResponse::Defer);
        });
        fs::rename(&backup, &scene).unwrap();
        ui.state.stage3d.ui.roam.forward = true;
        ui.state.begin_open(first.clone()).unwrap();
        assert!(!ui.state.stage3d.ui.roam.any());
        ui.state.poll_project_transition();
        assert_eq!(ui.state.root, first);
        assert!(!ui.state.stage_is_open());
        let parked = ui.state.opened(&current).unwrap();
        assert_eq!(parked.stage_load(id).unwrap(), pending);
        assert!(!parked.is_saving());
    });
}

#[test]
fn home_creation_and_script_commit_the_view_before_leaving_the_editor() {
    run((1370., 932.), true, |ui| {
        click(ui, "new-canvas");
        let id = create_stage(ui);
        let home = edit_view(ui, id);
        click(ui, "fixed-home");
        assert!(ui.state.shell.home_visible);
        assert!(!ui.state.stage_is_open());
        assert_eq!(ui.state.stage_load(id).unwrap(), home);
        click(ui, "current-project");

        ui.state.gen_ui.open_page(CreateMode::Image);
        ui.state.gen_ui.close_page();
        let image = edit_view(ui, id);
        click(ui, "creation-tab-image");
        assert_eq!(ui.state.gen_ui.page(), Some(CreateMode::Image));
        assert!(!ui.state.stage_is_open());
        assert_eq!(ui.state.stage_load(id).unwrap(), image);
        click(ui, "current-project");

        let script = edit_view(ui, id);
        ui.state.enter_stage(Stage::Script);
        assert_eq!(ui.state.shell.work.stage, Stage::Script);
        assert!(!ui.state.stage_is_open());
        assert_eq!(ui.state.stage_load(id).unwrap(), script);
    });
}

#[test]
fn command_s_saves_scene_and_canvas_without_leaving_the_editor() {
    run((1370., 932.), true, |ui| {
        click(ui, "new-canvas");
        let id = create_stage(ui);
        let pending = edit_view(ui, id);
        step(ui);
        let scene = ui.state.root.join(stage_scene_rel(&pending.id));
        let backup = scene.with_extension("bak");
        fs::rename(&scene, &backup).unwrap();
        key(ui, Key::Command('s'));
        assert!(ui.state.stage3d.dirty_gesture);
        assert_eq!(ui.state.stage3d.scene.as_ref(), Some(&pending));
        let notice = ui.state.stage3d.ui.notice.as_deref().unwrap();
        assert!(notice.contains("保存失败"));

        fs::rename(&backup, &scene).unwrap();
        key(ui, Key::Command('s'));
        assert_eq!(ui.state.stage3d.ui.open_node_id, Some(id));
        assert!(!ui.state.stage3d.dirty_gesture);
        assert!(!ui.state.is_saving());
        assert!(!ui.state.stage3d.ui.roam.any());
        assert_eq!(ui.state.stage_load(id).unwrap(), pending);
        let project = ui.state.storage.project.as_ref().unwrap();
        let disk = project.load().unwrap().unwrap();
        assert_eq!(
            disk.get(id).unwrap().stage,
            ui.state.node(id).unwrap().stage
        );
    });
}

#[test]
fn closing_retries_a_failed_canvas_write_without_recording_the_scene_twice() {
    run((1370., 932.), true, |ui| {
        click(ui, "new-canvas");
        let id = create_stage(ui);
        ui.state.flush().unwrap();
        let pending = edit_view(ui, id);
        let canvases = ui.state.root.join("episodes/ep01/canvases");
        let backup = canvases.with_extension("bak");
        fs::rename(&canvases, &backup).unwrap();
        ui.update(|s, tx| {
            assert_eq!(s.on_quit_request(tx), QuitResponse::Defer);
            assert!(s.stage_is_open());
            let notice = s.stage3d.ui.notice.as_deref().unwrap();
            assert!(notice.starts_with("项目保存失败"));
            assert!(!s.stage3d.dirty_gesture);
            assert!(s.storage.error.is_some());
            assert_eq!(s.stage_load(id).unwrap(), pending);
            let revision = s.revision;
            s.stage_close();
            assert_eq!(s.stage3d.ui.open_node_id, Some(id));
            assert_eq!(s.stage3d.scene.as_ref(), Some(&pending));
            assert_eq!(s.on_close_request(tx), CloseResponse::Defer);
            fs::rename(&backup, &canvases).unwrap();
            assert_eq!(s.on_close_request(tx), CloseResponse::Close);
            assert_eq!(s.on_quit_request(tx), QuitResponse::Quit);
            assert_eq!(s.revision, revision);
            assert!(!s.is_saving());
            assert!(s.storage.error.is_none());
        });
    });
}
