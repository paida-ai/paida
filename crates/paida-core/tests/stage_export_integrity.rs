//! A local preview must describe the actual camera and publish its media,
//! canvas change, immutable snapshot and history together.
use paida_core::{
    Session,
    canvas::Id,
    jobs::Receipt,
    media,
    project::{MEDIA, uid},
    stage::{
        StageCaptureOptions, StageVideoOptions, stage_dir, stage_history_rel, stage_snapshot_rel,
    },
    stage3d::{StageHistoryEntry, StageHistoryKind, StageOp, StageSnapshot},
};
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

const W: u32 = 224;
const H: u32 = 128;

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        let folder = std::env::temp_dir().join(format!("paida-stage-export-{}", uid()));
        fs::create_dir(&folder).unwrap();
        Self(folder)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn scene(dir: &Temp) -> (Session, Id) {
    let mut s = Session::open(dir.0.clone()).unwrap();
    let stage = s
        .stage_create([0., 0.], Some("对话"), Some("dialogue"))
        .unwrap();
    let ops: Vec<StageOp> = serde_json::from_value(json!([
        {"op":"set_timeline_range", "fps":24, "start_frame":0, "end_frame":23},
        {"op":"add_camera", "id":"wide", "name":"全景机位", "position":[0,1.45,5.4],
         "target":[0,1.08,0], "fov_deg":44},
        {"op":"add_camera", "id":"close", "name":"来电者特写", "position":[-1.1,1.48,1.35],
         "target":[-1.1,1.44,0], "fov_deg":28},
        {"op":"set_active_camera", "id":"wide"},
        {"op":"set_shot_cut", "camera_id":"close", "start_frame":2, "end_frame":5},
        {"op":"set_shot_cut", "camera_id":"wide", "start_frame":6, "end_frame":9}
    ]))
    .unwrap();
    s.stage_apply(stage, &ops, false).unwrap();
    (s, stage)
}

fn photo(s: &mut Session, stage: Id, camera: &str, frame: u32) -> Id {
    let shot = s
        .stage_capture(
            stage,
            StageCaptureOptions {
                camera_id: Some(camera.to_owned()),
                frame,
                width: Some(W),
                height: Some(H),
                ..Default::default()
            },
        )
        .unwrap();
    shot.created_nodes[0]
}

fn options(first: u32, last: u32, cuts: bool) -> StageVideoOptions {
    StageVideoOptions {
        camera_id: Some("wide".into()),
        use_shot_cuts: cuts,
        start_frame: Some(first),
        end_frame: Some(last),
        width: Some(W),
        height: Some(H),
        ..Default::default()
    }
}

fn wait(s: &mut Session, task: Id) -> Receipt {
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        s.collect_media();
        let state = s.jobs.receipt(task).unwrap();
        if !matches!(state.status, "running" | "stopping") {
            return state.clone();
        }
        assert!(Instant::now() < deadline, "stage rendering timed out");
        thread::sleep(Duration::from_millis(8));
    }
}

fn complete(s: &mut Session, task: Id) -> Id {
    let result = wait(s, task);
    assert_eq!(result.status, "completed", "{}", result.message);
    assert!(result.take_id.is_some());
    result.node_id.unwrap()
}

fn latest(s: &Session, stage: Id) -> Option<String> {
    s.node(stage)
        .unwrap()
        .stage
        .as_ref()
        .unwrap()
        .latest_snapshot
        .clone()
}

fn stage_id(s: &Session, stage: Id) -> &str {
    &s.node(stage).unwrap().stage.as_ref().unwrap().stage_id
}

fn snapshot(s: &Session, stage: Id, key: &str) -> StageSnapshot {
    let rel = stage_snapshot_rel(stage_id(s, stage), key);
    serde_json::from_slice(&fs::read(s.root.join(rel)).unwrap()).unwrap()
}

fn video_record(s: &Session, stage: Id, video: Id) -> StageHistoryEntry {
    let entries: Vec<_> = s
        .stage_list_history(stage)
        .unwrap()
        .into_iter()
        .filter(|row| row.kind == StageHistoryKind::Video && row.node_id == Some(video))
        .collect();
    assert_eq!(entries.len(), 1);
    entries.into_iter().next().unwrap()
}

fn read_assets(path: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut result = BTreeMap::new();
    for item in fs::read_dir(path).unwrap() {
        let file = item.unwrap().path();
        if file.is_dir() {
            result.extend(read_assets(&file));
        } else {
            let bytes = fs::read(&file).unwrap();
            result.insert(file, bytes);
        }
    }
    result
}

