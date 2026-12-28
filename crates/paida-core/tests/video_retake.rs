//! Real H.264 fixtures, verifiable frame boundaries and stale-input defenses.
#[path = "video_retake/prepare.rs"]
mod prepare;

use paida_core::{
    Session,
    canvas::{Id, Kind},
    jobs::Receipt,
    media,
    project::{MEDIA, uid},
    video::{Clip, Retake, RetakeFit, RetakeRecord, probe_retake_source},
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, OnceLock, atomic::AtomicBool, mpsc},
    thread,
    time::{Duration, Instant},
};

const PIXELS: usize = 96 * 64;
const YUV: usize = PIXELS * 3 / 2;

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        // A URL fragment delimiter must stay in the project path, never
        // become part of FFmpeg's base URL for the concat playlist.
        let dir = std::env::temp_dir().join(format!("paida retake #{}", uid()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(cmd: &mut Command) -> Vec<u8> {
    media::capture_bounded(cmd, Duration::from_secs(50), None)
        .unwrap()
        .stdout
}

fn video(patch: bool, sound: bool, fps: u32, extra: &[&str]) -> Vec<u8> {
    let temp = Temp::new();
    let raw = temp.0.join("luma.bin");
    let dest = temp.0.join("source.mp4");
    let mut frames = vec![128_u8; 48 * YUV];
    for (i, frame) in frames.chunks_exact_mut(YUV).enumerate() {
        let value = if patch {
            88 + i as u8 * 3
        } else {
            28 + (i % 24) as u8
        };
        frame[..PIXELS].fill(value);
    }
    fs::write(&raw, frames).unwrap();
    let mut c = Command::new(media::binary("ffmpeg"));
    c.args([
        "-v",
        "error",
        "-nostdin",
        "-f",
        "rawvideo",
        "-pixel_format",
        "yuv420p",
        "-video_size",
        "96x64",
        "-framerate",
        &fps.to_string(),
        "-i",
    ])
    .arg(raw);
    if sound {
        let duration = 48. / f64::from(fps);
        let seed = if patch { 2 } else { 1 };
        c.args([
            "-f",
            "lavfi",
            "-i",
            &format!("anoisesrc=r=48000:d={duration}:a=0.1:seed={seed}"),
            "-c:a",
            "aac",
        ]);
    }
    c.args([
        "-c:v",
        "libx264",
        "-threads",
        "1",
        "-crf",
        "16",
        "-g",
        &fps.to_string(),
        "-sc_threshold",
        "0",
        "-bf",
        "0",
        "-colorspace",
        "bt709",
        "-color_range",
        "tv",
        "-vf",
        "setsar=0",
    ]);
    run(c.args(extra).arg(&dest));
    fs::read(dest).unwrap()
}

fn pair() -> &'static [Vec<u8>; 2] {
    static INPUTS: OnceLock<[Vec<u8>; 2]> = OnceLock::new();
    INPUTS.get_or_init(|| {
        let mut pair = [video(false, true, 24, &[]), video(true, true, 24, &[])];
        let cap = pair[0].len().max(pair[1].len()) + 8;
        for b in &mut pair {
            let n = (cap - b.len()) as u32;
            b.extend(n.to_be_bytes());
            b.extend(b"free");
            b.resize(cap, 0);
        }
        pair
    })
}

fn wait(s: &mut Session, id: Id) -> Receipt {
    let begin = Instant::now();
    loop {
        s.collect_media();
        let r = s.jobs.receipt(id).unwrap();
        if !matches!(r.status, "running" | "stopping") {
            return r.clone();
        }
        assert!(begin.elapsed() < Duration::from_secs(50));
        thread::sleep(Duration::from_millis(10));
    }
}
fn done(s: &mut Session, id: Id) -> Receipt {
    let r = wait(s, id);
    assert_eq!(r.status, "completed", "{}", r.message);
    assert!(r.external_id.is_none() && r.service_id.is_none());
    r
}
fn film(s: &mut Session, title: &str, bytes: Vec<u8>) -> (Id, Id) {
    let n = s
        .create(Kind::Video, [40., 50.], title, "原来的描述")
        .unwrap();
    let task = s.upload(Some(n), "mp4", bytes).unwrap();
    (n, done(s, task).take_id.unwrap())
}
fn setup(temp: &Temp) -> (Session, Retake) {
    setup_in(Session::open(temp.0.clone()).unwrap())
}

fn drama(temp: &Temp) -> (Session, Retake) {
    setup_in(Session::create_project(&temp.0, paida_core::canvas::ProjectKind::Drama).unwrap())
}

fn setup_in(mut session: Session) -> (Session, Retake) {
    let (node_id, take_id) = film(&mut session, "原片", pair()[0].clone());
    let (patch_node_id, patch_take_id) = film(&mut session, "补拍", pair()[1].clone());
    let request = Retake {
        node_id,
        take_id,
        patch_node_id,
        patch_take_id,
        start: 8,
        end: 24,
        patch_start: 12,
        patch_end: 28,
        fps: 24,
        fit: RetakeFit::Exact,
        audio_mode: paida_core::video::RetakeAudioMode::KeepOriginal,
        source: None,
        patch: None,
    };
    (session, request)
}

fn clip(s: &Session, n: Id, t: Id) -> &Clip {
    s.node(n).unwrap().roll.clip(t).unwrap()
}
fn root_of(s: &Session, node: Id, take: Id) -> PathBuf {
    s.root.join(&clip(s, node, take).file)
}
fn picture(p: &Path) -> Vec<u8> {
    run(Command::new(media::binary("ffmpeg"))
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(p)
        .args([
            "-map",
            "0:v:0",
            "-pix_fmt",
            "yuv420p",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "pipe:1",
        ]))
}
fn audio(p: &Path) -> Vec<u8> {
    run(Command::new(media::binary("ffmpeg"))
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(p)
        .args(["-map", "0:a:0", "-c:a", "pcm_s16le", "-f", "wav", "pipe:1"]))
}
fn assets(s: &Session) -> BTreeMap<PathBuf, Vec<u8>> {
    fs::read_dir(s.root.join(MEDIA))
        .unwrap()
        .map(|item| {
            let p = item.unwrap().path();
            assert!(
                p.is_file(),
                "unexpected directory after retake: {:?}",
                p.file_name()
            );
            let data = fs::read(&p).unwrap();
            (p, data)
        })
        .collect()
}

fn middle(yuv: &[u8], frame: usize) -> u8 {
    yuv[frame * YUV + PIXELS / 2]
}

fn verify(s: &Session, edit: &Retake, file: &Path) {
    let base = picture(&root_of(s, edit.node_id, edit.take_id));
    let patch = picture(&root_of(s, edit.patch_node_id, edit.patch_take_id));
    let output = picture(file);
    assert_eq!(output.len(), 48 * YUV);
    let (a, b, p, q) = (
        edit.start as usize,
        edit.end as usize,
        edit.patch_start as usize,
        edit.patch_end as usize,
    );
    for i in 0..48 {
        let target = if (a..b).contains(&i) {
            let j = if b - a == 1 {
                0
            } else {
                ((i - a) * (q - p - 1) + (b - a - 1) / 2) / (b - a - 1)
            };
            middle(&patch, p + j)
        } else {
            middle(&base, i)
        };
        let actual = middle(&output, i);
        assert!(
            target.abs_diff(actual) <= 1,
            "frame {i} expected {target}, saw {actual}"
        );
    }
}

#[test]
fn smart_cut_preserves_all_pixels_outside_range_and_exact_original_audio() {
    let temp = Temp::new();
    let (mut s, mut edit) = setup(&temp);
    let before = s.board.to_json().unwrap();
    let root = s.root.clone();
    let original = clip(&s, edit.node_id, edit.take_id).clone();
    let replacement = clip(&s, edit.patch_node_id, edit.patch_take_id).clone();
    let stop = AtomicBool::new(false);
    let base = probe_retake_source(&root, &original, &stop).unwrap();
    let insert = probe_retake_source(&root, &replacement, &stop).unwrap();
    assert_eq!((base.frames, base.fps, base.has_audio), (48, 24, true));
    assert_eq!(base.fingerprint().len(), 64);
    assert!(!format!("{base:?}").contains(base.fingerprint()));
    edit.source = Some(base.clone());
    edit.patch = Some(insert.clone());
    assert_eq!(edit.validate(), Ok(16));
    let task = s.video_retake(edit.clone()).unwrap();
    assert!(s.video_retake(edit.clone()).is_err());
    let receipt = done(&mut s, task);
    assert_eq!(receipt.node_id, Some(edit.node_id));
    let id = receipt.take_id.unwrap();
    let node = s.node(edit.node_id).unwrap();
    assert_eq!(node.roll.len(), 2);
    assert_eq!(node.roll.main(), Some(&original));
    assert_eq!(node.prompt, "原来的描述");
    let out = clip(&s, edit.node_id, id).clone();
    assert!(out.is_local_retake() && !out.is_local_recut());
    assert_eq!(out.prompt.as_deref(), Some("局部重拍 · 8–23 帧 · 沿用原声"));
    let map = out.retake.as_ref().unwrap();
    assert!(map.valid() && map.matches(&base) && map.matches_patch(&insert));
    assert!(map.copied_surroundings && map.kept_audio);
    assert!(out.generation.is_none());
    assert_eq!(out.duration, original.duration);
    assert_eq!([out.width, out.height], [96, 64]);
    assert!(root.join(out.poster()).is_file());
    let output = root.join(&out.file);
    verify(&s, &edit, &output);
    let pixels = picture(&output);
    let initial = picture(&root.join(&original.file));
    assert!(pixels[..8 * YUV] == initial[..8 * YUV] && pixels[24 * YUV..] == initial[24 * YUV..]);
    assert!(audio(&output) == audio(&root.join(&original.file)));
    assert!(audio(&output) != audio(&root.join(&replacement.file)));
    assert!(fs::read(root.join(&original.file)).unwrap() == pair()[0]);
    assert!(s.undo());
    assert_eq!(s.board.to_json().unwrap(), before);
    assert!(s.redo());
    assert!(s.choose(edit.node_id, id));
    s.jobs.note("已将 V2 设为主视频，可撤销");
    assert!(s.undo());
    assert_eq!(s.node(edit.node_id).unwrap().roll.main(), Some(&original));
    assert_eq!(s.jobs.message, "已撤销选片，主视频为 V1");
    assert!(s.redo());
    assert_eq!(s.jobs.message, "已重做选片，主视频为 V2");
    s.flush().unwrap();
    drop(s);
    let reopened = Session::open(temp.0.clone()).unwrap();
    assert_eq!(reopened.node(edit.node_id).unwrap().roll.main(), Some(&out));
}

#[test]
fn non_keyframe_edits_stretch_both_ways_and_lock_original_endpoints() {
    let tmp = Temp::new();
    let (mut s, source) = setup(&tmp);
    for (start, end, patch_start, patch_end) in [
        // 7/24 seconds rounds UP to the nearest microsecond. The concat
        // boundary still has to exclude frame 7 from the original prefix.
        (7, 24, 8, 16),
        (0, 11, 10, 42),
        (35, 48, 14, 16),
        (0, 48, 0, 48),
        (10, 12, 0, 48),
    ] {
        let edit = Retake {
            start,
            end,
            patch_start,
            patch_end,
            fit: RetakeFit::Stretch,
            ..source.clone()
        };
        let task = s.video_retake(edit.clone()).unwrap();
        let answer = done(&mut s, task);
        let take = answer.take_id.unwrap();
        let record = clip(&s, edit.node_id, take).retake.as_ref().unwrap();
        assert!(record.valid() && record.kept_audio);
        if end == 11 {
            assert!(!record.copied_surroundings);
        } else if end == 24 {
            assert!(record.copied_surroundings);
        }
        let path = root_of(&s, edit.node_id, take);
        verify(&s, &edit, &path);
        assert!(audio(&path) == audio(&root_of(&s, edit.node_id, edit.take_id)));
    }
}

#[test]
fn a_silent_original_stays_silent_and_an_alternate_take_can_supply_the_insert() {
    let tmp = Temp::new();
    let mut s = Session::open(tmp.0.clone()).unwrap();
    let (n, t) = film(&mut s, "无声原片", video(false, false, 24, &["-bf", "2"]));
    let task = s.upload(Some(n), "mp4", pair()[1].clone()).unwrap();
    let patch = done(&mut s, task).take_id.unwrap();
    let edit = Retake {
        node_id: n,
        take_id: t,
        patch_node_id: n,
        patch_take_id: patch,
        start: 0,
        end: 9,
        patch_start: 13,
        patch_end: 22,
        fps: 24,
        fit: RetakeFit::Exact,
        audio_mode: paida_core::video::RetakeAudioMode::KeepOriginal,
        source: None,
        patch: None,
    };
    let task = s.video_retake(edit.clone()).unwrap();
    let result = done(&mut s, task).take_id.unwrap();
    let out = clip(&s, n, result);
    assert!(!out.retake.as_ref().unwrap().kept_audio);
    let details = probe_retake_source(&s.root, out, &AtomicBool::new(false)).unwrap();
    assert!(!details.has_audio);
    assert_eq!(details.frames, 48);
    assert_eq!(s.node(n).unwrap().roll.main().unwrap().id, t);
    verify(&s, &edit, &s.root.join(&out.file));
}

fn reject(s: &mut Session, request: Retake) {
    let prior = s.board.to_json().unwrap();
    let before = assets(s);
    if let Ok(task) = s.video_retake(request) {
        let report = wait(s, task);
        assert_eq!(report.status, "failed");
        assert!(report.take_id.is_none());
    }
    assert_eq!(s.board.to_json().unwrap(), prior);
    assert!(assets(s) == before);
}

#[test]
fn invalid_ranges_wrong_takes_and_payloads_are_rejected_without_changes() {
    let tmp = Temp::new();
    let (mut s, edit) = setup(&tmp);
    for invalid in [
        Retake {
            start: edit.end,
            ..edit.clone()
        },
        Retake {
            start: u32::MAX,
            ..edit.clone()
        },
        Retake {
            end: u32::MAX,
            ..edit.clone()
        },
        Retake {
            patch_start: u32::MAX,
            ..edit.clone()
        },
        Retake {
            patch_end: 0,
            ..edit.clone()
        },
        Retake {
            patch_end: 27,
            ..edit.clone()
        },
        Retake {
            patch_start: 42,
            patch_end: 58,
            ..edit.clone()
        },
        Retake {
            start: 34,
            end: 50,
            ..edit.clone()
        },
        Retake {
            patch_take_id: edit.take_id,
            ..edit.clone()
        },
        Retake {
            patch_take_id: edit.take_id,
            patch_node_id: edit.node_id,
            ..edit.clone()
        },
        Retake {
            fps: 23,
            ..edit.clone()
        },
        Retake {
            take_id: u64::MAX,
            ..edit.clone()
        },
        Retake {
            fit: RetakeFit::Stretch,
            end: 9,
            ..edit.clone()
        },
        Retake {
            fit: RetakeFit::Stretch,
            patch_end: 13,
            ..edit.clone()
        },
    ] {
        reject(&mut s, invalid);
    }
    let old = clip(&s, edit.node_id, edit.take_id);
    let stop = AtomicBool::new(false);
    let snapshot = probe_retake_source(&s.root, old, &stop).unwrap();
    assert!(probe_retake_source(&s.root, old, &AtomicBool::new(true)).is_err());
    let mut changed = old.clone();
    changed.width += 32;
    assert!(probe_retake_source(&s.root, &changed, &stop).is_err());
    changed.file = PathBuf::from("../movie.mp4");
    assert!(probe_retake_source(&s.root, &changed, &stop).is_err());
    let base = s.root.join(&old.file);
    fs::write(&base, &pair()[1]).unwrap();
    reject(
        &mut s,
        Retake {
            source: Some(snapshot),
            ..edit.clone()
        },
    );
    fs::write(&base, &pair()[0][..120]).unwrap();
    reject(&mut s, edit);
}

#[test]
fn no_orphans_when_cancelled_before_work_or_after_encoding_or_when_owners_disappear() {
    for mode in [
        "immediate",
        "finished",
        "remove-insert",
        "remove-base",
        "swap-base",
        "swap-patch",
        "swap-output",
    ] {
        let tmp = Temp::new();
        let (mut s, edit) = setup(&tmp);
        let (tx, rx) = mpsc::channel();
        s.wake = Some(Arc::new(move || {
            let _ = tx.send(());
        }));
        let mut expected = assets(&s);
        let task = s.video_retake(edit.clone()).unwrap();
        if mode != "immediate" {
            rx.recv_timeout(Duration::from_secs(45)).unwrap();
        }
        match mode {
            "immediate" | "finished" => assert!(s.jobs.cancel(task)),
            "remove-insert" => s.delete(&[edit.patch_node_id]).unwrap(),
            "remove-base" => s.delete(&[edit.node_id]).unwrap(),
            "swap-base" | "swap-patch" => {
                let (id, take, bytes) = if mode == "swap-base" {
                    (edit.node_id, edit.take_id, &pair()[1])
                } else {
                    (edit.patch_node_id, edit.patch_take_id, &pair()[0])
                };
                let file = root_of(&s, id, take);
                assert_eq!(fs::metadata(&file).unwrap().len(), bytes.len() as u64);
                fs::write(&file, bytes).unwrap();
                expected.insert(file, bytes.clone());
            }
            "swap-output" => {
                let file = assets(&s)
                    .keys()
                    .find(|f| {
                        f.file_name()
                            .unwrap()
                            .to_string_lossy()
                            .starts_with("retake-")
                            && f.extension().unwrap() == "mp4"
                    })
                    .unwrap()
                    .clone();
                fs::write(file, &pair()[1]).unwrap();
            }
            _ => unreachable!(),
        }
        let edited = s.board.to_json().unwrap();
        let response = wait(&mut s, task);
        assert!(matches!(response.status, "cancelled" | "failed"));
        assert!(response.take_id.is_none());
        assert_eq!(s.board.to_json().unwrap(), edited);
        assert!(assets(&s) == expected, "media leaked: {mode}");
    }
}

#[test]
fn untrusted_edit_metadata_cannot_trigger_replay_or_invalid_frame_math() {
    let tmp = Temp::new();
    let (mut s, edit) = setup(&tmp);
    let task = s.video_retake(edit.clone()).unwrap();
    let id = done(&mut s, task).take_id.unwrap();
    let result = clip(&s, edit.node_id, id);
    let data = serde_json::to_value(result.retake.as_ref().unwrap()).unwrap();
    for (key, value) in [
        ("start", serde_json::json!(u32::MAX)),
        ("end", serde_json::json!(1)),
        ("source_frames", serde_json::json!(0)),
        ("patch_start", serde_json::json!(u32::MAX)),
        ("patch_frames", serde_json::json!(10)),
        ("fps", serde_json::json!(0)),
        ("patch_fps", serde_json::json!(23)),
        ("source_sha256", serde_json::json!("not a hash")),
        ("patch_sha256", serde_json::json!("not a hash")),
    ] {
        let mut changed = data.clone();
        changed[key] = value;
        let record: RetakeRecord = serde_json::from_value(changed).unwrap();
        assert!(!record.valid(), "{key}");
        let mut forged = result.clone();
        forged.retake = Some(Box::new(record));
        assert!(!forged.is_local_retake());
    }
    let mut legacy = serde_json::to_value(result).unwrap();
    legacy.as_object_mut().unwrap().remove("retake");
    let decoded: Clip = serde_json::from_value(legacy).unwrap();
    assert!(!decoded.is_local_retake());
}

#[test]
#[cfg(unix)]
fn linked_original_is_not_opened_by_probe_or_accepted_for_render() {
    let tmp = Temp::new();
    let other = Temp::new();
    let (mut s, edit) = setup(&tmp);
    let prior = clip(&s, edit.node_id, edit.take_id).clone();
    let path = s.root.join(&prior.file);
    let outside = other.0.join("foreign.mp4");
    fs::rename(&path, &outside).unwrap();
    std::os::unix::fs::symlink(&outside, &path).unwrap();
    assert!(probe_retake_source(&s.root, &prior, &AtomicBool::new(false)).is_err());
    assert!(s.video_retake(edit).is_err());
    assert!(path.is_symlink() && fs::read(outside).unwrap() == pair()[0]);
}

#[test]
fn completed_take_returns_to_source_canvas_and_copied_ids_never_cross_canvas_boundaries() {
    let tmp = Temp::new();
    let (mut session, edit) = drama(&tmp);
    let here = session.board.active_canvas_id();
    let there = session.create_canvas("对照").unwrap();
    session.switch_canvas(here).unwrap();
    let id = session.video_retake(edit.clone()).unwrap();
    session.switch_canvas(there).unwrap();
    let take = done(&mut session, id).take_id.unwrap();
    assert_eq!(session.board.active_canvas_id(), there);
    assert!(session.board.get(edit.node_id).is_none());
    session.switch_canvas(here).unwrap();
    assert!(clip(&session, edit.node_id, take).is_local_retake());
    assert_eq!(
        session.copy_upstream(&[edit.node_id]).unwrap(),
        vec![edit.patch_node_id]
    );
    assert!(
        session
            .copy_to_canvas(&[edit.node_id], there, false, None)
            .is_err()
    );
    let copy = session
        .copy_to_canvas(&[edit.node_id], there, true, None)
        .unwrap();
    session.switch_canvas(there).unwrap();
    let base = copy.node_map[&edit.node_id];
    let patch = copy.node_map[&edit.patch_node_id];
    assert_ne!(base, edit.node_id);
    assert_ne!(patch, edit.patch_node_id);
    let note = clip(&session, base, take).retake.as_ref().unwrap();
    assert_eq!(
        (note.patch_node_id, note.patch_take_id),
        (patch, edit.patch_take_id)
    );
    assert_eq!(note.source_take_id, edit.take_id);
    let probe = probe_retake_source(
        &session.root,
        clip(&session, patch, edit.patch_take_id),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(note.matches_patch(&probe));
    session.delete(&[patch]).unwrap();
    assert!(clip(&session, base, take).is_local_retake());
    assert_eq!(
        session.node(base).unwrap().roll.main().unwrap().id,
        edit.take_id
    );
}

#[test]
fn changed_fps_requires_explicit_retiming_and_one_frame_ranges_only_work_in_exact_mode() {
    let tmp = Temp::new();
    let (mut s, edit) = setup(&tmp);
    let (n, t) = film(&mut s, "30 fps", video(true, false, 30, &[]));
    let mismatch = Retake {
        patch_node_id: n,
        patch_take_id: t,
        ..edit.clone()
    };
    reject(&mut s, mismatch.clone());
    let adjusted = Retake {
        fit: RetakeFit::Stretch,
        patch_end: 31,
        ..mismatch
    };
    let task = s.video_retake(adjusted.clone()).unwrap();
    let id = done(&mut s, task).take_id.unwrap();
    verify(&s, &adjusted, &root_of(&s, edit.node_id, id));
    let brief = Retake {
        end: 9,
        patch_end: 13,
        ..edit.clone()
    };
    let task = s.video_retake(brief.clone()).unwrap();
    let id = done(&mut s, task).take_id.unwrap();
    verify(&s, &brief, &root_of(&s, edit.node_id, id));
}

#[test]
fn real_rotated_hdr_and_conflicting_sdr_sources_are_rejected_before_render() {
    let tmp = Temp::new();
    let (mut session, edit) = setup(&tmp);
    let original = root_of(&session, edit.node_id, edit.take_id);
    let insert = clip(&session, edit.patch_node_id, edit.patch_take_id).clone();
    let path = session.root.join(&insert.file);
    let rotated = tmp.0.join("rotated.mp4");
    run(Command::new(media::binary("ffmpeg"))
        .args([
            "-nostdin",
            "-v",
            "error",
            "-display_rotation:v:0",
            "90",
            "-i",
        ])
        .arg(&original)
        .args(["-c", "copy"])
        .arg(&rotated));
    let stop = AtomicBool::new(false);
    for (bytes, reason) in [
        (fs::read(rotated).unwrap(), "旋转"),
        (
            video(
                true,
                false,
                24,
                &[
                    "-x264-params",
                    "colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc",
                ],
            ),
            "HDR",
        ),
    ] {
        fs::write(&path, bytes).unwrap();
        let reason_seen = probe_retake_source(&session.root, &insert, &stop).unwrap_err();
        assert!(reason_seen.contains(reason), "{reason_seen}");
        reject(&mut session, edit.clone());
    }
    // Both files are supported separately, but silently retagging one as
    // the other's primaries would change its presentation.
    for (file, patch, primaries) in [(&original, false, "bt709"), (&path, true, "smpte170m")] {
        fs::write(
            file,
            video(
                patch,
                false,
                24,
                &[
                    "-x264-params",
                    &format!("colorprim={primaries}:transfer=bt709"),
                ],
            ),
        )
        .unwrap();
    }
    probe_retake_source(&session.root, &insert, &stop).unwrap();
    probe_retake_source(
        &session.root,
        clip(&session, edit.node_id, edit.take_id),
        &stop,
    )
    .unwrap();
    reject(&mut session, edit.clone());
    fs::write(
        &path,
        video(
            true,
            false,
            24,
            &["-x264-params", "colorprim=bt709:transfer=bt709"],
        ),
    )
    .unwrap();
    let task = session.video_retake(edit.clone()).unwrap();
    let result = done(&mut session, task).take_id.unwrap();
    verify(&session, &edit, &root_of(&session, edit.node_id, result));
}

#[test]
fn probe_cache_requires_original_bytes_and_trusted_track_fields() {
    use paida_core::video::probe_retake_cached;
    let tmp = Temp::new();
    let (mut session, edit) = setup(&tmp);
    let original = clip(&session, edit.node_id, edit.take_id).clone();
    let root = session.root.clone();
    let stop = AtomicBool::new(false);
    let probe = |source: Option<&paida_core::video::RetakeSource>| {
        probe_retake_cached(&root, &original, &stop, source)
    };
    let checked = probe(None).unwrap();
    assert_eq!(probe(Some(&checked)).unwrap(), checked);
    assert!(probe_retake_cached(&root, &original, &AtomicBool::new(true), Some(&checked)).is_err());
    for field in ["fps", "frames", "sound"] {
        let mut forged = checked.clone();
        match field {
            "fps" => forged.fps += 1,
            "frames" => forged.frames += 1,
            "sound" => forged.has_audio = !forged.has_audio,
            _ => unreachable!(),
        }
        assert_eq!(probe(Some(&forged)).unwrap(), checked);
        let mut invalid = edit.clone();
        invalid.source = Some(forged.clone());
        invalid.fps = forged.fps;
        assert!(session.video_retake(invalid).is_err());
    }
    let mut stale = original.clone();
    stale.width += 2;
    assert!(probe_retake_cached(&root, &stale, &stop, Some(&checked)).is_err());
    stale = original.clone();
    stale.duration += 0.001;
    let new_duration = probe_retake_cached(&root, &stale, &stop, Some(&checked)).unwrap();
    assert_ne!(new_duration, checked);
    let file = root.join(&original.file);
    assert_eq!(fs::metadata(&file).unwrap().len(), pair()[1].len() as u64);
    fs::write(&file, &pair()[1]).unwrap();
    let swapped = probe(Some(&checked)).unwrap();
    assert_ne!(swapped.fingerprint(), checked.fingerprint());
    assert_eq!(swapped, probe(None).unwrap());
    fs::write(&file, &pair()[0][..120]).unwrap();
    assert!(probe(Some(&checked)).is_err());
}
