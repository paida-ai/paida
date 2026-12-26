//! Recalibration is a caller decision, never an inference from incoming metadata.
use paida_stage3d::{GeometrySource, StageOp, StageScene, apply_ops, evaluate_frame};
use serde_json::{Value, json};

fn ops(value: Value) -> Vec<StageOp> {
    serde_json::from_value(value).unwrap()
}

fn calibrated() -> StageScene {
    let mut scene = StageScene::default();
    let initial = ops(json!([
        {"op":"set_calibration_room", "source":"measured", "width_m":6.2, "depth_m":4.5, "height_m":3.0},
        {"op":"set_measurement", "id":"aisle", "source":"measured", "label":"通道",
         "from":[0,0,0], "to":[1,0,0], "distance_m":1.0},
        {"op":"add_prop", "id":"desk", "name":"桌", "shape":"desk", "position":[0,0,0],
         "source":"measured", "dimensions":[1.6,0.75,0.8]}
    ]));
    let report = apply_ops(&mut scene, &initial, false).unwrap();
    assert_eq!(report.applied, 3);
    assert!(report.skipped_measured.is_empty());
    scene
}

#[test]
fn measured_input_does_not_authorize_recalibration_or_block_material_changes() {
    let mut scene = calibrated();
    let before = scene.clone();
    let changes = ops(json!([
        {"op":"set_calibration_room", "source":"measured", "width_m":8, "depth_m":6, "height_m":4},
        {"op":"set_measurement", "id":"aisle", "source":"measured", "label":"调整通道",
         "from":[0,0,0], "to":[2,0,0], "distance_m":2.0},
        {"op":"update_prop", "id":"desk", "source":"measured", "position":[1,0,1],
         "dimensions":[1.0,0.5,0.75], "rotation_deg":[0,45,0], "scale":[2,2,2],
         "material_node":7, "material_label":"新木纹", "color_index":3},
        {"op":"add_actor", "id":"actor", "name":"演员", "position":[0,0,2]}
    ]));
    let report = apply_ops(&mut scene, &changes, false).unwrap();
    assert_eq!(scene.calibration, before.calibration);
    assert_eq!(scene.props[0].transform, before.props[0].transform);
    assert_eq!(scene.props[0].dimensions, before.props[0].dimensions);
    assert_eq!(scene.props[0].material_node, Some(7));
    assert_eq!(scene.props[0].material_label.as_deref(), Some("新木纹"));
    assert_eq!(scene.props[0].color_index, 3);
    assert_eq!(scene.actors.len(), before.actors.len() + 1);
    assert_eq!(
        report.skipped_measured,
        ["calibration.room", "aisle", "desk"]
    );
    assert_eq!(report.applied, 2);

    let changed = apply_ops(&mut scene, &changes[..3], true).unwrap();
    assert_eq!(changed.applied, 3);
    assert!(changed.skipped_measured.is_empty());
    assert_eq!(scene.calibration.room.unwrap().width_m, 8.0);
    assert_eq!(scene.calibration.measurements[0].distance_m, 2.0);
    assert_eq!(scene.props[0].transform.position, [1., 0., 1.]);
    assert_eq!(scene.props[0].dimensions, [1.0, 0.5, 0.75]);
}

#[test]
fn source_only_update_does_not_unlock_a_later_move_or_removal() {
    for source in ["manual", "inferred"] {
        let mut scene = calibrated();
        let original = scene.clone();
        let changes = ops(json!([
            {"op":"update_prop", "id":"desk", "source":source},
            {"op":"update_prop", "id":"desk", "position":[1,0,2]},
            {"op":"remove_prop", "id":"desk"},
            {"op":"remove_measurement", "id":"aisle"}
        ]));
        let report = apply_ops(&mut scene, &changes, false).unwrap();
        assert_eq!(scene, original);
        assert_eq!(report.applied, 0);
        assert_eq!(report.skipped_measured, ["desk", "desk", "desk", "aisle"]);
        let approved = apply_ops(&mut scene, &changes[..1], true).unwrap();
        assert_eq!(approved.applied, 1);
        assert_ne!(scene.props[0].source, GeometrySource::Measured);
        apply_ops(&mut scene, &changes[1..], true).unwrap();
        assert!(scene.props.is_empty());
        assert!(scene.calibration.measurements.is_empty());
    }
}

