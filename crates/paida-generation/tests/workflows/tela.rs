//! The exact same shot controls used by workflows, resolved by the Tela model.
use super::{
    fixtures::*,
    support::{ReceiptsGuard, mock_server},
};
use paida_generation::{
    AudioControl, Capability::*, Dimensions, Driver, ModelEntry, ModelModality, Profile,
    ReferenceAudioUse, RequestExtras, TelaModel, WorkflowPlan, generate_with, probe_catalog,
    resolve_plan, validate_profile,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

fn service() -> Profile {
    let mut profile = Profile::new(Driver::Tela, "tela-local".into());
    profile.name = "测试连接".into();
    profile.model = "first".into();
    let mut entry = ModelEntry::new("first".into(), ModelModality::Video);
    entry.enable_tela_h3();
    profile.models.push(entry);
    profile.sync_capabilities_from_models();
    profile.poll_ms = 50;
    profile.timeout_seconds = 5;
    profile
}

fn standard(ratio: &str, res: &str) -> RequestExtras {
    RequestExtras {
        aspect_ratio: Some(ratio.into()),
        resolution: Some(res.into()),
        ..Default::default()
    }
}

#[test]
fn configured_defaults_override_the_old_connection_but_never_an_explicit_unknown_shot() {
    let mut p = service();
    p.size = Some(Dimensions {
        width: 512,
        height: 512,
    });
    p.seconds = Some(9);
    let default = resolve_plan(&p, Video, 0, None, None, &RequestExtras::default())
        .unwrap()
        .unwrap();
    assert_eq!(
        default.dimensions,
        Some(Dimensions {
            width: 672,
            height: 384
        })
    );
    assert_eq!(
        (default.seconds, default.frames, default.fps),
        (Some(2), Some(56), Some(24))
    );
    assert!(default.seed_min == Some(1) && default.resolve_seed(Some(0)).is_err());
    assert_eq!(
        default.resolve_seed(Some(u32::MAX)).unwrap(),
        Some(u32::MAX)
    );
    let copy: WorkflowPlan = serde_json::from_value(json!(default)).unwrap();
    assert_eq!(copy, default);
    let shot = standard("9:16", "720P");
    let explicit = resolve_plan(&p, Video, 0, None, Some(5), &shot)
        .unwrap()
        .unwrap();
    assert_eq!(
        explicit.dimensions,
        Some(Dimensions {
            width: 736,
            height: 1280
        })
    );
    assert_eq!(explicit.frames, Some(124));
    assert_eq!(explicit.seconds, Some(5));
    assert_eq!(explicit.generate_audio, Some(true));
    assert_eq!(explicit.selection, default.selection);
    assert_eq!(explicit.changes().len(), 3);
    let nominal = Some(Dimensions {
        width: 720,
        height: 1280,
    });
    assert_eq!(
        resolve_plan(&p, Video, 0, nominal, Some(5), &shot)
            .unwrap()
            .unwrap(),
        explicit
    );
    assert!(resolve_plan(&p, Video, 0, nominal, None, &standard("16:9", "720P")).is_err());
    assert!(resolve_plan(&p, Video, 0, None, None, &standard("16:9", "660P")).is_err());
    assert!(resolve_plan(&p, Video, 0, None, Some(16), &shot).is_err());
    let image = resolve_plan(&p, Image, 0, None, None, &shot)
        .unwrap()
        .unwrap();
    assert_eq!(
        (image.generate_audio, image.seconds, image.fps, image.frames),
        (None, None, None, None)
    );
    assert!(!image.summary().contains("音频"));
}

#[test]
fn every_exposed_choice_matches_the_planner_and_has_safe_h3_alignment() {
    let p = service();
    let spec = p.creation_spec("first", Video, 0).unwrap().unwrap();
    assert_eq!(spec.formats.len(), 42);
    assert_eq!(spec.durations.len(), 15);
    for f in &spec.formats {
        assert!(f.width % 32 == 0 && f.height % 32 == 0);
        for &s in &spec.durations {
            let q = standard(&f.ratio, &f.resolution);
            let plan = resolve_plan(&p, Video, 0, None, Some(s), &q)
                .unwrap()
                .unwrap();
            assert_eq!(plan.dimensions, Some(f.dimensions()));
            assert_eq!(plan.frames, spec.frames_for_seconds(s));
            let count = plan.frames.unwrap();
            assert_eq!((count - 5) % 17, 0);
            assert!((s * 24..s * 24 + 17).contains(&count));
        }
    }
    assert_eq!(TelaModel::frames(8), 192);
    assert_eq!(TelaModel::frames(10), 243);
    assert_eq!(
        spec.choose_format(Some("16:9"), Some("1080P"))
            .unwrap()
            .dimensions(),
        Dimensions {
            width: 1920,
            height: 1088
        }
    );
}

#[test]
fn audio_purpose_is_resolved_from_the_model_and_only_saved_for_selected_audio() {
    let mut p = service();
    let mut q = standard("16:9", "384P");
    q.audios.push(wav());
    let selected = |profile: &Profile, extra: &RequestExtras| {
        resolve_plan(profile, ReferenceToVideo, 1, None, None, extra)
            .unwrap()
            .unwrap()
    };
    let guide = selected(&p, &q);
    assert_eq!(guide.reference_audio_use, Some(ReferenceAudioUse::Guide));
    p.models[0].tela.as_mut().unwrap().force_reference_audio = true;
    let saved = json!(selected(&p, &q));
    assert_eq!(saved["reference_audio_use"], "soundtrack");
    let frozen: WorkflowPlan = serde_json::from_value(saved.clone()).unwrap();
    assert_eq!(
        frozen.reference_audio_use,
        Some(ReferenceAudioUse::Soundtrack)
    );
    let mut old = saved;
    old.as_object_mut().unwrap().remove("reference_audio_use");
    assert_eq!(
        serde_json::from_value::<WorkflowPlan>(old)
            .unwrap()
            .reference_audio_use,
        None
    );
    q.audios.clear();
    let no_audio = selected(&p, &q);
    assert_eq!(no_audio.generate_audio, Some(true));
    assert!(json!(no_audio).get("reference_audio_use").is_none());
    assert_eq!(guide.reference_audio_use, Some(ReferenceAudioUse::Guide));
}

#[test]
fn a_local_model_binds_its_own_formats_duration_and_reference_limits() {
    let mut p = service();
    let mut second = p.models[0].clone();
    second.id = "second".into();
    second.durations = vec![3, 8];
    second.max_input_images = Some(1);
    second.max_input_videos = Some(0);
    let mapping = second.tela.as_mut().unwrap();
    mapping.default_seconds = 8;
    mapping.generate_audio = false;
    mapping.max_input_audios = 1;
    mapping.formats.truncate(1);
    mapping.formats[0].dimensions = Dimensions {
        width: 640,
        height: 384,
    };
    p.models.push(second);
    validate_profile(&p).unwrap();
    let restored: Profile = serde_json::from_value(json!(&p)).unwrap();
    assert_eq!(restored.models, p.models);
    let mut q = RequestExtras {
        model_override: Some("second".into()),
        ..Default::default()
    };
    let planned = resolve_plan(&restored, Video, 0, None, None, &q)
        .unwrap()
        .unwrap();
    assert_eq!(planned.dimensions.unwrap().width, 640);
    assert_eq!(
        (planned.frames, planned.generate_audio),
        (Some(192), Some(false))
    );
    assert!(!p.supports_model_route("second", FirstLastFrame));
    assert!(p.supports_model_route("first", FirstLastFrame));
    assert!(resolve_plan(&p, ReferenceToVideo, 2, None, None, &q).is_err());
    q.videos.push(mp4(24, 2, false));
    assert!(resolve_plan(&p, ReferenceToVideo, 0, None, None, &q).is_err());
    q.videos.clear();
    q.audios.push(wav());
    assert!(resolve_plan(&p, ReferenceToVideo, 0, None, None, &q).is_err());
    q.generate_audio = Some(true);
    assert!(
        resolve_plan(&p, ReferenceToVideo, 0, None, None, &q)
            .unwrap()
            .is_some()
    );
    q.audios.push(wav());
    assert!(resolve_plan(&p, ReferenceToVideo, 0, None, None, &q).is_err());
    let t = serde_json::to_string(&p.summary()).unwrap();
    for name in [
        "creation_specs",
        "aspect_ratio",
        "slot_limits",
        "resolution",
    ] {
        assert!(t.contains(name));
    }
    for name in [
        "tela-h3",
        "force_reference_audio",
        "max_input_audios",
        "127.0.0.1",
    ] {
        assert!(!t.contains(name));
    }
}

#[test]
fn coexisting_tela_models_report_and_enforce_only_their_own_limits() {
    use paida_generation::{provider_parameters, validate_inputs_with};
    let mut p = service();
    let mut legacy = p.models[0].clone();
    legacy.id = "legacy".into();
    legacy.tela = None;
    legacy.max_input_images = None;
    p.models.push(legacy);
    let stop = AtomicBool::new(false);
    let capacity = |p: &Profile, id: &str| {
        let model = json!({"model": id});
        let cap = json!({"model": id, "capability": "reference_to_video"});
        let actual = provider_parameters(p, &model, &stop).unwrap()["max_input_images"].clone();
        assert_eq!(
            actual,
            provider_parameters(p, &cap, &stop).unwrap()["max_input_images"]
        );
        actual
    };
    let check = |p: &Profile, id: &str, cap, count| {
        let q = RequestExtras {
            model_override: Some(id.into()),
            ..Default::default()
        };
        validate_inputs_with(p, cap, "tram", count, None, None, Some(&q))
    };
    for limit in [1, 9] {
        p.models[0].max_input_images = Some(limit);
        assert_eq!(capacity(&p, "legacy"), 8);
        assert_eq!(capacity(&p, "first"), limit);
        check(&p, "legacy", FirstLastFrame, 2).unwrap();
        check(&p, "legacy", ReferenceToVideo, 8).unwrap();
        assert!(check(&p, "legacy", ReferenceToVideo, 9).is_err());
        check(&p, "first", ReferenceToVideo, limit).unwrap();
        assert!(check(&p, "first", ReferenceToVideo, limit + 1).is_err());
        assert_eq!(p.reference_limit(), limit.max(8));
    }
    p.max_references = Some(2);
    assert_eq!(capacity(&p, "first"), 2);
    assert_eq!(capacity(&p, "legacy"), 2);
    assert!(check(&p, "first", ReferenceToVideo, 3).is_err());
}

#[test]
fn old_models_stay_legacy_and_only_the_declared_tela_family_is_mapped() {
    let mut p = service();
    p.models[0].tela = None;
    assert!(!p.has_model_routes("first"));
    assert!(
        resolve_plan(&p, Video, 0, None, None, &Default::default())
            .unwrap()
            .is_none()
    );
    assert!(json!(p.models[0]).get("tela").is_none());
    let (addr, halt) = mock_server(|_, _| {
        (200,"application/json",vec![],json!({"data":[
        {"id":"h3-as-a-name","owned_by":"tela","capabilities":{"video":true,"image":true}},
        {"id":"family","family":"h3","default_fps":24,"capabilities":{"video":true,"image":true,"audio":true}},
        {"id":"other-rate","family":"h3","default_fps":30,"capabilities":{"video":true,"image":true}},
        {"id":"disabled-ref","family":"h3","capabilities":{"video":true,"image":true,"reference_to_video":false,"audio":false}}
    ]}).to_string().into_bytes())
    });
    p.base_url = addr;
    let probe = probe_catalog(&p, None).unwrap();
    let m = |id: &str| {
        probe
            .models
            .iter()
            .find(|m| m.id == id)
            .unwrap()
            .discovered
            .as_ref()
            .unwrap()
    };
    assert!(m("h3-as-a-name").tela.is_none());
    assert!(m("family").tela.is_some());
    assert_eq!(m("family").audio_control, AudioControl::Toggle);
    assert!(m("other-rate").tela.is_none());
    assert_eq!(m("disabled-ref").audio_control, AudioControl::Unsupported);
    assert!(!m("disabled-ref").capabilities.contains(&ReferenceToVideo));
    p.driver = Driver::Openai;
    assert!(
        probe_catalog(&p, None)
            .unwrap()
            .models
            .iter()
            .all(|m| m.discovered.as_ref().is_none_or(|d| d.tela.is_none()))
    );
    halt.store(true, Ordering::Release);
}

#[test]
fn forged_mapping_or_bad_configuration_is_never_promoted() {
    let mut p = service();
    p.driver = Driver::Openai;
    assert!(validate_profile(&p).is_err());
    p.driver = Driver::Tela;
    p.options.insert("frames".into(), json!(7));
    assert!(validate_profile(&p).is_err());
    p.options.clear();
    let mut selection = resolve_plan(&p, Video, 0, None, None, &Default::default())
        .unwrap()
        .unwrap()
        .selection;
    selection.overrides.insert("width".into(), json!(9));
    let q = RequestExtras {
        flow: Some(selection),
        ..Default::default()
    };
    assert!(resolve_plan(&p, Video, 0, None, None, &q).is_err());
    let m = p.models[0].tela.as_mut().unwrap();
    m.formats[0].dimensions.height = 720;
    assert!(validate_profile(&p).is_err());
    p.models[0].tela.as_mut().unwrap().formats.clear();
    assert!(validate_profile(&p).is_err());
}

#[test]
fn wire_does_not_pass_canvas_labels_or_turn_references_into_anchors() {
    let _receipts = ReceiptsGuard::new("tela-129-wire");
    let calls = Arc::new(Mutex::new(Vec::new()));
    let log = calls.clone();
    let (addr, halt) = mock_server(move |_, req| {
        let body: Value = serde_json::from_slice(&req.body).unwrap();
        log.lock().unwrap().push((req.target.clone(), body));
        (200, "video/mp4", vec![], mp4(24, 2, false))
    });
    let mut p = service();
    p.base_url = addr;
    let mut capture = |cap, images, extra: &RequestExtras, lock: bool| {
        p.models[0].tela.as_mut().unwrap().force_reference_audio = lock;
        let mut input = plain_input(cap);
        input.images = images;
        input.seconds = Some(5);
        generate_with(&p, input, Some(extra), &AtomicBool::new(false), &|_| {}).unwrap();
        let (path, body) = calls.lock().unwrap().pop().unwrap();
        assert_eq!(path, "/v1/videos");
        assert_eq!(body["frames"], 124);
        assert_eq!(body["seed"], 31);
        for key in [
            "seconds",
            "aspect_ratio",
            "resolution",
            "generate_audio",
            "input_reference",
            "reference_audio_use",
            "workflow",
            "tela",
            "fps",
            "options",
        ] {
            assert!(body.get(key).is_none(), "{key}");
        }
        body
    };
    let mut q = standard("16:9", "720P");
    let anchor = capture(ImageToVideo, vec![png()], &q, false);
    assert!(anchor["first_frame"].is_string() && anchor.get("refs").is_none());
    let reference = capture(ReferenceToVideo, vec![png()], &q, false);
    assert_eq!(reference["refs"][0], anchor["first_frame"]);
    assert!(reference.get("first_frame").is_none());
    q.last_frame = Some(png());
    let pair = capture(FirstLastFrame, vec![png()], &q, false);
    assert_eq!(pair["first_frame"], pair["last_frame"]);
    assert_eq!(pair["size"], "1280x736");
    q.last_frame = None;
    q.generate_audio = Some(false);
    let mute = capture(Video, vec![], &q, false);
    assert_eq!(mute["audio"], "none");
    q.generate_audio = Some(true);
    q.videos.push(mp4(24, 2, false));
    q.audios.push(wav());
    let mixed = capture(ReferenceToVideo, vec![png()], &q, false);
    assert_eq!(mixed["audio"], "generate");
    assert!(
        mixed["videos"][0]
            .as_str()
            .unwrap()
            .starts_with("data:video/mp4;base64,")
    );
    assert!(
        mixed["audios"][0]
            .as_str()
            .unwrap()
            .starts_with("data:audio/wav;base64,")
    );
    q.videos.clear();
    let lock = capture(ReferenceToVideo, vec![], &q, true);
    assert_eq!(lock["audio"], "forced");
    assert!(lock.get("refs").is_none());
    assert!(calls.lock().unwrap().is_empty());
    halt.store(true, Ordering::Release);
}

#[test]
fn mismatched_roles_invalid_bytes_and_unconfirmed_capabilities_send_nothing() {
    let _receipts = ReceiptsGuard::new("tela-129-reject");
    let mut p = service();
    let (addr, halt) = mock_server(|_, _| (200, "video/mp4", vec![], mp4(24, 2, false)));
    p.base_url = addr;
    let run = |cap, images, seed, extra: &RequestExtras| {
        let mut input = plain_input(cap);
        input.seed = Some(seed);
        input.images = images;
        let error =
            generate_with(&p, input, Some(extra), &AtomicBool::new(false), &|_| {}).unwrap_err();
        assert_eq!(error.code, "preflight_failed");
    };
    let mut q = RequestExtras::default();
    run(Video, vec![], 0, &q);
    run(ReferenceToVideo, vec![], 4, &q);
    q.audios.push(vec![]);
    run(ReferenceToVideo, vec![], 5, &q);
    q.audios.clear();
    q.videos.push(mp4(24, 2, true));
    run(ReferenceToVideo, vec![png()], 6, &q);
    q.videos[0] = mp4(24, 2, false);
    run(FirstLastFrame, vec![png(), png()], 7, &q);
    halt.store(true, Ordering::Release);
}

#[test]
fn audio_modes_and_declared_media_slots_are_independent_from_video_guide_capacity() {
    use paida_generation::SlotKind;
    let mut p = service();
    p.models[0].audio_control = AudioControl::Unsupported;
    assert_eq!(
        p.model_slot_limit("first", ReferenceToVideo, SlotKind::Audio),
        0
    );
    assert_eq!(
        p.model_slot_limit("first", ReferenceToVideo, SlotKind::Video),
        3
    );
    let q = RequestExtras {
        audios: vec![wav()],
        ..Default::default()
    };
    assert!(resolve_plan(&p, ReferenceToVideo, 0, None, None, &q).is_err());
    p.models[0].audio_control = AudioControl::Toggle;
    p.models[0].tela.as_mut().unwrap().force_reference_audio = true;
    // Studio 12.12 unlocks static slot limits so per-shot VoiceGuide can attach up to 3 audios,
    // while default Auto mode with force_reference_audio=true still dynamically enforces 1 audio.
    assert_eq!(
        p.model_slot_limit("first", ReferenceToVideo, SlotKind::Audio),
        3
    );
    assert!(
        resolve_plan(&p, ReferenceToVideo, 0, None, None, &q)
            .unwrap()
            .is_some()
    );
    let mut two = q.clone();
    two.audios.push(wav());
    assert!(resolve_plan(&p, ReferenceToVideo, 0, None, None, &two).is_err());
    p.models[0].tela.as_mut().unwrap().force_reference_audio = false;
    assert!(
        resolve_plan(&p, ReferenceToVideo, 0, None, None, &two)
            .unwrap()
            .is_some()
    );
    two.generate_audio = Some(false);
    assert!(resolve_plan(&p, ReferenceToVideo, 0, None, None, &two).is_err());
}

#[test]
fn provider_progress_separates_queue_from_render_and_hides_untrusted_errors() {
    let _receipts = ReceiptsGuard::new("tela-129-error");
    let mut p = service();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = requests.clone();
    let (base, halt) = mock_server(move |i, r| {
        log.lock()
            .unwrap()
            .push((r.method.clone(), r.target.clone()));
        let body = match i {
            0 => json!({"id":"tela_test","status":"queued","progress":0}),
            1 => json!({"id":"tela_test","status":"in_progress","progress":41}),
            _ => {
                json!({"id":"tela_test","status":"failed","error":{"message":"cannot upgrade shared ledger gate /private/VALUE_DO_NOT_ECHO"}})
            }
        };
        (
            200,
            "application/json",
            vec![],
            serde_json::to_vec(&body).unwrap(),
        )
    });
    p.base_url = base;
    let stages = Mutex::new(Vec::new());
    let err = generate_with(
        &p,
        plain_input(Video),
        None,
        &AtomicBool::new(false),
        &|e| stages.lock().unwrap().push((e.stage, e.percent)),
    )
    .unwrap_err();
    assert_eq!(err.code, "remote_failed");
    assert!(err.message.contains("参考素材"));
    assert!(!err.message.contains("VALUE_DO_NOT_ECHO"));
    let stages = stages.into_inner().unwrap();
    assert!(stages.contains(&("等待服务排队".into(), Some(0))));
    assert!(stages.contains(&("正在生成视频".into(), Some(41))));
    let calls = requests.lock().unwrap();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0], ("POST".to_string(), "/v1/videos".to_string()));
    assert_eq!(
        calls[1],
        ("GET".to_string(), "/v1/videos/tela_test".to_string())
    );
    assert_eq!(calls[1], calls[2]);
    halt.store(true, Ordering::Release);
}

