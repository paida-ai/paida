//! Integration tests for 3D Director Stage persistence, Copy-on-Fork duplication,
//! shared `.glb` library, Measured calibration protection, snapshots, still capture,
//! project duplication, and real FFmpeg 30fps pre-vis MP4 export.
use paida_core::{
    Session,
    canvas::Kind,
    imagery::Operation,
    project::uid,
    stage::{StageCaptureOptions, StageVideoOptions},
    stage3d::{
        ActorPreset, AnimChannel, GeometrySource, Interpolation, PropShape, StageOp,
        glb::encode_minimal_glb,
    },
};
use std::{fs, path::PathBuf, thread, time::Duration};

struct TempDir(PathBuf);
impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("paida-stage-{tag}-{}", uid()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn stage_copy_on_fork_shares_glb_and_isolates_scenes() {
    let dir = TempDir::new("fork");
    let mut s = Session::open(dir.0.clone()).unwrap();

    // Import a shared 3D asset into project-wide library/models/
    let mesh = paida_core::stage3d::mesh::build_prop_mesh(
        PropShape::Box,
        [0.4, 1.7, 0.3],
        [0.8, 0.8, 0.8, 1.0],
    );
    let glb_bytes = encode_minimal_glb(&mesh);
    let asset = s.stage_import_model_bytes("主角白模", &glb_bytes).unwrap();
    assert!(asset.file.starts_with("library/models"));
    assert_eq!(asset.triangles, 12);

    // Deduplication: re-importing identical GLB bytes returns same asset
    let asset2 = s.stage_import_model_bytes("重复导入", &glb_bytes).unwrap();
    assert_eq!(asset.file, asset2.file);
    assert_eq!(s.stage_list_models().unwrap().len(), 1);

    // Create Ep1 stage node with office template + shared GLB prop + measured room
    let ep1 = s
        .stage_create([100., 120.], Some("第一集 办公室"), Some("office"))
        .unwrap();
    let report = s
        .stage_apply(
            ep1,
            &[
                StageOp::SetCalibrationRoom {
                    width_m: 6.2,
                    depth_m: 4.5,
                    height_m: 3.0,
                    source: GeometrySource::Measured,
                },
                StageOp::AddProp {
                    id: Some("hero-desk".into()),
                    name: "实测长桌".into(),
                    shape: PropShape::GlbModel,
                    dimensions: Some([1.8, 0.76, 0.9]),
                    position: [0.0, 0.0, 0.0],
                    rotation_deg: [0.0, 0.0, 0.0],
                    source: GeometrySource::Measured,
                    model_asset: Some(asset.file.clone()),
                    material_node: None,
                    material_label: Some("原木".into()),
                },
            ],
            false,
        )
        .unwrap();
    assert_eq!(report.applied, 2);

    // A2: Measured room & prop geometry protected, but material swap succeeds!
    let rep2 = s
        .stage_apply(
            ep1,
            &[
                StageOp::SetCalibrationRoom {
                    width_m: 9.0,
                    depth_m: 9.0,
                    height_m: 4.0,
                    source: GeometrySource::Inferred,
                },
                StageOp::UpdateProp {
                    id: "hero-desk".into(),
                    name: None,
                    position: Some([3.0, 0.0, 3.0]),
                    rotation_deg: None,
                    scale: None,
                    dimensions: Some([5.0, 1.0, 2.0]),
                    source: Some(GeometrySource::Inferred),
                    material_node: None,
                    material_label: Some("胡桃木".into()),
                    color_index: None,
                    visible: None,
                    locked: None,
                },
            ],
            false,
        )
        .unwrap();
    assert_eq!(rep2.skipped_measured.len(), 2);
    let ep1_scene = s.stage_load(ep1).unwrap();
    assert!((ep1_scene.calibration.room.as_ref().unwrap().width_m - 6.2).abs() < 1e-4);
    let desk = ep1_scene
        .props
        .iter()
        .find(|p| p.id == "hero-desk")
        .unwrap();
    assert_eq!(desk.transform.position, [0.0, 0.0, 0.0]);
    assert_eq!(desk.material_label.as_deref(), Some("胡桃木"));

    // Q8/Q14: Duplicate node for Ep2 -> independent scene.json, shared GLB file
    let ep2 = s.duplicate(ep1).unwrap();
    assert_ne!(
        s.node(ep1).unwrap().stage.as_ref().unwrap().stage_id,
        s.node(ep2).unwrap().stage.as_ref().unwrap().stage_id
    );
    s.stage_apply(
        ep2,
        &[StageOp::AddActor {
            id: Some("guest".into()),
            name: "第二集来客".into(),
            preset: ActorPreset::AdultMale,
            position: [1.5, 0.0, 0.5],
            rotation_deg: [0.0, -45.0, 0.0],
            color_index: Some(2),
            character_node: None,
            outfit_label: None,
            pose_preset: Some("talk".into()),
        }],
        false,
    )
    .unwrap();
    assert_eq!(s.stage_load(ep1).unwrap().actors.len(), 1);
    assert_eq!(s.stage_load(ep2).unwrap().actors.len(), 2);
    assert_eq!(
        s.stage_load(ep2)
            .unwrap()
            .props
            .iter()
            .find(|p| p.id == "hero-desk")
            .unwrap()
            .model_asset
            .as_ref(),
        Some(&asset.file)
    );
    // Still only 1 GLB file on disk in library/models/
    assert_eq!(s.stage_list_models().unwrap().len(), 1);

    // Test project_duplicate copies stages + shared models cleanly
    let copy_lib = TempDir::new("copy-lib");
    s.copy_library = Some(copy_lib.0.clone());
    s.flush().unwrap();
    let copy_task = s.duplicate_project(Some("副本测试".into())).unwrap();
    for _ in 0..100 {
        s.collect_media();
        if s.jobs
            .receipt(copy_task)
            .is_some_and(|r| r.status != "running")
        {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(s.jobs.receipt(copy_task).unwrap().status, "completed");
    let copied_root = s.jobs.ready_projects.pop().unwrap();
    let reopened = Session::open(copied_root).unwrap();
    assert_eq!(reopened.stage_list_models().unwrap().len(), 1);
    assert_eq!(reopened.stage_load(ep2).unwrap().actors.len(), 2);
}

#[test]
fn stage_capture_snapshot_restore_and_undo() {
    let dir = TempDir::new("capture");
    let mut s = Session::open(dir.0.clone()).unwrap();
    let sid = s
        .stage_create([0., 0.], Some("片场 01"), Some("dialogue"))
        .unwrap();

    // Add second camera and capture all cameras + depth
    s.stage_apply(
        sid,
        &[StageOp::AddCamera {
            id: Some("cam-2".into()),
            name: "特写机位".into(),
            position: [0.0, 1.5, 2.2],
            target: [0.0, 1.4, 0.0],
            look_at_actor: Some("actor-1".into()),
            fov_deg: Some(28.0),
            aspect: None,
            preset_id: None,
        }],
        false,
    )
    .unwrap();

    let cap = s
        .stage_capture(
            sid,
            StageCaptureOptions {
                camera_id: None,
                all_cameras: true,
                frame: 0,
                width: Some(320),
                height: Some(180),
                include_depth: true,
                show_labels: true,
            },
        )
        .unwrap();
    assert_eq!(cap.created_nodes.len(), 2);
    assert_eq!(cap.depth_nodes.len(), 2);
    assert!(!cap.prompt.is_empty());

    // Check linked Image node recipe carries StageShot provenance
    let img_node = s.node(cap.created_nodes[0]).unwrap();
    assert_eq!(img_node.kind, Kind::Image);
    assert!(s.root.join(img_node.image.as_ref().unwrap()).is_file());
    assert!(matches!(
        img_node.recipe.as_ref().unwrap().operation,
        Operation::StageShot { .. }
    ));

    // Mutate scene then restore immutable snapshot -> actors restored & undoable!
    s.stage_apply(
        sid,
        &[StageOp::RemoveActor {
            id: "actor-2".into(),
        }],
        false,
    )
    .unwrap();
    assert_eq!(s.stage_load(sid).unwrap().actors.len(), 1);

    s.stage_snapshot_restore(sid, &cap.snapshot_id).unwrap();
    assert_eq!(s.stage_load(sid).unwrap().actors.len(), 2);

    // Undo restores post-removal state, redo brings snapshot back
    assert!(s.undo());
    assert_eq!(s.stage_load(sid).unwrap().actors.len(), 1);
    assert!(s.redo());
    assert_eq!(s.stage_load(sid).unwrap().actors.len(), 2);

    // Resend from history creates a new linked Image node
    let hist = s.stage_list_history(sid).unwrap();
    assert_eq!(hist.len(), 2);
    let resent = s.stage_history_resend(sid, &hist[0].id).unwrap();
    assert_ne!(resent, cap.created_nodes[0]);
    assert!(s.board.has_link(sid, resent));
}

#[test]
fn stage_render_video_exports_real_h264_mp4_with_poster() {
    // Only skip if neither bundled nor PATH ffmpeg exists
    if std::process::Command::new(paida_core::media::binary("ffmpeg"))
        .arg("-version")
        .output()
        .is_err()
    {
        eprintln!("skipping ffmpeg test: ffmpeg not available");
        return;
    }

    let dir = TempDir::new("video");
    let mut s = Session::open(dir.0.clone()).unwrap();
    let sid = s
        .stage_create([0., 0.], Some("运镜预演"), Some("dialogue"))
        .unwrap();

    // Keyframe camera push-in over 12 frames at 24fps (0.5s fast real export)
    s.stage_apply(
        sid,
        &[
            StageOp::SetTimelineRange {
                fps: Some(24),
                start_frame: Some(0),
                end_frame: Some(12),
            },
            StageOp::SetKeyframe {
                entity_id: "cam-1".into(),
                channel: AnimChannel::Position,
                frame: 0,
                value: [0.0, 1.6, 5.0],
                interp: Interpolation::Bezier,
            },
            StageOp::SetKeyframe {
                entity_id: "cam-1".into(),
                channel: AnimChannel::Position,
                frame: 12,
                value: [0.0, 1.5, 2.8],
                interp: Interpolation::Bezier,
            },
        ],
        false,
    )
    .unwrap();

    let task = s
        .stage_render_video(
            sid,
            StageVideoOptions {
                camera_id: Some("cam-1".into()),
                use_shot_cuts: false,
                start_frame: Some(0),
                end_frame: Some(12),
                fps: Some(24),
                width: Some(320),
                height: Some(180),
                target_video_node: None,
                ..Default::default()
            },
        )
        .unwrap();

    for _ in 0..300 {
        s.collect_media();
        if s.jobs.receipt(task).is_some_and(|r| r.status != "running") {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    let receipt = s.jobs.receipt(task).unwrap();
    assert_eq!(receipt.status, "completed", "receipt: {receipt:?}");
    let vid_id = receipt.node_id.unwrap();
    let vid = s.node(vid_id).unwrap();
    assert_eq!(vid.kind, Kind::Video);
    let clip = vid.roll.main().unwrap();
    assert_eq!(clip.width, 320);
    assert_eq!(clip.height, 180);
    assert!(s.root.join(&clip.file).is_file());
    assert!(s.root.join(clip.poster()).is_file());
    assert!(s.board.has_link(sid, vid_id));

    // History recorded the exported video
    let hist = s.stage_list_history(sid).unwrap();
    assert_eq!(hist.len(), 1);
    assert_eq!(hist[0].kind, paida_core::stage3d::StageHistoryKind::Video);
}

#[test]
fn skipped_remeasurements_do_not_take_an_undo_step() {
    let dir = TempDir::new("measured-history");
    let mut s = Session::open(dir.0.clone()).unwrap();
    let id = s.stage_create([0., 0.], None, Some("blank")).unwrap();
    let initial = s.stage_load(id).unwrap();
    let room = |width_m| StageOp::SetCalibrationRoom {
        width_m,
        depth_m: 5.,
        height_m: 3.,
        source: GeometrySource::Measured,
    };
    s.stage_apply(id, &[room(6.)], true).unwrap();
    let revision = s.revision;
    let calibrated = s.stage_load(id).unwrap();
    let report = s.stage_apply(id, &[room(8.)], false).unwrap();
    assert_eq!(report.applied, 0);
    assert_eq!(report.skipped_measured, ["calibration.room"]);
    assert_eq!(s.revision, revision);
    assert_eq!(s.stage_load(id).unwrap(), calibrated);
    assert!(s.try_undo().unwrap());
    assert_eq!(s.stage_load(id).unwrap(), initial);
    assert!(s.try_redo().unwrap());
    assert_eq!(s.stage_load(id).unwrap(), calibrated);
}
