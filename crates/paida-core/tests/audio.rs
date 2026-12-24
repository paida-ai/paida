use paida_core::{
    Session,
    audio::{
        self, AudioAsset, AudioCapability, AudioMetadata, AudioOrigin, DEFAULT_PEAK_BINS,
        MAX_AUDIO_DURATION_MS, MAX_AUDIO_GENERATED_BYTES, MAX_AUDIO_PEAKS, NORMALIZED_SAMPLE_RATE,
        cleanup_audio_asset, is_audio_extension, is_safe_audio_path, normalize_audio_bytes,
        normalize_audio_file,
    },
    canvas::{AssetRole, Board, Kind},
    media,
    project::{MEDIA, Project, uid},
    video::Clip,
};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

struct Sandbox(PathBuf);
impl Sandbox {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("paida-audio-{label}-{}", uid()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn synth_audio(dir: &Path, name: &str, codec_args: &[&str]) -> PathBuf {
    let out = dir.join(name);
    let mut cmd = Command::new(media::binary("ffmpeg"));
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=440:duration=0.4",
    ])
    .args(codec_args)
    .args(["-y"])
    .arg(&out);
    media::capture(&mut cmd).unwrap();
    out
}

fn synth_wav_bytes(dir: &Path, name: &str, channels: u8, seconds: f32) -> Vec<u8> {
    let out = dir.join(name);
    let filter = format!("sine=frequency=440:duration={seconds}");
    let ch = channels.to_string();
    let mut cmd = Command::new(media::binary("ffmpeg"));
    cmd.args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", &filter])
        .args(["-ac", &ch, "-ar", "24000", "-c:a", "pcm_s16le", "-y"])
        .arg(&out);
    media::capture(&mut cmd).unwrap();
    fs::read(&out).unwrap()
}

