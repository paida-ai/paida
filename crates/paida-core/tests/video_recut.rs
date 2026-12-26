//! Exercise the real, local recut path. Generated fixtures have no user media:
//! a moving grey card, an unwanted flash and independent test noise.
#[path = "video_recut/preflight.rs"]
mod preflight;
#[path = "video_recut/sound_only.rs"]
mod sound_only;

use paida_core::{
    Session,
    audio::NORMALIZED_SAMPLE_RATE,
    canvas::{Id, Kind},
    jobs::Receipt,
    media,
    project::{MEDIA, uid},
    video::{Recut, RecutSource, RecutSpan, probe_recut_source},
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

const WIDTH: usize = 192;
const HEIGHT: usize = 128;
const FRAME_BYTES: usize = WIDTH * HEIGHT;
const RATE: usize = NORMALIZED_SAMPLE_RATE as usize;

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("paida-recut-{}", uid()));
        fs::create_dir(&path).unwrap();
        Temp(path)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(command: &mut Command) -> Vec<u8> {
    media::capture_bounded(command, Duration::from_secs(30), None)
        .unwrap()
        .stdout
}

// The chosen take moves right to left. The requested alternate moves left
// to right; its discarded frames 8..12 contain a full-frame white flash.
fn encode(alternate: bool, codec: &str, extra: &[&str]) -> Vec<u8> {
    encode_at(alternate, codec, extra, "24")
}

fn encode_at(alternate: bool, codec: &str, extra: &[&str], rate: &str) -> Vec<u8> {
    let scratch = Temp::new();
    let input = scratch.0.join("card.gray");
    let destination = scratch.0.join("preview.mp4");
    let mut raw = vec![28u8; FRAME_BYTES * 24];
    for (i, frame) in raw.as_chunks_mut::<FRAME_BYTES>().0.iter_mut().enumerate() {
        if alternate && (8..=12).contains(&i) {
            frame.fill(245);
            continue;
        }
        let x0 = 20 + 4 * if alternate { i } else { 23 - i };
        for y in 32..96 {
            for x in x0..x0 + 52 {
                let texture = ((x - x0) * 13 + y * 17) % 64;
                frame[y * WIDTH + x] = 180 + texture as u8;
            }
        }
    }
    fs::write(&input, raw).unwrap();
    let mut command = Command::new(media::binary("ffmpeg"));
    command
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "rawvideo",
            "-pixel_format",
            "gray",
            "-video_size",
            "192x128",
            "-framerate",
            rate,
            "-i",
        ])
        .arg(&input)
        .args([
            "-f",
            "lavfi",
            "-i",
            "anoisesrc=sample_rate=44100:amplitude=0.3:seed=29:duration=1",
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-threads",
            "1",
            "-c:v",
            codec,
            "-pix_fmt",
            "yuv420p",
            "-bf",
            "0",
            "-c:a",
            "aac",
        ]);
    run(command.args(extra).arg(&destination));
    fs::read(destination).unwrap()
}

fn movies() -> &'static [Vec<u8>; 2] {
    static MOVIES: OnceLock<[Vec<u8>; 2]> = OnceLock::new();
    MOVIES.get_or_init(|| {
        let mut pair = [encode(false, "libx264", &[]), encode(true, "libx264", &[])];
        // Equalise file sizes with a standard MP4 free-space box. Both files
        // remain playable; a same-path replacement can't be detected by size.
        let size = pair[0].len().max(pair[1].len()) + 8;
        for bytes in &mut pair {
            let gap = size - bytes.len();
            bytes.extend((gap as u32).to_be_bytes());
            bytes.extend(b"free");
            bytes.resize(size, 0);
        }
        pair
    })
}

fn sample(i: usize) -> i16 {
    let x = (i as u32).wrapping_mul(1664525).wrapping_add(1013904223);
    let word = (x ^ (x >> 11)).wrapping_mul(2246822519);
    (word >> 20) as i16 - 2048
}

fn wav(frames: usize, value: impl Fn(usize) -> i16) -> Vec<u8> {
    let bytes = (frames * 2) as u32;
    let mut data = b"RIFF".to_vec();
    data.extend((bytes + 36).to_le_bytes());
    data.extend(b"WAVEfmt ");
    data.extend(16_u32.to_le_bytes());
    data.extend(1_u16.to_le_bytes()); // Linear PCM
    data.extend(1_u16.to_le_bytes()); // Mono
    data.extend(NORMALIZED_SAMPLE_RATE.to_le_bytes());
    data.extend((NORMALIZED_SAMPLE_RATE * 2).to_le_bytes());
    data.extend(2_u16.to_le_bytes());
    data.extend(16_u16.to_le_bytes());
    data.extend(b"data");
    data.extend(bytes.to_le_bytes());
    for i in 0..frames {
        data.extend(value(i).to_le_bytes());
    }
    data
}

