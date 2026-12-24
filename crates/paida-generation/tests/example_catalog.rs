//! Offline validation for `examples/generation/studio12.example.json` and
//! `plugins/creative-provider/provider.js` installation/selection behavior.
use paida_generation::{
    AudioControl, AudioRequest, Capability, Catalogue, Driver, GenParams, ModelModality,
    ReconcileIntent, RequestExtras, Settings, chat::ChatProtocol, install_plugin,
    merge_media_directory, parse_media_directory, provider_parameters, provider_quote,
    reconcile_params, sha256_hex, validate_audio_request, validate_inputs, validate_inputs_with,
    validate_profile, validate_video_combination,
};
use serde_json::json;
use std::sync::atomic::AtomicBool;

const STUDIO12_JSON: &str = include_str!("../../../examples/generation/studio12.example.json");
const PROVIDER_JS: &str = include_str!("../../../plugins/creative-provider/provider.js");

fn load_studio12() -> Catalogue {
    let settings: Settings =
        serde_json::from_str(STUDIO12_JSON).expect("studio12 example must deserialize");
    assert_eq!(settings.version, 1);
    Catalogue::new(settings).expect("studio12 example must validate")
}

#[test]
fn studio12_catalog_validates_defaults_and_redacts_summaries() {
    let cat = load_studio12();
    assert_eq!(cat.profiles().len(), 10);

    let defaults = cat.default_ids();
    for (cap, expected_service) in [
        (Capability::Chat, "chat-completions-gateway"),
        (Capability::Speech, "openai-speech"),
        (Capability::Image, "openai-image"),
        (Capability::Edit, "openai-image"),
        (Capability::Inpaint, "openai-image"),
        (Capability::Panorama, "tela-media"),
        (Capability::Video, "openai-video"),
        (Capability::ImageToVideo, "openai-video"),
        (Capability::FirstLastFrame, "openai-video"),
        (Capability::ReferenceToVideo, "openai-video"),
    ] {
        assert_eq!(
            defaults.get(&cap).map(String::as_str),
            Some(expected_service)
        );
        let (profile, _model) = cat.resolve_model(cap, None, None).unwrap();
        assert_eq!(profile.id, expected_service);
    }

    assert!(cat.resolve(Capability::Music, None).is_err());
    assert!(cat.resolve(Capability::SoundEffect, None).is_err());

    for profile in cat.profiles() {
        validate_profile(profile).unwrap();
    }

    let summary_text = serde_json::to_string(&cat.summaries()).unwrap();
    for private in [
        ".invalid",
        "PAIDA_DEMO_",
        "credential",
        "auth_header",
        "x-api-key",
        "X-API-Key",
        "KSampler",
        "submit_path",
        "content_path",
        "cancel_path",
        "download_origins",
        "workflow",
    ] {
        assert!(
            !summary_text.contains(private),
            "summary leaked private field {private}"
        );
    }
}

#[test]
fn studio12_covers_all_three_chat_protocols_and_rejects_cross_modality_use() {
    let cat = load_studio12();
    for (service_id, model_id, expected_proto, expected_header, expect_v1) in [
        (
            "chat-completions-gateway",
            "demo-chat-v1",
            ChatProtocol::ChatCompletions,
            "Authorization",
            true,
        ),
        (
            "responses-gateway",
            "demo-responses-v1",
            ChatProtocol::Responses,
            "Authorization",
            true,
        ),
        (
            "messages-gateway",
            "demo-messages-v1",
            ChatProtocol::AnthropicMessages,
            "x-api-key",
            false,
        ),
    ] {
        let (profile, model) = cat
            .resolve_model(Capability::Chat, Some(service_id), Some(model_id))
            .unwrap();
        assert_eq!(profile.driver, Driver::Openai);
        assert_eq!(profile.auth_header, expected_header);
        assert_eq!(profile.base_url.ends_with("/v1"), expect_v1);
        assert_eq!(model.modality, ModelModality::Text);
        assert_eq!(model.text_model.unwrap().protocol, expected_proto);
        assert!(validate_inputs(profile, Capability::Chat, "test", 0, None, None).is_err());
        assert!(
            validate_audio_request(
                profile,
                &AudioRequest {
                    capability: Capability::Speech,
                    model: Some(model_id.into()),
                    prompt: "test".into(),
                    voice: None,
                    seconds: None,
                    idempotency_key: None,
                }
            )
            .is_err()
        );
    }
}

