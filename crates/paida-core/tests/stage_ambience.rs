//! The 3D exporter works with an explicit local audio node only. Exercise the
//! actual packaged-media interfaces including AAC decode, not a stub encoder.
use paida_core::{
    Session,
    audio::{AudioMetadata, NORMALIZED_SAMPLE_RATE},
    canvas::{Id, Kind},
    jobs::Receipt,
    media,
    project::{MEDIA, uid},
    stage::{StageVideoOptions, stage_snapshot_rel},
    stage3d::StageSnapshot,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
    thread,
    time::{Duration, Instant},
};

const RATE: usize = NORMALIZED_SAMPLE_RATE as usize;

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("paida-stage-ambience-{}", uid()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn scene(temp: &Temp) -> (Session, Id) {
    let mut session = Session::open(temp.0.clone()).unwrap();
    let id = session
        .stage_create([0., 0.], Some("双人机位"), Some("office"))
        .unwrap();
    (session, id)
}

// Deterministic low-level test noise. No network, microphone or real media.
fn noise(i: usize) -> i16 {
    let n = (i as u32).wrapping_mul(1664525).wrapping_add(1013904223);
    let m = (n ^ (n >> 11)).wrapping_mul(2246822519);
    ((m >> 21) as i16) - 1024
}

fn wav(frames: usize, channels: u16, sample: impl Fn(usize, u16) -> i16) -> Vec<u8> {
    let size = (frames * usize::from(channels) * 2) as u32;
    let mut data = Vec::new();
    data.extend(b"RIFF");
    data.extend((size + 36).to_le_bytes());
    data.extend(b"WAVEfmt ");
    data.extend(16_u32.to_le_bytes());
    data.extend(1_u16.to_le_bytes());
    data.extend(channels.to_le_bytes());
    data.extend(NORMALIZED_SAMPLE_RATE.to_le_bytes());
    data.extend((NORMALIZED_SAMPLE_RATE * u32::from(channels) * 2).to_le_bytes());
    data.extend((channels * 2).to_le_bytes());
    data.extend(16_u16.to_le_bytes());
    data.extend(b"data");
    data.extend(size.to_le_bytes());
    for i in 0..frames {
        for ch in 0..channels {
            data.extend(sample(i, ch).to_le_bytes());
        }
    }
    data
}

fn add_audio(session: &mut Session, input: &[u8]) -> Id {
    let result = session
        .publish_generated_audio_bytes(
            None,
            "wav",
            input,
            AudioMetadata::default(),
            &[],
            false,
            &AtomicBool::new(false),
        )
        .unwrap();
    result.node_id
}

fn asset(s: &Session, id: Id) -> PathBuf {
    s.root
        .join(&s.node(id).unwrap().audio.as_ref().unwrap().file)
}

fn options(audio: Option<Id>) -> StageVideoOptions {
    StageVideoOptions {
        ambience_node_id: audio,
        camera_id: Some("cam-1".into()),
        start_frame: Some(0),
        end_frame: Some(11),
        fps: Some(24),
        width: Some(192),
        height: Some(128),
        ..Default::default()
    }
}

fn wait(s: &mut Session, task: Id) -> Receipt {
    let start = Instant::now();
    loop {
        s.collect_media();
        let receipt = s.jobs.receipt(task).unwrap();
        if !matches!(receipt.status, "running" | "stopping") {
            return receipt.clone();
        }
        assert!(start.elapsed() < Duration::from_secs(45), "job timed out");
        thread::sleep(Duration::from_millis(10));
    }
}

fn archive(s: &Session) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(s.root.join(MEDIA))
        .unwrap()
        .map(|f| f.unwrap().file_name().to_str().unwrap().to_owned())
        .collect();
    names.sort();
    names
}

