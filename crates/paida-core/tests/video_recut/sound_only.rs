//! Exercise the public operation end to end. Inspect actual AVCC packets
//! independently of the optimization gate, including on a second round trip.
use super::*;
use serde_json::Value;

fn inspect(path: &Path) -> Value {
    let raw = run(Command::new(media::binary("ffprobe")).args([
        "-v", "error", "-protocol_whitelist", "file", "-f", "mov", "-enable_drefs", "0",
        "-show_data_hash", "sha256", "-show_entries",
        concat!(
            "stream=index,codec_type,codec_name,start_pts,duration_ts,time_base,has_b_frames,",
            "nb_frames,extradata_hash:stream_tags:format_tags:packet=stream_index,pts,dts,duration,data_hash",
        ),
        "-of", "json",
    ]).arg(path));
    serde_json::from_slice(&raw).unwrap()
}

fn video(info: &Value) -> &Value {
    info["streams"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["codec_type"] == "video")
        .unwrap()
}

fn packets(info: &Value) -> impl Iterator<Item = &Value> {
    let index = &video(info)["index"];
    info["packets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(move |p| &p["stream_index"] == index)
}

fn hashes(info: &Value) -> Vec<&str> {
    packets(info)
        .map(|p| p["data_hash"].as_str().unwrap())
        .collect()
}

fn assert_same_video(original: &Value, candidate: &Value, count: usize) {
    assert_eq!(hashes(original).len(), count);
    assert_eq!(hashes(original), hashes(candidate));
    let decoder = &video(original)["extradata_hash"];
    assert!(decoder.is_string());
    assert_eq!(decoder, &candidate["streams"][0]["extradata_hash"]);
    let tracks = candidate["streams"].as_array().unwrap();
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[0]["codec_name"], "h264");
    assert_eq!(tracks[1]["codec_name"], "aac");
    for track in tracks {
        assert_eq!(track["start_pts"], 0);
        let scale: u64 = track["time_base"]
            .as_str()
            .unwrap()
            .strip_prefix("1/")
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(
            track["duration_ts"].as_u64().unwrap() * 24,
            count as u64 * scale
        );
        if track["codec_type"] == "video" {
            for (i, packet) in packets(candidate).enumerate() {
                assert_eq!(packet["pts"], packet["dts"]);
                assert_eq!(packet["pts"].as_u64().unwrap() * 24, i as u64 * scale);
                assert_eq!(packet["duration"].as_u64().unwrap() * 24, scale);
            }
        }
    }
}

fn take_path(s: &Session, shot: &Shot, take: Id) -> PathBuf {
    let roll = &s.node(shot.video).unwrap().roll;
    assert_eq!(roll.main().unwrap().id, shot.chosen);
    s.root.join(&roll.clip(take).unwrap().file)
}

fn replace(s: &mut Session, shot: &Shot, take: Id, sound: Id) -> (Id, PathBuf) {
    let clip = s.node(shot.video).unwrap().roll.clip(take).unwrap();
    let source = probe_recut_source(&s.root, clip, &AtomicBool::new(false)).unwrap();
    let last = source.frames - 1;
    let edit = Recut {
        node_id: shot.video,
        take_id: take,
        ambience_node_id: sound,
        fps: source.fps,
        spans: vec![span(0, last, 0, last)],
        source: Some(source),
    };
    let job = s.video_recut(edit).unwrap();
    let next = complete(s, job).take_id.unwrap();
    assert_ne!(next, take);
    (next, take_path(s, shot, next))
}

fn other_sound(index: usize) -> i16 {
    sample(index + 137)
}

#[test]
fn two_sound_replacements_preserve_every_packet_of_the_retimed_candidate() {
    let dir = Temp::new();
    let (mut s, shot) = setup(&dir);
    // Start with the result of a real, non-identity edit.
    let job = s.video_recut(shot.options()).unwrap();
    let base = complete(&mut s, job).take_id.unwrap();
    let original = take_path(&s, &shot, base);
    check_picture(&original);
    check_sound(&original);
    let approved = inspect(&original);
    let alternate = audio(&mut s, wav(RATE, other_sound));
    let (second, path2) = replace(&mut s, &shot, base, alternate);
    let (_, path3) = replace(&mut s, &shot, second, shot.sound);
    check_sound_with(&path2, other_sound);
    check_sound(&path3);
    for path in [&path2, &path3] {
        assert_same_video(&approved, &inspect(path), 24);
        check_picture(path);
    }
    assert_eq!(s.node(shot.video).unwrap().roll.len(), 5);
    assert!(
        inventory(&s)
            .keys()
            .all(|path| !path.to_string_lossy().contains(".part."))
    );
}

#[test]
fn full_124_frame_replacement_strips_container_tags_and_extra_audio_tracks() {
    let dir = Temp::new();
    let (mut s, shot) = setup(&dir);
    let path = shot.source_path(&s);
    let input = encode(
        true,
        "libx264",
        &[
            "-vf",
            "tpad=stop_mode=clone:stop=100",
            // Put the only picture track between two audio tracks.
            "-map",
            "-0:v:0",
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-metadata",
            "title=PrivateGlobalTag",
            "-metadata:s:v:0",
            "handler_name=PrivateStreamTag",
        ],
    );
    fs::write(&path, &input).unwrap();
    let original = inspect(&path);
    assert_eq!(original["streams"].as_array().unwrap().len(), 3);
    assert_eq!(original["streams"][1]["codec_type"], "video");
    assert!(original.to_string().contains("PrivateGlobalTag"));
    assert!(original.to_string().contains("PrivateStreamTag"));
    let audio_id = audio(&mut s, wav(RATE * 6, other_sound));
    // The same optimization works for the original five-field protocol.
    // A native preflight token must never enable or authorize stream copy.
    let request: Recut = serde_json::from_value(serde_json::json!({
        "node_id": shot.video, "take_id": shot.source, "ambience_node_id": audio_id,
        "fps": 24, "spans": [span(0, 123, 0, 123)],
    }))
    .unwrap();
    assert!(request.source.is_none());
    let job = s.video_recut(request).unwrap();
    let take = complete(&mut s, job).take_id.unwrap();
    let output = take_path(&s, &shot, take);
    let candidate = inspect(&output);
    assert_same_video(&original, &candidate, 124);
    assert!(!candidate.to_string().contains("Private"));
    check_sound_with(&output, other_sound);
    assert!(fs::read(&path).unwrap() == input);
}

#[test]
fn nonzero_start_or_b_frames_use_the_normal_retiming_filter() {
    for offset in [true, false] {
        let dir = Temp::new();
        let (mut s, shot) = setup(&dir);
        let path = shot.source_path(&s);
        let extra: &[&str] = if offset {
            &["-output_ts_offset", "1"]
        } else {
            &["-bf", "2", "-x264-params", "b-adapt=0"]
        };
        fs::write(&path, encode(true, "libx264", extra)).unwrap();
        let original = inspect(&path);
        let property = if offset { "start_pts" } else { "has_b_frames" };
        assert!(original["streams"][0][property].as_i64().unwrap() > 0);
        let (_, output) = replace(&mut s, &shot, shot.source, shot.sound);
        let candidate = inspect(&output);
        assert_eq!(candidate["streams"][0]["start_pts"], 0);
        assert_eq!(candidate["streams"][0]["has_b_frames"], 0);
        assert_eq!(hashes(&candidate).len(), 24);
        assert_ne!(hashes(&original), hashes(&candidate));
        check_sound(&output);
    }
}