#[test]
fn studio12_image_video_and_optional_parameter_plans_validate_offline() {
    let cat = load_studio12();

    let (img_p, img_m) = cat
        .resolve_model(Capability::Image, Some("openai-image"), None)
        .unwrap();
    validate_inputs_with(
        img_p,
        Capability::Image,
        "雨夜站台",
        0,
        None,
        None,
        Some(&RequestExtras {
            aspect_ratio: Some("16:9".into()),
            resolution: Some("2K".into()),
            ..Default::default()
        }),
    )
    .unwrap();
    assert!(
        validate_inputs_with(
            img_p,
            Capability::Image,
            "雨夜站台",
            0,
            None,
            None,
            Some(&RequestExtras {
                aspect_ratio: Some("9:16".into()),
                resolution: Some("2K".into()),
                ..Default::default()
            }),
        )
        .is_err()
    );
    assert!(
        validate_inputs_with(
            img_p,
            Capability::Image,
            "雨夜站台",
            0,
            None,
            None,
            Some(&RequestExtras {
                generate_audio: Some(true),
                ..Default::default()
            }),
        )
        .is_err()
    );
    assert!(
        validate_inputs_with(
            img_p,
            Capability::Edit,
            "雨夜站台",
            2,
            None,
            None,
            Some(&RequestExtras {
                aspect_ratio: Some("16:9".into()),
                resolution: Some("1K".into()),
                ..Default::default()
            }),
        )
        .is_ok()
    );
    assert!(
        validate_inputs_with(
            img_p,
            Capability::Edit,
            "雨夜站台",
            3,
            None,
            None,
            Some(&RequestExtras {
                aspect_ratio: Some("16:9".into()),
                resolution: Some("1K".into()),
                ..Default::default()
            }),
        )
        .is_err()
    );
    assert_eq!(
        img_m.dimensions_for("16:9", "1K", true).unwrap().width,
        1280
    );

    let (vid_p, vid_m) = cat
        .resolve_model(Capability::Video, Some("openai-video"), None)
        .unwrap();
    assert_eq!(vid_m.audio_control, AudioControl::Toggle);
    validate_video_combination(&vid_m, Some(5), Some("1080p"), Some("16:9")).unwrap();
    validate_video_combination(&vid_m, Some(10), Some("720p"), Some("16:9")).unwrap();
    assert!(validate_video_combination(&vid_m, Some(10), Some("1080p"), Some("16:9")).is_err());
    assert!(validate_video_combination(&vid_m, Some(10), Some("720p"), Some("9:16")).is_err());

    validate_inputs_with(
        vid_p,
        Capability::Video,
        "固定机位空镜",
        0,
        None,
        Some(5),
        Some(&RequestExtras {
            aspect_ratio: Some("16:9".into()),
            resolution: Some("1080p".into()),
            generate_audio: Some(true),
            ..Default::default()
        }),
    )
    .unwrap();
    validate_inputs_with(
        vid_p,
        Capability::FirstLastFrame,
        "首尾帧过渡",
        1,
        None,
        Some(5),
        Some(&RequestExtras {
            aspect_ratio: Some("16:9".into()),
            resolution: Some("720p".into()),
            last_frame: Some(vec![]),
            ..Default::default()
        }),
    )
    .unwrap();
    validate_inputs_with(
        vid_p,
        Capability::ReferenceToVideo,
        "多图参考镜头",
        2,
        None,
        Some(10),
        Some(&RequestExtras {
            aspect_ratio: Some("16:9".into()),
            resolution: Some("720p".into()),
            ..Default::default()
        }),
    )
    .unwrap();
    assert!(
        validate_inputs_with(
            vid_p,
            Capability::ImageToVideo,
            "误传尾帧",
            1,
            None,
            Some(5),
            Some(&RequestExtras {
                last_frame: Some(vec![]),
                ..Default::default()
            }),
        )
        .is_err()
    );

    let reconciled = reconcile_params(
        &GenParams {
            capability: Capability::Video,
            aspect_ratio: Some("9:16".into()),
            resolution: Some("1080p".into()),
            dimensions: None,
            seconds: Some(10),
            generate_audio: Some(true),
            count: 1,
        },
        &vid_m,
        ReconcileIntent::Select,
    );
    assert_eq!(reconciled.seconds, Some(10));
    assert_eq!(reconciled.resolution.as_deref(), Some("720p"));
    assert_eq!(reconciled.aspect_ratio.as_deref(), Some("16:9"));
    assert_eq!(reconciled.generate_audio, Some(true));

    for (cap, id, refs) in [
        (Capability::Image, "custom-image", 0),
        (Capability::Edit, "custom-image", 4),
        (Capability::ImageToVideo, "custom-video", 1),
        (Capability::Panorama, "tela-media", 1),
        (Capability::Image, "comfy-image", 0),
    ] {
        let p = cat.resolve(cap, Some(id)).unwrap();
        validate_inputs(p, cap, "测试镜头", refs, None, None).unwrap();
    }
    let custom_img = cat.resolve(Capability::Edit, Some("custom-image")).unwrap();
    assert!(validate_inputs(custom_img, Capability::Edit, "超出上限", 5, None, None).is_err());

    let parsed = parse_media_directory(
        &json!({
            "data": [
                {
                    "id": "catalog-video-v1",
                    "type": "video",
                    "modelInfo": {
                        "mode": ["text", "singleImage"],
                        "audio": "optional",
                        "durationResolutionMap": [
                            { "duration": [5], "resolution": ["720p"], "ratio": ["16:9", "9:16"] }
                        ]
                    }
                },
                {
                    "id": "demo-image-v1",
                    "type": "image",
                    "modelInfo": {
                        "capabilities": ["image"],
                        "imageRatios": ["1:1"]
                    }
                }
            ]
        }),
        None,
    )
    .unwrap();
    let merged = merge_media_directory(&img_p.models, &parsed).unwrap();
    let kept_manual = merged.iter().find(|m| m.id == "demo-image-v1").unwrap();
    assert_eq!(kept_manual.capabilities.len(), 3);
    assert_eq!(kept_manual.aspect_ratios, vec!["1:1", "16:9", "9:16"]);
}