fn probe(file: &Path) -> Vec<serde_json::Value> {
    let result = media::capture(
        Command::new(media::binary("ffprobe"))
            .args([
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-count_frames",
                "-show_entries",
                "stream=codec_type,codec_name,duration,channels,nb_read_frames",
                "-of",
                "json",
            ])
            .arg(file),
    )
    .unwrap();
    serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap()["streams"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn explicit_local_track_applies_to_all_124_frames_and_survives_reopen() {
    let temp = Temp::new();
    let (mut s, stage) = scene(&temp);
    let samples = RATE * 124 / 24;
    let sound = add_audio(&mut s, &wav(samples, 2, |i, ch| noise(i + usize::from(ch))));
    let source = asset(&s, sound);
    let original = fs::read(&source).unwrap();
    let mut opts = options(Some(sound));
    opts.end_frame = Some(123);
    let task = s.stage_render_video(stage, opts).unwrap();
    let receipt = wait(&mut s, task);
    assert_eq!(receipt.status, "completed", "{}", receipt.message);
    assert!(receipt.service_id.is_none() && receipt.external_id.is_none());
    let video = receipt.node_id.unwrap();
    assert!(s.board.has_link(stage, video));
    assert!(s.board.has_link(sound, video));
    let clip = s.node(video).unwrap().roll.main().unwrap().clone();
    let streams = probe(&s.root.join(&clip.file));
    assert_eq!(streams.len(), 2);
    assert_eq!(streams[0]["nb_read_frames"], "124");
    assert_eq!(streams[1]["codec_name"], "aac");
    assert_eq!(streams[1]["channels"], 2);
    for stream in streams {
        let duration = stream["duration"].as_str().unwrap().parse::<f64>().unwrap();
        assert!((duration - 124.0 / 24.0).abs() < 0.001);
    }
    let history = s.stage_list_history(stage).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].file, clip.file);
    assert!(history[0].prompt.contains("本地环境声"));
    assert!(history[0].prompt.contains("124 帧，24 帧/秒，5.17 秒"));
    assert!(s.linked_images(video).is_empty());
    assert!(s.linked_texts(video).is_empty());
    let stage_id = &s.node(stage).unwrap().stage.as_ref().unwrap().stage_id;
    let file = stage_snapshot_rel(stage_id, &history[0].snapshot_id);
    let saved: StageSnapshot =
        serde_json::from_slice(&fs::read(s.root.join(file)).unwrap()).unwrap();
    let binding = saved
        .bound_refs
        .iter()
        .find(|r| r.role == "ambience")
        .unwrap();
    assert_eq!(binding.node_id, sound);
    assert_eq!(
        binding.entity_id,
        format!(
            "audio-{}",
            s.node(sound).unwrap().audio.as_ref().unwrap().id
        )
    );
    assert!(!s.node(video).unwrap().prompt.contains("本地环境声"));
    assert!(clip.generation.is_none());
    assert_eq!(fs::read(&source).unwrap(), original);
    assert!(archive(&s).iter().all(|name| !name.contains(".part")));
    assert!(s.undo());
    assert!(s.board.get(video).is_none());
    assert!(s.redo());
    assert!(s.board.has_link(sound, video));
    s.flush().unwrap();
    drop(s);
    let reopened = Session::open(temp.0.clone()).unwrap();
    assert_eq!(
        reopened.node(video).unwrap().roll.main().unwrap().id,
        clip.id
    );
    assert_eq!(reopened.stage_list_history(stage).unwrap(), history);
    assert!(reopened.board.has_link(sound, video));
    assert_eq!(fs::read(&source).unwrap(), original);
}

