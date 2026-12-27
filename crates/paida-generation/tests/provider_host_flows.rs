//! Loopback integration tests covering install, parameters, quote, model catalog,
//! image/video/audio plugin execution, and standard OpenAI speech.
mod support;

use base64::{Engine, engine::general_purpose::STANDARD};
use paida_generation::{
    AudioRequest, Capability, Driver, Input, ModelEntry, ModelModality, Profile, ReceiptStatus,
    ReceiptStore, RequestExtras, generate_audio, generate_with, install_plugin, plugin_models,
    probe_catalog, provider_parameters, provider_quote, sha256_hex, validate_audio_request,
};
use serde_json::{Value, json};
use std::{
    fs,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};
use support::{
    EXAMPLE_JS, ReceiptsGuard, header_value, mock_server, setup_example_profile, write_secret_file,
};

#[test]
fn install_parameters_and_quote_work_offline_with_pinning() {
    let p = install_plugin(EXAMPLE_JS.to_owned(), "plug-demo".into()).unwrap();
    assert_eq!(p.driver, Driver::Plugin);
    assert_eq!(p.id, "plug-demo");
    assert_eq!(p.name, "Generic Provider v1 Example");
    assert!(p.base_url.is_empty());
    assert!(p.credential.is_none());
    assert_eq!(p.models.len(), 5);
    assert_eq!(
        p.plugin.as_ref().unwrap().sha256,
        sha256_hex(EXAMPLE_JS.as_bytes())
    );
    assert!(p.capabilities.contains(&Capability::Speech));
    assert!(p.capabilities.contains(&Capability::Music));
    assert!(p.capabilities.contains(&Capability::SoundEffect));

    assert!(install_plugin(EXAMPLE_JS.to_owned(), "bad/id".into()).is_err());
    assert!(install_plugin(String::new(), "ok-id".into()).is_err());
    let missing_hook = r#"globalThis.paida = { apiVersion: 1, id: "m", name: "M", models: [], submit() { return { path: "x", method: "POST", body: {} }; } };"#;
    assert!(install_plugin(missing_hook.into(), "ok-id".into()).is_err());

    let stop = AtomicBool::new(false);
    let vid_params = provider_parameters(
        &p,
        &json!({
            "model": "generic-video-v1",
            "capability": "first_last_frame",
            "seconds": 5,
            "resolution": "1080p"
        }),
        &stop,
    )
    .unwrap();
    assert_eq!(vid_params["max_input_images"], 2);
    assert_eq!(vid_params["supports_audio_toggle"], true);

    let q = provider_quote(
        &p,
        &json!({
            "model": "generic-video-v1",
            "capability": "video",
            "seconds": 5,
            "resolution": "1080p",
            "generate_audio": true
        }),
        &stop,
    )
    .unwrap()
    .unwrap();
    assert!((q.amount - 0.70).abs() < 1e-6);
    assert_eq!(q.unit, "USD");
    assert!(
        provider_quote(&p, &json!({ "model": "unknown-model" }), &stop)
            .unwrap()
            .is_none()
    );

    for bad in [
        json!({ "api_key": "tok-example-123" }),
        json!({ "prompt": "secret" }),
        json!({ "base64": "AAAA" }),
        json!({ "headers": {} }),
    ] {
        assert!(provider_quote(&p, &bad, &stop).is_err());
        assert!(provider_parameters(&p, &bad, &stop).is_err());
    }

    assert!(
        provider_parameters(
            &p,
            &json!({ "model": "generic-image-v1", "capability": "speech" }),
            &stop
        )
        .is_err()
    );

    let mut oa = Profile::new(Driver::Openai, "oa".into());
    oa.name = "OpenAI".into();
    oa.base_url = "https://api.example.invalid/v1".into();
    oa.model = "img-1".into();
    assert!(
        provider_quote(&oa, &json!({ "model": "img-1" }), &stop)
            .unwrap()
            .is_none()
    );

    let mut tampered = p.clone();
    tampered.plugin.as_mut().unwrap().source.push(' ');
    assert!(provider_quote(&tampered, &json!({ "model": "generic-image-v1" }), &stop).is_err());

    let mut disabled = p;
    disabled.enabled = false;
    assert!(provider_quote(&disabled, &json!({ "model": "generic-image-v1" }), &stop).is_err());
    assert!(
        provider_parameters(&disabled, &json!({ "model": "generic-image-v1" }), &stop).is_err()
    );
}