// Include temporary files, stage snapshots, historical entries and the
// previously chosen MP4. No project-wide byte dump if a comparison fails.
struct Checkpoint {
    latest: Option<String>,
    files: BTreeMap<PathBuf, Vec<u8>>,
}

impl Checkpoint {
    fn take(s: &Session, stage: Id) -> Self {
        let mut files = read_assets(&s.root.join(MEDIA));
        files.extend(read_assets(&s.root.join(stage_dir(stage_id(s, stage)))));
        Self {
            latest: latest(s, stage),
            files,
        }
    }

    fn verify(&self, s: &Session, stage: Id) {
        let after = Self::take(s, stage);
        assert_eq!(after.latest, self.latest);
        assert_eq!(
            after.files.keys().collect::<Vec<_>>(),
            self.files.keys().collect::<Vec<_>>()
        );
        for (file, bytes) in &self.files {
            assert!(
                after.files[file] == *bytes,
                "changed original: {}",
                file.display()
            );
        }
    }
}

fn pixels(s: &Session, id: Id) -> Vec<u8> {
    let file = s.node(id).unwrap().image.as_ref().unwrap();
    image::open(s.root.join(file))
        .unwrap()
        .into_rgb8()
        .into_raw()
}

fn frames(path: &Path) -> Vec<u8> {
    media::capture_bounded(
        Command::new(media::binary("ffmpeg"))
            .args([
                "-nostdin",
                "-v",
                "error",
                "-xerror",
                "-protocol_whitelist",
                "file",
                "-f",
                "mov",
                "-enable_drefs",
                "0",
                "-i",
            ])
            .arg(path)
            .args([
                "-map",
                "0:v:0",
                "-fps_mode",
                "passthrough",
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
                "pipe:1",
            ]),
        Duration::from_secs(30),
        None,
    )
    .unwrap()
    .stdout
}

fn error(frame: &[u8], expected: &[u8]) -> f64 {
    assert_eq!(frame.len(), expected.len());
    let difference: u64 = frame
        .iter()
        .zip(expected)
        .map(|(x, y)| u64::from(x.abs_diff(*y)))
        .sum();
    difference as f64 / frame.len() as f64
}

#[test]
fn first_cut_matches_the_decoded_picture_snapshot_history_and_shot_description() {
    let dir = Temp::new();
    let (mut s, id) = scene(&dir);
    let wide_id = photo(&mut s, id, "wide", 2);
    let close_id = photo(&mut s, id, "close", 2);
    let wide = pixels(&s, wide_id);
    let close = pixels(&s, close_id);
    assert!(error(&wide, &close) > 5.);
    let job = s
        .stage_render_video(
            id,
            StageVideoOptions {
                opening_node_id: Some(close_id),
                ..options(2, 9, true)
            },
        )
        .unwrap();
    let video = complete(&mut s, job);
    let entry = video_record(&s, id, video);
    assert_eq!(entry.camera_id, "close");
    assert_eq!(entry.frame_range, Some([2, 9]));
    assert!(entry.prompt.contains("来电者特写"), "{}", entry.prompt);
    assert!(entry.prompt.contains("分镜切镜"));
    assert!(s.node(video).unwrap().prompt.contains("来电者特写"));
    let snap = snapshot(&s, id, &entry.snapshot_id);
    assert_eq!(snap.camera_id.as_deref(), Some("close"));
    assert_eq!(snap.frame_range, [2, 9]);
    assert_eq!(latest(&s, id).as_deref(), Some(entry.snapshot_id.as_str()));
    assert!(
        snap.bound_refs
            .iter()
            .any(|r| r.role == "opening" && r.node_id == close_id)
    );
    let decoded = frames(&s.root.join(entry.file));
    let stride = wide.len();
    assert_eq!(decoded.len(), 8 * stride);
    for (i, frame) in decoded.chunks(stride).enumerate() {
        let (expected, other) = if i < 4 {
            (&close, &wide)
        } else {
            (&wide, &close)
        };
        // A scene boundary in the encoded file must match both inclusive
        // ranges. Compare against the two actual photos, tolerating H.264 loss.
        assert!(
            error(frame, expected) + 2. < error(frame, other),
            "wrong camera at {i}"
        );
    }
}