#[test]
fn linked_audio_is_never_automatic_and_an_explicit_take_does_not_replace_the_main() {
    let temp = Temp::new();
    let (mut s, stage) = scene(&temp);
    let sound = add_audio(&mut s, &wav(RATE, 1, |i, _| noise(i)));
    s.link(sound, stage, true).unwrap();
    let task = s.stage_render_video(stage, options(None)).unwrap();
    let first = wait(&mut s, task);
    assert_eq!(first.status, "completed", "{}", first.message);
    let video = first.node_id.unwrap();
    let main = s.node(video).unwrap().roll.main().unwrap().clone();
    let bytes = fs::read(s.root.join(&main.file)).unwrap();
    assert_eq!(probe(&s.root.join(&main.file)).len(), 1);
    assert!(!s.board.has_link(sound, video));

    let mut opts = options(Some(sound));
    opts.target_video_node = Some(video);
    opts.start_frame = Some(5);
    opts.end_frame = Some(17);
    opts.fps = Some(29);
    let task = s.stage_render_video(stage, opts).unwrap();
    let receipt = wait(&mut s, task);
    assert_eq!(receipt.status, "completed", "{}", receipt.message);
    assert_eq!(receipt.node_id, Some(video));
    let roll = &s.node(video).unwrap().roll;
    assert_eq!(roll.len(), 2);
    assert_eq!(roll.main().unwrap().id, main.id);
    let new_take = roll.clip(receipt.take_id.unwrap()).unwrap();
    let streams = probe(&s.root.join(&new_take.file));
    assert_eq!(streams[0]["nb_read_frames"], "13");
    assert_eq!(streams[1]["codec_name"], "aac");
    assert_eq!(streams[1]["channels"], 1);
    assert_eq!(fs::read(s.root.join(&main.file)).unwrap(), bytes);
    assert!(!s.board.has_link(sound, video));
    assert_eq!(s.stage_list_history(stage).unwrap().len(), 2);
}

fn reject(s: &mut Session, stage: Id, sound: Id, fragment: &str) {
    let before = s.board.to_json().unwrap();
    let count = s.jobs.receipts().count();
    let files = archive(s);
    let error = s
        .stage_render_video(stage, options(Some(sound)))
        .unwrap_err();
    assert!(error.contains(fragment), "wanted {fragment}, got {error}");
    assert_eq!(s.board.to_json().unwrap(), before);
    assert_eq!(s.jobs.receipts().count(), count);
    assert_eq!(archive(s), files);
    assert!(s.stage_list_history(stage).unwrap().is_empty());
}

#[test]
fn reject_missing_wrong_and_non_pcm_sources_before_publishing() {
    let temp = Temp::new();
    let (mut s, stage) = scene(&temp);
    let empty = s.create(Kind::Audio, [800.0, 0.0], "空音频", "").unwrap();
    reject(&mut s, stage, empty, "还没有音频");
    reject(&mut s, stage, stage, "音频节点");
    reject(&mut s, stage, 9999, "节点不存在");

    let sound = add_audio(&mut s, &wav(RATE, 1, |i, _| noise(i)));
    let path = asset(&s, sound);
    fs::write(&path, b"bad audio").unwrap();
    reject(&mut s, stage, sound, "损坏或已替换");
    fs::write(&path, wav(RATE, 2, |i, _| noise(i))).unwrap();
    reject(&mut s, stage, sound, "导入时");
    fs::write(&path, wav(RATE, 1, |i, _| noise(i) * 3)).unwrap();
    reject(&mut s, stage, sound, "导入波形");
    fs::remove_file(&path).unwrap();
    reject(&mut s, stage, sound, "源文件缺失");
}

#[cfg(unix)]
#[test]
fn rejects_audio_symlink_even_when_its_target_is_a_valid_wav() {
    let temp = Temp::new();
    let other = Temp::new();
    let (mut s, stage) = scene(&temp);
    let sound = add_audio(&mut s, &wav(RATE, 1, |i, _| noise(i)));
    let orig = asset(&s, sound);
    let external = other.0.join("outside.wav");
    fs::rename(&orig, &external).unwrap();
    std::os::unix::fs::symlink(&external, &orig).unwrap();
    reject(&mut s, stage, sound, "路径不安全");
    assert!(external.is_file());
}