fn wait_task(s: &mut Session, task_id: u64) -> paida_core::jobs::Receipt {
    let start = Instant::now();
    loop {
        s.collect_media();
        let receipt = s.jobs.receipt(task_id).unwrap().clone();
        if !matches!(receipt.status, "running" | "stopping") {
            return receipt;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "task timed out");
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn media_entries(root: &Path) -> Vec<String> {
    let dir = root.join(MEDIA);
    if !dir.is_dir() {
        return vec![];
    }
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn verify_portable_wav(path: &Path, expected_channels: u8) {
    let bytes = fs::read(path).unwrap();
    assert!(bytes.len() >= 44);
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    let mut pos = 12usize;
    let mut found_fmt = false;
    let mut found_data = false;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let payload = &bytes[pos + 8..pos + 8 + size];
        if id == b"fmt " {
            assert_eq!(u16::from_le_bytes([payload[0], payload[1]]), 1);
            assert_eq!(
                u16::from_le_bytes([payload[2], payload[3]]),
                u16::from(expected_channels)
            );
            assert_eq!(
                u32::from_le_bytes(payload[4..8].try_into().unwrap()),
                NORMALIZED_SAMPLE_RATE
            );
            assert_eq!(u16::from_le_bytes([payload[14], payload[15]]), 16);
            found_fmt = true;
        } else if id == b"data" {
            assert!(!payload.is_empty());
            found_data = true;
            break;
        }
        pos += 8 + size + (size & 1);
    }
    assert!(found_fmt && found_data);
}

#[test]
fn kind_audio_serde_compat_role_matrix_and_roll_isolation() {
    // Legacy board JSON without audio field stays byte-for-byte free of "audio".
    let mut legacy = Board::default();
    let t = legacy.add(Kind::Text, [0., 0.], "对白与声音 01");
    let i = legacy.add(Kind::Image, [10., 0.], "角色 02");
    let v = legacy.add(Kind::Video, [20., 0.], "成片 03");
    let legacy_raw = String::from_utf8(legacy.to_json().unwrap()).unwrap();
    assert!(!legacy_raw.contains("\"audio\""));
    let loaded = Board::from_json(legacy_raw.as_bytes()).unwrap();
    assert!(loaded.get(t).unwrap().audio.is_none());
    assert!(loaded.get(i).unwrap().audio.is_none());
    assert!(loaded.get(v).unwrap().audio.is_none());
    assert_eq!(loaded.get(t).unwrap().role(), AssetRole::Dialogue);

    // Kind::Audio supports Plain only and keeps Roll isolated.
    let mut board = Board::default();
    let a = board.add(Kind::Audio, [30., 40.], "角色 01");
    assert_eq!(board.get(a).unwrap().role(), AssetRole::Plain);
    assert!(AssetRole::Plain.allows(Kind::Audio));
    for role in [
        AssetRole::Character,
        AssetRole::Scene,
        AssetRole::Prop,
        AssetRole::Script,
        AssetRole::Dialogue,
        AssetRole::Note,
        AssetRole::Storyboard,
    ] {
        assert!(!role.allows(Kind::Audio));
    }
    let clip = Clip::new(7, Path::new(MEDIA).join("x.mp4"), [16, 9], 1.0);
    assert!(!board.receive(a, clip.clone()));
    assert!(board.get(a).unwrap().roll.is_empty());

    let mut asset = AudioAsset::new(
        101,
        Path::new(MEDIA).join("audio-101.wav"),
        420,
        vec![0, 64, 128, 255],
    );
    asset.sample_rate = Some(NORMALIZED_SAMPLE_RATE);
    asset.channels = Some(2);
    asset.capability = Some(AudioCapability::Music);
    asset.prompt = Some("ambient pad".into());
    asset.generation = Some(AudioOrigin {
        service_id: "svc-audio".into(),
        model: Some("model-v1".into()),
        capability: AudioCapability::Music,
        references: vec![t],
        seed: Some(9),
    });
    board.nodes.get_mut(&a).unwrap().audio = Some(asset.clone());
    let json_bytes = board.to_json().unwrap();
    let reloaded = Board::from_json(&json_bytes).unwrap();
    assert_eq!(reloaded.get(a).unwrap().audio.as_ref(), Some(&asset));

    // Distinct capabilities serialize cleanly on the same Audio kind.
    for (cap, wire) in [
        (AudioCapability::Speech, "speech"),
        (AudioCapability::Music, "music"),
        (AudioCapability::SoundEffect, "sound_effect"),
    ] {
        assert_eq!(serde_json::to_value(cap).unwrap(), json!(wire));
        assert_eq!(
            serde_json::from_value::<AudioCapability>(json!(wire)).unwrap(),
            cap
        );
    }
}

#[test]
fn native_audio_paths_round_trip_through_the_portable_project_format() {
    for base in [MEDIA, "samples"] {
        let native = Path::new(base).join("旁白").join("audio-101.wav");
        assert!(is_safe_audio_path(&native));
        let asset = AudioAsset::new(101, native.clone(), 420, vec![16, 32, 96]);
        assert!(asset.valid());
        let mut persisted = serde_json::to_value(&asset).unwrap();
        let portable = format!("{base}/旁白/audio-101.wav");
        assert_eq!(persisted["file"], portable);
        persisted["file"] = json!(portable.replace('/', "\\"));
        let reopened: AudioAsset = serde_json::from_value(persisted).unwrap();
        assert_eq!(reopened.file, native);
        assert!(reopened.valid());
        assert_eq!(serde_json::to_value(reopened).unwrap()["file"], portable);
    }
    for invalid in [
        r"episodes/ep01/assets\..\outside.wav",
        r"episodes/ep01/assets\a.wav:stream.wav",
        r"episodes/ep01/assets\.hidden\voice.wav",
        r"\\host\samples\voice.wav",
        r"C:\samples\voice.wav",
    ] {
        assert!(!is_safe_audio_path(Path::new(invalid)));
    }
    #[cfg(unix)]
    assert!(!is_safe_audio_path(Path::new(
        r"samples/ambiguous\file.wav"
    )));
}

#[test]
fn malicious_audio_type_and_path_games_are_rejected_on_load() {
    let mut b = Board::default();
    let a = b.add(Kind::Audio, [0., 0.], "音频");
    let img = b.add(Kind::Image, [10., 0.], "图");
    let vid = b.add(Kind::Video, [20., 0.], "片");
    let txt = b.add(Kind::Text, [30., 0.], "文");
    let good_asset = json!({
        "id": 5,
        "file": "episodes/ep01/assets/audio-5.wav",
        "duration_ms": 500,
        "peaks": [12, 34, 56],
        "sample_rate": 44100,
        "channels": 1
    });
    b.nodes.get_mut(&a).unwrap().audio = Some(serde_json::from_value(good_asset.clone()).unwrap());
    let base: serde_json::Value = serde_json::from_slice(&b.to_json().unwrap()).unwrap();

    // Non-audio nodes cannot carry audio assets.
    for other in [img, vid, txt] {
        let mut copy = base.clone();
        copy["nodes"][other.to_string()]["audio"] = good_asset.clone();
        assert!(
            Board::from_json(&serde_json::to_vec(&copy).unwrap()).is_err(),
            "node {other} must reject audio"
        );
    }

    // Audio node cannot carry image, roll, recipe, or generation.
    for (field, val) in [
        ("image", json!("episodes/ep01/assets/x.png")),
        (
            "roll",
            json!({"selected":1,"clips":[{"id":1,"file":"episodes/ep01/assets/x.mp4","width":16,"height":9,"duration":1.0}]}),
        ),
        (
            "generation",
            json!({"service_id":"s","capability":"image","references":[],"seed":1}),
        ),
    ] {
        let mut copy = base.clone();
        copy["nodes"][a.to_string()][field] = val;
        assert!(
            Board::from_json(&serde_json::to_vec(&copy).unwrap()).is_err(),
            "audio node must reject {field}"
        );
    }

    // Malicious paths and invalid metadata must fail Board::from_json.
    for bad_path in [
        "/etc/passwd.wav",
        "../outside.wav",
        "episodes/ep01/assets/../../evil.wav",
        "episodes\\ep01\\assets\\..\\..\\evil.wav",
        "C:\\Windows\\system32\\evil.wav",
        "http://example.com/a.wav",
        "file:///tmp/a.wav",
        "episodes/ep01/assets/.hidden.wav",
        "episodes/ep01/assets/clip.mp4",
        "episodes/ep01/assets/list.m3u",
        "episodes/ep01/canvases/main.canvas.json",
        "generation.json",
        "episodes/ep01/assets/bad\0.wav",
    ] {
        assert!(!is_safe_audio_path(Path::new(bad_path)), "{bad_path}");
        let mut copy = base.clone();
        copy["nodes"][a.to_string()]["audio"]["file"] = json!(bad_path);
        assert!(
            Board::from_json(&serde_json::to_vec(&copy).unwrap()).is_err(),
            "bad path {bad_path} must fail"
        );
    }

    let invalid_cases = [
        ("id", json!(0)),
        ("duration_ms", json!(0)),
        ("duration_ms", json!(MAX_AUDIO_DURATION_MS + 1)),
        ("peaks", json!([])),
        ("peaks", json!(vec![1u8; MAX_AUDIO_PEAKS + 1])),
        ("sample_rate", json!(1000)),
        ("channels", json!(3)),
        ("channels", json!(0)),
        ("capability", json!("voice")),
        (
            "generation",
            json!({"service_id":"","capability":"speech","references":[]}),
        ),
        (
            "generation",
            json!({"service_id":"ok\nline","capability":"speech","references":[]}),
        ),
        (
            "generation",
            json!({"service_id":"ok","capability":"music","references":[]}),
        ),
    ];
    for (field, val) in invalid_cases {
        let mut copy = base.clone();
        if field == "generation" {
            copy["nodes"][a.to_string()]["audio"]["capability"] = json!("speech");
        }
        copy["nodes"][a.to_string()]["audio"][field] = val.clone();
        assert!(
            Board::from_json(&serde_json::to_vec(&copy).unwrap()).is_err(),
            "field {field}={val} must fail"
        );
    }

    // Legacy Windows backslash separator on a valid relative wav path still loads.
    let mut win = base.clone();
    win["nodes"][a.to_string()]["audio"]["file"] = json!("episodes\\ep01\\assets\\audio-5.wav");
    assert!(Board::from_json(&serde_json::to_vec(&win).unwrap()).is_ok());

    // Project::load rejects symlinked audio files inside the project directory.
    #[cfg(unix)]
    {
        let tmp = Sandbox::new("symlink-load");
        let s = Session::open(tmp.0.clone()).unwrap();
        let target = tmp.0.join("outside.wav");
        fs::write(&target, b"not-allowed").unwrap();
        let link = tmp.0.join(MEDIA).join("audio-5.wav");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let loaded_board = Board::from_json(&serde_json::to_vec(&base).unwrap()).unwrap();
        let project = s.storage.project.as_ref().unwrap();
        project.save(&loaded_board).unwrap();
        drop(s);
        assert!(Project::open(tmp.0.clone()).unwrap().load().is_err());
        assert!(Session::open(tmp.0.clone()).is_err());
    }
}

#[test]
fn normalize_imports_all_six_formats_deterministically_into_portable_wav() {
    let tmp = Sandbox::new("formats");
    let src_dir = tmp.0.join("inputs");
    let proj_dir = tmp.0.join("project");
    fs::create_dir_all(&src_dir).unwrap();
    let _s = Session::open(proj_dir.clone()).unwrap();

    let files = [
        synth_audio(
            &src_dir,
            "tone.wav",
            &["-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"],
        ),
        synth_audio(
            &src_dir,
            "tone.mp3",
            &[
                "-ac",
                "2",
                "-ar",
                "48000",
                "-c:a",
                "libmp3lame",
                "-b:a",
                "96k",
            ],
        ),
        synth_audio(
            &src_dir,
            "tone.m4a",
            &["-ac", "2", "-ar", "44100", "-c:a", "aac", "-b:a", "96k"],
        ),
        synth_audio(
            &src_dir,
            "tone.ogg",
            &["-ac", "1", "-ar", "48000", "-c:a", "libopus", "-b:a", "48k"],
        ),
        synth_audio(
            &src_dir,
            "tone.flac",
            &["-ac", "2", "-ar", "22050", "-c:a", "flac"],
        ),
        synth_audio(
            &src_dir,
            "tone.aac",
            &["-ac", "1", "-ar", "44100", "-c:a", "aac", "-f", "adts"],
        ),
    ];
    let stop = AtomicBool::new(false);

    for (idx, path) in files.iter().enumerate() {
        let ext = path.extension().unwrap().to_str().unwrap();
        assert!(is_audio_extension(ext));
        let expected_ch = if matches!(ext, "wav" | "ogg" | "aac") {
            1
        } else {
            2
        };
        let id1 = (idx as u64) * 10 + 1;
        let id2 = (idx as u64) * 10 + 2;

        let from_file = normalize_audio_file(&proj_dir, path, id1, &stop).unwrap();
        let raw_bytes = fs::read(path).unwrap();
        let from_bytes = normalize_audio_bytes(&proj_dir, ext, &raw_bytes, id2, &stop).unwrap();

        assert!(from_file.valid() && from_bytes.valid());
        assert_eq!(from_file.peaks.len(), DEFAULT_PEAK_BINS);
        assert_eq!(
            from_file.peaks, from_bytes.peaks,
            "non-deterministic peaks for {ext}"
        );
        let max_peak = *from_file.peaks.iter().max().unwrap();
        assert!(
            (20..=255).contains(&max_peak),
            "unexpected peak range for {ext}: {max_peak}"
        );
        assert_eq!(from_file.duration_ms, from_bytes.duration_ms);
        assert!(
            (250..=600).contains(&from_file.duration_ms),
            "{ext}: {}ms",
            from_file.duration_ms
        );
        assert_eq!(from_file.sample_rate, Some(NORMALIZED_SAMPLE_RATE));
        assert_eq!(from_file.channels, Some(expected_ch));
        assert_eq!(from_bytes.sample_rate, Some(NORMALIZED_SAMPLE_RATE));
        assert_eq!(from_bytes.channels, Some(expected_ch));
        verify_portable_wav(&proj_dir.join(&from_file.file), expected_ch);
        verify_portable_wav(&proj_dir.join(&from_bytes.file), expected_ch);
    }

    // No leftover staging or partial files in MEDIA.
    for name in media_entries(&proj_dir) {
        assert!(!name.starts_with('.'), "stale temp file: {name}");
        assert!(name.ends_with(".wav"), "unexpected non-wav file: {name}");
    }
}

#[test]
fn invalid_bytes_playlists_video_renamed_paths_and_cancel_leave_no_stale_data() {
    let tmp = Sandbox::new("reject");
    let src_dir = tmp.0.join("src");
    let proj_dir = tmp.0.join("proj");
    fs::create_dir_all(&src_dir).unwrap();
    let mut s = Session::open(proj_dir.clone()).unwrap();
    let node = s.create(Kind::Audio, [0., 0.], "目标音频", "").unwrap();
    let rev = s.revision;
    let stop = AtomicBool::new(false);

    // Invalid payloads rejected cleanly.
    let bad_payloads: &[(&str, &[u8])] = &[
        ("wav", b""),
        ("wav", b"not a wav file"),
        ("wav", b"#EXTM3U\n#EXTINF:1,a\n/etc/passwd\n"),
        ("mp3", b"ffconcat version 1.0\nfile '/etc/passwd'\n"),
        ("m4a", b"<?xml version='1.0'?><MPD></MPD>"),
        ("ogg", b"http://127.0.0.1/evil.ogg"),
        ("flac", b"file:///etc/passwd"),
        ("aac", b"RIFF\x24\x00\x00\x00WAVEfmt "),
        ("m3u", b"#EXTM3U\nfoo.mp3\n"),
        (
            "wav",
            b"RIFF\x24\x00\x00\x00WAVEfmt \x10\x00\x00\x00corrupt",
        ),
    ];
    for (idx, (ext, bytes)) in bad_payloads.iter().enumerate() {
        assert!(
            normalize_audio_bytes(&proj_dir, ext, bytes, 100 + idx as u64, &stop).is_err(),
            "must reject {ext} payload #{idx}"
        );
        assert!(
            s.publish_generated_audio_bytes(
                Some(node),
                ext,
                bytes,
                AudioMetadata::default(),
                &[],
                false,
                &stop,
            )
            .is_err()
        );
    }

    // Renamed MP4 with a video stream must be rejected as m4a audio.
    let mp4_path = src_dir.join("movie.m4a");
    media::capture(
        Command::new(media::binary("ffmpeg"))
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=64x64:d=0.2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=0.2",
                "-c:v",
                "libx264",
                "-c:a",
                "aac",
                "-f",
                "mp4",
                "-y",
            ])
            .arg(&mp4_path),
    )
    .unwrap();
    assert!(normalize_audio_file(&proj_dir, &mp4_path, 900, &stop).is_err());

    // URL, dash-prefixed, missing, and symlinked source paths must fail.
    for bad in [
        "http://127.0.0.1/sound.wav",
        "file:///tmp/sound.wav",
        "-i.wav",
    ] {
        assert!(normalize_audio_file(&proj_dir, Path::new(bad), 901, &stop).is_err());
    }
    #[cfg(unix)]
    {
        let real = synth_audio(&src_dir, "real.wav", &["-ac", "1", "-c:a", "pcm_s16le"]);
        let link = src_dir.join("link.wav");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(normalize_audio_file(&proj_dir, &link, 902, &stop).is_err());
    }

    // Oversized bytes check without allocating a full 65 MiB WAV on disk.
    let fake_large = vec![0u8; MAX_AUDIO_GENERATED_BYTES + 1];
    assert!(normalize_audio_bytes(&proj_dir, "wav", &fake_large, 903, &stop).is_err());

    // Pre-cancelled flag prevents any writes.
    let valid_wav = synth_wav_bytes(&src_dir, "ok.wav", 1, 0.3);
    let cancelled = AtomicBool::new(true);
    assert!(normalize_audio_bytes(&proj_dir, "wav", &valid_wav, 904, &cancelled).is_err());

    // Publishing with missing target or missing reference leaves zero files and zero board edits.
    assert!(
        s.publish_generated_audio_bytes(
            Some(99999),
            "wav",
            &valid_wav,
            AudioMetadata::default(),
            &[],
            false,
            &stop,
        )
        .is_err()
    );
    assert!(
        s.publish_generated_audio_bytes(
            Some(node),
            "wav",
            &valid_wav,
            AudioMetadata::default(),
            &[88888],
            false,
            &stop,
        )
        .is_err()
    );

    // Cancel an in-flight background audio import job.
    let long_src = synth_audio(&src_dir, "cancel.wav", &["-ac", "1", "-c:a", "pcm_s16le"]);
    let task = s.queue_import(Some(node), long_src).unwrap();
    let _ = s.jobs.cancel(task);
    let receipt = wait_task(&mut s, task);
    assert_eq!(receipt.status, "cancelled", "{}", receipt.message);

    // Read-only preview session cannot publish.
    let mut ro = Session::preview(Board::default(), proj_dir.clone());
    assert!(
        ro.publish_generated_audio_bytes(
            None,
            "wav",
            &valid_wav,
            AudioMetadata::default(),
            &[],
            false,
            &stop,
        )
        .is_err()
    );

    assert_eq!(s.revision, rev);
    assert!(s.node(node).unwrap().audio.is_none());
    assert!(
        media_entries(&proj_dir).is_empty(),
        "{:?}",
        media_entries(&proj_dir)
    );

    // Also verify cleanup_audio_asset ignores unsafe paths and removes safe staged files.
    let staged = normalize_audio_bytes(&proj_dir, "wav", &valid_wav, 905, &stop).unwrap();
    assert!(proj_dir.join(&staged.file).is_file());
    let outside = tmp.0.join("keep.wav");
    fs::write(&outside, b"keep").unwrap();
    cleanup_audio_asset(
        &proj_dir,
        &AudioAsset::new(1, outside.clone(), 100, vec![1]),
    );
    assert!(outside.is_file());
    cleanup_audio_asset(&proj_dir, &staged);
    assert!(!proj_dir.join(&staged.file).exists());
}

