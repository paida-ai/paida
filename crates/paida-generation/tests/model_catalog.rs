//! Focused tests for v12 model catalog, capabilities, PluginSource pinning,
//! VideoProfile combo constraints, voice validation, and conservative discovery.
use paida_generation::{
    AudioControl, Capability, Catalogue, Driver, ErrorKind, GenParams, Input,
    MAX_PLUGIN_SOURCE_BYTES, ModelEntry, ModelModality, ModelSource, PluginSource, Profile,
    ReconcileIntent, RequestExtras, Settings, TextModel, VideoProfile, Workflow,
    chat::ChatProtocol, expand_duration_resolution_map, generate_with, merge_media_directory,
    parse_media_directory, preview_discovered_models, probe_catalog, reconcile_params,
    recover_receipt, sha256_hex, validate_inputs_with, validate_profile,
    validate_video_combination, validate_voice_id, validate_voice_selection,
};
use serde_json::json;
use std::{
    fs,
    sync::atomic::AtomicBool,
    time::{SystemTime, UNIX_EPOCH},
};

fn tmp_dir(name: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("paida-cat-{name}-{}-{nanos}", std::process::id()))
}

fn base_openai_profile(id: &str) -> Profile {
    let mut p = Profile::new(Driver::Openai, id.into());
    p.name = "测试服务".into();
    p.base_url = "https://api.example.com/v1".into();
    p
}