#[test]
fn reject_one_frame_short_before_submitting_even_if_ms_match() {
    let temp = Temp::new();
    let (mut s, stage) = scene(&temp);
    let sound = add_audio(&mut s, &wav(RATE / 2 - 1, 1, |i, _| noise(i)));
    assert_eq!(
        s.node(sound).unwrap().audio.as_ref().unwrap().duration_ms,
        500
    );
    reject(&mut s, stage, sound, "时长不足");
}

#[test]
fn reject_dc_impulses_subthreshold_and_out_of_range_audio() {
    let temp = Temp::new();
    let (mut s, stage) = scene(&temp);
    for (data, error) in [
        (wav(RATE, 1, |_, _| 0), "静音"),
        (wav(RATE, 1, |_, _| 16384), "静音"),
        (wav(RATE, 1, |i, _| noise(i) / 100), "电平过低"),
        (
            wav(RATE, 1, |i, _| if i == RATE / 4 { 32767 } else { 0 }),
            "不连续",
        ),
        (
            wav(RATE, 1, |i, _| if i >= RATE / 2 { noise(i) } else { 0 }),
            "静音",
        ),
        (
            wav(RATE, 2, |i, ch| if ch == 0 { noise(i) } else { -noise(i) }),
            "静音",
        ),
        (
            wav(RATE, 1, |i, _| if i < RATE / 4 { noise(i) } else { 0 }),
            "不连续",
        ),
    ] {
        let sound = add_audio(&mut s, &data);
        reject(&mut s, stage, sound, error);
    }
}

#[test]
fn source_replaced_at_same_path_during_render_leaves_no_candidate_or_temp_files() {
    let temp = Temp::new();
    let (mut s, stage) = scene(&temp);
    let sound = add_audio(&mut s, &wav(RATE, 1, |i, _| noise(i)));
    let dest = s.create(Kind::Video, [500.0, 400.0], "原节点", "").unwrap();
    let before = archive(&s);
    let mut opts = options(Some(sound));
    opts.target_video_node = Some(dest);
    let task = s.stage_render_video(stage, opts).unwrap();
    // The replacement is valid audio of identical duration and channel count.
    let file = asset(&s, sound);
    let replacement = wav(RATE, 1, |i, _| noise(i + 97));
    fs::write(&file, &replacement).unwrap();
    let receipt = wait(&mut s, task);
    assert_eq!(receipt.status, "failed", "{}", receipt.message);
    assert!(receipt.message.contains("已替换"));
    assert!(s.node(dest).unwrap().roll.is_empty());
    assert!(s.stage_list_history(stage).unwrap().is_empty());
    assert_eq!(fs::read(file).unwrap(), replacement);
    assert_eq!(archive(&s), before);
}

#[test]
fn cancelled_render_and_removed_sound_do_not_create_an_orphan_video() {
    let temp = Temp::new();
    let (mut s, stage) = scene(&temp);
    let sound = add_audio(&mut s, &wav(RATE, 1, |i, _| noise(i)));
    let before = archive(&s);
    let task = s.stage_render_video(stage, options(Some(sound))).unwrap();
    assert!(s.jobs.cancel(task));
    let receipt = wait(&mut s, task);
    assert_eq!(receipt.status, "cancelled");
    assert_eq!(archive(&s), before);

    let task = s.stage_render_video(stage, options(Some(sound))).unwrap();
    s.delete(&[sound]).unwrap();
    let failed = wait(&mut s, task);
    assert_eq!(failed.status, "failed");
    assert!(failed.message.contains("环境声节点不存在"));
    assert_eq!(archive(&s), before);
    assert!(s.stage_list_history(stage).unwrap().is_empty());
}