#[test]
fn repeated_audio_results_references_undo_group_clone_save_reopen_and_duplicate() {
    let base = Sandbox::new("lifecycle");
    let src_dir = base.0.join("src");
    let proj_dir = base.0.join("source");
    let library = base.0.join("library");
    fs::create_dir_all(&src_dir).unwrap();
    let wav_mono = synth_wav_bytes(&src_dir, "mono.wav", 1, 0.35);
    let wav_stereo = synth_wav_bytes(&src_dir, "stereo.wav", 2, 0.5);
    let mp3_path = synth_audio(&src_dir, "ref.mp3", &["-ac", "1", "-c:a", "libmp3lame"]);
    let stop = AtomicBool::new(false);

    let (target, second_id, third_id, ref_audio_id, video_id, group_id, cloned_audio_id);
    {
        let mut s = Session::open(proj_dir.clone()).unwrap();
        let script = s.create(Kind::Text, [0., 0.], "剧本", "雨夜对白").unwrap();
        video_id = s.create(Kind::Video, [400., 260.], "镜头", "").unwrap();
        target = s.create(Kind::Audio, [300., 0.], "配音", "").unwrap();
        s.link(script, target, true).unwrap();

        // First publish populates empty audio node and keeps existing reference.
        let r1 = s
            .publish_generated_audio_bytes(
                Some(target),
                "wav",
                &wav_mono,
                AudioMetadata {
                    capability: Some(AudioCapability::Speech),
                    prompt: Some("第一句台词".into()),
                    generation: Some(AudioOrigin {
                        service_id: "svc-tts".into(),
                        model: Some("tts-v1".into()),
                        capability: AudioCapability::Speech,
                        references: vec![script],
                        seed: Some(11),
                    }),
                },
                &[script],
                false,
                &stop,
            )
            .unwrap();
        assert_eq!(r1.node_id, target);
        assert!(!r1.created_node);
        let first_asset = s.node(target).unwrap().audio.clone().unwrap();

        // Second result into the SAME node creates a new independent linked sibling node.
        let r2 = s
            .publish_generated_audio_bytes(
                Some(target),
                "wav",
                &wav_stereo,
                AudioMetadata {
                    capability: Some(AudioCapability::Music),
                    prompt: Some("背景弦乐".into()),
                    generation: None,
                },
                &[script],
                false,
                &stop,
            )
            .unwrap();
        assert!(r2.created_node);
        assert_ne!(r2.node_id, target);
        second_id = r2.node_id;
        assert_eq!(s.node(target).unwrap().audio.as_ref(), Some(&first_asset));
        assert_eq!(s.board.inputs(second_id), vec![script, target]);
        assert_eq!(s.linked_audio(second_id), vec![target]);

        // Undo removes only the second node, preserving first asset and script link.
        assert!(s.undo());
        assert!(s.node(second_id).is_err());
        assert_eq!(s.node(target).unwrap().audio.as_ref(), Some(&first_asset));
        assert_eq!(s.board.inputs(target), vec![script]);
        assert!(s.redo());
        assert!(s.node(second_id).is_ok());

        // Third result via queue_import onto occupied audio node also creates a new node.
        let import_task = s.queue_import(Some(target), mp3_path.clone()).unwrap();
        let receipt = wait_task(&mut s, import_task);
        assert_eq!(receipt.status, "completed", "{}", receipt.message);
        third_id = receipt.node_id.unwrap();
        assert_ne!(third_id, target);
        assert_ne!(third_id, second_id);
        assert_eq!(s.node(target).unwrap().audio.as_ref(), Some(&first_asset));
        assert_eq!(s.board.inputs(third_id), vec![target]);

        // Import audio as reference for a Video node.
        let before_count = s.board.nodes.len();
        s.import_reference(video_id, mp3_path.clone()).unwrap();
        let deadline = Instant::now();
        while s.busy() {
            s.collect_media();
            assert!(deadline.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(15));
        }
        assert_eq!(s.board.nodes.len(), before_count + 1);
        ref_audio_id = s.linked_audio(video_id)[0];
        assert_eq!(s.node(ref_audio_id).unwrap().kind, Kind::Audio);

        // Grouped selection, cloning, duplicate node, and undo/redo preserve audio.
        group_id = s
            .group_nodes(&[target, second_id], Some("音频组".into()), Some(2))
            .unwrap();
        let cloned = s
            .clone_nodes(&[target, second_id], Some([0., 300.]), None, true)
            .unwrap();
        assert_eq!(cloned.node_ids.len(), 2);
        assert_eq!(cloned.group_ids.len(), 1);
        cloned_audio_id = cloned.node_ids[0];
        assert_eq!(
            s.node(cloned_audio_id).unwrap().audio.as_ref(),
            Some(&first_asset)
        );

        // Duplicate project copies referenced WAVs and skips unregistered sibling WAVs.
        fs::write(proj_dir.join(MEDIA).join("orphan.wav"), b"unregistered").unwrap();
        s.flush().unwrap();
        s.copy_library = Some(library.clone());
        let dup_task = s.duplicate_project(Some("音频副本".into())).unwrap();
        let dup_receipt = wait_task(&mut s, dup_task);
        assert_eq!(dup_receipt.status, "completed", "{}", dup_receipt.message);
        let copied_dir = s.jobs.ready_projects.pop().unwrap();
        assert!(!copied_dir.join(MEDIA).join("orphan.wav").exists());
        let copied = Session::open(copied_dir.clone()).unwrap();
        let copied_asset = copied.node(target).unwrap().audio.as_ref().unwrap();
        assert_eq!(copied_asset, &first_asset);
        assert!(copied_dir.join(&copied_asset.file).is_file());
        assert_eq!(copied.board.groups[&group_id].members.len(), 2);
        drop(copied);
    }

    // Move source project directory and verify portable relative audio paths survive reopen.
    let moved = base.0.join("moved");
    fs::rename(&proj_dir, &moved).unwrap();
    let reopened = Session::open(moved.clone()).unwrap();
    assert_eq!(reopened.node(target).unwrap().kind, Kind::Audio);
    assert!(reopened.node(target).unwrap().audio.is_some());
    assert!(reopened.node(second_id).unwrap().audio.is_some());
    assert!(reopened.node(third_id).unwrap().audio.is_some());
    assert!(reopened.node(cloned_audio_id).unwrap().audio.is_some());
    assert_eq!(reopened.linked_audio(video_id), vec![ref_audio_id]);
    assert!(
        moved
            .join(&reopened.node(target).unwrap().audio.as_ref().unwrap().file)
            .is_file()
    );
    assert_eq!(reopened.board.group_of(target), Some(group_id));
    drop(reopened);
}

