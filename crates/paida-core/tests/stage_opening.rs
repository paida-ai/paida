//! Guarded opening frames use real stage photos, not depth images, actor
//! names, camera labels, or a single still swapped in front of another shot.
use paida_core::{
    Session,
    canvas::Id,
    project::uid,
    stage::{StageCaptureOptions, StageVideoOptions, stage_dir, stage_snapshot_rel},
    stage3d::{StageOp, StageSnapshot},
};
use std::{fs, path::PathBuf, thread, time::Duration};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn scene() -> (Folder, Session, Id, Id, Id) {
    let folder = Folder(std::env::temp_dir().join(format!("paida-opening-{}", uid())));
    let mut s = Session::open(folder.0.clone()).unwrap();
    let stage = s
        .stage_create([0., 0.], Some("起幅核对"), Some("dialogue"))
        .unwrap();
    let capture = s
        .stage_capture(
            stage,
            StageCaptureOptions {
                camera_id: Some("cam-1".into()),
                width: Some(320),
                height: Some(180),
                include_depth: true,
                ..Default::default()
            },
        )
        .unwrap();
    (
        folder,
        s,
        stage,
        capture.created_nodes[0],
        capture.depth_nodes[0],
    )
}

fn options(shot: Id) -> StageVideoOptions {
    StageVideoOptions {
        camera_id: Some("cam-1".into()),
        opening_node_id: Some(shot),
        start_frame: Some(0),
        end_frame: Some(4),
        fps: Some(24),
        ..Default::default()
    }
}

fn refuse(s: &mut Session, stage: Id, options: StageVideoOptions, why: &str) {
    let version = s.revision;
    let refs = s.node(stage).unwrap().stage.clone().unwrap();
    let dir = s.root.join(stage_dir(&refs.stage_id)).join("snapshots");
    let count = || fs::read_dir(&dir).map_or(0, |rows| rows.count());
    let before = count();
    let history = s.stage_list_history(stage).unwrap();
    let reason = s.stage_render_video(stage, options).unwrap_err();
    assert!(reason.contains(why), "{reason}");
    assert_eq!(version, s.revision);
    assert_eq!(count(), before);
    assert_eq!(history, s.stage_list_history(stage).unwrap());
    assert_eq!(s.node(stage).unwrap().stage.as_ref(), Some(&refs));
    assert!(!s.jobs.waiting(stage));
}

#[test]
fn a_depth_node_another_stage_and_implicit_dimension_changes_are_rejected() {
    let (_dir, mut s, stage, photo, depth) = scene();
    refuse(&mut s, stage, options(depth), "彩色");
    refuse(&mut s, stage, options(stage), "彩色");
    let other = s.stage_create([1., 0.], None, Some("dialogue")).unwrap();
    refuse(&mut s, other, options(photo), "彩色");
    for (width, height) in [
        (Some(320), None),
        (None, Some(180)),
        (Some(322), Some(180)),
        (Some(321), Some(181)),
    ] {
        refuse(
            &mut s,
            stage,
            StageVideoOptions {
                width,
                height,
                ..options(photo)
            },
            "尺寸",
        );
    }
}

