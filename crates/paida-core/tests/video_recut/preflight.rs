//! Read-only source inspection and editor bindings.
use super::*;

#[test]
fn preflight_uses_the_real_stream_without_modifying_the_project_or_wire_schema() {
    let dir = Temp::new();
    let (s, shot) = setup(&dir);
    let before = s.board.to_json().unwrap();
    let revision = s.revision;
    let mut clip = s
        .node(shot.video)
        .unwrap()
        .roll
        .clip(shot.source)
        .unwrap()
        .clone();
    // Duration can include a longer audio stream. It is not a frame count.
    clip.duration = 99.9;
    let original = shot.source_path(&s);
    fs::write(original.with_extension("preview.mp4"), b"bad preview").unwrap();
    let files = inventory(&s);
    let source = probe_recut_source(&s.root, &clip, &AtomicBool::new(false)).unwrap();
    assert_eq!((source.fps, source.frames), (24, 24));
    let debug = format!("{source:?}");
    assert!(!debug.contains("digest") && !debug.contains("take_id"));
    assert!(!debug.contains(&paida_core::generation::sha256_hex(&movies()[1])));
    let approved = Recut {
        source: Some(source),
        ..shot.options()
    };
    let mut json = serde_json::to_value(approved).unwrap();
    assert_eq!(json, serde_json::to_value(shot.options()).unwrap());
    let schema = serde_json::to_value(schemars::schema_for!(Recut)).unwrap();
    assert!(schema["properties"]["take_id"].is_object());
    assert!(schema["properties"].get("source").is_none());
    let request: Recut = serde_json::from_value(json.clone()).unwrap();
    assert!(request.source.is_none());
    json["source"] = serde_json::json!({"fps":24,"frames":24,"take_id":shot.source});
    assert!(serde_json::from_value::<Recut>(json).is_err());
    let stopped = probe_recut_source(&s.root, &clip, &AtomicBool::new(true)).unwrap_err();
    assert!(stopped.contains("取消"));
    assert_eq!(s.revision, revision);
    assert_eq!(s.board.to_json().unwrap(), before);
    assert!(inventory(&s) == files);
}

#[test]
fn native_validation_checks_the_probed_timebase_and_inclusive_last_frame() {
    let dir = Temp::new();
    let (s, shot) = setup(&dir);
    let mut edit = Recut {
        source: Some(shot.probe(&s).unwrap()),
        ..shot.options()
    };
    assert_eq!(edit.validate().unwrap(), 24);
    edit.spans[1].output_end = 32;
    assert_eq!(edit.validate().unwrap(), 33);
    edit.fps = 30;
    assert!(edit.validate().is_err());
    edit.fps = 24;
    edit.spans[1].source_end = 24;
    assert!(edit.validate().is_err());
    edit.spans[1].source_end = 23;
    // Validation of the UI state is pure. A stale source still fails in the
    // worker even if the frame ranges themselves are correct.
    fs::remove_file(shot.source_path(&s)).unwrap();
    assert_eq!(edit.validate().unwrap(), 33);
}

#[test]
fn native_preflight_rejects_another_take_or_same_size_replacement_before_submit() {
    let dir = Temp::new();
    let (mut s, shot) = setup(&dir);
    let source = shot.probe(&s).unwrap();
    let path = shot.source_path(&s);
    let main = s.node(shot.video).unwrap().roll.main().unwrap();
    // Same bytes under a different take ID must not redirect an edit.
    let mut alias = main.clone();
    alias.file = s
        .node(shot.video)
        .unwrap()
        .roll
        .clip(shot.source)
        .unwrap()
        .file
        .clone();
    let wrong_take = probe_recut_source(&s.root, &alias, &AtomicBool::new(false)).unwrap();
    reject(
        &mut s,
        Recut {
            source: Some(wrong_take),
            ..shot.options()
        },
    );
    assert_eq!(movies()[0].len(), movies()[1].len());
    fs::write(&path, &movies()[0]).unwrap();
    let updated = shot.probe(&s).unwrap();
    assert_eq!((source.fps, source.frames), (updated.fps, updated.frames));
    reject(
        &mut s,
        Recut {
            source: Some(source),
            ..shot.options()
        },
    );
}

#[test]
fn probe_reads_non_24fps_and_rejects_fractional_or_unusable_rates() {
    let dir = Temp::new();
    let (s, shot) = setup(&dir);
    let path = shot.source_path(&s);
    for rate in [12, 30, 60] {
        fs::write(&path, encode_at(true, "libx264", &[], &rate.to_string())).unwrap();
        let source = shot.probe(&s).unwrap();
        assert_eq!((source.fps, source.frames), (rate, 24));
    }
    for rate in ["11", "24000/1001", "61"] {
        fs::write(&path, encode_at(true, "libx264", &[], rate)).unwrap();
        assert!(shot.probe(&s).is_err(), "rate {rate}");
    }
    fs::write(&path, encode(true, "libx264", &["-frames:v", "1"])).unwrap();
    assert!(shot.probe(&s).is_err());
    // Keep a finite look-ahead at the 900-frame boundary. A truncated probe
    // must never make frame 901 disappear from the source.
    for count in ["900", "901"] {
        let extra = ["-vf", "tpad=stop_mode=clone:stop=877", "-frames:v", count];
        fs::write(&path, encode(true, "libx264", &extra)).unwrap();
        if count == "900" {
            assert_eq!(shot.probe(&s).unwrap().frames, 900);
        } else {
            assert!(shot.probe(&s).is_err());
        }
    }
}