#[test]
fn plugin_models_probe_and_full_image_video_audio_flows() {
    let guard = ReceiptsGuard::new("full-flows");
    let secret = "test-op-tok-alpha-9876";
    let key_file = write_secret_file(&guard.dir, "key.txt", secret);
    let post_count = Arc::new(AtomicUsize::new(0));
    let seen_posts = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
    let poll_hits = Arc::new(AtomicUsize::new(0));
    let admin_auth = Arc::new(Mutex::new(Option::<String>::None));
    let base_holder: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));

    let post_count_s = Arc::clone(&post_count);
    let seen_posts_s = Arc::clone(&seen_posts);
    let poll_hits_s = Arc::clone(&poll_hits);
    let admin_auth_s = Arc::clone(&admin_auth);
    let base_holder_s = Arc::clone(&base_holder);

    let (server_url, stop_srv) = mock_server(move |_, req| {
        let base = base_holder_s.lock().unwrap().clone();
        if req.method == "GET" && req.target == "/api/v1/models" {
            let auth = header_value(&req.headers, "authorization");
            assert!(matches!(
                auth,
                Some("Bearer test-op-tok-alpha-9876") | Some("Bearer temp-probe-key-42")
            ));
            let body = json!({
                "data": [
                    { "id": "cat-img", "modality": "image", "capabilities": ["image"] },
                    { "id": "cat-sfx", "modality": "audio", "capabilities": ["sound_effect"], "durations": [2, 5] }
                ]
            });
            return (
                200,
                "application/json",
                vec![],
                serde_json::to_vec(&body).unwrap(),
            );
        }
        if req.method == "GET" && req.target == "/admin/asset.png" {
            *admin_auth_s.lock().unwrap() =
                header_value(&req.headers, "authorization").map(str::to_owned);
            return (200, "image/png", vec![], b"NO_AUTH_ASSET".to_vec());
        }
        if req.method == "GET" && req.target == "/api/v1/assets/video.mp4" {
            assert_eq!(
                header_value(&req.headers, "authorization"),
                Some("Bearer test-op-tok-alpha-9876")
            );
            return (200, "video/mp4", vec![], b"PLUGIN_VIDEO_BYTES".to_vec());
        }
        if req.method == "POST" {
            post_count_s.fetch_add(1, Ordering::SeqCst);
            let val: Value = serde_json::from_slice(&req.body).unwrap();
            seen_posts_s.lock().unwrap().push((req.target.clone(), val));
            return match req.target.as_str() {
                "/api/v1/images/edits" => {
                    let b64 = STANDARD.encode(b"INPAINT_PNG");
                    let body = json!({
                        "status": "succeeded",
                        "b64_json": format!("data:image/png;base64,{b64}")
                    });
                    (
                        200,
                        "application/json",
                        vec![],
                        serde_json::to_vec(&body).unwrap(),
                    )
                }
                "/api/v1/videos/generations" => {
                    let body = json!({ "id": "vid_01", "status": "queued" });
                    (
                        200,
                        "application/json",
                        vec![],
                        serde_json::to_vec(&body).unwrap(),
                    )
                }
                "/api/v1/audio/speech" => {
                    (200, "audio/mpeg", vec![], b"PLUGIN_SPEECH_MP3".to_vec())
                }
                "/api/v1/audio/sound-effects" => {
                    let b64 = STANDARD.encode(b"PLUGIN_SFX_WAV");
                    let body = json!({
                        "status": "succeeded",
                        "audio_base64": format!("data:audio/wav;base64,{b64}")
                    });
                    (
                        200,
                        "application/json",
                        vec![],
                        serde_json::to_vec(&body).unwrap(),
                    )
                }
                "/api/v1/audio/music" => {
                    let body = json!({ "id": "mus_01", "status": "queued" });
                    (
                        200,
                        "application/json",
                        vec![],
                        serde_json::to_vec(&body).unwrap(),
                    )
                }
                other => panic!("unexpected POST {other}"),
            };
        }
        if req.method == "GET" && req.target == "/api/v1/tasks/vid_01" {
            let n = poll_hits_s.fetch_add(1, Ordering::SeqCst);
            let body = if n == 0 {
                json!({ "task_id": "vid_01", "status": "processing", "progress": 55 })
            } else {
                json!({
                    "task_id": "vid_01",
                    "status": "succeeded",
                    "video_url": format!("{base}/api/v1/assets/video.mp4")
                })
            };
            return (
                200,
                "application/json",
                vec![],
                serde_json::to_vec(&body).unwrap(),
            );
        }
        if req.method == "GET" && req.target == "/api/v1/tasks/mus_01" {
            let body = json!({
                "task_id": "mus_01",
                "status": "succeeded",
                "audio_url": format!("{base}/admin/asset.png")
            });
            return (
                200,
                "application/json",
                vec![],
                serde_json::to_vec(&body).unwrap(),
            );
        }
        (
            404,
            "application/json",
            vec![],
            br#"{"error":"nope"}"#.to_vec(),
        )
    });
    *base_holder.lock().unwrap() = server_url.clone();

    let api_base = format!("{server_url}/api/v1");
    let p = setup_example_profile("plug-flow", &api_base, Some(key_file));
    let stop = AtomicBool::new(false);

    // Explicit operator model probe with stored key and temporary key (GET only).
    let discovered = plugin_models(&p, None, &stop).unwrap();
    assert_eq!(discovered.len(), 2);
    assert_eq!(discovered[0].id, "cat-img");
    assert_eq!(discovered[1].id, "cat-sfx");
    let temp_discovered = plugin_models(&p, Some("temp-probe-key-42"), &stop).unwrap();
    assert_eq!(temp_discovered.len(), 2);
    let probed = probe_catalog(&p, None).unwrap();
    assert_eq!(probed.status, 200);
    assert_eq!(probed.models.len(), 2);
    assert_eq!(post_count.load(Ordering::SeqCst), 0);

    // Image inpaint with host-side placeholder substitution.
    let img = generate_with(
        &p,
        Input {
            capability: Capability::Inpaint,
            prompt: "fill sky".into(),
            dimensions: None,
            seconds: None,
            seed: None,
            images: vec![b"RAW_IMG_BYTES".to_vec()],
            mask: Some(b"RAW_MASK_BYTES".to_vec()),
        },
        None,
        &stop,
        &|_| {},
    )
    .unwrap();
    assert_eq!(img, b"INPAINT_PNG");

    // Video first_last_frame async POST -> poll with progress -> prefix download.
    let progress_seen = Arc::new(Mutex::new(Vec::<Option<u8>>::new()));
    let prog_cb = Arc::clone(&progress_seen);
    let vid = generate_with(
        &p,
        Input {
            capability: Capability::FirstLastFrame,
            prompt: "slow pan".into(),
            dimensions: None,
            seconds: Some(5),
            seed: None,
            images: vec![b"FRAME_0".to_vec()],
            mask: None,
        },
        Some(&RequestExtras {
            model_override: Some("generic-video-v1".into()),
            aspect_ratio: Some("16:9".into()),
            resolution: Some("1080p".into()),
            generate_audio: Some(true),
            last_frame: Some(b"FRAME_1".to_vec()),
            idempotency_key: Some("idem-vid-01".into()),
            ..RequestExtras::default()
        }),
        &stop,
        &move |ev| prog_cb.lock().unwrap().push(ev.percent),
    )
    .unwrap();
    assert_eq!(vid, b"PLUGIN_VIDEO_BYTES");
    assert!(progress_seen.lock().unwrap().contains(&Some(55)));

    let raw_receipt = fs::read_to_string(&guard.path).unwrap();
    assert!(!raw_receipt.contains(secret));
    assert!(!raw_receipt.contains("slow pan"));
    assert!(!raw_receipt.contains("http://"));
    assert_eq!(
        ReceiptStore::load(&guard.path)
            .get("plug-flow", "vid_01")
            .unwrap()
            .status,
        ReceiptStatus::Succeeded
    );

    // Plugin Speech (binary), SoundEffect (inline audio base64), Music (poll + URL).
    let speech = generate_audio(
        &p,
        AudioRequest {
            capability: Capability::Speech,
            model: Some("generic-speech-v1".into()),
            prompt: "hello from paida".into(),
            voice: Some("bright_narrator".into()),
            seconds: None,
            idempotency_key: Some("idem-sp-1".into()),
        },
        &stop,
        &|_| {},
    )
    .unwrap();
    assert_eq!(speech, b"PLUGIN_SPEECH_MP3");

    let sfx = generate_audio(
        &p,
        AudioRequest {
            capability: Capability::SoundEffect,
            model: Some("generic-sfx-v1".into()),
            prompt: "door click".into(),
            voice: None,
            seconds: Some(5),
            idempotency_key: Some("idem-sfx-1".into()),
        },
        &stop,
        &|_| {},
    )
    .unwrap();
    assert_eq!(sfx, b"PLUGIN_SFX_WAV");

    let music = generate_audio(
        &p,
        AudioRequest {
            capability: Capability::Music,
            model: Some("generic-music-v1".into()),
            prompt: "ambient synth".into(),
            voice: None,
            seconds: Some(30),
            idempotency_key: Some("idem-mus-1".into()),
        },
        &stop,
        &|_| {},
    )
    .unwrap();
    assert_eq!(music, b"NO_AUTH_ASSET");
    // Same-origin download outside /api/v1 MUST NOT receive credentials.
    assert_eq!(*admin_auth.lock().unwrap(), None);

    let posts = seen_posts.lock().unwrap();
    assert_eq!(
        posts[0].1["images"][0],
        format!(
            "data:image/png;base64,{}",
            STANDARD.encode(b"RAW_IMG_BYTES")
        )
    );
    assert_eq!(
        posts[0].1["mask"],
        format!(
            "data:image/png;base64,{}",
            STANDARD.encode(b"RAW_MASK_BYTES")
        )
    );
    assert_eq!(
        posts[1].1["first_frame"],
        format!("data:image/png;base64,{}", STANDARD.encode(b"FRAME_0"))
    );
    assert_eq!(
        posts[1].1["last_frame"],
        format!("data:image/png;base64,{}", STANDARD.encode(b"FRAME_1"))
    );
    assert_eq!(posts[2].1["input"], "hello from paida");
    assert_eq!(posts[2].1["voice"], "bright_narrator");
    assert_eq!(posts[3].1["seconds"], 5);
    assert_eq!(posts[4].1["seconds"], 30);

    stop_srv.store(true, Ordering::Release);
}