#[test]
fn an_unchanged_photo_restored_from_history_can_still_anchor_a_render() {
    let (_dir, mut s, stage, photo, _depth) = scene();
    let old = s.stage_list_history(stage).unwrap().remove(0);
    s.delete(&[photo]).unwrap();
    let restored = s.stage_history_resend(stage, &old.id).unwrap();
    assert_ne!(restored, photo);
    let job = s.stage_render_video(stage, options(restored)).unwrap();
    for _ in 0..600 {
        s.collect_media();
        if s.jobs.receipt(job).is_some_and(|r| r.status != "running") {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    assert_eq!(s.jobs.receipt(job).unwrap().status, "completed");
    let stage = s.node(stage).unwrap().stage.as_ref().unwrap();
    let file = stage_snapshot_rel(&stage.stage_id, stage.latest_snapshot.as_ref().unwrap());
    let saved: StageSnapshot =
        serde_json::from_slice(&fs::read(s.root.join(file)).unwrap()).unwrap();
    assert!(
        saved
            .bound_refs
            .iter()
            .any(|r| r.node_id == restored && r.role == "opening")
    );
}

#[test]
fn changing_the_pose_after_the_capture_fails_before_a_snapshot_or_job_exists() {
    let (_dir, mut s, stage, photo, _) = scene();
    // The dialogue preset is an over-the-shoulder view of the second actor.
    // The first actor's arms are outside this crop and may change invisibly.
    s.stage_apply(
        stage,
        &[StageOp::SetPose {
            actor_id: "actor-2".into(),
            preset_id: "t_pose".into(),
        }],
        false,
    )
    .unwrap();
    refuse(&mut s, stage, options(photo), "不一致");
}

#[test]
fn the_actual_first_cut_and_the_requested_start_frame_control_the_guard() {
    let (_dir, mut s, stage, photo, _) = scene();
    s.stage_apply(
        stage,
        &[
            StageOp::AddCamera {
                id: Some("close".into()),
                name: "近景".into(),
                position: [0., 1.45, 1.7],
                target: [-0.9, 1.44, 0.],
                fov_deg: Some(33.),
                look_at_actor: None,
                aspect: None,
                preset_id: None,
            },
            StageOp::SetShotCut {
                camera_id: "close".into(),
                start_frame: 2,
                end_frame: 4,
            },
        ],
        false,
    )
    .unwrap();
    let mut cut = options(photo);
    cut.use_shot_cuts = true;
    cut.start_frame = Some(2);
    refuse(&mut s, stage, cut.clone(), "第 2 帧");
    cut.start_frame = Some(0);
    let job = s.stage_render_video(stage, cut).unwrap();
    for _ in 0..600 {
        s.collect_media();
        if s.jobs.receipt(job).is_some_and(|r| r.status != "running") {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    let task = s.jobs.receipt(job).unwrap();
    assert_eq!(task.status, "completed", "{}", task.message);
    let take = s.node(task.node_id.unwrap()).unwrap().roll.main().unwrap();
    assert_eq!((take.width, take.height), (320, 180));
    let info = s.node(stage).unwrap().stage.as_ref().unwrap();
    let snap = stage_snapshot_rel(&info.stage_id, info.latest_snapshot.as_ref().unwrap());
    let saved: StageSnapshot =
        serde_json::from_slice(&fs::read(s.root.join(snap)).unwrap()).unwrap();
    assert!(
        saved
            .bound_refs
            .iter()
            .any(|r| r.role == "opening" && r.node_id == photo)
    );
    assert!(!saved.bound_refs.iter().any(|r| r.role == "ambience"));
}

#[test]
fn changed_pixels_truncation_and_missing_photos_never_silently_disable_the_guard() {
    let (_dir, mut s, stage, photo, _) = scene();
    let file = s.root.join(s.node(photo).unwrap().image.as_ref().unwrap());
    let mut image = image::open(&file).unwrap().into_rgba8();
    image.get_pixel_mut(25, 25)[0] ^= 1;
    image.save(&file).unwrap();
    refuse(&mut s, stage, options(photo), "不一致");
    fs::write(&file, b"\x89PNG\r\n\x1a\n").unwrap();
    refuse(&mut s, stage, options(photo), "PNG");
    fs::remove_file(&file).unwrap();
    refuse(&mut s, stage, options(photo), "丢失");
}

#[cfg(unix)]
#[test]
fn even_an_identical_file_behind_a_symlink_is_not_a_stage_capture() {
    let (_dir, mut s, stage, photo, _) = scene();
    let file = s.root.join(s.node(photo).unwrap().image.as_ref().unwrap());
    let copy = file.with_extension("saved.png");
    fs::rename(&file, &copy).unwrap();
    std::os::unix::fs::symlink(&copy, &file).unwrap();
    refuse(&mut s, stage, options(photo), "符号链接");
}
