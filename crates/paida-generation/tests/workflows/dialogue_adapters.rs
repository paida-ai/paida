//! Studio 12.12 ComfyUI, Custom HTTP, Plugin, OpenAI, and legacy Tela
//! dialogue performance mode gating and passthrough tests.
use super::{
    dialogue::tela_profile,
    fixtures::*,
    support::{ReceiptsGuard, mock_server},
};
use paida_generation::{
    AudioControl, Capability::*, Driver, Encoding, HttpMapping, LipSyncWindow, PerformanceMode,
    Profile, RequestExtras, SlotKind, Workflow, WorkflowPreset, generate_with, install_plugin,
    provider_parameters, resolve_plan, validate_inputs_with,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

fn toggle_comfy_preset() -> WorkflowPreset {
    let mut p = multi();
    p.audio = AudioControl::Toggle;
    p.parameters.push(
        serde_json::from_value(json!({
            "key": "generate_audio",
            "label": "视频声音",
            "placement": "common",
            "default": true
        }))
        .unwrap(),
    );
    let wf = p.workflow.as_mut().unwrap();
    wf.graph["103"] = json!({"class_type": "PrimitiveBoolean", "inputs": {"value": true}});
    wf.graph["8"]["inputs"]["generate_audio"] = json!(["103", 0]);
    wf.bindings
        .insert("generate_audio".into(), vec!["103.value".into()]);
    p
}

fn no_audio_ref_comfy_preset() -> WorkflowPreset {
    let mut p = multi();
    p.audio = AudioControl::Unsupported;
    p.slots.retain(|s| s.kind != SlotKind::Audio);
    let wf = p.workflow.as_mut().unwrap();
    wf.graph.as_object_mut().unwrap().remove("11");
    wf.graph["6"]["inputs"]
        .as_object_mut()
        .unwrap()
        .remove("ref_audios.ref_audio_0");
    wf.graph["99"]["inputs"]
        .as_object_mut()
        .unwrap()
        .remove("audio");
    p
}

#[test]
fn comfyui_performance_mode_gating_and_creation_spec() {
    // 1. Workflow with 1 optional Audio slot and audio=AlwaysOn (multi):
    // supports AmbientOnly, LipSync & VoiceGuide(1), never window, and rejects SilentListen.
    let p = profile(multi());
    let spec = p.creation_spec("h3", ReferenceToVideo, 1).unwrap().unwrap();
    assert!(spec.supports_lip_sync);
    assert!(!spec.supports_lip_sync_window);
    assert!(spec.supports_voice_guide);

    let ok_cases = [
        (PerformanceMode::AmbientOnly, vec![]),
        (PerformanceMode::LipSync, vec![wav()]),
        (PerformanceMode::VoiceGuide, vec![wav()]),
    ];
    for (mode, audios) in ok_cases {
        let plan = resolve_plan(
            &p,
            ReferenceToVideo,
            1,
            None,
            None,
            &RequestExtras {
                performance_mode: Some(mode),
                audios,
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(plan.performance_mode, Some(mode));
    }

    // Explicit rejections on ComfyUI AlwaysOn (SilentListen, window, missing audio, >slot count).
    let bad_cases = [
        RequestExtras {
            performance_mode: Some(PerformanceMode::SilentListen),
            ..Default::default()
        },
        RequestExtras {
            performance_mode: Some(PerformanceMode::LipSync),
            lip_sync_window: Some(LipSyncWindow {
                start_ms: 100,
                end_ms: 900,
            }),
            audios: vec![wav()],
            ..Default::default()
        },
        RequestExtras {
            performance_mode: Some(PerformanceMode::LipSync),
            ..Default::default()
        },
        RequestExtras {
            performance_mode: Some(PerformanceMode::VoiceGuide),
            audios: vec![wav(), wav()],
            ..Default::default()
        },
        RequestExtras {
            performance_mode: Some(PerformanceMode::VoiceGuide),
            ..Default::default()
        },
        RequestExtras {
            performance_mode: Some(PerformanceMode::SilentListen),
            audios: vec![wav()],
            ..Default::default()
        },
        RequestExtras {
            performance_mode: Some(PerformanceMode::SilentListen),
            generate_audio: Some(true),
            ..Default::default()
        },
    ];
    for extra in &bad_cases {
        assert!(
            resolve_plan(&p, ReferenceToVideo, 1, None, None, extra).is_err(),
            "expected ComfyUI reject for {extra:?}"
        );
    }

    // 2. Toggleable ComfyUI workflow auto-mutes generate_audio for SilentListen and rejects audio/true.
    let toggle_p = profile(toggle_comfy_preset());
    let muted_plan = resolve_plan(
        &toggle_p,
        ReferenceToVideo,
        1,
        None,
        None,
        &RequestExtras {
            performance_mode: Some(PerformanceMode::SilentListen),
            ..Default::default()
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(muted_plan.performance_mode, Some(PerformanceMode::SilentListen));
    assert_eq!(muted_plan.generate_audio, Some(false));
    assert!(
        resolve_plan(
            &toggle_p,
            ReferenceToVideo,
            1,
            None,
            None,
            &RequestExtras {
                performance_mode: Some(PerformanceMode::SilentListen),
                generate_audio: Some(true),
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(
        resolve_plan(
            &toggle_p,
            ReferenceToVideo,
            1,
            None,
            None,
            &RequestExtras {
                performance_mode: Some(PerformanceMode::SilentListen),
                audios: vec![wav()],
                ..Default::default()
            }
        )
        .is_err()
    );

    // 3. Muted (Unsupported) and Unknown-audio workflows without SlotKind::Audio allow
    // SilentListen/AmbientOnly (with generate_audio != Some(true)) and reject LipSync/VoiceGuide.
    let no_aud = profile(no_audio_ref_comfy_preset());
    let no_aud_spec = no_aud
        .creation_spec("h3", ReferenceToVideo, 1)
        .unwrap()
        .unwrap();
    assert!(!no_aud_spec.supports_lip_sync);
    assert!(!no_aud_spec.supports_lip_sync_window);
    assert!(!no_aud_spec.supports_voice_guide);
    for mode in [PerformanceMode::SilentListen, PerformanceMode::AmbientOnly] {
        let plan = resolve_plan(
            &no_aud,
            ReferenceToVideo,
            1,
            None,
            None,
            &RequestExtras {
                performance_mode: Some(mode),
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_ne!(plan.generate_audio, Some(true));
    }
    for mode in [PerformanceMode::LipSync, PerformanceMode::VoiceGuide] {
        assert!(
            resolve_plan(
                &no_aud,
                ReferenceToVideo,
                1,
                None,
                None,
                &RequestExtras {
                    performance_mode: Some(mode),
                    ..Default::default()
                }
            )
            .is_err()
        );
    }

    let unknown_aud = profile(anchors());
    let unknown_plan = resolve_plan(
        &unknown_aud,
        FirstLastFrame,
        2,
        None,
        None,
        &RequestExtras {
            performance_mode: Some(PerformanceMode::SilentListen),
            ..Default::default()
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(unknown_plan.generate_audio, None);
    assert_eq!(
        unknown_plan.performance_mode,
        Some(PerformanceMode::SilentListen)
    );

    // 4. Legacy ComfyUI workflow rejects LipSync/VoiceGuide, allows 0-audio SilentListen.
    let mut legacy = Profile::new(Driver::Comfyui, "legacy-comfy".into());
    legacy.name = "Legacy Comfy".into();
    legacy.base_url = "http://127.0.0.1:8188".into();
    legacy.capabilities = vec![Video];
    legacy.workflow = Some(Workflow {
        graph: json!({
            "1": {"class_type": "CLIPTextEncode", "inputs": {"text": "{{prompt}}"}},
            "2": {"class_type": "SaveVideo", "inputs": {"video": ["1", 0]}}
        }),
        output_node: Some("2".into()),
        bindings: Default::default(),
    });
    assert!(
        validate_inputs_with(
            &legacy,
            Video,
            "rain street",
            0,
            None,
            None,
            Some(&RequestExtras {
                performance_mode: Some(PerformanceMode::SilentListen),
                ..Default::default()
            })
        )
        .is_ok()
    );
    assert!(
        validate_inputs_with(
            &legacy,
            Video,
            "rain street",
            0,
            None,
            None,
            Some(&RequestExtras {
                performance_mode: Some(PerformanceMode::LipSync),
                ..Default::default()
            })
        )
        .is_err()
    );
    // Legacy ComfyUI with AudioControl::AlwaysOn rejects SilentListen.
    let mut legacy_on = legacy.clone();
    let mut m_on = paida_generation::ModelEntry::new("v".into(), paida_generation::ModelModality::Video);
    m_on.capabilities = vec![Video];
    m_on.audio_control = AudioControl::AlwaysOn;
    legacy_on.models.push(m_on);
    assert!(
        validate_inputs_with(
            &legacy_on,
            Video,
            "rain street",
            0,
            None,
            None,
            Some(&RequestExtras {
                performance_mode: Some(PerformanceMode::SilentListen),
                ..Default::default()
            })
        )
        .is_err()
    );
}

#[test]
fn custom_plugin_and_openai_performance_mode_gating_and_passthrough() {
    let _receipts = ReceiptsGuard::new("adapters-1212-dialogue");
    let captured = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
    let log = captured.clone();
    let (addr, halt) = mock_server(move |_, req| {
        log.lock().unwrap().push(req.body.clone());
        (200, "video/mp4", vec![], mp4(24, 2, false))
    });

    // 1. Custom HTTP with {{performance_mode}} in JSON and Multipart.
    let mut custom_p = Profile::new(Driver::Custom, "custom-dialogue".into());
    custom_p.name = "Custom Dialogue".into();
    custom_p.base_url = addr.clone();
    custom_p.model = "v1".into();
    custom_p.capabilities = vec![Video];
    let mut map = HttpMapping::simple("/gen");
    map.body = json!({
        "model": "{{model}}",
        "prompt": "{{prompt}}",
        "performance_mode": "{{performance_mode}}"
    });
    map.encoding = Encoding::Json;
    custom_p.http = Some(map);

    generate_with(
        &custom_p,
        plain_input(Video),
        Some(&RequestExtras {
            performance_mode: Some(PerformanceMode::SilentListen),
            ..Default::default()
        }),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    let json_body: Value = serde_json::from_slice(&captured.lock().unwrap().pop().unwrap()).unwrap();
    assert_eq!(json_body["performance_mode"], "silent_listen");

    generate_with(
        &custom_p,
        plain_input(Video),
        None,
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    let default_body: Value =
        serde_json::from_slice(&captured.lock().unwrap().pop().unwrap()).unwrap();
    assert_eq!(default_body["performance_mode"], "auto");

    custom_p.http.as_mut().unwrap().encoding = Encoding::Multipart;
    generate_with(
        &custom_p,
        plain_input(Video),
        Some(&RequestExtras {
            performance_mode: Some(PerformanceMode::AmbientOnly),
            ..Default::default()
        }),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    let mp_raw = String::from_utf8_lossy(&captured.lock().unwrap().pop().unwrap()).into_owned();
    assert!(mp_raw.contains("name=\"performance_mode\""));
    assert!(mp_raw.contains("ambient_only"));

    // Custom HTTP with AudioControl::AlwaysOn rejects SilentListen even when {{performance_mode}} is bound.
    let mut custom_on = custom_p.clone();
    let mut cm_on = paida_generation::ModelEntry::new("v1".into(), paida_generation::ModelModality::Video);
    cm_on.capabilities = vec![Video];
    cm_on.audio_control = AudioControl::AlwaysOn;
    custom_on.models.push(cm_on);
    assert!(
        validate_inputs_with(
            &custom_on,
            Video,
            "rain",
            0,
            None,
            None,
            Some(&RequestExtras {
                performance_mode: Some(PerformanceMode::SilentListen),
                ..Default::default()
            })
        )
        .is_err()
    );

    // Custom HTTP rejects LipSync/VoiceGuide and rejects SilentListen if {{performance_mode}} is unbound.
    for mode in [PerformanceMode::LipSync, PerformanceMode::VoiceGuide] {
        assert!(
            validate_inputs_with(
                &custom_p,
                Video,
                "rain",
                0,
                None,
                None,
                Some(&RequestExtras {
                    performance_mode: Some(mode),
                    ..Default::default()
                })
            )
            .is_err()
        );
    }
    custom_p.http.as_mut().unwrap().encoding = Encoding::Json;
    custom_p.http.as_mut().unwrap().body = json!({"model": "{{model}}", "prompt": "{{prompt}}"});
    assert!(
        validate_inputs_with(
            &custom_p,
            Video,
            "rain",
            0,
            None,
            None,
            Some(&RequestExtras {
                performance_mode: Some(PerformanceMode::SilentListen),
                ..Default::default()
            })
        )
        .is_err()
    );

    // 2. Plugin passthrough & explicit capability gating.
    let plain_js = r#"
globalThis.paida = {
  apiVersion: 1,
  id: "dialogue-plugin",
  name: "DialoguePlugin",
  version: "1.0.0",
  models: [{ id: "p-vid", modality: "video", capabilities: ["video"], audio_control: "toggle" }],
  modelsRequest: function () { return { method: "GET", path: "models" }; },
  parseModels: function () { return []; },
  parameters: function () { return { model: "p-vid", modality: "video", capabilities: ["video"], max_input_images: 0 }; },
  estimate: function () { return { unit: "USD", amount: 0, detail: "test" }; },
  submit: function (input) {
    return {
      method: "POST",
      path: "submit",
      body: {
        prompt: input.prompt,
        generate_audio: input.generate_audio === undefined ? null : input.generate_audio,
        performance_mode: input.performance_mode || null,
        lip_sync_window: input.lip_sync_window || null
      }
    };
  },
  poll: function (input) { return { method: "GET", path: "poll/" + input.taskId }; },
  parse: function () { return { state: "failed" }; }
};
"#;
    let mut plugin_p = install_plugin(plain_js.into(), "dialogue-plugin".into()).unwrap();
    plugin_p.base_url = addr.clone();
    plugin_p.poll_ms = 50;
    plugin_p.timeout_seconds = 5;

    generate_with(
        &plugin_p,
        plain_input(Video),
        None,
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    let p_auto: Value = serde_json::from_slice(&captured.lock().unwrap().pop().unwrap()).unwrap();
    assert!(p_auto["performance_mode"].is_null());

    generate_with(
        &plugin_p,
        plain_input(Video),
        Some(&RequestExtras {
            performance_mode: Some(PerformanceMode::SilentListen),
            ..Default::default()
        }),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    let p_listen: Value = serde_json::from_slice(&captured.lock().unwrap().pop().unwrap()).unwrap();
    assert_eq!(p_listen["performance_mode"], "silent_listen");
    // Toggle-capable plugin automatically receives generate_audio: false under SilentListen when unset.
    assert_eq!(p_listen["generate_audio"], json!(false));

    // When plugin explicitly declares supports_audio_toggle: false, SilentListen omits generate_audio.
    let no_toggle_js = plain_js.replace(
        "max_input_images: 0 };",
        "max_input_images: 0, supports_audio_toggle: false };",
    );
    let mut no_toggle_plugin = install_plugin(no_toggle_js, "dialogue-plugin-notoggle".into()).unwrap();
    no_toggle_plugin.base_url = addr.clone();
    no_toggle_plugin.poll_ms = 50;
    no_toggle_plugin.timeout_seconds = 5;
    generate_with(
        &no_toggle_plugin,
        plain_input(Video),
        Some(&RequestExtras {
            performance_mode: Some(PerformanceMode::SilentListen),
            ..Default::default()
        }),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    let p_no_toggle: Value =
        serde_json::from_slice(&captured.lock().unwrap().pop().unwrap()).unwrap();
    assert_eq!(p_no_toggle["performance_mode"], "silent_listen");
    assert!(p_no_toggle["generate_audio"].is_null());

    for mode in [PerformanceMode::LipSync, PerformanceMode::VoiceGuide] {
        assert!(
            validate_inputs_with(
                &plugin_p,
                Video,
                "rain",
                0,
                None,
                None,
                Some(&RequestExtras {
                    performance_mode: Some(mode),
                    ..Default::default()
                })
            )
            .is_err()
        );
    }

    let stop = AtomicBool::new(false);
    assert!(
        provider_parameters(
            &plugin_p,
            &json!({"model": "p-vid", "capability": "video", "performance_mode": "silent_listen"}),
            &stop
        )
        .is_ok()
    );
    assert!(
        provider_parameters(
            &plugin_p,
            &json!({"model": "p-vid", "capability": "video", "performance_mode": "invalid_mode"}),
            &stop
        )
        .is_err()
    );

    // Plugin declaring LipSync + LipSyncWindow forwards both in standard JSON payload.
    let cap_js = plain_js.replace(
        "max_input_images: 0 };",
        "max_input_images: 0, supports_lip_sync: true, supports_lip_sync_window: true, supports_voice_guide: true };",
    );
    let mut cap_plugin = install_plugin(cap_js, "dialogue-plugin-cap".into()).unwrap();
    cap_plugin.base_url = addr;
    cap_plugin.poll_ms = 50;
    cap_plugin.timeout_seconds = 5;
    generate_with(
        &cap_plugin,
        plain_input(Video),
        Some(&RequestExtras {
            performance_mode: Some(PerformanceMode::LipSync),
            lip_sync_window: Some(LipSyncWindow {
                start_ms: 250,
                end_ms: 1500,
            }),
            ..Default::default()
        }),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    let p_lip: Value = serde_json::from_slice(&captured.lock().unwrap().pop().unwrap()).unwrap();
    assert_eq!(p_lip["performance_mode"], "lip_sync");
    assert_eq!(
        p_lip["lip_sync_window"],
        json!({ "start_ms": 250, "end_ms": 1500 })
    );

    // Even if a plugin advertises supports_lip_sync/supports_voice_guide, AudioControl::Unsupported rejects both.
    let mut muted_cap = cap_plugin.clone();
    muted_cap.models[0].audio_control = AudioControl::Unsupported;
    for mode in [PerformanceMode::LipSync, PerformanceMode::VoiceGuide] {
        assert!(
            validate_inputs_with(
                &muted_cap,
                Video,
                "rain",
                0,
                None,
                None,
                Some(&RequestExtras {
                    performance_mode: Some(mode),
                    ..Default::default()
                })
            )
            .is_err()
        );
    }

    // 3. OpenAI & legacy Tela (tela = None) explicitly reject all non-Auto dialogue modes.
    let mut oai = Profile::new(Driver::Openai, "oai-dialogue".into());
    oai.name = "OAI".into();
    oai.base_url = "https://example.invalid".into();
    oai.model = "m".into();
    oai.capabilities = vec![Video, ReferenceToVideo];
    for mode in [
        PerformanceMode::LipSync,
        PerformanceMode::VoiceGuide,
        PerformanceMode::SilentListen,
        PerformanceMode::AmbientOnly,
    ] {
        assert!(
            validate_inputs_with(
                &oai,
                Video,
                "rain",
                0,
                None,
                None,
                Some(&RequestExtras {
                    performance_mode: Some(mode),
                    ..Default::default()
                })
            )
            .is_err(),
            "OpenAI must reject {mode:?}"
        );
    }
    assert!(
        validate_inputs_with(
            &oai,
            Video,
            "rain",
            0,
            None,
            None,
            Some(&RequestExtras {
                performance_mode: Some(PerformanceMode::Auto),
                ..Default::default()
            })
        )
        .is_ok()
    );

    let mut legacy_tela = tela_profile();
    legacy_tela.models[0].tela = None;
    assert!(
        validate_inputs_with(
            &legacy_tela,
            Video,
            "rain",
            0,
            None,
            None,
            Some(&RequestExtras {
                performance_mode: Some(PerformanceMode::SilentListen),
                ..Default::default()
            })
        )
        .is_err()
    );

    halt.store(true, Ordering::Release);
}