#[test]
fn studio12_speech_and_provider_js_music_sfx_validate_offline() {
    let cat = load_studio12();
    let (speech_p, speech_m) = cat.resolve_model(Capability::Speech, None, None).unwrap();
    assert_eq!(speech_p.driver, Driver::Openai);
    assert_eq!(speech_m.voices, vec!["neutral_warm", "calm_studio"]);

    validate_audio_request(
        speech_p,
        &AudioRequest {
            capability: Capability::Speech,
            model: Some("demo-speech-v1".into()),
            prompt: "你好，这是离线校验示例。".into(),
            voice: Some("neutral_warm".into()),
            seconds: None,
            idempotency_key: None,
        },
    )
    .unwrap();
    assert!(
        validate_audio_request(
            speech_p,
            &AudioRequest {
                capability: Capability::Speech,
                model: Some("demo-speech-v1".into()),
                prompt: "不允许传时长".into(),
                voice: Some("neutral_warm".into()),
                seconds: Some(5),
                idempotency_key: None,
            },
        )
        .is_err()
    );
    assert!(
        validate_audio_request(
            speech_p,
            &AudioRequest {
                capability: Capability::Music,
                model: Some("demo-speech-v1".into()),
                prompt: "兼容驱动不支持音乐".into(),
                voice: None,
                seconds: Some(15),
                idempotency_key: None,
            },
        )
        .is_err()
    );

    // Offline installation of plugins/creative-provider/provider.js for music & sfx.
    let mut plugin_p = install_plugin(PROVIDER_JS.to_owned(), "plugin-demo-audio".into()).unwrap();
    assert_eq!(plugin_p.driver, Driver::Plugin);
    assert!(plugin_p.base_url.is_empty());
    assert!(plugin_p.credential.is_none());
    assert_eq!(
        plugin_p.plugin.as_ref().unwrap().sha256,
        sha256_hex(PROVIDER_JS.as_bytes())
    );
    plugin_p.base_url = "https://plugin-gateway.example.invalid".into();
    validate_profile(&plugin_p).unwrap();

    for (cap, model_id, secs) in [
        (Capability::Music, "generic-music-v1", 30),
        (Capability::SoundEffect, "generic-sfx-v1", 5),
    ] {
        validate_audio_request(
            &plugin_p,
            &AudioRequest {
                capability: cap,
                model: Some(model_id.into()),
                prompt: "雨声与环境配乐".into(),
                voice: None,
                seconds: Some(secs),
                idempotency_key: None,
            },
        )
        .unwrap();
    }

    assert!(
        validate_audio_request(
            &plugin_p,
            &AudioRequest {
                capability: Capability::SoundEffect,
                model: Some("generic-sfx-v1".into()),
                prompt: "不在声明时长集合中".into(),
                voice: None,
                seconds: Some(3),
                idempotency_key: None,
            },
        )
        .is_err()
    );

    let stop = AtomicBool::new(false);
    let music_params = provider_parameters(
        &plugin_p,
        &json!({ "model": "generic-music-v1", "capability": "music" }),
        &stop,
    )
    .unwrap();
    assert_eq!(music_params["durations"], json!([15, 30, 60]));
    assert!(
        plugin_p
            .find_model("generic-music-v1")
            .unwrap()
            .durations
            .is_empty()
    );

    let quote = provider_quote(
        &plugin_p,
        &json!({ "model": "generic-music-v1", "capability": "music", "seconds": 30 }),
        &stop,
    )
    .unwrap()
    .unwrap();
    assert_eq!(quote.unit, "USD");
    assert!((quote.amount - 0.15).abs() < 1e-6);
}
