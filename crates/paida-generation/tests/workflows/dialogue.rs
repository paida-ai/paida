//! Studio 12.12 dialogue performance controls, Tela v0.6.1 audio protocol mapping,
//! pitfall guards (`audio_mode`, `dub`, plain WAV Data URIs), and v3/v2/v1 idempotency keys.
use super::{
    fixtures::*,
    support::{ReceiptsGuard, mock_server},
};
use paida_generation::{
    AnchorStrength, AudioControl, Capability::*, Driver, LipSyncWindow, MAX_LIP_SYNC_WINDOW_MS,
    ModelEntry, ModelModality, MotionGuidance, PerformanceMode, Profile, RefImageRole,
    ReferenceAudioUse, RequestExtras, SlotKind, TelaModel, WorkflowPlan, generate_with,
    resolve_plan, validate_lip_sync_window, validate_profile, workflow_idempotency_key,
    workflow_idempotency_key_v2, workflow_idempotency_key_v3,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

pub(super) fn tela_profile() -> Profile {
    let mut profile = Profile::new(Driver::Tela, "tela-1212".into());
    profile.name = "Tela Dialogue Test".into();
    profile.model = "h3".into();
    let mut entry = ModelEntry::new("h3".into(), ModelModality::Video);
    entry.enable_tela_h3();
    profile.models.push(entry);
    profile.sync_capabilities_from_models();
    profile.poll_ms = 50;
    profile.timeout_seconds = 5;
    profile
}

fn assert_clean_tela_audio_wire(body: &Value) {
    assert!(
        body.get("audio_mode").is_none(),
        "Tela v0.6.1 must never receive audio_mode"
    );
    assert!(
        body.get("dub").is_none(),
        "Tela v0.6.1 dialogue shots must never send dub"
    );
    if let Some(audios) = body.get("audios") {
        let items = audios.as_array().expect("audios must be an array");
        assert!(!items.is_empty(), "audios array must be omitted when empty");
        for item in items {
            let uri = item
                .as_str()
                .expect("Tela audios[] items must be plain WAV Data URI strings, never objects");
            assert!(
                uri.starts_with("data:audio/wav;base64,"),
                "Tela audios[] item must be a WAV Data URI"
            );
        }
    }
}

#[test]
fn performance_mode_and_lip_sync_window_serde_and_validation() {
    assert_eq!(PerformanceMode::default(), PerformanceMode::Auto);
    assert!(PerformanceMode::Auto.is_default());
    assert!(!PerformanceMode::LipSync.is_default());
    for (mode, wire) in [
        (PerformanceMode::Auto, "auto"),
        (PerformanceMode::LipSync, "lip_sync"),
        (PerformanceMode::VoiceGuide, "voice_guide"),
        (PerformanceMode::SilentListen, "silent_listen"),
        (PerformanceMode::AmbientOnly, "ambient_only"),
    ] {
        assert_eq!(mode.as_str(), wire);
        assert_eq!(json!(mode), wire);
        let decoded: PerformanceMode = serde_json::from_value(json!(wire)).unwrap();
        assert_eq!(decoded, mode);
    }

    let ok_min = LipSyncWindow {
        start_ms: 0,
        end_ms: 1,
    };
    let ok_mid = LipSyncWindow {
        start_ms: 400,
        end_ms: 2800,
    };
    let ok_max = LipSyncWindow {
        start_ms: 0,
        end_ms: MAX_LIP_SYNC_WINDOW_MS,
    };
    assert_eq!(validate_lip_sync_window(ok_min).unwrap(), ok_min);
    assert_eq!(validate_lip_sync_window(ok_mid).unwrap(), ok_mid);
    assert_eq!(validate_lip_sync_window(ok_max).unwrap(), ok_max);

    for bad in [
        LipSyncWindow {
            start_ms: 0,
            end_ms: 0,
        },
        LipSyncWindow {
            start_ms: 500,
            end_ms: 500,
        },
        LipSyncWindow {
            start_ms: 600,
            end_ms: 500,
        },
        LipSyncWindow {
            start_ms: 0,
            end_ms: MAX_LIP_SYNC_WINDOW_MS + 1,
        },
    ] {
        assert!(validate_lip_sync_window(bad).is_err(), "{bad:?}");
    }
    assert!(
        serde_json::from_value::<LipSyncWindow>(json!({
            "start_ms": 100,
            "end_ms": 500,
            "extra": true
        }))
        .is_err()
    );

    let extras = RequestExtras {
        performance_mode: Some(PerformanceMode::LipSync),
        lip_sync_window: Some(ok_mid),
        ..Default::default()
    };
    let dbg = format!("{extras:?}");
    assert!(dbg.contains("LipSync"));
    assert!(dbg.contains("start_ms: 400"));
    assert!(dbg.contains("end_ms: 2800"));
}

#[test]
fn backward_compatible_plan_and_creation_spec_dialogue_flags() {
    // 12.11 TelaModel services.json round-trips byte-for-byte cleanly.
    let services_1211 = json!({
        "formats": [{
            "ratio": "16:9",
            "resolution": "448P",
            "dimensions": { "width": 800, "height": 448 }
        }],
        "default_seconds": 2,
        "max_input_audios": 3,
        "force_reference_audio": true,
        "generate_audio": true,
        "cfg": 2.0,
        "default_negative_prompt": "subtitles, watermark"
    });
    let decoded_tela: TelaModel = serde_json::from_value(services_1211.clone()).unwrap();
    assert_eq!(json!(decoded_tela), services_1211);

    let mut p = tela_profile();
    let plan_none = resolve_plan(&p, Video, 0, None, None, &RequestExtras::default())
        .unwrap()
        .unwrap();
    let plan_auto = resolve_plan(
        &p,
        Video,
        0,
        None,
        None,
        &RequestExtras {
            performance_mode: Some(PerformanceMode::Auto),
            ..Default::default()
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(plan_none, plan_auto);
    let plan_json = json!(plan_none);
    assert!(plan_json.get("performance_mode").is_none());
    assert!(plan_json.get("lip_sync_window").is_none());

    // Explicit Some(Auto) on a hand-built plan also omits performance_mode on serialization.
    let mut explicit_auto = plan_none.clone();
    explicit_auto.performance_mode = Some(PerformanceMode::Auto);
    assert!(json!(explicit_auto).get("performance_mode").is_none());

    // Legacy 12.11 WorkflowPlan JSON without 12.12 keys deserializes cleanly.
    let decoded: WorkflowPlan = serde_json::from_value(plan_json).unwrap();
    assert_eq!(decoded.performance_mode, None);
    assert_eq!(decoded.lip_sync_window, None);

    // Tela CreationSpec flags across capabilities and settings.
    let ref_spec = p.creation_spec("h3", ReferenceToVideo, 0).unwrap().unwrap();
    assert!(ref_spec.supports_lip_sync);
    assert!(ref_spec.supports_lip_sync_window);
    assert!(ref_spec.supports_voice_guide);

    // force_reference_audio=true keeps all 3 capabilities true and audio slot limit at 3.
    p.models[0].tela.as_mut().unwrap().force_reference_audio = true;
    assert_eq!(p.model_slot_limit("h3", ReferenceToVideo, SlotKind::Audio), 3);
    let locked_spec = p
        .creation_spec_for_inputs("h3", ReferenceToVideo, 1, 0, 2)
        .unwrap()
        .unwrap();
    assert!(locked_spec.supports_lip_sync);
    assert!(locked_spec.supports_lip_sync_window);
    assert!(locked_spec.supports_voice_guide);

    for cap in [Video, ImageToVideo, FirstLastFrame, Image] {
        let count = match cap {
            ImageToVideo => 1,
            FirstLastFrame => 2,
            _ => 0,
        };
        let spec = p.creation_spec("h3", cap, count).unwrap().unwrap();
        assert!(!spec.supports_lip_sync, "{cap:?}");
        assert!(!spec.supports_lip_sync_window, "{cap:?}");
        assert!(!spec.supports_voice_guide, "{cap:?}");
    }

    // AudioControl::Unsupported disables all audio dialogue capabilities and drops slots to 0.
    p.models[0].audio_control = AudioControl::Unsupported;
    assert_eq!(p.model_slot_limit("h3", ReferenceToVideo, SlotKind::Audio), 0);
    let muted_spec = p.creation_spec("h3", ReferenceToVideo, 1).unwrap().unwrap();
    assert!(!muted_spec.supports_lip_sync);
    assert!(!muted_spec.supports_lip_sync_window);
    assert!(!muted_spec.supports_voice_guide);

    // Summary never exposes provider-private fields.
    p.models[0].audio_control = AudioControl::Toggle;
    let summary_text = serde_json::to_string(&p.summary()).unwrap();
    assert!(summary_text.contains("\"supports_lip_sync\":true"));
    assert!(summary_text.contains("\"supports_lip_sync_window\":true"));
    assert!(summary_text.contains("\"supports_voice_guide\":true"));
    for forbidden in [
        "audio_mode",
        "\"forced\"",
        "\"dub\"",
        "force_reference_audio",
        "max_input_audios",
    ] {
        assert!(!summary_text.contains(forbidden), "leaked {forbidden}");
    }
}

#[test]
fn tela_v061_performance_mode_wire_matrix_and_pitfall_guards() {
    let _receipts = ReceiptsGuard::new("tela-1212-wire-matrix");
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let log = bodies.clone();
    let (addr, halt) = mock_server(move |_, req| {
        let body: Value = serde_json::from_slice(&req.body).unwrap();
        log.lock().unwrap().push((req.target.clone(), body));
        (200, "video/mp4", vec![], mp4(24, 2, false))
    });
    let mut p = tela_profile();
    p.base_url = addr;

    let run = |profile: &Profile, cap, images, seconds, extra: &RequestExtras| {
        let mut input = plain_input(cap);
        input.images = images;
        input.seconds = seconds;
        generate_with(profile, input, Some(extra), &AtomicBool::new(false), &|_| {}).unwrap();
        let (path, body) = bodies.lock().unwrap().pop().unwrap();
        assert_eq!(path, "/v1/videos");
        assert_clean_tela_audio_wire(&body);
        body
    };

    // 1. LipSync orthogonal with first_frame, last_frame, refs(match), videos(Balanced), prompt_neg, cfg.
    p.models[0].tela.as_mut().unwrap().cfg = Some(2.0);
    p.models[0].tela.as_mut().unwrap().generate_audio = false;
    let lip_sync_extra = RequestExtras {
        aspect_ratio: Some("16:9".into()),
        resolution: Some("448P".into()),
        first_frame: Some(png()),
        last_frame: Some(png()),
        negative_prompt: Some("subtitles, captions".into()),
        anchor_strength: Some(AnchorStrength::Balanced),
        motion_guidance: Some(MotionGuidance::Balanced),
        image_roles: vec![RefImageRole::Character, RefImageRole::Scene],
        performance_mode: Some(PerformanceMode::LipSync),
        videos: vec![mp4(24, 2, false)],
        audios: vec![wav()],
        ..Default::default()
    };
    let lip_plan = resolve_plan(&p, ReferenceToVideo, 2, None, Some(2), &lip_sync_extra)
        .unwrap()
        .unwrap();
    assert_eq!(lip_plan.generate_audio, Some(true));
    assert_eq!(
        lip_plan.reference_audio_use,
        Some(ReferenceAudioUse::Soundtrack)
    );
    assert_eq!(lip_plan.performance_mode, Some(PerformanceMode::LipSync));
    let lip_body = run(&p, ReferenceToVideo, vec![png(), png()], Some(2), &lip_sync_extra);
    assert_eq!(lip_body["audio"], "forced");
    assert_eq!(lip_body["audios"].as_array().unwrap().len(), 1);
    assert_eq!(lip_body["refs"][0]["size"], "match");
    assert!(lip_body["refs"][1].is_string());
    assert!(lip_body["first_frame"].is_string());
    assert!(lip_body["last_frame"].is_string());
    assert_eq!(lip_body["videos"][0]["size"], "0.23mp");
    assert_eq!(lip_body["prompt_neg"], "subtitles, captions");
    assert_eq!(lip_body["cfg"], json!(2.0));

    // 2. LipSync with LipSyncWindow(400, 2800) on 2s clip (56 frames -> 2333 ms; start_ms < 2333).
    let win_extra = RequestExtras {
        aspect_ratio: Some("16:9".into()),
        resolution: Some("448P".into()),
        performance_mode: Some(PerformanceMode::LipSync),
        lip_sync_window: Some(LipSyncWindow {
            start_ms: 400,
            end_ms: 2800,
        }),
        audios: vec![wav()],
        ..Default::default()
    };
    let win_body = run(&p, ReferenceToVideo, vec![png()], Some(2), &win_extra);
    assert_eq!(win_body["audio"], "forced:400ms-2800ms");
    assert_eq!(win_body["audios"].as_array().unwrap().len(), 1);

    // 3. VoiceGuide with 2 WAVs succeeds even when force_reference_audio = true.
    p.models[0].tela.as_mut().unwrap().force_reference_audio = true;
    let guide_extra = RequestExtras {
        aspect_ratio: Some("16:9".into()),
        resolution: Some("448P".into()),
        performance_mode: Some(PerformanceMode::VoiceGuide),
        audios: vec![wav(), wav()],
        ..Default::default()
    };
    let guide_plan = resolve_plan(&p, ReferenceToVideo, 1, None, Some(2), &guide_extra)
        .unwrap()
        .unwrap();
    assert_eq!(guide_plan.generate_audio, Some(true));
    assert_eq!(guide_plan.reference_audio_use, Some(ReferenceAudioUse::Guide));
    assert_eq!(guide_plan.performance_mode, Some(PerformanceMode::VoiceGuide));
    let guide_body = run(&p, ReferenceToVideo, vec![png()], Some(2), &guide_extra);
    assert_eq!(guide_body["audio"], "generate");
    assert_eq!(guide_body["audios"].as_array().unwrap().len(), 2);

    // Auto mode with force_reference_audio = true still rejects 2 audios (12.11 compat).
    let auto_two = RequestExtras {
        audios: vec![wav(), wav()],
        generate_audio: Some(true),
        ..Default::default()
    };
    assert!(resolve_plan(&p, ReferenceToVideo, 1, None, Some(2), &auto_two).is_err());

    // 4. SilentListen auto-mutes even when model default generate_audio = true and omits audios key.
    p.models[0].tela.as_mut().unwrap().generate_audio = true;
    let listen_extra = RequestExtras {
        aspect_ratio: Some("16:9".into()),
        resolution: Some("448P".into()),
        first_frame: Some(png()),
        negative_prompt: Some("talking, open mouth, subtitles".into()),
        performance_mode: Some(PerformanceMode::SilentListen),
        ..Default::default()
    };
    let listen_plan = resolve_plan(&p, ReferenceToVideo, 1, None, Some(3), &listen_extra)
        .unwrap()
        .unwrap();
    assert_eq!(listen_plan.generate_audio, Some(false));
    assert_eq!(listen_plan.reference_audio_use, None);
    assert_eq!(
        listen_plan.performance_mode,
        Some(PerformanceMode::SilentListen)
    );
    let listen_body = run(&p, ReferenceToVideo, vec![png()], Some(3), &listen_extra);
    assert_eq!(listen_body["audio"], "none");
    assert!(listen_body.get("audios").is_none());
    assert_eq!(listen_body["prompt_neg"], "talking, open mouth, subtitles");

    let i2v_listen = RequestExtras {
        aspect_ratio: Some("16:9".into()),
        resolution: Some("448P".into()),
        performance_mode: Some(PerformanceMode::SilentListen),
        ..Default::default()
    };
    let i2v_body = run(&p, ImageToVideo, vec![png()], Some(2), &i2v_listen);
    assert_eq!(i2v_body["audio"], "none");
    assert!(i2v_body.get("audios").is_none());

    // 5. AmbientOnly maps generate_audio=false -> "none" and true/default -> "generate", omitting audios.
    let amb_gen = RequestExtras {
        aspect_ratio: Some("16:9".into()),
        resolution: Some("448P".into()),
        performance_mode: Some(PerformanceMode::AmbientOnly),
        ..Default::default()
    };
    let amb_gen_body = run(&p, Video, vec![], Some(2), &amb_gen);
    assert_eq!(amb_gen_body["audio"], "generate");
    assert!(amb_gen_body.get("audios").is_none());

    let amb_mute = RequestExtras {
        generate_audio: Some(false),
        ..amb_gen
    };
    let amb_mute_body = run(&p, Video, vec![], Some(2), &amb_mute);
    assert_eq!(amb_mute_body["audio"], "none");
    assert!(amb_mute_body.get("audios").is_none());

    halt.store(true, Ordering::Release);
}

#[test]
fn tela_preflight_rejects_invalid_dialogue_modes_windows_and_options_without_network() {
    let _receipts = ReceiptsGuard::new("tela-1212-reject");
    let hit = Arc::new(AtomicBool::new(false));
    let flag = hit.clone();
    let (addr, halt) = mock_server(move |_, _| {
        flag.store(true, Ordering::Release);
        (200, "video/mp4", vec![], mp4(24, 2, false))
    });
    let mut p = tela_profile();
    p.base_url = addr;

    let reject = |profile: &Profile, cap, images, seconds, extra: &RequestExtras| {
        let mut input = plain_input(cap);
        input.images = images;
        input.seconds = seconds;
        let err = generate_with(profile, input, Some(extra), &AtomicBool::new(false), &|_| {})
            .unwrap_err();
        assert!(
            matches!(err.code.as_str(), "preflight_failed" | "invalid_profile"),
            "unexpected error code {}",
            err.code
        );
    };

    // LipSync window start_ms >= duration_ms (2s -> 56 frames -> 2333 ms).
    for start_ms in [2333, 2500] {
        reject(
            &p,
            ReferenceToVideo,
            vec![png()],
            Some(2),
            &RequestExtras {
                performance_mode: Some(PerformanceMode::LipSync),
                lip_sync_window: Some(LipSyncWindow {
                    start_ms,
                    end_ms: 3000,
                }),
                audios: vec![wav()],
                ..Default::default()
            },
        );
    }

    let cases = [
        // LipSync: 0 audios, 2 audios, generate_audio=false, non-ReferenceToVideo
        (
            ReferenceToVideo,
            vec![png()],
            Some(2),
            RequestExtras {
                performance_mode: Some(PerformanceMode::LipSync),
                ..Default::default()
            },
        ),
        (
            ReferenceToVideo,
            vec![png()],
            Some(2),
            RequestExtras {
                performance_mode: Some(PerformanceMode::LipSync),
                audios: vec![wav(), wav()],
                ..Default::default()
            },
        ),
        (
            ReferenceToVideo,
            vec![png()],
            Some(2),
            RequestExtras {
                performance_mode: Some(PerformanceMode::LipSync),
                generate_audio: Some(false),
                audios: vec![wav()],
                ..Default::default()
            },
        ),
        (
            ImageToVideo,
            vec![png()],
            Some(2),
            RequestExtras {
                performance_mode: Some(PerformanceMode::LipSync),
                audios: vec![wav()],
                ..Default::default()
            },
        ),
        // VoiceGuide: 0 audios, 4 audios, with window, generate_audio=false
        (
            ReferenceToVideo,
            vec![png()],
            Some(2),
            RequestExtras {
                performance_mode: Some(PerformanceMode::VoiceGuide),
                ..Default::default()
            },
        ),
        (
            ReferenceToVideo,
            vec![png()],
            Some(2),
            RequestExtras {
                performance_mode: Some(PerformanceMode::VoiceGuide),
                audios: vec![wav(), wav(), wav(), wav()],
                ..Default::default()
            },
        ),
        (
            ReferenceToVideo,
            vec![png()],
            Some(2),
            RequestExtras {
                performance_mode: Some(PerformanceMode::VoiceGuide),
                lip_sync_window: Some(LipSyncWindow {
                    start_ms: 0,
                    end_ms: 1000,
                }),
                audios: vec![wav()],
                ..Default::default()
            },
        ),
        (
            ReferenceToVideo,
            vec![png()],
            Some(2),
            RequestExtras {
                performance_mode: Some(PerformanceMode::VoiceGuide),
                generate_audio: Some(false),
                audios: vec![wav()],
                ..Default::default()
            },
        ),
        // SilentListen: audio upload, generate_audio=true, lip_sync_window
        (
            ReferenceToVideo,
            vec![png()],
            Some(2),
            RequestExtras {
                performance_mode: Some(PerformanceMode::SilentListen),
                audios: vec![wav()],
                ..Default::default()
            },
        ),
        (
            ReferenceToVideo,
            vec![png()],
            Some(2),
            RequestExtras {
                performance_mode: Some(PerformanceMode::SilentListen),
                generate_audio: Some(true),
                ..Default::default()
            },
        ),
        (
            ReferenceToVideo,
            vec![png()],
            Some(2),
            RequestExtras {
                performance_mode: Some(PerformanceMode::SilentListen),
                lip_sync_window: Some(LipSyncWindow {
                    start_ms: 0,
                    end_ms: 1000,
                }),
                ..Default::default()
            },
        ),
        // AmbientOnly with audio, non-video with dialogue mode, Auto with lip_sync_window
        (
            ReferenceToVideo,
            vec![png()],
            Some(2),
            RequestExtras {
                performance_mode: Some(PerformanceMode::AmbientOnly),
                audios: vec![wav()],
                ..Default::default()
            },
        ),
        (
            Image,
            vec![],
            None,
            RequestExtras {
                performance_mode: Some(PerformanceMode::SilentListen),
                ..Default::default()
            },
        ),
        (
            ReferenceToVideo,
            vec![png()],
            Some(2),
            RequestExtras {
                lip_sync_window: Some(LipSyncWindow {
                    start_ms: 100,
                    end_ms: 800,
                }),
                audios: vec![wav()],
                ..Default::default()
            },
        ),
    ];
    for (cap, images, seconds, extra) in &cases {
        reject(&p, *cap, images.clone(), *seconds, extra);
    }

    // AudioControl::AlwaysOn rejects SilentListen; Unsupported rejects LipSync and VoiceGuide.
    let mut always_on = p.clone();
    always_on.models[0].audio_control = AudioControl::AlwaysOn;
    reject(
        &always_on,
        Video,
        vec![],
        Some(2),
        &RequestExtras {
            performance_mode: Some(PerformanceMode::SilentListen),
            ..Default::default()
        },
    );
    let mut muted = p.clone();
    muted.models[0].audio_control = AudioControl::Unsupported;
    for mode in [PerformanceMode::LipSync, PerformanceMode::VoiceGuide] {
        reject(
            &muted,
            ReferenceToVideo,
            vec![png()],
            Some(2),
            &RequestExtras {
                performance_mode: Some(mode),
                audios: vec![wav()],
                ..Default::default()
            },
        );
    }

    // validate_options blocks audio_mode / dub (including hyphenated and uppercase forms).
    for key in [
        "audio_mode",
        "audio-mode",
        "AUDIO_MODE",
        "audio_mode[]",
        "dub",
        "DUB",
        "dub[]",
    ] {
        let mut bad = p.clone();
        bad.options.insert(key.into(), json!("forced"));
        assert!(validate_profile(&bad).is_err(), "option {key} must fail");
        assert!(
            resolve_plan(&bad, Video, 0, None, None, &RequestExtras::default()).is_err(),
            "resolve_plan must block {key}"
        );
        reject(&bad, Video, vec![], Some(2), &RequestExtras::default());
    }

    assert!(!hit.load(Ordering::Acquire), "preflight must send zero HTTP");
    halt.store(true, Ordering::Release);
}

#[test]
fn workflow_idempotency_key_v3_preserves_v2_v1_and_hashes_dialogue_controls() {
    let p = tela_profile();
    let plan = resolve_plan(&p, ReferenceToVideo, 1, None, None, &RequestExtras::default())
        .unwrap()
        .unwrap();
    let videos = vec![mp4(24, 2, false)];
    let audios = vec![wav()];

    // None and Some(Auto) with no lip_sync_window stay byte-for-byte identical to v2 and v1.
    for mode in [None, Some(PerformanceMode::Auto)] {
        assert_eq!(
            workflow_idempotency_key_v3(
                "base", None, &[], &[], None, None, None, None, None, &[], mode, None,
            ),
            workflow_idempotency_key("base", None, &[], &[])
        );
        assert_eq!(
            workflow_idempotency_key_v3(
                "base",
                Some(&plan),
                &videos,
                &audios,
                None,
                None,
                None,
                None,
                None,
                &[],
                mode,
                None,
            ),
            workflow_idempotency_key("base", Some(&plan), &videos, &audios)
        );
        assert_eq!(
            workflow_idempotency_key_v3(
                "base",
                Some(&plan),
                &videos,
                &audios,
                Some(b"head"),
                None,
                Some("subtitles"),
                Some(AnchorStrength::Balanced),
                Some(MotionGuidance::SemanticOnly),
                &[RefImageRole::Character],
                mode,
                None,
            ),
            workflow_idempotency_key_v2(
                "base",
                Some(&plan),
                &videos,
                &audios,
                Some(b"head"),
                None,
                Some("subtitles"),
                Some(AnchorStrength::Balanced),
                Some(MotionGuidance::SemanticOnly),
                &[RefImageRole::Character],
            )
        );
    }

    let k = |plan_ref: Option<&WorkflowPlan>, mode, win| {
        workflow_idempotency_key_v3(
            "base", plan_ref, &videos, &audios, None, None, None, None, None, &[], mode, win,
        )
    };
    let w1 = LipSyncWindow {
        start_ms: 400,
        end_ms: 1800,
    };
    let w2 = LipSyncWindow {
        start_ms: 400,
        end_ms: 2000,
    };
    let w3 = LipSyncWindow {
        start_ms: 500,
        end_ms: 1800,
    };
    let all = [
        k(Some(&plan), None, None),
        k(Some(&plan), Some(PerformanceMode::LipSync), None),
        k(Some(&plan), Some(PerformanceMode::LipSync), Some(w1)),
        k(Some(&plan), Some(PerformanceMode::LipSync), Some(w2)),
        k(Some(&plan), Some(PerformanceMode::LipSync), Some(w3)),
        k(Some(&plan), Some(PerformanceMode::VoiceGuide), None),
        k(Some(&plan), Some(PerformanceMode::SilentListen), None),
        k(Some(&plan), Some(PerformanceMode::AmbientOnly), None),
    ];
    assert_eq!(all.iter().collect::<BTreeSet<_>>().len(), all.len());

    // Setting mode/window on WorkflowPlan alone also activates v3 hashing.
    let mut lip_plan = plan.clone();
    lip_plan.performance_mode = Some(PerformanceMode::LipSync);
    lip_plan.lip_sync_window = Some(w1);
    assert_ne!(
        k(Some(&lip_plan), None, None),
        workflow_idempotency_key_v2(
            "base",
            Some(&lip_plan),
            &videos,
            &audios,
            None,
            None,
            None,
            None,
            None,
            &[]
        )
    );
}