#[test]
fn openai_standard_speech_and_audio_validation() {
    let _guard = ReceiptsGuard::new("openai-speech");
    let seen = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
    let seen_s = Arc::clone(&seen);
    let (url, stop_srv) = mock_server(move |_, req| {
        let body: Value = serde_json::from_slice(&req.body).unwrap();
        seen_s.lock().unwrap().push((req.target.clone(), body));
        (200, "audio/mpeg", vec![], b"ID3_FAKE_SPEECH".to_vec())
    });

    let mut oa = Profile::new(Driver::Openai, "oa-tts".into());
    oa.name = "OpenAI Speech".into();
    oa.base_url = format!("{url}/v1");
    oa.model = "tts-1".into();
    oa.capabilities = vec![Capability::Speech];
    let mut entry = ModelEntry::new("tts-1".into(), ModelModality::Audio);
    entry.voices = vec!["alloy".into(), "nova".into()];
    oa.models = vec![entry];

    let stop = AtomicBool::new(false);
    let audio = generate_audio(
        &oa,
        AudioRequest {
            capability: Capability::Speech,
            model: Some("tts-1".into()),
            prompt: "Read this line".into(),
            voice: Some("nova".into()),
            seconds: None,
            idempotency_key: Some("oa-sp-1".into()),
        },
        &stop,
        &|_| {},
    )
    .unwrap();
    assert_eq!(audio, b"ID3_FAKE_SPEECH");

    let mut oa_bare = oa.clone();
    oa_bare.base_url = url.clone();
    let _ = generate_audio(
        &oa_bare,
        AudioRequest {
            capability: Capability::Speech,
            model: Some("tts-1".into()),
            prompt: "Second".into(),
            voice: None,
            seconds: None,
            idempotency_key: Some("oa-sp-2".into()),
        },
        &stop,
        &|_| {},
    )
    .unwrap();

    let calls = seen.lock().unwrap();
    assert_eq!(calls[0].0, "/v1/audio/speech");
    assert_eq!(
        calls[0].1,
        json!({ "model": "tts-1", "input": "Read this line", "voice": "nova" })
    );
    assert_eq!(calls[1].0, "/audio/speech");
    assert_eq!(calls[1].1["voice"], "alloy");

    assert!(
        validate_audio_request(
            &oa,
            &AudioRequest {
                capability: Capability::Image,
                model: None,
                prompt: "hi".into(),
                voice: None,
                seconds: None,
                idempotency_key: None,
            }
        )
        .is_err()
    );

    let mut oa_music = oa.clone();
    oa_music.capabilities = vec![Capability::Music];
    oa_music.models.clear();
    assert!(
        validate_audio_request(
            &oa_music,
            &AudioRequest {
                capability: Capability::Music,
                model: None,
                prompt: "beat".into(),
                voice: None,
                seconds: Some(10),
                idempotency_key: None,
            }
        )
        .is_err()
    );
    assert!(
        validate_audio_request(
            &oa,
            &AudioRequest {
                capability: Capability::Speech,
                model: Some("tts-1".into()),
                prompt: "hi".into(),
                voice: Some("unlisted".into()),
                seconds: None,
                idempotency_key: None,
            }
        )
        .is_err()
    );
    assert!(
        validate_audio_request(
            &oa,
            &AudioRequest {
                capability: Capability::Speech,
                model: Some("tts-1".into()),
                prompt: "hi".into(),
                voice: Some("alloy".into()),
                seconds: Some(5),
                idempotency_key: None,
            }
        )
        .is_err()
    );

    let stopped = AtomicBool::new(true);
    let err = generate_audio(
        &oa,
        AudioRequest {
            capability: Capability::Speech,
            model: Some("tts-1".into()),
            prompt: "hi".into(),
            voice: Some("alloy".into()),
            seconds: None,
            idempotency_key: None,
        },
        &stopped,
        &|_| {},
    )
    .unwrap_err();
    assert_eq!(err.code, "cancelled");

    let mut tela = Profile::new(Driver::Tela, "tela-a".into());
    tela.name = "Tela".into();
    tela.capabilities = vec![Capability::Speech];
    assert!(
        validate_audio_request(
            &tela,
            &AudioRequest {
                capability: Capability::Speech,
                model: None,
                prompt: "hi".into(),
                voice: None,
                seconds: None,
                idempotency_key: None,
            }
        )
        .is_err()
    );

    let mut p_ok = install_plugin(EXAMPLE_JS.to_owned(), "plug-audio-val".into()).unwrap();
    p_ok.base_url = url.clone();
    assert!(
        validate_audio_request(
            &p_ok,
            &AudioRequest {
                capability: Capability::SoundEffect,
                model: Some("generic-sfx-v1".into()),
                prompt: "boom".into(),
                voice: None,
                seconds: Some(3),
                idempotency_key: None,
            }
        )
        .is_err()
    );
    assert!(
        validate_audio_request(
            &p_ok,
            &AudioRequest {
                capability: Capability::Speech,
                model: Some("generic-speech-v1".into()),
                prompt: "hi".into(),
                voice: Some("neutral_warm".into()),
                seconds: Some(5),
                idempotency_key: None,
            }
        )
        .is_err()
    );

    stop_srv.store(true, Ordering::Release);
}