fn wait(s: &mut Session, task: Id) -> Receipt {
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        s.collect_media();
        let receipt = s.jobs.receipt(task).unwrap();
        if !matches!(receipt.status, "running" | "stopping") {
            return receipt.clone();
        }
        assert!(Instant::now() < deadline, "media task timed out");
        thread::sleep(Duration::from_millis(8));
    }
}

fn complete(s: &mut Session, task: Id) -> Receipt {
    let receipt = wait(s, task);
    assert_eq!(receipt.status, "completed", "{}", receipt.message);
    assert!(receipt.service_id.is_none() && receipt.external_id.is_none());
    receipt
}

fn audio(s: &mut Session, input: Vec<u8>) -> Id {
    let task = s.upload(None, "wav", input).unwrap();
    complete(s, task).node_id.unwrap()
}

struct Shot {
    video: Id,
    chosen: Id,
    source: Id,
    sound: Id,
}

fn span(start: u32, end: u32, first: u32, last: u32) -> RecutSpan {
    RecutSpan {
        source_start: start,
        source_end: end,
        output_start: first,
        output_end: last,
    }
}

impl Shot {
    fn options(&self) -> Recut {
        Recut {
            node_id: self.video,
            take_id: self.source,
            ambience_node_id: self.sound,
            fps: 24,
            spans: vec![span(0, 7, 0, 9), span(13, 23, 14, 23)],
            source: None,
        }
    }

    fn probe(&self, s: &Session) -> Result<RecutSource, String> {
        let clip = s.node(self.video)?.roll.clip(self.source).unwrap();
        probe_recut_source(&s.root, clip, &AtomicBool::new(false))
    }

    fn source_path(&self, s: &Session) -> PathBuf {
        s.root.join(
            &s.node(self.video)
                .unwrap()
                .roll
                .clip(self.source)
                .unwrap()
                .file,
        )
    }

    fn sound_path(&self, s: &Session) -> PathBuf {
        s.root
            .join(&s.node(self.sound).unwrap().audio.as_ref().unwrap().file)
    }
}

fn setup(dir: &Temp) -> (Session, Shot) {
    let mut s = Session::open(dir.0.clone()).unwrap();
    let video = s
        .create(Kind::Video, [0., 0.], "双人镜头", "保留原提示词")
        .unwrap();
    let primary = s.upload(Some(video), "mp4", movies()[0].clone()).unwrap();
    let chosen = complete(&mut s, primary).take_id.unwrap();
    let sound = audio(&mut s, wav(RATE, sample));
    let alternate = s.upload(Some(video), "mp4", movies()[1].clone()).unwrap();
    let source = complete(&mut s, alternate).take_id.unwrap();
    let shot = Shot {
        video,
        chosen,
        source,
        sound,
    };
    assert_eq!(s.node(video).unwrap().roll.main().unwrap().id, chosen);
    assert!(fs::read(shot.source_path(&s)).unwrap() == movies()[1]);
    (s, shot)
}

fn inventory(s: &Session) -> BTreeMap<PathBuf, Vec<u8>> {
    fs::read_dir(s.root.join(MEDIA))
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let bytes = fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect()
}

fn streams(path: &Path) -> Vec<serde_json::Value> {
    let output = run(Command::new(media::binary("ffprobe")).args([
        "-v", "error", "-protocol_whitelist", "file", "-f", "mov", "-enable_drefs", "0",
        "-count_frames", "-show_entries",
        "stream=codec_name,codec_type,width,height,avg_frame_rate,nb_read_frames,duration,channels",
        "-of", "json",
    ]).arg(path));
    serde_json::from_slice::<serde_json::Value>(&output).unwrap()["streams"]
        .as_array()
        .unwrap()
        .clone()
}

fn decode(path: &Path, args: &[&str]) -> Vec<u8> {
    run(Command::new(media::binary("ffmpeg"))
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
        .args(args)
        .arg("pipe:1"))
}