#[test]
fn corrupt_history_is_not_overwritten_and_leaves_no_new_node_or_wires() {
    let temp = Temp::new();
    let (mut s, stage) = scene(&temp);
    let sound = add_audio(&mut s, &wav(RATE, 1, |i, _| noise(i)));
    let before = archive(&s);
    let wires = s.board.link_count();
    let id = s
        .node(stage)
        .unwrap()
        .stage
        .as_ref()
        .unwrap()
        .stage_id
        .clone();
    let history = s.root.join(paida_core::stage::stage_history_rel(&id));
    let task = s.stage_render_video(stage, options(Some(sound))).unwrap();
    fs::write(&history, b"unreadable-history").unwrap();
    let failed = wait(&mut s, task);
    assert_eq!(failed.status, "failed");
    assert!(failed.message.contains("历史记录损坏"));
    assert_eq!(fs::read(history).unwrap(), b"unreadable-history");
    assert_eq!(s.board.link_count(), wires);
    assert!(s.board.outputs(sound).is_empty());
    assert!(s.board.outputs(stage).is_empty());
    assert_eq!(archive(&s), before);
}

#[test]
fn copied_project_keeps_opening_and_sound_bindings_without_an_audio_file_dependency_for_playback() {
    let temp = Temp::new();
    let copies = Temp::new();
    let (mut s, stage) = scene(&temp);
    let still = s
        .stage_capture(
            stage,
            paida_core::stage::StageCaptureOptions {
                camera_id: Some("cam-1".into()),
                width: Some(192),
                height: Some(128),
                ..Default::default()
            },
        )
        .unwrap();
    let photo = still.created_nodes[0];
    let sound = add_audio(&mut s, &wav(RATE, 1, |i, _| noise(i)));
    let mut opts = options(Some(sound));
    opts.opening_node_id = Some(photo);
    let task = s.stage_render_video(stage, opts).unwrap();
    let receipt = wait(&mut s, task);
    assert_eq!(receipt.status, "completed", "{}", receipt.message);
    let video = receipt.node_id.unwrap();
    let original = s.node(video).unwrap().roll.main().unwrap().clone();
    let content = fs::read(s.root.join(&original.file)).unwrap();

    s.copy_library = Some(copies.0.clone());
    s.flush().unwrap();
    let task = s.duplicate_project(Some("含环境声的副本".into())).unwrap();
    let copied = wait(&mut s, task);
    assert_eq!(copied.status, "completed", "{}", copied.message);
    let dir = s.jobs.ready_projects.pop().unwrap();
    drop(s);
    drop(temp);

    let mut copy = Session::open(dir).unwrap();
    let history = copy.stage_list_history(stage).unwrap();
    let entry = history.iter().find(|e| e.node_id == Some(video)).unwrap();
    let stage_id = &copy.node(stage).unwrap().stage.as_ref().unwrap().stage_id;
    let path = stage_snapshot_rel(stage_id, &entry.snapshot_id);
    let snapshot: StageSnapshot =
        serde_json::from_slice(&fs::read(copy.root.join(path)).unwrap()).unwrap();
    assert!(
        snapshot
            .bound_refs
            .iter()
            .any(|r| r.role == "ambience" && r.node_id == sound)
    );
    assert!(
        snapshot
            .bound_refs
            .iter()
            .any(|r| r.role == "opening" && r.node_id == photo)
    );
    assert!(copy.board.has_link(sound, video));
    assert!(copy.linked_images(video).is_empty());
    assert_eq!(fs::read(copy.root.join(&original.file)).unwrap(), content);

    // The exported clip is self-contained. Resending a historical shot must
    // not silently pull audio from a new node after the source was removed.
    let source = asset(&copy, sound);
    copy.delete(&[sound]).unwrap();
    fs::remove_file(source).unwrap();
    let resent = copy.stage_history_resend(stage, &entry.id).unwrap();
    let clip = copy.node(resent).unwrap().roll.main().unwrap();
    assert_eq!(fs::read(copy.root.join(&clip.file)).unwrap(), content);
    assert_eq!(probe(&copy.root.join(&clip.file))[1]["codec_name"], "aac");
    assert_eq!(copy.board.inputs(resent), vec![stage]);
}
