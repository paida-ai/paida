//! Studio 12.11 consistency controls, Tela v0.6.1 mixed anchoring / `prompt_neg` / CFG,
//! ComfyUI negative_prompt + optional anchors, Custom template, Plugin passthrough,
//! and v1/v2 idempotency key invariants.
use super::{
    fixtures::*,
    support::{ReceiptsGuard, mock_server},
};
use paida_generation::{
    AnchorStrength, Capability::*, Driver, ModelEntry, ModelModality, MotionGuidance, Profile,
    RefImageRole, RequestExtras, TelaModel, WorkflowPlan, generate_with, resolve_plan,
    validate_negative_prompt, validate_profile, workflow_idempotency_key,
    workflow_idempotency_key_v2,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

fn tela_profile() -> Profile {
    let mut profile = Profile::new(Driver::Tela, "tela-1211".into());
    profile.name = "Tela 12.11".into();
    profile.model = "h3".into();
    let mut entry = ModelEntry::new("h3".into(), ModelModality::Video);
    entry.enable_tela_h3();
    profile.models.push(entry);
    profile.sync_capabilities_from_models();
    profile.poll_ms = 50;
    profile.timeout_seconds = 5;
    profile
}

#[test]
fn controls_serde_defaults_and_negative_prompt_validation() {
    assert_eq!(AnchorStrength::default(), AnchorStrength::Strict);
    assert_eq!(MotionGuidance::default(), MotionGuidance::Balanced);
    assert_eq!(RefImageRole::default(), RefImageRole::General);
    assert_eq!(json!(AnchorStrength::Strict), "strict");
    assert_eq!(json!(AnchorStrength::Balanced), "balanced");
    assert_eq!(json!(AnchorStrength::Loose), "loose");
    assert_eq!(json!(MotionGuidance::Balanced), "balanced");
    assert_eq!(json!(MotionGuidance::SemanticOnly), "semantic_only");
    assert_eq!(json!(MotionGuidance::Full), "full");
    assert_eq!(json!(RefImageRole::General), "general");
    assert_eq!(json!(RefImageRole::Character), "character");
    assert_eq!(json!(RefImageRole::Scene), "scene");
    assert_eq!(json!(RefImageRole::Prop), "prop");

    assert_eq!(validate_negative_prompt(None).unwrap(), None);
    assert_eq!(validate_negative_prompt(Some("")).unwrap(), None);
    assert_eq!(validate_negative_prompt(Some("   ")).unwrap(), None);
    assert_eq!(
        validate_negative_prompt(Some("  subtitles, watermark  ")).unwrap(),
        Some("subtitles, watermark")
    );
    let exact = "a".repeat(2048);
    assert_eq!(
        validate_negative_prompt(Some(&exact)).unwrap(),
        Some(exact.as_str())
    );
    assert!(validate_negative_prompt(Some(&"a".repeat(2049))).is_err());
    assert!(validate_negative_prompt(Some("subtitles\nwatermark")).is_err());
    assert!(validate_negative_prompt(Some("subtitles\0bad")).is_err());

    let extras = RequestExtras {
        first_frame: Some(vec![1, 2, 3]),
        negative_prompt: Some("SECRET_NEG_PHRASE".into()),
        anchor_strength: Some(AnchorStrength::Balanced),
        motion_guidance: Some(MotionGuidance::SemanticOnly),
        image_roles: vec![RefImageRole::Character],
        ..Default::default()
    };
    let dbg = format!("{extras:?}");
    assert!(!dbg.contains("SECRET_NEG_PHRASE"));
    assert!(dbg.contains("first_frame: true"));
    assert!(dbg.contains("negative_prompt: true"));
}

#[test]
fn tela_1210_services_json_and_workflow_plan_backward_compatible() {
    let legacy_json = json!({
        "formats": [{
            "ratio": "16:9",
            "resolution": "384P",
            "dimensions": { "width": 672, "height": 384 }
        }],
        "default_seconds": 2,
        "max_input_audios": 3,
        "force_reference_audio": false,
        "generate_audio": true
    });
    let restored: TelaModel = serde_json::from_value(legacy_json.clone()).unwrap();
    assert_eq!(restored.cfg, None);
    assert!(!restored.cfg_active());
    assert!(restored.default_negative_prompt.is_empty());
    assert!((restored.anchor_balanced_until - 0.72).abs() < 1e-6);
    assert!((restored.anchor_loose_until - 0.45).abs() < 1e-6);
    assert!((restored.guide_megapixels_balanced - 0.23).abs() < 1e-6);
    assert_eq!(json!(restored), legacy_json);

    let mut p = tela_profile();
    let plan = resolve_plan(&p, Video, 0, None, None, &RequestExtras::default())
        .unwrap()
        .unwrap();
    let mut plan_json = json!(plan);
    for key in [
        "anchored_reference",
        "anchor_strength",
        "motion_guidance",
        "negative_prompt_active",
        "cfg_active",
    ] {
        assert!(plan_json.get(key).is_none(), "unexpected default key {key}");
    }
    plan_json.as_object_mut().unwrap().remove("seed_min");
    let decoded: WorkflowPlan = serde_json::from_value(plan_json).unwrap();
    assert!(!decoded.anchored_reference);
    assert_eq!(decoded.anchor_strength, None);
    assert_eq!(decoded.motion_guidance, None);
    assert!(!decoded.negative_prompt_active);
    assert!(!decoded.cfg_active);

    // Invalid TelaModel consistency ranges are rejected.
    let mut bad = p.clone();
    bad.models[0].tela.as_mut().unwrap().cfg = Some(-0.5);
    assert!(validate_profile(&bad).is_err());
    bad.models[0].tela.as_mut().unwrap().cfg = Some(25.0);
    assert!(validate_profile(&bad).is_err());
    bad.models[0].tela.as_mut().unwrap().cfg = None;
    bad.models[0].tela.as_mut().unwrap().anchor_balanced_until = 0.05;
    assert!(validate_profile(&bad).is_err());
    bad.models[0].tela.as_mut().unwrap().anchor_balanced_until = 0.72;
    bad.models[0].tela.as_mut().unwrap().anchor_loose_until = 1.1;
    assert!(validate_profile(&bad).is_err());
    bad.models[0].tela.as_mut().unwrap().anchor_loose_until = 0.45;
    bad.models[0].tela.as_mut().unwrap().guide_megapixels_balanced = 0.05;
    assert!(validate_profile(&bad).is_err());
    bad.models[0].tela.as_mut().unwrap().guide_megapixels_balanced = 2.5;
    assert!(validate_profile(&bad).is_err());
    bad.models[0].tela.as_mut().unwrap().guide_megapixels_balanced = 0.23;
    bad.models[0].tela.as_mut().unwrap().default_negative_prompt = "bad\nline".into();
    assert!(validate_profile(&bad).is_err());

    // CreationSpec flags & privacy in summary().
    let ref_spec = p.creation_spec("h3", ReferenceToVideo, 0).unwrap().unwrap();
    assert!(ref_spec.supports_anchored_reference);
    assert!(ref_spec.supports_negative_prompt);
    assert!(ref_spec.supports_anchor_strength);
    assert!(ref_spec.supports_motion_guidance);
    assert!(!ref_spec.cfg_active);

    let i2v_spec = p.creation_spec("h3", ImageToVideo, 1).unwrap().unwrap();
    assert!(!i2v_spec.supports_anchored_reference);
    assert!(i2v_spec.supports_negative_prompt);
    assert!(i2v_spec.supports_anchor_strength);
    assert!(!i2v_spec.supports_motion_guidance);

    let t2v_spec = p.creation_spec("h3", Video, 0).unwrap().unwrap();
    assert!(!t2v_spec.supports_anchored_reference);
    assert!(t2v_spec.supports_negative_prompt);
    assert!(!t2v_spec.supports_anchor_strength);
    assert!(!t2v_spec.supports_motion_guidance);

    let mapping = p.models[0].tela.as_mut().unwrap();
    mapping.cfg = Some(2.25);
    mapping.default_negative_prompt = "PRIVATE_DEFAULT_NEG".into();
    let cfg_spec = p.creation_spec("h3", ReferenceToVideo, 0).unwrap().unwrap();
    assert!(cfg_spec.cfg_active);
    let summary_text = serde_json::to_string(&p.summary()).unwrap();
    assert!(summary_text.contains("\"cfg_active\":true"));
    for private in [
        "PRIVATE_DEFAULT_NEG",
        "anchor_balanced_until",
        "anchor_loose_until",
        "guide_megapixels_balanced",
        "prompt_neg",
        "keyframe_until",
        "prefix_noise_aug",
        "guide_megapixels",
        "2.25",
    ] {
        assert!(!summary_text.contains(private), "leaked {private}");
    }
}

#[test]
fn tela_mixed_anchored_reference_roles_motion_guidance_and_anchor_strength_wire() {
    let _receipts = ReceiptsGuard::new("tela-1211-mixed-wire");
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let log = bodies.clone();
    let (addr, halt) = mock_server(move |_, req| {
        let body: Value = serde_json::from_slice(&req.body).unwrap();
        log.lock().unwrap().push((req.target.clone(), body));
        (200, "video/mp4", vec![], mp4(24, 2, false))
    });
    let mut p = tela_profile();
    p.base_url = addr;

    let run = |profile: &Profile, cap, images, extra: &RequestExtras| {
        let mut input = plain_input(cap);
        input.images = images;
        input.seconds = Some(2);
        generate_with(profile, input, Some(extra), &AtomicBool::new(false), &|_| {}).unwrap();
        bodies.lock().unwrap().pop().unwrap()
    };

    // 1. Mixed anchored reference + Character/Prop match + Balanced motion + Balanced anchor + prompt_neg
    let mut extra = RequestExtras {
        aspect_ratio: Some("16:9".into()),
        resolution: Some("576P".into()),
        generate_audio: Some(true),
        first_frame: Some(png()),
        last_frame: Some(png()),
        negative_prompt: Some("subtitles, watermark".into()),
        anchor_strength: Some(AnchorStrength::Balanced),
        motion_guidance: Some(MotionGuidance::Balanced),
        image_roles: vec![
            RefImageRole::Character,
            RefImageRole::Prop,
            RefImageRole::Scene,
            RefImageRole::General,
        ],
        videos: vec![mp4(24, 2, false)],
        audios: vec![wav()],
        ..Default::default()
    };
    let (path, body) = run(
        &p,
        ReferenceToVideo,
        vec![png(), png(), png(), png()],
        &extra,
    );
    assert_eq!(path, "/v1/videos");
    assert_eq!(body["size"], "1024x576");
    assert!(body["first_frame"].as_str().unwrap().starts_with("data:image/png;base64,"));
    assert!(body["last_frame"].as_str().unwrap().starts_with("data:image/png;base64,"));
    assert_eq!(body["refs"].as_array().unwrap().len(), 4);
    assert_eq!(body["refs"][0]["size"], "match");
    assert!(body["refs"][0]["data"].as_str().unwrap().starts_with("data:image/png;base64,"));
    assert_eq!(body["refs"][1]["size"], "match");
    assert!(body["refs"][2].is_string());
    assert!(body["refs"][3].is_string());
    assert_eq!(body["videos"][0]["size"], "0.23mp");
    assert!(body["videos"][0].get("prompt_only").is_none());
    assert!(body["videos"][0]["data"].as_str().unwrap().starts_with("data:video/mp4;base64,"));
    assert!(body["audios"][0].is_string());
    assert_eq!(body["keyframe_until"], json!(0.72));
    assert!(body.get("prefix_noise_aug").is_none());
    assert_eq!(body["prompt_neg"], "subtitles, watermark");
    assert!(body.get("negative_prompt").is_none());
    assert!(body.get("cfg").is_none());

    // 2. SemanticOnly motion + Loose anchor + custom model tuning
    let mapping = p.models[0].tela.as_mut().unwrap();
    mapping.anchor_loose_until = 0.4;
    mapping.guide_megapixels_balanced = 0.35;
    extra.anchor_strength = Some(AnchorStrength::Loose);
    extra.motion_guidance = Some(MotionGuidance::SemanticOnly);
    extra.audios.clear();
    extra.generate_audio = Some(false);
    extra.image_roles.clear();
    let (_, loose) = run(&p, ReferenceToVideo, vec![png()], &extra);
    assert_eq!(loose["keyframe_until"], json!(0.4));
    assert_eq!(loose["prefix_noise_aug"], json!(0.1));
    assert_eq!(loose["videos"][0]["size"], "0.35mp");
    assert_eq!(loose["videos"][0]["prompt_only"], json!(true));
    assert!(loose["refs"][0].is_string());
    assert_eq!(loose["audio"], "none");

    // 3. Full motion + Strict anchor omits keyframe_until and prefix_noise_aug; no refs allowed with anchor+video
    extra.anchor_strength = Some(AnchorStrength::Strict);
    extra.motion_guidance = Some(MotionGuidance::Full);
    extra.last_frame = None;
    let (_, strict) = run(&p, ReferenceToVideo, vec![], &extra);
    assert!(strict.get("refs").is_none());
    assert!(strict["first_frame"].is_string());
    assert!(strict.get("last_frame").is_none());
    assert!(strict.get("keyframe_until").is_none());
    assert!(strict.get("prefix_noise_aug").is_none());
    assert!(strict["videos"][0].as_str().unwrap().starts_with("data:video/mp4;base64,"));

    // 4. ImageToVideo with AnchorStrength::Balanced
    let i2v_extra = RequestExtras {
        aspect_ratio: Some("16:9".into()),
        resolution: Some("384P".into()),
        generate_audio: Some(false),
        anchor_strength: Some(AnchorStrength::Balanced),
        ..Default::default()
    };
    let (_, i2v) = run(&p, ImageToVideo, vec![png()], &i2v_extra);
    assert!(i2v["first_frame"].is_string());
    assert_eq!(i2v["keyframe_until"], json!(0.72));
    assert!(i2v.get("negative_prompt").is_none());

    halt.store(true, Ordering::Release);
}

#[test]
fn tela_cfg_prompt_neg_conflict_guards_and_reserved_options() {
    let _receipts = ReceiptsGuard::new("tela-1211-cfg");
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let log = bodies.clone();
    let (addr, halt) = mock_server(move |_, req| {
        let body: Value = serde_json::from_slice(&req.body).unwrap();
        log.lock().unwrap().push((req.target.clone(), body));
        (200, "video/mp4", vec![], mp4(24, 2, false))
    });
    let mut p = tela_profile();
    p.base_url = addr;

    // All 11 new reserved option keys (including hyphenated forms) must be blocked.
    for key in [
        "prompt_neg",
        "prompt-neg",
        "prompt_negative",
        "negative_prompt",
        "negative-prompt",
        "cfg",
        "guidance",
        "slg",
        "pins",
        "keyframe_until",
        "keyframe-until",
        "guide_megapixels",
        "guide-megapixels",
        "sheet_megapixels",
        "sheet-megapixels",
        "prefix_noise_aug",
        "prefix-noise-aug",
    ] {
        p.options.clear();
        p.options.insert(key.into(), json!(1));
        assert!(validate_profile(&p).is_err(), "option {key} should be blocked");
        assert!(
            resolve_plan(&p, Video, 0, None, None, &RequestExtras::default()).is_err(),
            "resolve_plan should block {key}"
        );
    }
    p.options.clear();

    // When cfg <= 1.0 (or None), dwd_adapter / window_frames are allowed.
    p.models[0].tela.as_mut().unwrap().cfg = Some(1.0);
    for key in ["dwd_adapter", "dwd-adapter", "window_frames", "window-frames"] {
        p.options.clear();
        p.options.insert(key.into(), json!(true));
        validate_profile(&p).unwrap();
    }

    // When cfg > 1.0, dwd_adapter / dwd-adapter / window_frames / window-frames are blocked.
    p.models[0].tela.as_mut().unwrap().cfg = Some(2.0);
    for key in ["dwd_adapter", "dwd-adapter", "window_frames", "window-frames"] {
        p.options.clear();
        p.options.insert(key.into(), json!(1));
        assert!(validate_profile(&p).is_err(), "cfg>1 must block {key}");
        assert!(
            resolve_plan(&p, Video, 0, None, None, &RequestExtras::default()).is_err(),
            "cfg>1 resolve_plan must block {key}"
        );
        let err = generate_with(&p, plain_input(Video), None, &AtomicBool::new(false), &|_| {})
            .unwrap_err();
        assert_eq!(err.code, "invalid_profile");
    }
    assert!(bodies.lock().unwrap().is_empty());
    p.options.clear();

    // cfg > 1.0 with empty user & default negative prompt auto-fills non-empty prompt_neg.
    let plan = resolve_plan(&p, Video, 0, None, None, &RequestExtras::default())
        .unwrap()
        .unwrap();
    assert!(plan.cfg_active);
    assert!(plan.negative_prompt_active);
    generate_with(&p, plain_input(Video), None, &AtomicBool::new(false), &|_| {}).unwrap();
    let (_, body) = bodies.lock().unwrap().pop().unwrap();
    assert_eq!(body["cfg"], json!(2.0));
    assert!(body["prompt_neg"].as_str().is_some_and(|s| !s.trim().is_empty()));
    assert!(body.get("negative_prompt").is_none());

    // cfg > 1.0 uses model default_negative_prompt when request omits it, and Image also emits prompt_neg.
    p.models[0].tela.as_mut().unwrap().default_negative_prompt = "blurry, captions".into();
    generate_with(&p, plain_input(Image), None, &AtomicBool::new(false), &|_| {}).unwrap();
    let (img_path, img_body) = bodies.lock().unwrap().pop().unwrap();
    assert_eq!(img_path, "/v1/images/generations");
    assert_eq!(img_body["cfg"], json!(2.0));
    assert_eq!(img_body["prompt_neg"], "blurry, captions");
    assert!(img_body.get("negative_prompt").is_none());

    halt.store(true, Ordering::Release);
}

#[test]
fn tela_preflight_rejects_invalid_anchors_limits_and_roles_without_network() {
    let _receipts = ReceiptsGuard::new("tela-1211-preflight-reject");
    let hits = Arc::new(AtomicBool::new(false));
    let flag = hits.clone();
    let (addr, halt) = mock_server(move |_, _| {
        flag.store(true, Ordering::Release);
        (200, "video/mp4", vec![], mp4(24, 2, false))
    });
    let mut p = tela_profile();
    p.base_url = addr;

    // 1. last_frame without first_frame in ReferenceToVideo
    let no_head = RequestExtras {
        last_frame: Some(png()),
        ..Default::default()
    };
    assert!(resolve_plan(&p, ReferenceToVideo, 1, None, None, &no_head).is_err());

    // 2. refs + anchors > max_input_images (8 + 2 = 10 > 9 rejected; 7 + 2 = 9 allowed)
    let both = RequestExtras {
        first_frame: Some(png()),
        last_frame: Some(png()),
        ..Default::default()
    };
    assert!(resolve_plan(&p, ReferenceToVideo, 8, None, None, &both).is_err());
    let ok = resolve_plan(&p, ReferenceToVideo, 7, None, None, &both)
        .unwrap()
        .unwrap();
    assert!(ok.anchored_reference);

    // 3. first_frame outside ReferenceToVideo
    assert!(resolve_plan(&p, ImageToVideo, 1, None, None, &RequestExtras {
        first_frame: Some(png()),
        ..Default::default()
    }).is_err());

    // 4. anchor_strength without anchors
    assert!(resolve_plan(&p, Video, 0, None, None, &RequestExtras {
        anchor_strength: Some(AnchorStrength::Balanced),
        ..Default::default()
    }).is_err());
    assert!(resolve_plan(&p, ReferenceToVideo, 1, None, None, &RequestExtras {
        anchor_strength: Some(AnchorStrength::Balanced),
        ..Default::default()
    }).is_err());

    // 5. motion_guidance without videos
    assert!(resolve_plan(&p, ReferenceToVideo, 1, None, None, &RequestExtras {
        motion_guidance: Some(MotionGuidance::Balanced),
        ..Default::default()
    }).is_err());
    assert!(resolve_plan(&p, FirstLastFrame, 2, None, None, &RequestExtras {
        motion_guidance: Some(MotionGuidance::Balanced),
        ..Default::default()
    }).is_err());

    // 6. image_roles length mismatch
    assert!(resolve_plan(&p, ReferenceToVideo, 1, None, None, &RequestExtras {
        image_roles: vec![RefImageRole::Character, RefImageRole::Prop],
        ..Default::default()
    }).is_err());

    // 7. Invalid first_frame bytes rejected before network
    let mut input = plain_input(ReferenceToVideo);
    input.images = vec![png()];
    let bad_head = RequestExtras {
        first_frame: Some(b"not-a-png".to_vec()),
        ..Default::default()
    };
    let err = generate_with(&p, input, Some(&bad_head), &AtomicBool::new(false), &|_| {})
        .unwrap_err();
    assert_eq!(err.code, "preflight_failed");
    assert!(!hits.load(Ordering::Acquire));

    halt.store(true, Ordering::Release);
}

#[test]
fn workflow_idempotency_key_v2_preserves_v1_and_hashes_new_controls() {
    let p = tela_profile();
    let plan = resolve_plan(&p, ReferenceToVideo, 1, None, None, &RequestExtras::default())
        .unwrap()
        .unwrap();
    let videos = vec![mp4(24, 2, false)];
    let audios = vec![wav()];

    // Byte-for-byte identical to v1 when all v2 fields are default/unset.
    assert_eq!(
        workflow_idempotency_key_v2("base", None, &[], &[], None, None, None, None, None, &[]),
        workflow_idempotency_key("base", None, &[], &[])
    );
    assert_eq!(
        workflow_idempotency_key_v2(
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
        ),
        workflow_idempotency_key("base", Some(&plan), &videos, &audios)
    );
    // Legacy FirstLastFrame with separate tail and no v2 fields stays v1 byte-identical.
    let flf = resolve_plan(
        &p,
        FirstLastFrame,
        1,
        None,
        None,
        &RequestExtras {
            last_frame: Some(png()),
            ..Default::default()
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        workflow_idempotency_key_v2(
            "base",
            Some(&flf),
            &[],
            &[],
            None,
            Some(&png()),
            None,
            None,
            None,
            &[],
        ),
        workflow_idempotency_key("base", Some(&flf), &[], &[])
    );

    let baseline = workflow_idempotency_key_v2(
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
    );
    let with_head = workflow_idempotency_key_v2(
        "base",
        Some(&plan),
        &videos,
        &audios,
        Some(b"head-a"),
        None,
        None,
        None,
        None,
        &[],
    );
    let with_head_and_tail = workflow_idempotency_key_v2(
        "base",
        Some(&plan),
        &videos,
        &audios,
        Some(b"head-a"),
        Some(b"tail-a"),
        None,
        None,
        None,
        &[],
    );
    let with_neg = workflow_idempotency_key_v2(
        "base",
        Some(&plan),
        &videos,
        &audios,
        None,
        None,
        Some("subtitles"),
        None,
        None,
        &[],
    );
    let with_strength = workflow_idempotency_key_v2(
        "base",
        Some(&plan),
        &videos,
        &audios,
        None,
        None,
        None,
        Some(AnchorStrength::Balanced),
        None,
        &[],
    );
    let with_guidance = workflow_idempotency_key_v2(
        "base",
        Some(&plan),
        &videos,
        &audios,
        None,
        None,
        None,
        None,
        Some(MotionGuidance::SemanticOnly),
        &[],
    );
    let with_roles = workflow_idempotency_key_v2(
        "base",
        Some(&plan),
        &videos,
        &audios,
        None,
        None,
        None,
        None,
        None,
        &[RefImageRole::Character],
    );
    let mut cfg_plan = plan.clone();
    cfg_plan.cfg_active = true;
    let with_cfg = workflow_idempotency_key_v2(
        "base",
        Some(&cfg_plan),
        &videos,
        &audios,
        None,
        None,
        None,
        None,
        None,
        &[],
    );
    let all = [
        baseline,
        with_head,
        with_head_and_tail,
        with_neg,
        with_strength,
        with_guidance,
        with_roles,
        with_cfg,
    ];
    let unique: std::collections::BTreeSet<_> = all.iter().collect();
    assert_eq!(unique.len(), all.len());
}