#[test]
fn unused_cuts_do_not_turn_a_single_camera_section_into_a_multicamera_take() {
    let dir = Temp::new();
    let (mut s, id) = scene(&dir);
    for (first, last, enabled, camera, label) in [
        (2, 9, false, "wide", "全景机位"),
        (14, 20, true, "wide", "全景机位"),
        (3, 5, true, "close", "来电者特写"),
        // Frames 6..9 use the explicit wide cut, 10..11 use the same fallback.
        (7, 11, true, "wide", "全景机位"),
    ] {
        let still = photo(&mut s, id, camera, first);
        let task = s
            .stage_render_video(
                id,
                StageVideoOptions {
                    opening_node_id: Some(still),
                    ..options(first, last, enabled)
                },
            )
            .unwrap();
        let video = complete(&mut s, task);
        let entry = video_record(&s, id, video);
        assert_eq!(entry.camera_id, camera);
        assert_eq!(entry.camera_name, label);
        let snap = snapshot(&s, id, &entry.snapshot_id);
        assert_eq!(snap.camera_id.as_deref(), Some(camera));
        let node = s.node(video).unwrap();
        for field in [&entry.prompt, &entry.camera_name, &node.title, &node.prompt] {
            assert!(field.contains(label), "{field}");
            assert!(
                !field.contains("多机位") && !field.contains("分镜切镜"),
                "{field}"
            );
        }
    }
}

fn with_target(dir: &Temp) -> (Session, Id, Id) {
    let (mut s, id) = scene(dir);
    let job = s.stage_render_video(id, options(0, 3, false)).unwrap();
    let target = complete(&mut s, job);
    assert_eq!(s.node(target).unwrap().roll.len(), 1);
    assert!(latest(&s, id).is_some());
    (s, id, target)
}

fn append(s: &mut Session, stage: Id, target: Id) -> Id {
    s.stage_render_video(
        stage,
        StageVideoOptions {
            target_video_node: Some(target),
            ..options(0, 10, true)
        },
    )
    .unwrap()
}

#[test]
fn cancellation_preserves_the_previous_snapshot_and_candidate() {
    let dir = Temp::new();
    let (mut s, id, target) = with_target(&dir);
    let before = Checkpoint::take(&s, id);
    let board = s.board.to_json().unwrap();
    let task = append(&mut s, id, target);
    assert!(s.jobs.cancel(task));
    let receipt = wait(&mut s, task);
    assert_eq!(receipt.status, "cancelled");
    assert!(receipt.take_id.is_none());
    before.verify(&s, id);
    assert!(board == s.board.to_json().unwrap());
}

#[test]
fn removing_the_explicit_target_does_not_create_an_unrequested_node() {
    let dir = Temp::new();
    let (mut s, id, target) = with_target(&dir);
    let before = Checkpoint::take(&s, id);
    let old = s.node(target).unwrap().roll.clone();
    let task = append(&mut s, id, target);
    s.delete(&[target]).unwrap();
    let edited = s.board.to_json().unwrap();
    let receipt = wait(&mut s, task);
    assert!(matches!(receipt.status, "cancelled" | "failed"));
    assert!(receipt.take_id.is_none());
    assert!(s.board.to_json().unwrap() == edited);
    before.verify(&s, id);
    assert!(s.undo());
    assert_eq!(s.node(target).unwrap().roll, old);
}

#[test]
fn unreadable_history_does_not_advance_the_latest_snapshot_or_replace_the_main() {
    let dir = Temp::new();
    let (mut s, id, target) = with_target(&dir);
    let mut before = Checkpoint::take(&s, id);
    let board = s.board.to_json().unwrap();
    let task = append(&mut s, id, target);
    let file = s.root.join(stage_history_rel(stage_id(&s, id)));
    fs::write(&file, b"incomplete history").unwrap();
    before.files.insert(file, b"incomplete history".to_vec());
    let receipt = wait(&mut s, task);
    assert_eq!(receipt.status, "failed");
    before.verify(&s, id);
    assert!(s.board.to_json().unwrap() == board);
}

// Simulate a project directory that becomes read-only while keeping its
// existing snapshots subdirectory writable. A corrupt JSON fixture alone
// would fail earlier, before the new media and snapshot were attached.
#[cfg(unix)]
fn deny_history_commit(file: &Path) -> Option<impl Drop> {
    use std::os::unix::fs::PermissionsExt;
    struct Reset(PathBuf, fs::Permissions);
    impl Drop for Reset {
        fn drop(&mut self) {
            fs::set_permissions(&self.0, self.1.clone()).unwrap();
        }
    }
    let parent = file.parent().unwrap();
    let original = fs::metadata(parent).unwrap().permissions();
    let protected = fs::Permissions::from_mode(original.mode() & !0o222);
    let reset = Reset(parent.to_owned(), original);
    fs::set_permissions(parent, protected).unwrap();
    let probe = file.with_extension("probe");
    match fs::File::create_new(&probe) {
        Ok(f) => {
            // A privileged CI account can bypass directory mode bits.
            drop(f);
            fs::remove_file(probe).unwrap();
            return None;
        }
        Err(err) => assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied),
    }
    let snapshot_probe = parent.join("snapshots").join("probe");
    drop(fs::File::create_new(&snapshot_probe).unwrap());
    fs::remove_file(snapshot_probe).unwrap();
    Some(reset)
}

