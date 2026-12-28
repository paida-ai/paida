//! Studio 12.11 ComfyUI, Custom HTTP, Plugin, and OpenAI adapter checks.
use super::{
    fixtures::*,
    support::{ReceiptsGuard, mock_server},
};
use paida_generation::{
    AnchorStrength, Capability::*, Driver, Encoding, HttpMapping, MotionGuidance, Profile,
    RequestExtras, WorkflowPreset, generate_with, install_plugin, resolve_plan,
    validate_inputs_with,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

fn anchored_comfy_preset() -> WorkflowPreset {
    let mut p = multi();
    p.slots = serde_json::from_value(json!([
        {"kind":"image","target":"90.image","required":false,"optional_inputs":["6.ref_images.ref_image_0"]},
        {"kind":"image","target":"19.image","required":false,"optional_inputs":["6.ref_images.ref_image_1"]},
        {"kind":"first","target":"41.image","required":false,"optional_inputs":["6.first_frame"]},
        {"kind":"last","target":"42.image","required":false,"optional_inputs":["6.last_frame"]},
        {"kind":"video","target":"18.video","required":false,"optional_inputs":["6.ref_videos.ref_video_0"]},
        {"kind":"audio","target":"11.audio","required":false,"optional_inputs":["6.ref_audios.ref_audio_0"]}
    ]))
    .unwrap();
    let wf = p.workflow.as_mut().unwrap();
    wf.graph["41"] = json!({"class_type":"LoadImage","inputs":{"image":"first.png"}});
    wf.graph["42"] = json!({"class_type":"LoadImage","inputs":{"image":"last.png"}});
    wf.graph["43"] = json!({"class_type":"CLIPTextEncode","inputs":{"text":"old neg"}});
    wf.graph["6"]["inputs"]["first_frame"] = json!(["41", 0]);
    wf.graph["6"]["inputs"]["last_frame"] = json!(["42", 0]);
    wf.graph["8"]["inputs"]["negative"] = json!(["43", 0]);
    wf.bindings
        .insert("negative_prompt".into(), vec!["43.text".into()]);
    p
}

#[test]
fn comfyui_negative_prompt_and_optional_anchored_reference_slots() {
    let _receipts = ReceiptsGuard::new("comfy-1211-anchored-neg");
    let wf = anchored_comfy_preset();
    wf.validate().unwrap();
    let p = profile(wf);
    let spec = p.creation_spec("h3", ReferenceToVideo, 0).unwrap().unwrap();
    assert!(spec.supports_anchored_reference);
    assert!(spec.supports_negative_prompt);
    assert!(!spec.supports_anchor_strength);
    assert!(!spec.supports_motion_guidance);
    assert!(!spec.cfg_active);

    // Reject unsupported non-default controls explicitly (never silently drop).
    assert!(
        resolve_plan(
            &p,
            ReferenceToVideo,
            1,
            None,
            None,
            &RequestExtras {
                first_frame: Some(png()),
                anchor_strength: Some(AnchorStrength::Balanced),
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(
        resolve_plan(
            &p,
            ReferenceToVideo,
            1,
            None,
            None,
            &RequestExtras {
                videos: vec![mp4(24, 2, false)],
                motion_guidance: Some(MotionGuidance::Balanced),
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(
        resolve_plan(
            &p,
            ReferenceToVideo,
            1,
            None,
            None,
            &RequestExtras {
                last_frame: Some(png()),
                ..Default::default()
            }
        )
        .is_err()
    );

    // Reject inverted optionality (Last required while First optional) and swapped prompt/negative ports.
    let mut bad_order = anchored_comfy_preset();
    bad_order.slots[3].required = true;
    bad_order.slots[3].optional_inputs.clear();
    assert!(bad_order.validate().is_err());

    let mut bad_role = anchored_comfy_preset();
    bad_role
        .workflow
        .as_mut()
        .unwrap()
        .bindings
        .insert("negative_prompt".into(), vec!["4.value".into()]);
    assert!(bad_role.validate().is_err());

    // Strict anchor + Full motion + negative_prompt succeed on anchored ComfyUI workflow.
    let submitted = Arc::new(Mutex::new(Vec::<Value>::new()));
    let log = submitted.clone();
    let uploads = Arc::new(Mutex::new(0usize));
    let count = uploads.clone();
    let (addr, halt) = mock_server(move |_, req| match (req.method.as_str(), req.target.as_str()) {
        ("POST", "/upload/image") => {
            let mut n = count.lock().unwrap();
            let id = *n;
            *n += 1;
            let body = String::from_utf8_lossy(&req.body);
            let ext = if body.contains(".mp4") {
                "mp4"
            } else if body.contains(".wav") {
                "wav"
            } else {
                "png"
            };
            (
                200,
                "application/json",
                vec![],
                json!({"name": format!("a-{id}.{ext}"), "subfolder": "inputs", "type": "input"})
                    .to_string()
                    .into_bytes(),
            )
        }
        ("POST", "/prompt") => {
            let body: Value = serde_json::from_slice(&req.body).unwrap();
            log.lock().unwrap().push(body["prompt"].clone());
            (
                200,
                "application/json",
                vec![],
                json!({"prompt_id": "job-1"}).to_string().into_bytes(),
            )
        }
        ("GET", "/history/job-1") => (
            200,
            "application/json",
            vec![],
            json!({
                "job-1": {
                    "status": {"completed": true},
                    "outputs": {"99": {"gifs": [{"filename": "out.mp4", "subfolder": "", "type": "output"}]}}
                }
            })
            .to_string()
            .into_bytes(),
        ),
        ("GET", t) if t.starts_with("/view?") => (200, "video/mp4", vec![], mp4(24, 2, false)),
        _ => (404, "text/plain", vec![], vec![]),
    });
    let mut p = p;
    p.base_url = addr;

    let mut input = plain_input(ReferenceToVideo);
    input.images = vec![png()];
    let with_anchors = RequestExtras {
        first_frame: Some(png()),
        last_frame: Some(png()),
        negative_prompt: Some("subtitles, text".into()),
        anchor_strength: Some(AnchorStrength::Strict),
        motion_guidance: Some(MotionGuidance::Full),
        videos: vec![mp4(24, 2, false)],
        ..Default::default()
    };
    generate_with(&p, input, Some(&with_anchors), &AtomicBool::new(false), &|_| {}).unwrap();
    let g1 = submitted.lock().unwrap().pop().unwrap();
    assert_eq!(g1["43"]["inputs"]["text"], "subtitles, text");
    assert!(g1["41"]["inputs"]["image"].as_str().unwrap().ends_with(".png"));
    assert!(g1["42"]["inputs"]["image"].as_str().unwrap().ends_with(".png"));
    assert!(g1["90"]["inputs"]["image"].as_str().unwrap().ends_with(".png"));
    assert!(g1.get("19").is_none());

    // Without anchors or negative_prompt: optional anchor loaders are stripped and negative text becomes "".
    let mut input2 = plain_input(ReferenceToVideo);
    input2.images = vec![png()];
    generate_with(&p, input2, None, &AtomicBool::new(false), &|_| {}).unwrap();
    let g2 = submitted.lock().unwrap().pop().unwrap();
    assert_eq!(g2["43"]["inputs"]["text"], "");
    assert!(g2.get("41").is_none());
    assert!(g2.get("42").is_none());
    assert!(g2["6"]["inputs"].get("first_frame").is_none());
    assert!(g2["6"]["inputs"].get("last_frame").is_none());

    // Workflow WITHOUT negative_prompt or First slot must reject both explicitly.
    let plain = profile(multi());
    let plain_spec = plain.creation_spec("h3", ReferenceToVideo, 1).unwrap().unwrap();
    assert!(!plain_spec.supports_negative_prompt);
    assert!(!plain_spec.supports_anchored_reference);
    assert!(
        resolve_plan(
            &plain,
            ReferenceToVideo,
            1,
            None,
            None,
            &RequestExtras {
                negative_prompt: Some("subtitles".into()),
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(
        resolve_plan(
            &plain,
            ReferenceToVideo,
            1,
            None,
            None,
            &RequestExtras {
                first_frame: Some(png()),
                ..Default::default()
            }
        )
        .is_err()
    );

    // Custom scalar editing still cannot target negative ports.
    let graph = &anchored_comfy_preset().workflow.unwrap().graph;
    assert!(!paida_generation::flow::editable_scalar_target(
        graph,
        "43.text"
    ));

    halt.store(true, Ordering::Release);
}

#[test]
fn custom_template_and_plugin_support_negative_prompt_and_reject_unsupported() {
    let _receipts = ReceiptsGuard::new("custom-plugin-1211");
    let captured = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
    let log = captured.clone();
    let (addr, halt) = mock_server(move |_, req| {
        log.lock().unwrap().push(req.body.clone());
        (
            200,
            "application/json",
            vec![],
            json!({"data": [{"b64_json": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png())}]})
                .to_string()
                .into_bytes(),
        )
    });

    // 1. Custom HTTP binding {{negative_prompt}} in JSON and Multipart modes.
    let mut custom_p = Profile::new(Driver::Custom, "custom-neg".into());
    custom_p.name = "Custom Neg".into();
    custom_p.base_url = addr.clone();
    custom_p.model = "m1".into();
    custom_p.capabilities = vec![Image];
    let mut map = HttpMapping::simple("/gen");
    map.body = json!({
        "model": "{{model}}",
        "prompt": "{{prompt}}",
        "negative_prompt": "{{negative_prompt}}"
    });
    map.encoding = Encoding::Json;
    custom_p.http = Some(map);

    generate_with(
        &custom_p,
        plain_input(Image),
        Some(&RequestExtras {
            negative_prompt: Some("watermark, text".into()),
            ..Default::default()
        }),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    let json_body: Value = serde_json::from_slice(&captured.lock().unwrap().pop().unwrap()).unwrap();
    assert_eq!(json_body["negative_prompt"], "watermark, text");

    // Empty negative_prompt renders "" cleanly.
    generate_with(&custom_p, plain_input(Image), None, &AtomicBool::new(false), &|_| {}).unwrap();
    let empty_body: Value = serde_json::from_slice(&captured.lock().unwrap().pop().unwrap()).unwrap();
    assert_eq!(empty_body["negative_prompt"], "");

    // Multipart also binds {{negative_prompt}}.
    custom_p.http.as_mut().unwrap().encoding = Encoding::Multipart;
    generate_with(
        &custom_p,
        plain_input(Image),
        Some(&RequestExtras {
            negative_prompt: Some("no captions".into()),
            ..Default::default()
        }),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    let mp_raw = String::from_utf8_lossy(&captured.lock().unwrap().pop().unwrap()).into_owned();
    assert!(mp_raw.contains("name=\"negative_prompt\""));
    assert!(mp_raw.contains("no captions"));

    // Custom HTTP without {{negative_prompt}} rejects negative_prompt in preflight.
    custom_p.http.as_mut().unwrap().encoding = Encoding::Json;
    custom_p.http.as_mut().unwrap().body = json!({"model": "{{model}}", "prompt": "{{prompt}}"});
    assert!(
        validate_inputs_with(
            &custom_p,
            Image,
            "sun",
            0,
            None,
            None,
            Some(&RequestExtras {
                negative_prompt: Some("watermark".into()),
                ..Default::default()
            }),
        )
        .is_err()
    );

    // 2. Plugin forwards negative_prompt into submit payload and omits when unset.
    let js = r#"
globalThis.paida = {
  apiVersion: 1,
  id: "neg-plugin",
  name: "NegPlugin",
  version: "1.0.0",
  models: [{ id: "p-img", modality: "image", capabilities: ["image"] }],
  modelsRequest: function () { return { method: "GET", path: "models" }; },
  parseModels: function () { return []; },
  parameters: function () { return { model: "p-img", modality: "image", capabilities: ["image"], max_input_images: 0 }; },
  estimate: function () { return { unit: "USD", amount: 0, detail: "test" }; },
  submit: function (input) {
    return {
      method: "POST",
      path: "submit",
      body: { prompt: input.prompt, neg: input.negative_prompt || null }
    };
  },
  poll: function (input) { return { method: "GET", path: "poll/" + input.taskId }; },
  parse: function (input) {
    return { state: "succeeded", base64: input.data.data[0].b64_json };
  }
};
"#;
    let mut plugin_p = install_plugin(js.into(), "neg-plugin".into()).unwrap();
    plugin_p.base_url = addr;
    plugin_p.poll_ms = 50;
    plugin_p.timeout_seconds = 5;
    generate_with(
        &plugin_p,
        plain_input(Image),
        Some(&RequestExtras {
            negative_prompt: Some("captions".into()),
            ..Default::default()
        }),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    let plug_body: Value = serde_json::from_slice(&captured.lock().unwrap().pop().unwrap()).unwrap();
    assert_eq!(plug_body["neg"], "captions");

    generate_with(&plugin_p, plain_input(Image), None, &AtomicBool::new(false), &|_| {}).unwrap();
    let plug_empty: Value = serde_json::from_slice(&captured.lock().unwrap().pop().unwrap()).unwrap();
    assert!(plug_empty["neg"].is_null());

    // 3. OpenAI driver rejects unsupported negative_prompt / first_frame / motion_guidance.
    let mut oai = Profile::new(Driver::Openai, "oai".into());
    oai.name = "OAI".into();
    oai.base_url = "https://example.invalid".into();
    oai.model = "m".into();
    oai.capabilities = vec![Image, Video, ReferenceToVideo];
    assert!(
        validate_inputs_with(
            &oai,
            Image,
            "sun",
            0,
            None,
            None,
            Some(&RequestExtras {
                negative_prompt: Some("text".into()),
                ..Default::default()
            })
        )
        .is_err()
    );
    assert!(
        validate_inputs_with(
            &oai,
            ReferenceToVideo,
            "sun",
            1,
            None,
            None,
            Some(&RequestExtras {
                first_frame: Some(png()),
                ..Default::default()
            })
        )
        .is_err()
    );
    assert!(
        validate_inputs_with(
            &oai,
            Video,
            "sun",
            0,
            None,
            None,
            Some(&RequestExtras {
                motion_guidance: Some(MotionGuidance::Balanced),
                ..Default::default()
            })
        )
        .is_err()
    );

    halt.store(true, Ordering::Release);
}
