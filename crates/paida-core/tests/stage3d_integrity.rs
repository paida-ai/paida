//! Recoverable project files and stage history must remain usable across episodes.
use paida_core::{
    Session,
    canvas::{Kind, ProjectKind},
    project::{MEDIA, uid},
    stage::{
        StageCaptureOptions, resolve_scene_assets, stage_dir, stage_history_rel, stage_snapshot_rel,
    },
    stage3d::{
        PropShape, StageModelAsset, StageOp, StageSnapshot, glb::encode_minimal_glb,
        mesh::build_prop_mesh,
    },
};
use std::{fs, path::PathBuf};

struct Sandbox(PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn project() -> (Sandbox, Session, u64) {
    let tmp = Sandbox(std::env::temp_dir().join(format!("paida-3d-verify-{}", uid())));
    let mut session = Session::create_project(&tmp.0, ProjectKind::Drama).unwrap();
    let stage = session
        .stage_create([0., 0.], None, Some("dialogue"))
        .unwrap();
    (tmp, session, stage)
}

fn photo() -> StageCaptureOptions {
    StageCaptureOptions {
        width: Some(320),
        height: Some(180),
        ..Default::default()
    }
}

fn prop_model() -> Vec<u8> {
    let mesh = build_prop_mesh(PropShape::Box, [1.; 3], [0., 0., 0., 1.]);
    encode_minimal_glb(&mesh)
}

#[test]
fn invalid_camera_leaves_no_history_or_latest_snapshot() {
    let (_tmp, mut s, id) = project();
    let reference = s.node(id).unwrap().stage.clone().unwrap();
    let revision = s.revision;
    let result = s.stage_capture(
        id,
        StageCaptureOptions {
            camera_id: Some("unavailable".into()),
            ..photo()
        },
    );
    assert!(result.is_err());
    assert_eq!(s.revision, revision);
    assert_eq!(s.node(id).unwrap().stage.as_ref(), Some(&reference));
    assert_eq!(s.board.nodes.len(), 1);
    assert!(
        !s.root
            .join(stage_dir(&reference.stage_id))
            .join("snapshots")
            .exists()
    );
    assert!(!s.root.join(stage_history_rel(&reference.stage_id)).exists());
}

#[test]
fn fork_rejects_missing_snapshots_even_behind_the_latest_one() {
    let (_tmp, mut s, id) = project();
    let first = s.stage_capture(id, photo()).unwrap();
    let latest = s.stage_snapshot_save(id, None, [0, 0]).unwrap();
    s.create_canvas("第二集").unwrap();
    let revision = s.revision;
    for name in [first.snapshot_id, latest.id] {
        let path = s.root.join(stage_snapshot_rel(&latest.scene.id, &name));
        let raw = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert!(s.stage_fork(id, [0., 0.], None).is_err());
        assert_eq!(s.revision, revision);
        assert!(s.board.nodes.is_empty());
        fs::write(path, raw).unwrap();
    }
    assert!(s.stage_fork(id, [0., 0.], None).is_ok());
}

#[test]
fn fork_and_restore_reject_missing_history_only_models() {
    let (_tmp, mut s, id) = project();
    let model = s.stage_import_model_bytes("门牌", &prop_model()).unwrap();
    let mut scene = s.stage_load(id).unwrap();
    scene.actors[0].model_asset = Some(model.file.clone());
    s.stage_save_scene(id, scene.clone()).unwrap();
    let snap = s.stage_snapshot_save(id, None, [0, 0]).unwrap();
    scene.actors[0].model_asset = None;
    s.stage_save_scene(id, scene.clone()).unwrap();
    fs::remove_file(s.root.join(&model.file)).unwrap();
    let revision = s.revision;
    assert!(s.stage_snapshot_restore(id, &snap.id).is_err());
    assert_eq!(s.revision, revision);
    assert_eq!(s.stage_load(id).unwrap(), scene);
    s.create_canvas("第二集").unwrap();
    assert!(s.stage_fork(id, [0., 0.], None).is_err());
    assert!(s.board.nodes.is_empty());
}

fn background(s: &Session, name: &str, color: [u8; 4]) -> PathBuf {
    let path = PathBuf::from(MEDIA).join(name);
    image::RgbaImage::from_pixel(64, 64, image::Rgba(color))
        .save(s.root.join(&path))
        .unwrap();
    path
}

#[test]
fn restored_backdrop_is_frozen_even_after_source_change_and_cross_canvas_fork() {
    let (_tmp, mut s, id) = project();
    let source = s.create(Kind::Image, [300., 0.], "背景", "").unwrap();
    let wall = background(&s, "原始背景.png", [221, 12, 56, 255]);
    s.board.nodes.get_mut(&source).unwrap().image = Some(wall.clone());
    let op: StageOp = serde_json::from_value(serde_json::json!({
        "op": "set_environment", "bg_source_node": source, "bg_mode": "image"
    }))
    .unwrap();
    s.stage_apply(id, &[op], false).unwrap();
    let shot = s.stage_capture(id, photo()).unwrap();
    let live = s.stage_load(id).unwrap();
    assert_eq!(live.environment.bg_source_node, Some(source));
    let raw = fs::read(s.root.join(stage_snapshot_rel(&live.id, &shot.snapshot_id))).unwrap();
    let snap: StageSnapshot = serde_json::from_slice(&raw).unwrap();
    assert!(
        snap.bound_refs
            .iter()
            .any(|r| r.node_id == source && r.role == "background")
    );

    let new_wall = background(&s, "第二版.png", [12, 34, 56, 255]);
    s.board.nodes.get_mut(&source).unwrap().image = Some(new_wall.clone());
    s.stage_snapshot_restore(id, &snap.id).unwrap();
    let restored = s.stage_load(id).unwrap();
    let (_, pixels) = resolve_scene_assets(&s.root, &s.board, &restored);
    assert_eq!(pixels.unwrap().get_pixel(0, 0).0, [221, 12, 56, 255]);
    assert!(s.undo());
    s.delete(&[source]).unwrap();
    s.create_canvas("第二集").unwrap();
    let fork = s.stage_fork(id, [0., 0.], None).unwrap();
    s.stage_snapshot_restore(fork, &snap.id).unwrap();
    s.flush().unwrap();
    let dir = s.root.clone();
    drop(s);
    let reopened = Session::open(dir).unwrap();
    let restored = reopened.stage_load(fork).unwrap();
    assert!(restored.environment.bg_source_node.is_none());
    assert_eq!(restored.environment.bg_image, Some(wall));
    let (_, pixels) = resolve_scene_assets(&reopened.root, &reopened.board, &restored);
    assert_eq!(pixels.unwrap().get_pixel(0, 0).0, [221, 12, 56, 255]);
}

#[test]
fn reimport_repairs_missing_or_corrupt_glb_without_duplicate_rows() {
    let (_tmp, mut s, _) = project();
    let data = prop_model();
    let model = s.stage_import_model_bytes("模型", &data).unwrap();
    let file = s.root.join(&model.file);
    fs::remove_file(&file).unwrap();
    let repaired = s.stage_import_model_bytes("别名", &data).unwrap();
    assert_eq!(repaired, model);
    assert_eq!(s.stage_list_models().unwrap(), vec![model.clone()]);
    assert_eq!(fs::read(&file).unwrap(), data);
    fs::write(&file, b"partial transfer").unwrap();
    let repaired = s.stage_import_model_bytes("别名", &data).unwrap();
    assert_eq!(fs::read(&file).unwrap(), data);
    assert_eq!(repaired, model);
    assert_eq!(s.stage_list_models().unwrap(), vec![model]);
}

#[test]
fn legacy_windows_paths_roundtrip_across_stage_documents() {
    let (_tmp, mut s, id) = project();
    let model = s.stage_import_model_bytes("路牌", &prop_model()).unwrap();
    let mut row = serde_json::to_value(&model).unwrap();
    let expected = model.file.to_str().unwrap().replace('\\', "/");
    assert_eq!(row["file"], expected);
    row["file"] = expected.replace('/', "\\").into();
    assert_eq!(
        serde_json::from_value::<StageModelAsset>(row).unwrap(),
        model
    );
    let snap = s.stage_snapshot_save(id, None, [0, 0]).unwrap();
    let mut doc = serde_json::to_value(&snap).unwrap();
    doc["scene"]["actors"][0]["model_asset"] = expected.replace('/', "\\").into();
    doc["scene"]["environment"]["bg_image"] = "episodes\\ep01\\assets\\背景.png".into();
    let parsed: StageSnapshot = serde_json::from_value(doc).unwrap();
    assert_eq!(
        parsed.scene.actors[0].model_asset.as_ref(),
        Some(&model.file)
    );
    let saved = serde_json::to_value(&parsed).unwrap();
    assert_eq!(saved["scene"]["actors"][0]["model_asset"], expected);
    assert_eq!(
        saved["scene"]["environment"]["bg_image"],
        "episodes/ep01/assets/背景.png"
    );
}

#[test]
fn scene_with_a_different_id_cannot_overwrite_another_stage() {
    let (_tmp, mut s, id) = project();
    let other = s.stage_create([320., 0.], None, Some("office")).unwrap();
    let scene = s.stage_load(id).unwrap();
    let other_scene = s.stage_load(other).unwrap();
    let path = s.root.join(paida_core::stage::stage_scene_rel(&scene.id));
    fs::write(path, serde_json::to_vec(&other_scene).unwrap()).unwrap();
    let revision = s.revision;
    assert!(s.stage_load(id).is_err());
    assert!(s.stage_capture(id, photo()).is_err());
    assert_eq!(s.revision, revision);
    assert_eq!(s.stage_load(other).unwrap(), other_scene);
    assert!(
        s.node(other)
            .unwrap()
            .stage
            .as_ref()
            .unwrap()
            .latest_snapshot
            .is_none()
    );
}