#[test]
fn audio_duration_cap_constant_and_publish_asset_uniqueness() {
    let tmp = Sandbox::new("unique");
    let src_dir = tmp.0.join("src");
    fs::create_dir_all(&src_dir).unwrap();
    let wav = synth_wav_bytes(&src_dir, "a.wav", 1, 0.2);
    let stop = AtomicBool::new(false);
    let mut s = Session::open(tmp.0.clone()).unwrap();
    let asset = audio::normalize_audio_bytes(&tmp.0, "wav", &wav, 777, &stop).unwrap();
    let first = s
        .publish_audio_asset(None, asset.clone(), &[], false)
        .unwrap();
    assert!(first.created_node);
    let rev = s.revision;
    assert!(
        s.publish_audio_asset(None, asset.clone(), &[], false)
            .is_err()
    );
    assert_eq!(s.revision, rev);

    // Explicit attach_as_new=true leaves an empty audio node empty and links a new sibling.
    let empty = s.create(Kind::Audio, [0., 0.], "空节点", "").unwrap();
    let asset2 = audio::normalize_audio_bytes(&tmp.0, "wav", &wav, 778, &stop).unwrap();
    let linked = s
        .publish_audio_asset(Some(empty), asset2, &[], true)
        .unwrap();
    assert!(linked.created_node);
    assert_ne!(linked.node_id, empty);
    assert!(s.node(empty).unwrap().audio.is_none());
    assert_eq!(s.board.inputs(linked.node_id), vec![empty]);
}