#[test]
fn locked_geometry_includes_motion_tracks_and_retargeted_paths() {
    let mut scene = calibrated();
    let original = scene.clone();
    let changes = ops(json!([
        {"op":"set_keyframe", "entity_id":"desk", "channel":"position", "frame":0, "value":[1,0,1]},
        {"op":"set_keyframe", "entity_id":"desk", "channel":"rotation", "frame":0, "value":[0,45,0]},
        {"op":"set_keyframe", "entity_id":"desk", "channel":"scale", "frame":0, "value":[1,2,1]},
        {"op":"add_trajectory", "id":"move", "name":"移动", "target_entity":"desk",
         "points":[[0,0,0],[2,0,2]]}
    ]));
    let report = apply_ops(&mut scene, &changes, false).unwrap();
    assert_eq!(report.applied, 0);
    assert_eq!(report.skipped_measured.len(), changes.len());
    assert_eq!(
        evaluate_frame(&scene, 30).props[0].transform,
        original.props[0].transform
    );
    assert_eq!(scene, original);

    let report = apply_ops(&mut scene, &changes, true).unwrap();
    assert_eq!(report.applied, 4);
    let with_motion = scene.clone();
    let remove = ops(json!([
        {"op":"remove_keyframe", "entity_id":"desk", "channel":"position", "frame":0},
        {"op":"remove_trajectory", "id":"move"},
        {"op":"add_trajectory", "id":"move", "name":"复用已有路径", "target_entity":"cam-1",
         "points":[[1,0,1],[3,0,3]]}
    ]));
    let report = apply_ops(&mut scene, &remove, false).unwrap();
    assert_eq!(report.skipped_measured, ["desk", "desk", "desk"]);
    assert_eq!(scene, with_motion);
    apply_ops(&mut scene, &remove, true).unwrap();
    assert_eq!(
        scene.trajectories[0].target_entity.as_deref(),
        Some("cam-1")
    );
    assert_eq!(scene.timeline.tracks.len(), 2);
}

#[test]
fn camera_motion_cannot_reuse_a_measured_prop_track_id() {
    let mut scene = calibrated();
    scene.props[0].id = "cam-2".into();
    let setup = ops(json!([
        {"op":"apply_camera_preset", "preset_id":"motion_push_in"}
    ]));
    let report = apply_ops(&mut scene, &setup, false).unwrap();
    assert_eq!(report.applied, 1);
    assert_ne!(scene.active_camera_id.as_deref(), Some("cam-2"));
    assert_eq!(
        evaluate_frame(&scene, 30).props[0].transform,
        scene.props[0].transform
    );
}

#[test]
fn material_only_updates_and_unlocked_objects_remain_editable() {
    let mut scene = calibrated();
    let changes = ops(json!([
        {"op":"update_prop", "id":"desk", "material_label":"胡桃木", "color_index":2},
        {"op":"add_prop", "id":"chair", "name":"椅子", "shape":"chair", "position":[0,0,0]},
        {"op":"update_prop", "id":"chair", "position":[2,0,1]},
        {"op":"set_keyframe", "entity_id":"chair", "channel":"position", "frame":0, "value":[1,0,1]}
    ]));
    let report = apply_ops(&mut scene, &changes, false).unwrap();
    assert_eq!(report.applied, 4);
    assert!(report.skipped_measured.is_empty());
    assert_eq!(scene.props[0].source, GeometrySource::Measured);
    assert_eq!(scene.props[0].color_index, 2);
    assert_eq!(scene.props[0].material_label.as_deref(), Some("胡桃木"));
    assert_eq!(scene.props[1].transform.position, [2., 0., 1.]);
    assert_eq!(
        evaluate_frame(&scene, 0).props[1].transform.position,
        [1., 0., 1.]
    );
}