#[cfg(windows)]
fn deny_history_commit(file: &Path) -> Option<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    // Permit readers while preventing replacement of the destination file.
    Some(
        fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(file)
            .unwrap(),
    )
}

#[cfg(any(unix, windows))]
#[test]
fn failed_history_commit_rolls_back_the_new_snapshot_and_candidate() {
    let dir = Temp::new();
    let (mut s, id, target) = with_target(&dir);
    let before = Checkpoint::take(&s, id);
    let board = s.board.to_json().unwrap();
    let task = append(&mut s, id, target);
    let file = s.root.join(stage_history_rel(stage_id(&s, id)));
    let Some(guard) = deny_history_commit(&file) else {
        assert!(s.jobs.cancel(task));
        wait(&mut s, task);
        before.verify(&s, id);
        eprintln!("Directory mode bits are not enforced for this account");
        return;
    };
    assert_eq!(s.stage_list_history(id).unwrap().len(), 1);
    let receipt = wait(&mut s, task);
    drop(guard);
    assert_eq!(receipt.status, "failed", "{}", receipt.message);
    assert!(receipt.take_id.is_none());
    before.verify(&s, id);
    assert!(s.board.to_json().unwrap() == board);
}

#[test]
fn cancelling_an_older_export_cannot_discard_the_newer_photograph() {
    let dir = Temp::new();
    let (mut s, id) = scene(&dir);
    let original = photo(&mut s, id, "wide", 0);
    let job = s.stage_render_video(id, options(0, 11, true)).unwrap();
    let current = photo(&mut s, id, "close", 4);
    let recent = latest(&s, id);
    assert!(s.jobs.cancel(job));
    assert_eq!(wait(&mut s, job).status, "cancelled");
    assert_eq!(latest(&s, id), recent);
    let history = s.stage_list_history(id).unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].node_id, Some(original));
    assert_eq!(history[1].node_id, Some(current));
    assert_eq!(recent.as_ref(), Some(&history[1].snapshot_id));
    let folder = s.root.join(stage_dir(stage_id(&s, id))).join("snapshots");
    assert_eq!(read_assets(&folder).len(), 2);
    assert!(
        s.node(current)
            .unwrap()
            .image
            .as_ref()
            .is_some_and(|p| s.root.join(p).is_file())
    );
}

#[test]
fn a_late_preview_does_not_replace_a_newer_photo_as_latest_after_reopen() {
    let dir = Temp::new();
    let (mut s, id) = scene(&dir);
    let old = photo(&mut s, id, "wide", 0);
    let initial = latest(&s, id).unwrap();
    let task = s
        .stage_render_video(
            id,
            StageVideoOptions {
                opening_node_id: Some(old),
                ..options(0, 10, false)
            },
        )
        .unwrap();
    let newer = photo(&mut s, id, "close", 6);
    let recent = latest(&s, id).unwrap();
    assert_ne!(recent, initial);
    assert_eq!(s.jobs.receipt(task).unwrap().status, "running");
    let video = complete(&mut s, task);
    let record = video_record(&s, id, video);
    assert_ne!(record.snapshot_id, recent);
    assert_eq!(latest(&s, id).as_deref(), Some(recent.as_str()));
    s.flush().unwrap();
    drop(s);
    let reopened = Session::open(dir.0.clone()).unwrap();
    assert_eq!(latest(&reopened, id).as_deref(), Some(recent.as_str()));
    let entries = reopened.stage_list_history(id).unwrap();
    assert_eq!(entries.len(), 3);
    assert!(
        entries
            .iter()
            .any(|r| r.node_id == Some(newer) && r.snapshot_id == recent)
    );
    assert_eq!(
        snapshot(&reopened, id, &record.snapshot_id).frame_range,
        [0, 10]
    );
    assert_eq!(snapshot(&reopened, id, &recent).frame_range, [6, 6]);
    assert!(reopened.node(video).unwrap().roll.main().is_some());
}