#[test]
fn capability_driver_modality_contracts_and_labels() {
    assert_eq!(json!(Driver::Plugin), json!("plugin"));
    assert!(!Driver::Plugin.label().is_empty());

    assert_eq!(Capability::CORE.len(), 6);
    assert_eq!(Capability::ALL.len(), 12);
    assert_eq!(json!(Capability::Chat), json!("chat"));
    assert_eq!(json!(Capability::Speech), json!("speech"));
    assert_eq!(json!(Capability::Music), json!("music"));
    assert_eq!(json!(Capability::SoundEffect), json!("sound_effect"));

    for cap in [
        Capability::Speech,
        Capability::Music,
        Capability::SoundEffect,
    ] {
        assert!(cap.audio());
        assert!(!cap.picture());
        assert!(!cap.video());
        assert!(!cap.reference());
        assert!(!cap.mask());
        assert!(!cap.label().is_empty());
    }
    assert!(!Capability::Chat.audio());
    assert!(!Capability::Chat.picture());
    assert!(!Capability::Chat.video());
    assert!(!Capability::Chat.reference());
    assert!(!Capability::Chat.label().is_empty());

    for cap in [
        Capability::Image,
        Capability::Edit,
        Capability::Inpaint,
        Capability::Panorama,
        Capability::Video,
        Capability::ImageToVideo,
        Capability::FirstLastFrame,
        Capability::ReferenceToVideo,
    ] {
        assert!(cap.picture());
        assert!(!cap.audio());
    }
    for cap in [
        Capability::Video,
        Capability::ImageToVideo,
        Capability::FirstLastFrame,
        Capability::ReferenceToVideo,
    ] {
        assert!(cap.video());
    }
    assert!(!Capability::Image.reference());
    assert!(!Capability::Video.reference());
    assert!(Capability::Edit.reference());
    assert!(Capability::ImageToVideo.reference());
    assert!(Capability::FirstLastFrame.reference());
    assert!(Capability::ReferenceToVideo.reference());

    let tm = TextModel::default();
    assert_eq!(tm.protocol, ChatProtocol::ChatCompletions);
    assert!(!tm.supports_vision);
    assert!(!tm.supports_tools);
    assert_eq!(tm.context_window, None);
    assert_eq!(tm.max_output_tokens, None);
    tm.validate().unwrap();
    assert!(
        TextModel {
            context_window: Some(0),
            ..Default::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        TextModel {
            max_output_tokens: Some(0),
            ..Default::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        TextModel {
            context_window: Some(4096),
            max_output_tokens: Some(8192),
            ..Default::default()
        }
        .validate()
        .is_err()
    );
}

#[test]
fn model_entry_new_legacy_roundtrip_and_modality_guards() {
    let cases = [
        (ModelModality::Text, vec![Capability::Chat]),
        (ModelModality::Audio, vec![Capability::Speech]),
        (ModelModality::Image, vec![Capability::Image]),
        (ModelModality::Video, vec![Capability::Video]),
    ];
    for (modality, expected_caps) in cases {
        let entry = ModelEntry::new("m".repeat(120), modality);
        entry.validate().unwrap();
        assert_eq!(entry.capabilities, expected_caps);
        assert_eq!(entry.display_name(), entry.id.as_str());
        assert_eq!(entry.source, ModelSource::Manual);
    }
    let text_default = ModelEntry::new("chat-1".into(), ModelModality::Text);
    assert_eq!(text_default.text_model, Some(TextModel::default()));

    // Legacy v1 JSON omitting added fields deserializes and re-serializes cleanly.
    let legacy_profile_json = json!({
        "id": "legacy-svc",
        "name": "旧服务",
        "driver": "openai",
        "base_url": "https://api.example.com/v1",
        "model": "img-legacy",
        "capabilities": ["image"],
        "models": [{
            "id": "img-legacy",
            "label": "旧模型",
            "capabilities": ["image"]
        }]
    });
    let profile: Profile = serde_json::from_value(legacy_profile_json).unwrap();
    validate_profile(&profile).unwrap();
    assert!(profile.plugin.is_none());
    let encoded = serde_json::to_value(&profile).unwrap();
    assert!(encoded.get("plugin").is_none());
    let m0 = &encoded["models"][0];
    assert!(m0.get("text_model").is_none());
    assert!(m0.get("voices").is_none());
    assert!(m0.get("video_profiles").is_none());

    // Legacy omitted-modality video entry stays valid.
    let legacy_vid: ModelEntry = serde_json::from_value(json!({
        "id": "vid-legacy",
        "capabilities": ["video"]
    }))
    .unwrap();
    legacy_vid.validate().unwrap();

    // Cross-modality violations are rejected.
    let mut bad_text = ModelEntry::new("t1".into(), ModelModality::Text);
    bad_text.capabilities = vec![Capability::Image];
    assert!(bad_text.validate().is_err());

    let mut bad_text_audio_toggle = ModelEntry::new("t2".into(), ModelModality::Text);
    bad_text_audio_toggle.audio_control = AudioControl::Toggle;
    assert!(bad_text_audio_toggle.validate().is_err());

    let mut bad_audio = ModelEntry::new("a1".into(), ModelModality::Audio);
    bad_audio.capabilities = vec![Capability::Speech, Capability::Video];
    assert!(bad_audio.validate().is_err());

    let mut bad_img_text = ModelEntry::new("i1".into(), ModelModality::Image);
    bad_img_text.text_model = Some(TextModel::default());
    assert!(bad_img_text.validate().is_err());

    let mut bad_vid_voice = ModelEntry::new("v1".into(), ModelModality::Video);
    bad_vid_voice.voices = vec!["alloy".into()];
    assert!(bad_vid_voice.validate().is_err());
}

#[test]
fn plugin_source_pinning_redaction_and_invalid_script_rejection() {
    let secret_snippet = "export default { marker: 'DO_NOT_LEAK_PLUGIN_SOURCE' };";
    let plugin = PluginSource::new(secret_snippet.into()).unwrap();
    let dbg = format!("{plugin:?}");
    assert!(!dbg.contains("DO_NOT_LEAK_PLUGIN_SOURCE"));
    assert!(dbg.contains("<redacted>"));

    let mut p = Profile::new(Driver::Plugin, "plug-1".into());
    p.name = "插件服务".into();
    p.base_url = "https://plugin.example.com/v1".into();
    p.capabilities = vec![Capability::Image];
    // Missing plugin source is rejected.
    assert!(validate_profile(&p).is_err());

    p.plugin = Some(plugin.clone());
    validate_profile(&p).unwrap();

    // Summary never exposes plugin field, source, sha256, or endpoint.
    let summary_val = p.summary();
    assert!(summary_val.get("plugin").is_none());
    let summary = serde_json::to_string(&summary_val).unwrap();
    for forbidden in [
        "source",
        "sha256",
        "DO_NOT_LEAK_PLUGIN_SOURCE",
        &plugin.sha256,
        "plugin.example.com",
    ] {
        assert!(
            !summary.contains(forbidden),
            "leaked {forbidden} in {summary}"
        );
    }
    let cat = Catalogue::new(Settings {
        version: 1,
        services: vec![p.clone()],
        defaults: Default::default(),
    })
    .unwrap();
    let summaries = cat.summaries();
    assert_eq!(summaries.len(), 1);
    assert!(summaries[0].get("plugin").is_none());
    let summaries_raw = serde_json::to_string(&summaries).unwrap();
    assert!(!summaries_raw.contains("DO_NOT_LEAK_PLUGIN_SOURCE"));
    assert!(!summaries_raw.contains(&plugin.sha256));

    // Oversize and digest-mismatched plugins are rejected on load.
    let dir = tmp_dir("plugin");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("generation.json");

    let mut mismatch = p.clone();
    mismatch.plugin = Some(PluginSource {
        source: "export default {};".into(),
        sha256: "0".repeat(64),
    });
    fs::write(
        &file,
        serde_json::to_vec(&Settings {
            version: 1,
            services: vec![mismatch],
            defaults: Default::default(),
        })
        .unwrap(),
    )
    .unwrap();
    assert!(Catalogue::from_path(&file, false).is_err());

    let big = "a".repeat(MAX_PLUGIN_SOURCE_BYTES + 1);
    let mut oversize = p.clone();
    oversize.plugin = Some(PluginSource {
        sha256: sha256_hex(big.as_bytes()),
        source: big,
    });
    fs::write(
        &file,
        serde_json::to_vec(&Settings {
            version: 1,
            services: vec![oversize],
            defaults: Default::default(),
        })
        .unwrap(),
    )
    .unwrap();
    assert!(Catalogue::from_path(&file, false).is_err());
    let _ = fs::remove_dir_all(&dir);

    // A correctly pinned but invalid script cannot trigger a provider call.
    let gen_err = generate_with(
        &p,
        Input {
            capability: Capability::Image,
            prompt: "mountain".into(),
            dimensions: None,
            seconds: None,
            seed: None,
            images: vec![],
            mask: None,
        },
        None,
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap_err();
    assert_eq!(gen_err.kind, ErrorKind::Rejected);
    assert_eq!(gen_err.code, "invalid_plugin");

    let probe_err = probe_catalog(&p, None).unwrap_err();
    assert_eq!(probe_err.kind, ErrorKind::Rejected);
    assert_eq!(probe_err.code, "invalid_plugin");

    let rec = paida_generation::Receipt {
        external_id: "job_1".into(),
        service_id: "plug-1".into(),
        model: String::new(),
        driver: Driver::Plugin,
        account_hash: paida_generation::account_hash(&p.base_url, "Authorization", "none"),
        idempotency_key: "abc".into(),
        status: paida_generation::ReceiptStatus::Submitted,
        attempts: 1,
        consecutive_unknown: 0,
        needs_reconciliation: false,
        created_epoch_s: 0,
        updated_epoch_s: 0,
    };
    let rec_err = recover_receipt(&p, &rec, &AtomicBool::new(false)).unwrap_err();
    assert_eq!(rec_err.kind, ErrorKind::Rejected);
    // The historical receipt was not bound to the pinned script.
    assert_eq!(rec_err.code, "account_mismatch");
}

#[test]
fn mixed_provider_selection_and_media_only_guards() {
    let mut p = base_openai_profile("mixed");
    let mut text = ModelEntry::new("chat-main".into(), ModelModality::Text);
    text.text_model = Some(TextModel {
        protocol: ChatProtocol::AnthropicMessages,
        supports_vision: true,
        supports_tools: true,
        context_window: Some(200_000),
        max_output_tokens: Some(8_192),
        advanced: None,
    });
    let mut audio = ModelEntry::new("tts-1".into(), ModelModality::Audio);
    audio.voices = vec!["alloy".into(), "nova".into()];
    let img1 = ModelEntry::new("img-1".into(), ModelModality::Image);
    let img2 = ModelEntry::new("img-2".into(), ModelModality::Image);
    p.models = vec![text, audio, img1, img2];
    p.model = "chat-main".into();
    p.sync_capabilities_from_models();
    validate_profile(&p).unwrap();

    let cat = Catalogue::new(Settings {
        version: 1,
        services: vec![p.clone()],
        defaults: Default::default(),
    })
    .unwrap();

    assert_eq!(
        cat.resolve_model(Capability::Chat, Some("mixed"), Some("chat-main"))
            .unwrap()
            .1
            .modality,
        ModelModality::Text
    );
    // Text-only or audio-only models can never be selected for image/video.
    assert!(
        cat.resolve_model(Capability::Image, Some("mixed"), Some("chat-main"))
            .is_err()
    );
    assert!(
        cat.resolve_model(Capability::Image, Some("mixed"), Some("tts-1"))
            .is_err()
    );
    // Default model is chat-main; selecting Image with None must NOT silently switch.
    assert!(
        cat.resolve_model(Capability::Image, Some("mixed"), None)
            .is_err()
    );

    // Clearing default model with 2 image models rejects ambiguity; with 1 succeeds.
    let mut p_ambig = p.clone();
    p_ambig.model.clear();
    assert!(p_ambig.select_model(Capability::Image, None).is_err());
    p_ambig.models.pop();
    assert_eq!(
        p_ambig.select_model(Capability::Image, None).unwrap().id,
        "img-1"
    );

    // Service claiming Image in capabilities but having only a Text model does NOT support Image.
    let mut chat_only = base_openai_profile("chat-only");
    chat_only.capabilities = vec![Capability::Chat, Capability::Image];
    chat_only.models = vec![ModelEntry::new("llm-only".into(), ModelModality::Text)];
    assert!(!chat_only.supports(Capability::Image));
    assert!(chat_only.supports(Capability::Chat));

    // Legacy single-model Chat/Audio profiles never become Image.
    let mut legacy_chat = base_openai_profile("lc");
    legacy_chat.model = "legacy-chat".into();
    legacy_chat.capabilities = vec![Capability::Chat];
    assert_eq!(
        legacy_chat.effective_models()[0].modality,
        ModelModality::Text
    );

    let mut legacy_audio = base_openai_profile("la");
    legacy_audio.model = "legacy-tts".into();
    legacy_audio.capabilities = vec![Capability::Speech];
    assert_eq!(
        legacy_audio.effective_models()[0].modality,
        ModelModality::Audio
    );

    // Ungrouped legacy profile mixing Chat + Image fails validation and never mixes inside effective_models.
    let mut ungrouped = base_openai_profile("ug");
    ungrouped.model = "both".into();
    ungrouped.capabilities = vec![Capability::Chat, Capability::Image];
    assert!(validate_profile(&ungrouped).is_err());
    let eff = ungrouped.effective_models();
    assert!(
        eff.iter()
            .all(|m| !m.modality.is_picture() || !m.capabilities.contains(&Capability::Chat))
    );

    // Media-only preflight rejects Chat and independent audio capabilities.
    for cap in [
        Capability::Chat,
        Capability::Speech,
        Capability::Music,
        Capability::SoundEffect,
    ] {
        assert!(validate_inputs_with(&p, cap, "hello", 0, None, None, None).is_err());
        let err = generate_with(
            &p,
            Input {
                capability: cap,
                prompt: "hello".into(),
                dimensions: None,
                seconds: None,
                seed: None,
                images: vec![],
                mask: None,
            },
            None,
            &AtomicBool::new(false),
            &|_| {},
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Rejected);
    }

    // ComfyUI rejects Chat-only profiles, accepts mixed Image+Chat profiles.
    let wf = Workflow::import(json!({
        "6": {"class_type": "CLIPTextEncode", "inputs": {"text": "x"}}
    }))
    .unwrap();
    let mut comfy_chat = Profile::new(Driver::Comfyui, "cc".into());
    comfy_chat.name = "ComfyChat".into();
    comfy_chat.capabilities = vec![Capability::Chat];
    comfy_chat.workflow = Some(wf.clone());
    assert!(wf.validate(&comfy_chat).is_err());
    comfy_chat.capabilities = vec![Capability::Image, Capability::Chat];
    wf.validate(&comfy_chat).unwrap();
}

#[test]
fn video_profiles_combos_reconcile_preflight_and_voice_validation() {
    let mut vid = ModelEntry::new("vid-matrix".into(), ModelModality::Video);
    vid.audio_control = AudioControl::Toggle;
    vid.aspect_ratios = vec!["16:9".into(), "9:16".into()];
    vid.video_profiles = vec![
        VideoProfile {
            seconds: 5,
            resolution: "720p".into(),
            aspect_ratios: vec!["16:9".into()],
        },
        VideoProfile {
            seconds: 5,
            resolution: "720p".into(),
            aspect_ratios: vec!["9:16".into()],
        },
        VideoProfile {
            seconds: 10,
            resolution: "1080p".into(),
            aspect_ratios: vec!["21:9".into()],
        },
        // Empty aspect_ratios falls back to general `vid.aspect_ratios`.
        VideoProfile {
            seconds: 8,
            resolution: "720p".into(),
            aspect_ratios: vec![],
        },
    ];
    vid.validate().unwrap();

    assert_eq!(vid.legal_video_durations(), vec![5, 10, 8]);
    assert_eq!(vid.legal_video_resolutions(Some(5)), vec!["720p"]);
    assert_eq!(vid.legal_video_resolutions(Some(10)), vec!["1080p"]);
    assert_eq!(
        vid.legal_video_ratios(Some(5), Some("720p")),
        vec!["16:9", "9:16"]
    );
    assert_eq!(
        vid.legal_video_ratios(Some(10), Some("1080p")),
        vec!["21:9"]
    );
    assert!(vid.legal_video_ratios(Some(10), Some("720p")).is_empty());
    assert_eq!(
        vid.legal_video_ratios(Some(8), Some("720p")),
        vec!["16:9", "9:16"]
    );
    assert!(
        !vid.video_options(Some(8), Some("720p"))
            .ratios_unconstrained
    );

    validate_video_combination(&vid, Some(5), Some("720p"), Some("16:9")).unwrap();
    validate_video_combination(&vid, Some(10), Some("1080p"), Some("21:9")).unwrap();
    assert!(validate_video_combination(&vid, Some(10), Some("720p"), Some("16:9")).is_err());
    assert!(validate_video_combination(&vid, Some(5), Some("720p"), Some("21:9")).is_err());

    // Restore preserves verbatim; Select converges to a valid combo tuple.
    let illegal = GenParams {
        capability: Capability::Video,
        aspect_ratio: Some("16:9".into()),
        resolution: Some("720p".into()),
        dimensions: None,
        seconds: Some(10),
        generate_audio: Some(true),
        count: 1,
    };
    assert_eq!(
        reconcile_params(&illegal, &vid, ReconcileIntent::Restore),
        illegal
    );
    let fixed = reconcile_params(&illegal, &vid, ReconcileIntent::Select);
    assert_eq!(fixed.seconds, Some(10));
    assert_eq!(fixed.resolution.as_deref(), Some("1080p"));
    assert_eq!(fixed.aspect_ratio.as_deref(), Some("21:9"));
    assert_eq!(fixed.generate_audio, Some(true));

    // Switching to Text clears stale video/image fields.
    let text = ModelEntry::new("chat-x".into(), ModelModality::Text);
    let cleared = reconcile_params(&fixed, &text, ReconcileIntent::Select);
    assert_eq!(cleared.capability, Capability::Chat);
    assert_eq!(cleared.aspect_ratio, None);
    assert_eq!(cleared.resolution, None);
    assert_eq!(cleared.seconds, None);
    assert_eq!(cleared.generate_audio, None);

    // generate_with rejects unsupported combo before any network request.
    let mut svc = base_openai_profile("vid-svc");
    svc.capabilities = vec![Capability::Video];
    svc.models = vec![vid.clone()];
    svc.model = "vid-matrix".into();
    let bad_combo = RequestExtras {
        model_override: Some("vid-matrix".into()),
        resolution: Some("720p".into()),
        aspect_ratio: Some("16:9".into()),
        ..Default::default()
    };
    let err = generate_with(
        &svc,
        Input {
            capability: Capability::Video,
            prompt: "sunset".into(),
            dimensions: None,
            seconds: Some(10),
            seed: None,
            images: vec![],
            mask: None,
        },
        Some(&bad_combo),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Rejected);
    assert_eq!(err.code, "preflight_failed");

    // Voice validators strictly separate independent audio from video toggle.
    validate_voice_id("zh-CN-XiaoxiaoNeural").unwrap();
    validate_voice_id("fish/narrator-1").unwrap();
    for bad in ["", " alloy", "alloy ", "bad\nvoice", "a/../b", "http://x"] {
        assert!(validate_voice_id(bad).is_err(), "expected err for {bad:?}");
    }
    assert!(validate_voice_selection(&vid, Some("alloy")).is_err());
    let mut tts = ModelEntry::new("tts-x".into(), ModelModality::Audio);
    tts.voices = vec!["alloy".into(), "nova".into()];
    validate_voice_selection(&tts, Some("alloy")).unwrap();
    validate_voice_selection(&tts, None).unwrap();
    assert!(validate_voice_selection(&tts, Some("unknown")).is_err());

    // Plain legacy video lists still work when video_profiles is empty.
    let mut plain_vid = ModelEntry::new("vid-plain".into(), ModelModality::Video);
    plain_vid.durations = vec![5, 10];
    plain_vid.resolutions = vec!["720p".into(), "1080p".into()];
    plain_vid.aspect_ratios = vec!["16:9".into()];
    plain_vid.validate().unwrap();
    assert_eq!(plain_vid.legal_video_durations(), vec![5, 10]);
    assert_eq!(
        plain_vid.legal_video_resolutions(Some(5)),
        vec!["720p", "1080p"]
    );
    assert_eq!(
        plain_vid.legal_video_ratios(Some(5), Some("720p")),
        vec!["16:9"]
    );
    validate_video_combination(&plain_vid, Some(10), Some("1080p"), Some("16:9")).unwrap();
    assert!(validate_video_combination(&plain_vid, Some(10), Some("4K"), Some("16:9")).is_err());

    // Unconstrained matching video profile (empty aspect_ratios everywhere) accepts any valid ratio.
    let mut open_vid = ModelEntry::new("vid-open".into(), ModelModality::Video);
    open_vid.video_profiles = vec![VideoProfile {
        seconds: 5,
        resolution: "720p".into(),
        aspect_ratios: vec![],
    }];
    open_vid.validate().unwrap();
    assert!(
        open_vid
            .video_options(Some(5), Some("720p"))
            .ratios_unconstrained
    );
    validate_video_combination(&open_vid, Some(5), Some("720p"), Some("3:2")).unwrap();

    // Image capability cannot set video generate_audio.
    let mut img_svc = base_openai_profile("img-svc");
    img_svc.model = "img-1".into();
    assert!(
        validate_inputs_with(
            &img_svc,
            Capability::Image,
            "tree",
            0,
            None,
            None,
            Some(&RequestExtras {
                generate_audio: Some(true),
                ..Default::default()
            })
        )
        .is_err()
    );
}

#[test]
fn conservative_media_directory_parsing_merging_and_ui_discovery() {
    let payload = json!({
        "data": [
            {
                "id": "gpt-image-edit-pro",
                "display_name": "Ambiguous Image Model",
                "type": "image",
                "imageRatios": ["1:1", "16:9"]
            },
            {
                "id": "vid-manual",
                "label": "Remote Label Should Not Overwrite",
                "type": "video",
                "modelInfo": {
                    "mode": ["text", "singleImage", ["imageReference:4"]],
                    "audio": "optional",
                    "durationResolutionMap": [
                        { "duration": [5, 10], "resolution": ["720p", "1080p"], "ratio": ["16:9"] }
                    ]
                }
            },
            {
                "id": "vid-cat",
                "label": "Catalog Video",
                "type": "video",
                "modelInfo": {
                    "mode": ["text", "startEndRequired"],
                    "audio": false,
                    "imageRatios": ["16:9", "9:16"],
                    "durationResolutionMap": [
                        { "duration": [5], "resolution": ["720p"], "ratio": ["16:9"] },
                        { "duration": [10], "resolution": ["1080p"], "ratio": [] }
                    ]
                }
            },
            {
                "id": "tts-new",
                "label": "New TTS",
                "type": "audio",
                "capabilities": ["speech"],
                "voices": [{ "title": "Xiao", "voice": "xiao_01" }, "nova"]
            }
        ]
    });

    let discovered = parse_media_directory(&payload, None).unwrap();
    assert_eq!(discovered.len(), 4);
    // Never guess Edit/Image from model name when `mode`/`capabilities` omitted.
    assert_eq!(discovered[0].info.capabilities, None);

    // Reject conflicting requested type or mismatched explicit capability.
    assert!(parse_media_directory(&payload, Some(ModelModality::Video)).is_err());
    let bad_cap = json!({
        "data": [{ "id": "m", "type": "image", "capabilities": ["chat"] }]
    });
    assert!(parse_media_directory(&bad_cap, None).is_err());

    // Build existing list containing a manual video override, an unlisted image
    // model, and an existing text model (must NOT be marked unlisted by non-text fetch).
    let mut manual_vid = ModelEntry::new("vid-manual".into(), ModelModality::Video);
    manual_vid.label = "我的视频模型".into();
    manual_vid.audio_control = AudioControl::AlwaysOn;
    manual_vid.durations = vec![5];
    let old_img = ModelEntry::new("old-img".into(), ModelModality::Image);
    let existing_text = ModelEntry::new("keep-chat".into(), ModelModality::Text);

    // UI preview surfaces ambiguous model with empty capabilities.
    let previews = preview_discovered_models(
        &[manual_vid.clone(), old_img.clone(), existing_text.clone()],
        &discovered,
    );
    let ambig = previews
        .iter()
        .find(|p| p.id == "gpt-image-edit-pro")
        .unwrap();
    assert!(ambig.capabilities.is_empty());
    assert!(!ambig.already_configured);
    let manual_prev = previews.iter().find(|p| p.id == "vid-manual").unwrap();
    assert!(manual_prev.manual_override);
    assert_eq!(manual_prev.label, "我的视频模型");

    let merged = merge_media_directory(&[manual_vid, old_img, existing_text], &discovered).unwrap();
    // Ambiguous image model is NOT auto-inserted with guessed capabilities.
    assert!(merged.iter().all(|m| m.id != "gpt-image-edit-pro"));
    // Manual override keeps label, capabilities, audio_control, and durations intact.
    let mv = merged.iter().find(|m| m.id == "vid-manual").unwrap();
    assert_eq!(mv.label, "我的视频模型");
    assert_eq!(mv.capabilities, vec![Capability::Video]);
    assert_eq!(mv.audio_control, AudioControl::AlwaysOn);
    assert_eq!(mv.durations, vec![5]);
    assert!(mv.video_profiles.is_empty());
    // Unlisted marks only covered modalities.
    assert!(merged.iter().find(|m| m.id == "old-img").unwrap().unlisted);
    assert!(
        !merged
            .iter()
            .find(|m| m.id == "keep-chat")
            .unwrap()
            .unlisted
    );

    // New catalog video & audio models populate tied video_profiles and voices.
    let vc = merged.iter().find(|m| m.id == "vid-cat").unwrap();
    assert_eq!(vc.source, ModelSource::Catalog);
    assert_eq!(
        vc.capabilities,
        vec![Capability::Video, Capability::FirstLastFrame]
    );
    assert_eq!(vc.legal_video_ratios(Some(5), Some("720p")), vec!["16:9"]);
    assert_eq!(
        vc.legal_video_ratios(Some(10), Some("1080p")),
        vec!["16:9", "9:16"]
    );
    assert!(
        vc.validate_video_combo(Some(5), Some("1080p"), None)
            .is_err()
    );

    let tn = merged.iter().find(|m| m.id == "tts-new").unwrap();
    assert_eq!(tn.modality, ModelModality::Audio);
    assert_eq!(tn.voices, vec!["xiao_01", "nova"]);

    // expand_duration_resolution_map merges duplicate rows sharing non-empty ratios.
    let expanded = expand_duration_resolution_map(&[
        paida_generation::DiscoveredDurationResolution {
            duration: vec![5],
            resolution: vec!["720p".into()],
            ratio: vec!["16:9".into()],
        },
        paida_generation::DiscoveredDurationResolution {
            duration: vec![5],
            resolution: vec!["720p".into()],
            ratio: vec!["9:16".into()],
        },
    ])
    .unwrap();
    assert_eq!(expanded.len(), 1);
    assert_eq!(expanded[0].aspect_ratios, vec!["16:9", "9:16"]);

    // Refreshing an existing Catalog video model updates its tied video_profiles
    // and clears stale plain lists.
    let mut old_cat = ModelEntry::new("vid-cat".into(), ModelModality::Video);
    old_cat.source = ModelSource::Catalog;
    old_cat.durations = vec![3];
    old_cat.resolutions = vec!["480p".into()];
    let refreshed = merge_media_directory(&[old_cat], &discovered).unwrap();
    let vc2 = refreshed.iter().find(|m| m.id == "vid-cat").unwrap();
    assert!(vc2.durations.is_empty());
    assert!(vc2.resolutions.is_empty());
    assert_eq!(vc2.legal_video_durations(), vec![5, 10]);
    assert_eq!(vc2.legal_video_resolutions(Some(5)), vec!["720p"]);
}

#[test]
fn tela_boolean_capabilities_map_and_probe_catalog_preserve_video_modality() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let payload = json!({
        "object": "list",
        "data": [
            {
                "bytes": 20967647456_u64,
                "capabilities": {
                    "audio": true,
                    "controlnet": true,
                    "dials": true,
                    "image": true,
                    "spectral": true,
                    "video": true
                },
                "created": 1798108820,
                "default_fps": 24.0,
                "family": "h3",
                "format": "INT8",
                "id": "Minimax-h3_Singularity_ref2va_v3_pruned_int8.safetensors",
                "object": "model",
                "owned_by": "tela",
                "source": "explicit",
                "upscaler": false
            },
            {
                "capabilities": {
                    "audio": false,
                    "controlnet": false,
                    "dials": true,
                    "image": true,
                    "spectral": false,
                    "video": false
                },
                "id": "ideogram_4.6.safetensors",
                "object": "model",
                "owned_by": "tela"
            },
            {
                "capabilities": {
                    "vision": true,
                    "function_calling": true
                },
                "id": "chat-only-stub",
                "object": "model",
                "owned_by": "vendor"
            },
            {
                "id": "plain-stub",
                "object": "model",
                "owned_by": "vendor"
            }
        ]
    });

    // Strict directory parsing recognizes Tela boolean capability objects without guessing.
    let discovered = parse_media_directory(&payload, None).unwrap();
    assert_eq!(discovered.len(), 4);
    assert_eq!(discovered[0].modality, Some(ModelModality::Video));
    assert_eq!(
        discovered[0].info.capabilities,
        Some(vec![
            Capability::Image,
            Capability::Video,
            Capability::ImageToVideo,
            Capability::FirstLastFrame,
            Capability::ReferenceToVideo,
        ])
    );
    assert_eq!(
        discovered[0].info.audio_control,
        Some(AudioControl::AlwaysOn)
    );
    assert_eq!(discovered[1].modality, Some(ModelModality::Image));
    assert_eq!(
        discovered[1].info.capabilities,
        Some(vec![Capability::Image])
    );
    assert_eq!(discovered[2].modality, None);
    assert_eq!(discovered[2].info.capabilities, None);
    assert_eq!(discovered[3].modality, None);
    assert_eq!(discovered[3].info.capabilities, None);

    let merged = merge_media_directory(&[], &discovered).unwrap();
    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0].modality, ModelModality::Video);
    assert_eq!(merged[0].media_modality_labels(), vec!["图片", "视频"]);
    assert!(merged[0].supports_image() && merged[0].supports_video());
    assert_eq!(merged[1].modality, ModelModality::Image);
    assert_eq!(merged[1].media_modality_labels(), vec!["图片"]);
    assert!(merged[1].supports_image() && !merged[1].supports_video());

    // Live HTTP probe_catalog preserves per-model discovered metadata across mixed responses.
    let body = serde_json::to_string(&payload).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let _ = stream.read(&mut buf);
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        stream.write_all(resp.as_bytes()).unwrap();
    });

    let mut tela = Profile::new(Driver::Tela, "tela-probe-test".into());
    tela.name = "Tela".into();
    tela.base_url = format!("http://{addr}");
    tela.capabilities = vec![
        Capability::Image,
        Capability::Video,
        Capability::ImageToVideo,
    ];

    let probe = probe_catalog(&tela, None).unwrap();
    server.join().unwrap();
    assert_eq!(probe.models.len(), 4);

    let h3 = probe.models[0].discovered.as_ref().unwrap();
    assert_eq!(h3.modality, ModelModality::Video);
    assert_eq!(h3.source, ModelSource::Catalog);
    assert_eq!(
        h3.capabilities,
        vec![
            Capability::Image,
            Capability::Video,
            Capability::ImageToVideo,
            Capability::FirstLastFrame,
            Capability::ReferenceToVideo,
        ]
    );
    assert_eq!(h3.media_modality_labels(), vec!["图片", "视频"]);
    // Only the explicitly selected driver can interpret the H3 family declaration.
    // Its audio mode is configurable even when the raw directory only says true.
    assert_eq!(h3.audio_control, AudioControl::Toggle);
    let mapping = h3.tela.as_ref().unwrap();
    assert_eq!(mapping.default_seconds, 2);
    assert!(mapping.generate_audio);
    assert_eq!(mapping.max_input_audios, 3);

    let img = probe.models[1].discovered.as_ref().unwrap();
    assert_eq!(img.modality, ModelModality::Image);
    assert_eq!(img.capabilities, vec![Capability::Image]);
    assert!(img.tela.is_none());

    assert!(probe.models[2].discovered.is_none());
    assert!(probe.models[3].discovered.is_none());
}