fn card_centers(path: &Path, frames: usize) -> Vec<f64> {
    let raw = decode(
        path,
        &[
            "-map",
            "0:v:0",
            "-pix_fmt",
            "gray",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
        ],
    );
    assert_eq!(raw.len(), FRAME_BYTES * frames);
    raw.as_chunks::<FRAME_BYTES>()
        .0
        .iter()
        .enumerate()
        .map(|(i, frame)| {
            let mut sum = 0.0;
            let mut moment = 0.0;
            for (n, &value) in frame.iter().enumerate() {
                let weight = f64::from(value.saturating_sub(72));
                sum += weight;
                moment += weight * (n % WIDTH) as f64;
            }
            assert!(
                (200_000.0..700_000.0).contains(&sum),
                "flash or missing card at {i}"
            );
            moment / sum
        })
        .collect()
}

fn check_picture(path: &Path) {
    let centers = card_centers(path, 24);
    // Both ends of both spans are inclusive. Wrong source selection, missing
    // endpoints and a one-frame slip are distinguishable at this scale.
    for (output, input) in [(0, 0), (9, 7), (14, 13), (23, 23)] {
        let expected = 45.5 + 4.0 * f64::from(input);
        assert!(
            (centers[output] - expected).abs() < 2.5,
            "frame {output}: {centers:?}"
        );
    }
    // The skipped source flash must not be played, nor may the output gap
    // consist of copies of the left and right boundary frames.
    let middle = &centers[10..14];
    assert!(
        middle
            .iter()
            .any(|&x| x > centers[9] + 3.0 && x < centers[14] - 3.0),
        "no motion across the bridge: {centers:?}"
    );
}

fn check_sound(path: &Path) {
    check_sound_with(path, sample)
}

fn check_sound_with(path: &Path, reference: impl Fn(usize) -> i16) {
    // The installed helper writes PCM in a WAV container. Its bare s16le
    // output muxer is intentionally not part of the package.
    let wav = decode(
        path,
        &[
            "-map",
            "0:a:0",
            "-ac",
            "1",
            "-ar",
            "44100",
            "-c:a",
            "pcm_s16le",
            "-bitexact",
            "-f",
            "wav",
        ],
    );
    assert_eq!(&wav[..4], b"RIFF");
    let data = wav.windows(4).position(|v| v == b"data").unwrap() + 8;
    let raw = &wav[data..];
    assert!(raw.len() >= RATE * 2);
    // Only the samples actually covered by picture frames count. Ignore
    // encoder padding after the last packet.
    let mut correlation = 0.0;
    let mut expected = 0.0;
    let mut actual = 0.0;
    for (i, pair) in raw[..RATE * 2].as_chunks::<2>().0.iter().enumerate() {
        let x = f64::from(reference(i));
        let y = f64::from(i16::from_le_bytes(*pair));
        correlation += x * y;
        expected += x * x;
        actual += y * y;
    }
    let similarity = correlation / (expected * actual).sqrt();
    assert!(
        similarity > 0.65,
        "audio did not come from the explicit node: {similarity}"
    );
}

