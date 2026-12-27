//! Exercise real project inputs and the production local helpers. Short
//! calibration pulses mark known sample times on each independent lane.
use paida_core::{
    Session,
    audio::AudioAsset,
    canvas::{Id, Kind, ProjectKind},
    media,
    project::{MEDIA, uid},
};
use paida_service::{
    Access, Permission, catalogue,
    dispatch::{self, Request},
};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

struct Fixture(PathBuf);
impl Fixture {
    fn create() -> (Self, Session) {
        let temp = Self(std::env::temp_dir().join(format!("paida-cut-{}", uid())));
        let s = Session::create_project(&temp.0, ProjectKind::Drama).unwrap();
        fs::create_dir_all(s.root.join(MEDIA)).unwrap();
        (temp, s)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const TOOL: &str = "timeline_export";
fn write() -> Access {
    Access {
        write: true,
        ..Default::default()
    }
}
fn call(s: &mut Session, name: &str, args: Value) -> Result<Value, String> {
    dispatch::execute(s, Request::parse(write(), name, args)?)
}
fn queued(s: &mut Session, args: Value) -> Id {
    let response = call(s, TOOL, args).unwrap();
    assert_eq!(response["status"], "queued");
    response["task_id"].as_u64().unwrap()
}
fn wait(s: &mut Session, id: Id) -> (String, Option<Id>) {
    let start = Instant::now();
    loop {
        s.collect_media();
        let task = s.jobs.receipt(id).unwrap();
        if !matches!(task.status, "running" | "stopping") {
            assert!(task.service_id.is_none() && task.external_id.is_none());
            assert!(!task.message.contains(s.root.to_str().unwrap()));
            return (task.status.into(), task.node_id);
        }
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "timeline helper timed out"
        );
        thread::sleep(Duration::from_millis(15));
    }
}
fn audio_file(path: &Path, duration_ms: u32, pulses: &[u32]) {
    let sample_rate = 44_100u32;
    let len = sample_rate * duration_ms / 1000;
    let mut bytes = Vec::new();
    bytes.extend(b"RIFF");
    bytes.extend((len * 2 + 36).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16_u32.to_le_bytes());
    bytes.extend([1, 0, 1, 0]);
    bytes.extend(sample_rate.to_le_bytes());
    bytes.extend((sample_rate * 2).to_le_bytes());
    bytes.extend([2, 0, 16, 0]);
    bytes.extend(b"data");
    bytes.extend((len * 2).to_le_bytes());
    for n in 0..len {
        let ms = n * 1000 / sample_rate;
        let mut sample = 0i16;
        if pulses.iter().any(|&start| ms >= start && ms < start + 100) {
            sample = if n % 80 < 40 { 12_000 } else { -12_000 };
        }
        bytes.extend(sample.to_le_bytes());
    }
    fs::File::create(path).unwrap().write_all(&bytes).unwrap();
}
fn lane(s: &mut Session, title: &str, duration: u32, pulses: &[u32]) -> Id {
    let id = s.create(Kind::Audio, [0., 0.], title, "").unwrap();
    let rel = Path::new(MEDIA).join(format!("lane-{id}.wav"));
    audio_file(&s.root.join(&rel), duration, pulses);
    let mut asset = AudioAsset::new(id + 400, rel, u64::from(duration), vec![0, 240, 0]);
    asset.channels = Some(1);
    asset.sample_rate = Some(44_100);
    assert!(asset.valid());
    let mut node = s.node(id).unwrap().clone();
    node.audio = Some(asset);
    s.board.put(node);
    id
}
fn movie(s: &mut Session, title: &str, filter: &str, track: bool) -> Id {
    let id = s.create(Kind::Video, [0., 0.], title, "").unwrap();
    let rel = Path::new(MEDIA).join(format!("input-{id}.mp4"));
    let mut cmd = Command::new(media::binary("ffmpeg"));
    cmd.args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", filter]);
    if track {
        let audio = s.root.join(MEDIA).join(format!("embedded-{id}.wav"));
        audio_file(&audio, 1000, &[200]);
        cmd.arg("-i")
            .arg(audio)
            .args(["-map", "0:v", "-map", "1:a", "-c:a", "aac"]);
    }
    cmd.args([
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-pix_fmt",
        "yuv420p",
        "-bf",
        "0",
        "-threads",
        "1",
        "-n",
    ])
    .arg(s.root.join(&rel));
    media::capture(&mut cmd).unwrap();
    let clip = media::inspect_video(&s.root, rel, uid()).unwrap();
    assert!(s.board.receive(id, clip));
    id
}

struct Edit {
    timeline: Id,
    a: Id,
    b: Id,
    dialogue: Id,
    ambient: Id,
}
fn cut(s: &mut Session) -> Edit {
    let a = movie(s, "红", "color=c=red:s=160x90:r=25:d=1", false);
    let b = movie(s, "绿", "color=c=lime:s=160x120:r=30:d=1", true);
    let dialogue = lane(s, "短声道", 650, &[300]);
    let ambient = lane(s, "长声道", 2500, &[1700, 2250]);
    let timeline = s.create(Kind::Timeline, [600., 100.], "剪辑", "").unwrap();
    for src in [a, b, dialogue, ambient] {
        s.link(src, timeline, true).unwrap();
    }
    Edit {
        timeline,
        a,
        b,
        dialogue,
        ambient,
    }
}
fn sound(file: &Path) -> Vec<i16> {
    let mut cmd = Command::new(media::binary("ffmpeg"));
    cmd.args(["-nostdin", "-v", "error", "-i"]).arg(file).args([
        "-map",
        "0:a:0",
        "-ac",
        "1",
        "-ar",
        "48000",
        "-c:a",
        "pcm_s16le",
        "-f",
        "s16le",
        "-",
    ]);
    let bytes = media::capture(&mut cmd).unwrap().stdout;
    bytes
        .chunks_exact(2)
        .map(|s| i16::from_le_bytes([s[0], s[1]]))
        .collect()
}
fn level(samples: &[i16], ms: usize) -> u32 {
    samples[ms * 48..(ms + 40) * 48]
        .iter()
        .map(|s| s.unsigned_abs() as u32)
        .sum::<u32>()
        / (40 * 48)
}
fn clean(s: &Session) {
    for file in fs::read_dir(s.root.join(MEDIA)).unwrap() {
        let name = file.unwrap().file_name().to_string_lossy().to_string();
        assert!(
            !name.starts_with(".timeline-"),
            "orphan staging file {name}"
        );
    }
}

#[test]
fn mcp_export_is_a_local_write_and_never_accepts_paths_or_grants_media_access() {
    assert!(
        catalogue(write())
            .iter()
            .any(|spec| spec.name == TOOL && spec.permission == Permission::Write)
    );
    for denied in [
        Access::default(),
        Access {
            read_media: true,
            allow_generation: true,
            ..Default::default()
        },
    ] {
        assert!(!catalogue(denied).iter().any(|s| s.name == TOOL));
        assert!(Request::parse(denied, TOOL, json!({"node_id":1})).is_err());
    }
    for invalid in [
        json!({"node_id":1,"destination":"/tmp/file.mp4"}),
        json!({"node_id":1,"filter_complex":"arbitrary"}),
        json!({"node_id":1,"aspect_ratio":"automatic"}),
    ] {
        assert!(Request::parse(write(), TOOL, invalid).is_err());
    }
    assert!(
        Request::parse(
            write(),
            "media_read",
            json!({"node_id":1,"part":"original"})
        )
        .is_err()
    );
    let (_temp, mut s) = Fixture::create();
    let empty = s.create(Kind::Timeline, [0., 0.], "空", "").unwrap();
    assert!(call(&mut s, TOOL, json!({"node_id":empty})).is_err());
    assert_eq!(s.jobs.receipts().count(), 0);
}

#[test]
fn export_decodes_two_shots_at_different_rates_and_mixes_original_and_independent_audio_at_known_times()
 {
    let (_temp, mut s) = Fixture::create();
    let Edit {
        timeline,
        a,
        b,
        dialogue,
        ambient,
    } = cut(&mut s);
    let original = s.board.timeline(timeline);
    let prior = s.selected.clone();
    let args = json!({"node_id":timeline});
    let task = queued(&mut s, args.clone());
    assert!(call(&mut s, TOOL, args).is_err());
    let (status, output) = wait(&mut s, task);
    assert_eq!(status, "completed");
    let output = output.unwrap();
    assert_eq!(s.selected, prior);
    assert_eq!(s.board.timeline(timeline), original);
    assert_eq!(s.board.cut_ids(), [a, b]);
    assert_eq!(s.board.inputs(timeline), [a, b, dialogue, ambient]);
    let clip = s.node(output).unwrap().roll.main().unwrap().clone();
    assert_eq!([clip.width, clip.height], [160, 90]);
    assert!((clip.duration - 2.5).abs() < 0.03);
    assert!(s.root.join(clip.poster()).is_file());
    let file = s.root.join(&clip.file);
    let mut decode = Command::new(media::binary("ffmpeg"));
    decode
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(&file)
        .args([
            "-map",
            "0:v:0",
            "-vf",
            "scale=2:2",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "-",
        ]);
    let pixels = media::capture(&mut decode).unwrap().stdout;
    assert_eq!(pixels.len(), 60 * 12);
    assert!(
        pixels[23 * 12] > 180 && pixels[23 * 12 + 1] < 50,
        "first shot ends at frame 23"
    );
    assert!(
        pixels[24 * 12 + 1] > 110 && pixels[24 * 12] < 50,
        "second shot begins at frame 24"
    );
    assert!(
        pixels[48 * 12..].iter().all(|x| *x < 10),
        "extension after the final image is black"
    );
    let pcm = sound(&file);
    for at in [325, 1225, 1725, 2275] {
        assert!(level(&pcm, at) > 500, "missing lane at {at} ms");
    }
    for at in [120, 510, 920, 1120, 1440, 2070, 2420] {
        assert!(level(&pcm, at) < 90, "unexpected signal at {at} ms");
    }
    let muted = queued(
        &mut s,
        json!({"node_id":timeline,"aspect_ratio":"9:16",
        "mute_original_audio":true,"muted_audio_node_ids":[ambient]}),
    );
    let (status, node) = wait(&mut s, muted);
    assert_eq!(status, "completed");
    let muted = node.unwrap();
    let next = s.node(muted).unwrap().roll.main().unwrap();
    assert_eq!([next.width, next.height], [90, 160]);
    let pcm = sound(&s.root.join(&next.file));
    assert!(level(&pcm, 325) > 500);
    for at in [1225, 1725, 2275] {
        assert!(level(&pcm, at) < 90, "muted signal at {at} ms");
    }
    assert!(s.undo());
    assert!(s.node(muted).is_err());
    assert_eq!(s.board.timeline(timeline), original);
    assert!(s.redo());
    clean(&s);
    s.flush().unwrap();
    let root = s.root.clone();
    drop(s);
    let s = Session::open(root).unwrap();
    assert_eq!(s.node(output).unwrap().roll.main().unwrap(), &clip);
    assert_eq!(s.board.timeline(timeline), original);
}

#[test]
fn export_cancels_discards_stale_results_and_rejects_an_invalid_source_before_rendering() {
    let (_temp, mut s) = Fixture::create();
    let Edit {
        timeline,
        a,
        b,
        dialogue,
        ..
    } = cut(&mut s);
    let original_count = s.board.nodes.len();
    for unknown in [vec![a], vec![dialogue, dialogue], vec![999]] {
        assert!(
            call(
                &mut s,
                TOOL,
                json!({"node_id":timeline,"muted_audio_node_ids":unknown})
            )
            .is_err()
        );
    }
    let revision = s.revision;
    assert!(
        call(
            &mut s,
            TOOL,
            json!({"node_id":timeline,"if_revision":revision-1})
        )
        .is_err()
    );
    let task = queued(&mut s, json!({"node_id":timeline}));
    assert!(s.jobs.cancel(task));
    assert_eq!(wait(&mut s, task).0, "cancelled");
    let stale = queued(&mut s, json!({"node_id":timeline}));
    s.set_project_cut(vec![b, a]).unwrap();
    assert_eq!(wait(&mut s, stale).0, "failed");
    assert_eq!(s.board.nodes.len(), original_count);
    clean(&s);
    assert!(!fs::read_dir(s.root.join(MEDIA)).unwrap().any(|f| {
        f.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("timeline-")
    }));
    let mut n = s.node(a).unwrap().clone();
    let old = n.roll.main().unwrap().clone();
    let mut outside = old;
    outside.id = uid();
    outside.file = PathBuf::from("outside.mp4");
    n.roll.receive(outside.clone());
    s.board.put(n);
    assert!(s.choose(a, outside.id));
    assert!(call(&mut s, TOOL, json!({"node_id":timeline})).is_err());
}

#[test]
fn exporting_one_silent_video_does_not_fabricate_a_soundtrack() {
    let (_temp, mut s) = Fixture::create();
    let a = movie(&mut s, "蓝", "color=c=blue:s=176x112:r=24:d=1.25", false);
    let timeline = s
        .create(Kind::Timeline, [650., 100.], "单镜头", "")
        .unwrap();
    s.link(a, timeline, true).unwrap();
    let id = queued(&mut s, json!({"node_id":timeline,"aspect_ratio":"1:1"}));
    let (status, node) = wait(&mut s, id);
    assert_eq!(status, "completed");
    let clip = s.node(node.unwrap()).unwrap().roll.main().unwrap();
    assert_eq!([clip.width, clip.height], [176; 2]);
    assert!((clip.duration - 1.25).abs() < 0.01);
    let mut probe = Command::new(media::binary("ffprobe"));
    probe
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type",
            "-of",
            "json",
        ])
        .arg(s.root.join(&clip.file));
    let data: Value = serde_json::from_slice(&media::capture(&mut probe).unwrap().stdout).unwrap();
    assert_eq!(data["streams"], json!([{"codec_type":"video"}]));
    clean(&s);
}
