use super::*;
use paida_core::stage::stage_scene_rel;
use paida_service::{Access, dispatch::Request};
use serde_json::Value;

fn with_stage(check: impl FnOnce(&mut Studio, Id)) {
    let root = std::env::temp_dir().join(format!("paida-viewport-{}", crate::project::uid()));
    let mut studio = Studio::open_project(root.clone()).unwrap();
    let id = studio
        .stage_create([20., 20.], None, Some("dialogue"))
        .unwrap();
    studio.stage_open(id);
    check(&mut studio, id);
    drop(studio);
    std::fs::remove_dir_all(root).unwrap();
}

fn submit(s: &mut Studio, name: &str, params: Value) -> paida_service::Output {
    let access = Access {
        write: true,
        desktop: true,
        ..Default::default()
    };
    s.commit_command(Request::parse(access, name, params)?)
}

fn change_view(s: &mut Studio) -> StageScene {
    let scene = s.stage3d.scene.as_mut().unwrap();
    scene.director_view.target[0] += 1.25;
    s.stage3d.dirty_gesture = true;
    scene.clone()
}

#[test]
fn invalid_targets_never_change_a_different_viewport() {
    with_stage(|s, id| {
        let old_view = s.stage3d.ui.view_mode;
        for bad in [
            json!({"action":"open", "node_id":id + 99, "view_mode":"plan2d"}),
            json!({"action":"open", "node_id":id, "view_mode":"invalid"}),
            json!({"action":"select", "node_id":id, "entity_id":"absent"}),
            json!({"action":"focus", "node_id":id, "entity_id":"absent"}),
            json!({"action":"play", "node_id":id + 99}),
            json!({"action":"close", "node_id":id + 99}),
        ] {
            assert!(submit(s, "stage_viewport", bad.clone()).is_err(), "{bad}");
            assert_eq!(s.stage3d.ui.open_node_id, Some(id));
            assert_eq!(s.stage3d.ui.view_mode, old_view);
            assert!(!s.stage3d.ui.playing);
        }
        submit(s, "stage_viewport", json!({"action":"close"})).unwrap();
        assert!(submit(s, "stage_viewport", json!({"action":"play"})).is_err());
        let status = submit(s, "stage_viewport", json!({"action":"status"})).unwrap();
        assert_eq!(status["open"], false);
    });
}

#[test]
fn failed_close_preserves_the_edit_until_the_scene_can_be_written() {
    with_stage(|s, id| {
        let pending = change_view(s);
        let file = s.root.join(stage_scene_rel(&pending.id));
        let backup = file.with_extension("bak");
        std::fs::rename(&file, &backup).unwrap();
        let revision = s.revision;
        s.stage_close();
        assert_eq!(s.stage3d.ui.open_node_id, Some(id));
        assert!(s.stage3d.dirty_gesture);
        assert!(s.stage3d.ui.notice.is_some());
        assert!(submit(s, "stage_viewport", json!({"action":"close"})).is_err());
        assert!(submit(s, "project_rename", json!({"title":"未写入"})).is_err());
        s.stage_capture_now();
        assert_eq!(s.stage3d.scene.as_ref(), Some(&pending));
        assert_eq!(s.revision, revision);
        std::fs::rename(&backup, &file).unwrap();
        submit(s, "stage_viewport", json!({"action":"close"})).unwrap();
        assert!(!s.stage_is_open());
        assert_eq!(s.stage_load(id).unwrap(), pending);
    });
}

#[test]
fn display_reads_do_not_commit_and_writes_preserve_pending_gestures() {
    with_stage(|s, id| {
        let revision = s.revision;
        let pending = change_view(s);
        submit(s, "canvas_state", json!({})).unwrap();
        submit(s, "stage_viewport", json!({"action":"status"})).unwrap();
        assert_eq!(s.revision, revision);
        assert!(s.stage3d.dirty_gesture);
        submit(s, "project_rename", json!({"title":"第二幕"})).unwrap();
        assert_eq!(s.stage_load(id).unwrap(), pending);
        assert!(!s.stage3d.dirty_gesture);
        assert_eq!(s.stage3d.scene.as_ref(), Some(&pending));
    });
}

#[test]
fn revision_checks_include_an_edit_that_is_still_in_the_viewport() {
    with_stage(|s, id| {
        let revision = s.revision;
        let pending = change_view(s);
        let request = json!({"title":"过期写入", "if_revision":revision});
        assert!(submit(s, "project_rename", request).is_err());
        assert_eq!(s.stage_load(id).unwrap(), pending);
        assert_eq!(s.revision, revision + 1);
        s.replay_stage_edit(false);
        assert_ne!(s.stage_load(id).unwrap(), pending);
        s.replay_stage_edit(true);
        assert_eq!(s.stage_load(id).unwrap(), pending);
    });
}

#[test]
fn switching_stages_flushes_the_old_view_and_releases_its_selection_and_tray() {
    with_stage(|s, first| {
        let second = s.stage_create([330., 20.], None, Some("dialogue")).unwrap();
        s.stage_capture_now();
        assert!(!s.stage3d.ui.shot_tray.is_empty());
        s.stage3d.ui.select_entity(Some("actor-1".into()));
        let pending = change_view(s);
        let opened = submit(
            s,
            "stage_viewport",
            json!({"action":"open", "node_id":second}),
        )
        .unwrap();
        assert_eq!(opened["node_id"], second);
        assert!(s.stage3d.ui.shot_tray.is_empty());
        assert!(s.stage3d.ui.selected_entity.is_none());
        assert_eq!(s.stage_load(first).unwrap(), pending);
        assert_ne!(s.stage3d.scene.as_ref().unwrap().id, pending.id);
        assert!(!s.session.is_saving());
    });
}

#[test]
fn cancelling_an_orbit_restores_the_saved_view_without_a_new_revision() {
    with_stage(|s, id| {
        let scene = s.stage_load(id).unwrap();
        let revision = s.revision;
        s.stage3d.drag = Some(DragState::Orbit {
            start_yaw: scene.director_view.yaw_deg,
            start_pitch: scene.director_view.pitch_deg,
        });
        change_view(s);
        s.stage_finish_drag(true);
        assert_eq!(s.stage3d.scene.as_ref(), Some(&scene));
        assert_eq!(s.revision, revision);
        assert!(!s.stage3d.dirty_gesture);
    });
}