#[test]
fn recuts_the_requested_alternate_and_preserves_the_chosen_take_across_undo_and_reopen() {
    let dir = Temp::new();
    let (mut s, shot) = setup(&dir);
    let before = s.node(shot.video).unwrap().clone();
    let assets = inventory(&s);
    let inputs = s.board.inputs(shot.video);
    let request = Recut {
        source: Some(shot.probe(&s).unwrap()),
        ..shot.options()
    };
    let task = s.video_recut(request).unwrap();
    let receipt = complete(&mut s, task);
    assert_eq!(receipt.node_id, Some(shot.video));
    let take = receipt.take_id.unwrap();
    let node = s.node(shot.video).unwrap();
    assert_eq!(node.prompt, before.prompt);
    assert_eq!(s.board.inputs(shot.video), inputs);
    assert_eq!(node.roll.len(), 3);
    assert_eq!(node.roll.main(), before.roll.main());
    for previous in before.roll.iter() {
        assert_eq!(node.roll.clip(previous.id), Some(previous));
    }
    let clip = node.roll.clip(take).unwrap().clone();
    assert_ne!(clip.id, shot.chosen);
    assert_ne!(clip.id, shot.source);
    let record = clip.recut.as_deref().expect("project edit list");
    let bound = shot.probe(&s).unwrap();
    assert!(record.matches(&bound));
    assert_eq!(record.source_take_id, shot.source);
    assert_eq!(record.ambience_node_id, shot.sound);
    assert_eq!(record.spans, shot.options().spans);
    let mut stale = record.clone();
    stale.source_take_id = shot.chosen;
    assert!(!stale.matches(&bound));
    stale = record.clone();
    stale.spans[1].source_start = 1;
    assert!(!stale.matches(&bound));
    let mut wrong = serde_json::to_value(record).unwrap();
    wrong["source_sha256"] = serde_json::json!("different");
    let wrong: paida_core::video::RecutRecord = serde_json::from_value(wrong).unwrap();
    assert!(!wrong.matches(&bound));
    let mut legacy = serde_json::to_value(&clip).unwrap();
    legacy.as_object_mut().unwrap().remove("recut");
    let legacy: paida_core::video::Clip = serde_json::from_value(legacy).unwrap();
    assert!(legacy.is_local_recut() && legacy.recut.is_none());
    assert!(clip.generation.is_none());
    assert!(clip.prompt.as_ref().is_some_and(|p| !p.is_empty()));
    assert!(clip.is_local_recut());
    let mut original = before.roll.main().unwrap().clone();
    assert!(!original.is_local_recut());
    original.prompt = clip.prompt.clone();
    assert!(!original.is_local_recut());
    let mut renamed = clip.clone();
    renamed.prompt = None;
    assert!(!renamed.is_local_recut());
    let file = s.root.join(&clip.file);
    assert!(!assets.contains_key(&file));
    assert!(s.root.join(clip.poster()).is_file());
    let output = fs::read(&file).unwrap();
    let tracks = streams(&file);
    assert_eq!(tracks.len(), 2);
    let video = &tracks[0];
    assert_eq!(video["codec_name"], "h264");
    assert_eq!(video["avg_frame_rate"], "24/1");
    assert_eq!(video["nb_read_frames"], "24");
    assert_eq!(video["width"], WIDTH);
    assert_eq!(video["height"], HEIGHT);
    assert_eq!(tracks[1]["codec_name"], "aac");
    assert_eq!(tracks[1]["channels"], 1);
    for track in &tracks {
        let seconds = track["duration"].as_str().unwrap().parse::<f64>().unwrap();
        assert!((seconds - 1.0).abs() < 0.001);
    }
    check_picture(&file);
    check_sound(&file);
    let after = node.roll.clone();
    assert!(
        inventory(&s)
            .keys()
            .all(|p| !p.file_name().unwrap().to_string_lossy().contains(".part"))
    );
    assert!(s.undo());
    assert_eq!(s.node(shot.video).unwrap().roll, before.roll);
    assert!(s.redo());
    assert_eq!(s.node(shot.video).unwrap().roll, after);
    s.flush().unwrap();
    drop(s);
    let reopened = Session::open(dir.0.clone()).unwrap();
    assert_eq!(reopened.node(shot.video).unwrap().roll, after);
    assert!(
        reopened
            .node(shot.video)
            .unwrap()
            .roll
            .clip(take)
            .unwrap()
            .is_local_recut()
    );
    assert!(fs::read(file).unwrap() == output);
    for (path, bytes) in assets {
        assert!(fs::read(path).unwrap() == bytes);
    }
}

#[test]
fn a_human_choice_during_recut_is_not_overridden_on_publication() {
    let dir = Temp::new();
    let (mut s, shot) = setup(&dir);
    let task = s.video_recut(shot.options()).unwrap();
    assert!(s.choose(shot.video, shot.source));
    let receipt = complete(&mut s, task);
    let roll = &s.node(shot.video).unwrap().roll;
    assert!(roll.clip(receipt.take_id.unwrap()).is_some());
    assert_eq!(roll.main().unwrap().id, shot.source);
    assert!(s.undo());
    let roll = &s.node(shot.video).unwrap().roll;
    assert_eq!(roll.len(), 2);
    assert_eq!(roll.main().unwrap().id, shot.source);
    assert!(s.undo());
    assert_eq!(
        s.node(shot.video).unwrap().roll.main().unwrap().id,
        shot.chosen
    );
}

#[test]
fn a_two_frame_cut_at_a_nonzero_source_offset_keeps_both_endpoints() {
    let dir = Temp::new();
    let (mut s, shot) = setup(&dir);
    let options = Recut {
        spans: vec![span(4, 5, 0, 1)],
        ..shot.options()
    };
    let task = s.video_recut(options).unwrap();
    let receipt = complete(&mut s, task);
    let roll = &s.node(shot.video).unwrap().roll;
    let take = roll.clip(receipt.take_id.unwrap()).unwrap();
    let path = s.root.join(&take.file);
    let centers = card_centers(&path, 2);
    assert!((centers[0] - 61.5).abs() < 2.0, "{centers:?}");
    assert!((centers[1] - 65.5).abs() < 2.0, "{centers:?}");
    assert_eq!(roll.main().unwrap().id, shot.chosen);
    let tracks = streams(&path);
    for stream in tracks {
        let length = stream["duration"].as_str().unwrap().parse::<f64>().unwrap();
        assert!((length - 2. / 24.).abs() < 0.001);
    }
}