#[test]
fn native_h3_accepts_short_motion_without_weakening_the_selflift_contract() {
    let p = service();
    let clip = mp4(24, 1, false);
    assert!(paida_generation::flow::validate_reference_video(&clip, true).is_err());
    let mut q = RequestExtras {
        videos: vec![clip],
        ..Default::default()
    };
    assert!(
        resolve_plan(&p, ReferenceToVideo, 0, None, None, &q)
            .unwrap()
            .is_some()
    );
    q.videos[0] = mp4(25, 1, false);
    assert!(resolve_plan(&p, ReferenceToVideo, 0, None, None, &q).is_err());
}

#[test]
fn upgrading_an_old_size_matches_only_declared_unambiguous_rows() {
    let mut m = TelaModel::default();
    let nominal = Dimensions {
        width: 1280,
        height: 720,
    };
    let actual = Dimensions {
        width: 1280,
        height: 736,
    };
    let i = m.format_index(nominal).unwrap();
    assert_eq!(m.formats[i].dimensions, actual);
    assert_eq!(m.format_index(actual), Some(i));
    assert_eq!(
        m.format_index(Dimensions {
            width: 1281,
            height: 720
        }),
        None
    );
    let mut duplicate = m.formats[i].clone();
    duplicate.resolution = "私人档位".into();
    m.formats.push(duplicate);
    assert_eq!(m.format_index(actual), None);
    assert_eq!(m.format_index(nominal), Some(i));
}