fn reject(s: &mut Session, options: Recut) {
    let before = s.board.to_json().unwrap();
    let files = inventory(s);
    // Frame layout may fail immediately; codec and presentation timestamps
    // require the decoder on the background thread.
    if let Ok(task) = s.video_recut(options) {
        let report = wait(s, task);
        assert_eq!(report.status, "failed", "{}", report.message);
        assert!(report.take_id.is_none());
    }
    assert_eq!(s.board.to_json().unwrap(), before);
    assert!(
        inventory(s) == files,
        "failed recut left a file or modified an original"
    );
}

#[test]
fn malformed_frame_ranges_fail_before_changing_the_board_or_files() {
    let dir = Temp::new();
    let (mut s, shot) = setup(&dir);
    for spans in [
        vec![],
        vec![span(3, 3, 0, 5)],
        vec![span(3, 4, 0, 0)],
        vec![span(4, 3, 0, 5)],
        vec![span(0, 3, 1, 4)],
        vec![span(0, 5, 0, 4), span(5, 11, 5, 10)],
        vec![span(0, 5, 0, 4), span(6, 11, 4, 10)],
        vec![span(12, 20, 0, 4), span(0, 4, 5, 11)],
        vec![span(0, 5, 0, 4), span(6, 11, 8, 5)],
        vec![span(0, 7, 0, 8), span(8, 23, 34, 46)],
        vec![span(0, 24, 0, 23)],
        vec![span(0, u32::MAX, 0, 23)],
        vec![span(0, 23, 0, u32::MAX)],
    ] {
        reject(
            &mut s,
            Recut {
                spans,
                ..shot.options()
            },
        );
    }
    for fps in [0, 11, 25, 61, u32::MAX] {
        reject(
            &mut s,
            Recut {
                fps,
                ..shot.options()
            },
        );
    }
}

#[test]
fn explicit_source_and_the_full_ambience_interval_are_mandatory() {
    let dir = Temp::new();
    let (mut s, shot) = setup(&dir);
    let empty = s.create(Kind::Audio, [0., 100.], "无素材", "").unwrap();
    for node_id in [shot.sound, Id::MAX] {
        reject(
            &mut s,
            Recut {
                node_id,
                ..shot.options()
            },
        );
    }
    for take_id in [0, Id::MAX] {
        reject(
            &mut s,
            Recut {
                take_id,
                ..shot.options()
            },
        );
    }
    for ambience_node_id in [
        shot.video,
        empty,
        Id::MAX,
        audio(&mut s, wav(RATE - 1, sample)),
        audio(&mut s, wav(RATE, |_| 0)),
        audio(
            &mut s,
            wav(RATE, |i| if i == RATE / 2 { 30_000 } else { 0 }),
        ),
    ] {
        reject(
            &mut s,
            Recut {
                ambience_node_id,
                ..shot.options()
            },
        );
    }
}

#[test]
fn rejects_a_missing_or_invalid_original_even_when_a_good_preview_is_available() {
    let dir = Temp::new();
    let (mut s, shot) = setup(&dir);
    let input = shot.source_path(&s);
    fs::write(input.with_extension("preview.mp4"), &movies()[1]).unwrap();
    fs::remove_file(&input).unwrap();
    assert!(shot.probe(&s).is_err());
    reject(&mut s, shot.options());
    for invalid in [
        b"not a movie".to_vec(),
        encode(true, "mpeg4", &[]),
        encode(true, "libx264", &["-map", "0:v:0"]),
    ] {
        fs::write(&input, invalid).unwrap();
        assert!(shot.probe(&s).is_err());
        reject(&mut s, shot.options());
    }
    // A 40-tick slip on just frame 12 changes the presentation cadence
    // without changing the number of frames or the advertised average fps.
    let irregular = encode(
        true,
        "libx264",
        &[
            "-vf",
            r"settb=1/2400,setpts=PTS+40*eq(N\,12)",
            "-fps_mode",
            "passthrough",
            "-enc_time_base",
            "1:2400",
            "-video_track_timescale",
            "2400",
        ],
    );
    fs::write(&input, irregular).unwrap();
    let video = &streams(&input)[0];
    assert_eq!(video["nb_read_frames"], "24");
    assert_eq!(video["avg_frame_rate"], "24/1");
    assert!(shot.probe(&s).is_err());
    reject(&mut s, shot.options());
}

#[cfg(unix)]
#[test]
fn a_symlink_cannot_stand_in_for_a_local_take() {
    let other = Temp::new();
    let dir = Temp::new();
    let (mut s, shot) = setup(&dir);
    let input = shot.source_path(&s);
    let outside = other.0.join("unrelated.mp4");
    fs::rename(&input, &outside).unwrap();
    std::os::unix::fs::symlink(&outside, &input).unwrap();
    assert!(shot.probe(&s).is_err());
    reject(&mut s, shot.options());
    assert!(input.is_symlink());
    assert!(fs::read(outside).unwrap() == movies()[1]);
}

#[test]
fn cancelling_a_recut_never_publishes_a_take_or_retains_an_unowned_file() {
    let dir = Temp::new();
    let (mut s, shot) = setup(&dir);
    let board = s.board.to_json().unwrap();
    let files = inventory(&s);
    for after_encoding in [false, true] {
        // Wait for the completion notification without collecting the result.
        // This covers the narrow window after the encoder has published its
        // files and before the main thread has attached a new take.
        let (sent, ready) = mpsc::channel();
        s.wake = Some(Arc::new(move || {
            let _ = sent.send(());
        }));
        let task = s.video_recut(shot.options()).unwrap();
        if after_encoding {
            ready.recv_timeout(Duration::from_secs(45)).unwrap();
            assert!(inventory(&s).len() > files.len());
        }
        assert!(s.jobs.cancel(task));
        let report = wait(&mut s, task);
        assert_eq!(report.status, "cancelled");
        assert!(report.take_id.is_none());
        assert_eq!(s.board.to_json().unwrap(), board);
        assert!(inventory(&s) == files);
    }
}

#[test]
fn input_files_replaced_at_the_same_paths_cannot_publish_a_stale_result() {
    for replace_sound in [false, true] {
        let dir = Temp::new();
        let (mut s, shot) = setup(&dir);
        let before = s.board.to_json().unwrap();
        let mut expected = inventory(&s);
        let (path, replacement) = if replace_sound {
            let path = shot.sound_path(&s);
            let mut bytes = fs::read(&path).unwrap();
            // Invert polarity to preserve duration, byte count and peak bins.
            let start = bytes.len() - 2 * RATE;
            for pair in bytes[start..].as_chunks_mut::<2>().0 {
                let old = i16::from_le_bytes(*pair);
                *pair = old.wrapping_neg().to_le_bytes();
            }
            (path, bytes)
        } else {
            (shot.source_path(&s), movies()[0].clone())
        };
        assert_eq!(expected[&path].len(), replacement.len());
        assert!(expected[&path] != replacement);
        let task = s.video_recut(shot.options()).unwrap();
        fs::write(&path, &replacement).unwrap();
        expected.insert(path, replacement);
        let report = wait(&mut s, task);
        assert_eq!(report.status, "failed");
        assert!(report.take_id.is_none());
        assert_eq!(s.board.to_json().unwrap(), before);
        assert!(
            inventory(&s) == expected,
            "replacement was changed or output leaked"
        );
    }
}

#[test]
fn removing_a_source_take_an_ambience_or_a_destination_leaves_no_orphan() {
    for remove in ["take", "sound", "video"] {
        let dir = Temp::new();
        let (mut s, shot) = setup(&dir);
        let files = inventory(&s);
        let task = s.video_recut(shot.options()).unwrap();
        match remove {
            "take" => {
                // The most recent edit imported B; A stays in its original node.
                assert!(s.undo());
                let roll = &s.node(shot.video).unwrap().roll;
                assert_eq!(roll.len(), 1);
                assert_eq!(roll.main().unwrap().id, shot.chosen);
            }
            "sound" => s.delete(&[shot.sound]).unwrap(),
            _ => s.delete(&[shot.video]).unwrap(),
        }
        let after_edit = s.board.to_json().unwrap();
        let report = wait(&mut s, task);
        assert!(matches!(report.status, "failed" | "cancelled"));
        assert!(report.take_id.is_none());
        assert_eq!(s.board.to_json().unwrap(), after_edit);
        assert!(
            inventory(&s) == files,
            "orphaned media after removing {remove}"
        );
    }
}
