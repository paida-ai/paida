//! End-to-end tests for truthful metadata-only image/video planning, parameter
//! propagation, strict model/combo validation, masked edits, legacy compatibility,
//! idempotency binding, leakage prevention, and MCP/permission regressions.
#[path = "media_plan/loopback.rs"]
mod loopback;
#[path = "media_plan/support.rs"]
mod support;

use base64::{Engine, engine::general_purpose::STANDARD};
use paida_core::{
    Session,
    canvas::Kind,
    generation::{
        AudioControl, Capability, Catalogue, Driver, ModelEntry, ModelModality, PluginSource,
        Profile, Settings, Workflow, idempotency_key, idempotency_key_with_extras, install_plugin,
    },
};
use paida_service::{
    Access, Operation, Permission, catalogue,
    dispatch::Request,
    host::{self, Reply},
    operations::Generate,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use support::*;

#[test]
fn plugin_planner_quotes_propagates_pins_refs_and_masks_end_to_end() {
    let env = IsolatedEnv::new("e2e");
    let mp4 = Arc::new(synth_mp4(&env.base, "clip.mp4"));
    let out_png = Arc::new(solid_png([12, 180, 90, 255]));
    let posts = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
    let post_hits = Arc::new(AtomicUsize::new(0));
    let url_holder = Arc::new(Mutex::new(String::new()));

    let mp4_s = mp4.clone();
    let png_s = out_png.clone();
    let posts_s = posts.clone();
    let hits_s = post_hits.clone();
    let url_s = url_holder.clone();

    let server = spawn_mock(move |method, target, body| {
        if method == "POST" {
            hits_s.fetch_add(1, Ordering::SeqCst);
            let json_body: Value = serde_json::from_slice(body).unwrap();
            posts_s.lock().unwrap().push((target.to_owned(), json_body));
            return match target {
                "/api/v1/images/generations" | "/api/v1/images/edits" => {
                    let b64 = STANDARD.encode(png_s.as_slice());
                    let resp = json!({
                        "status": "succeeded",
                        "b64_json": format!("data:image/png;base64,{b64}")
                    });
                    (200, "application/json", serde_json::to_vec(&resp).unwrap())
                }
                "/api/v1/videos/generations" => {
                    let resp = json!({ "id": "vid_e2e_1", "status": "queued" });
                    (200, "application/json", serde_json::to_vec(&resp).unwrap())
                }
                other => panic!("unexpected POST {other}"),
            };
        }
        if method == "GET" && target == "/api/v1/tasks/vid_e2e_1" {
            let base = url_s.lock().unwrap().clone();
            let resp = json!({
                "task_id": "vid_e2e_1",
                "status": "succeeded",
                "video_url": format!("{base}/api/v1/assets/out.mp4")
            });
            return (200, "application/json", serde_json::to_vec(&resp).unwrap());
        }
        if method == "GET" && target == "/api/v1/assets/out.mp4" {
            return (200, "video/mp4", mp4_s.as_ref().clone());
        }
        (404, "application/json", br#"{}"#.to_vec())
    });
    *url_holder.lock().unwrap() = server.url.clone();

    let proj = env.base.join("proj");
    let mut s = Session::open(proj).unwrap();
    let p = plugin_profile("plug-e2e", &server.url);
    let mut defaults = BTreeMap::new();
    for cap in [
        Capability::Image,
        Capability::Edit,
        Capability::Inpaint,
        Capability::Panorama,
        Capability::Video,
        Capability::ImageToVideo,
    ] {
        defaults.insert(cap, "plug-e2e".into());
    }
    s.services = Catalogue::new(Settings {
        version: 1,
        services: vec![p.clone()],
        defaults,
    })
    .unwrap();

    let img_node = s.create(Kind::Image, [0., 0.], "图", "").unwrap();
    let vid_node = s.create(Kind::Video, [300., 0.], "视频", "").unwrap();
    let red_png = solid_png([220, 20, 20, 255]);
    let blue_png = solid_png([20, 20, 220, 255]);
    let ref_a = import_png(&mut s, &red_png);
    let ref_b = import_png(&mut s, &blue_png);

    // 1. Image generation plan: whitespace normalized, truthful quote, zero HTTP hits, no leaks.
    let secret_prompt = "PRIVATE_PLAN_PROMPT_ALPHA";
    let img_plan = call(
        &mut s,
        gen_access(),
        "generation_plan",
        json!({
            "node_id": img_node,
            "prompt": secret_prompt,
            "aspect_ratio": " 16:9 ",
            "resolution": " 2K "
        }),
    )
    .unwrap();
    assert_eq!(post_hits.load(Ordering::SeqCst), 0);
    assert_eq!(img_plan["model"], "generic-image-v1");
    assert_eq!(img_plan["aspect_ratio"], "16:9");
    assert_eq!(img_plan["resolution"], "2K");
    assert!(img_plan["seconds"].is_null());
    assert!(img_plan["generate_audio"].is_null());
    assert_eq!(img_plan["estimate"]["amount"], 0.06);
    assert_eq!(img_plan["estimate"]["unit"], "USD");
    assert_eq!(img_plan["estimate"]["detail"], "1x 2K image");
    assert!(img_plan["charge"].as_str().unwrap().contains("仅供参考"));
    assert_no_leaks(&img_plan, &p, &server.url, secret_prompt, &env.base);

    // Execute image_generate and verify HTTP body matches normalized planned tuple.
    let img_task = call(
        &mut s,
        gen_access(),
        "image_generate",
        json!({
            "node_id": img_node,
            "prompt": "sunlit room",
            "aspect_ratio": " 16:9 ",
            "resolution": " 2K ",
            "confirm": true
        }),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    let img_done = wait_task(&mut s, img_task);
    assert_eq!(img_done["status"], "completed", "{img_done}");
    assert_eq!(img_done["model_id"], "generic-image-v1");
    let img_got = call(
        &mut s,
        Access::default(),
        "node_get",
        json!({"node_id": img_node}),
    )
    .unwrap();
    assert_eq!(img_got["generation"]["model"], "generic-image-v1");
    {
        let log = posts.lock().unwrap();
        assert_eq!(log[0].0, "/api/v1/images/generations");
        assert_eq!(log[0].1["model"], "generic-image-v1");
        assert_eq!(log[0].1["aspect_ratio"], "16:9");
        assert_eq!(log[0].1["resolution"], "2K");
    }

    // 2. Edit with explicit reference order [ref_b, ref_a]: order pinned end-to-end.
    let edit_node = s.create(Kind::Image, [600., 0.], "改图", "").unwrap();
    let edit_plan = call(
        &mut s,
        gen_access(),
        "generation_plan",
        json!({
            "node_id": edit_node,
            "prompt": "combine refs",
            "reference_ids": [ref_b, ref_a],
            "aspect_ratio": "16:9",
            "resolution": "1K"
        }),
    )
    .unwrap();
    assert_eq!(edit_plan["capability"], "edit");
    assert_eq!(edit_plan["reference_ids"], json!([ref_b, ref_a]));
    assert_eq!(edit_plan["estimate"]["amount"], 0.03);
    assert_eq!(post_hits.load(Ordering::SeqCst), 1);

    let edit_task = call(
        &mut s,
        gen_access(),
        "image_generate",
        json!({
            "node_id": edit_node,
            "prompt": "combine refs",
            "reference_ids": [ref_b, ref_a],
            "aspect_ratio": "16:9",
            "resolution": "1K",
            "confirm": true
        }),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    assert_eq!(wait_task(&mut s, edit_task)["status"], "completed");
    let edit_got = call(
        &mut s,
        Access::default(),
        "node_get",
        json!({"node_id": edit_node}),
    )
    .unwrap();
    assert_eq!(edit_got["generation"]["references"], json!([ref_b, ref_a]));
    {
        let log = posts.lock().unwrap();
        assert_eq!(log[1].0, "/api/v1/images/edits");
        let decode_first_pixel = |url: &Value, name: &str| -> [u8; 4] {
            let raw_b64 = url
                .as_str()
                .and_then(|s| s.strip_prefix("data:image/png;base64,"))
                .expect("expected PNG data URL");
            let bytes = STANDARD.decode(raw_b64).expect("valid base64 PNG");
            let path = env.base.join(name);
            std::fs::write(&path, bytes).unwrap();
            paida_core::imagery::load(&path).unwrap().get_pixel(0, 0).0
        };
        assert_eq!(
            decode_first_pixel(&log[1].1["images"][0], "sent-0.png"),
            [20, 20, 220, 255]
        );
        assert_eq!(
            decode_first_pixel(&log[1].1["images"][1], "sent-1.png"),
            [220, 20, 20, 255]
        );
    }

    // 3. Video plan & submit with toggle audio + combo propagation.
    let vid_plan_on = call(
        &mut s,
        gen_access(),
        "generation_plan",
        json!({
            "node_id": vid_node,
            "prompt": "ocean wave",
            "model": "generic-video-v1",
            "seconds": 5,
            "resolution": "1080p",
            "aspect_ratio": "16:9",
            "generate_audio": true
        }),
    )
    .unwrap();
    assert_eq!(vid_plan_on["model"], "generic-video-v1");
    assert_eq!(vid_plan_on["seconds"], 5);
    assert_eq!(vid_plan_on["resolution"], "1080p");
    assert_eq!(vid_plan_on["aspect_ratio"], "16:9");
    assert_eq!(vid_plan_on["generate_audio"], true);
    assert_eq!(vid_plan_on["estimate"]["amount"], 0.7);
    assert_eq!(vid_plan_on["estimate"]["detail"], "5s 1080p + audio");

    let vid_plan_off = call(
        &mut s,
        gen_access(),
        "generation_plan",
        json!({
            "node_id": vid_node,
            "prompt": "ocean wave",
            "model": "generic-video-v1",
            "seconds": 5,
            "resolution": "1080p",
            "aspect_ratio": "16:9",
            "generate_audio": false
        }),
    )
    .unwrap();
    assert_eq!(vid_plan_off["estimate"]["amount"], 0.6);
    assert_eq!(vid_plan_off["estimate"]["detail"], "5s 1080p");

    let vid_task = call(
        &mut s,
        gen_access(),
        "video_generate",
        json!({
            "node_id": vid_node,
            "prompt": "ocean wave",
            "model": "generic-video-v1",
            "seconds": 5,
            "resolution": "1080p",
            "aspect_ratio": "16:9",
            "generate_audio": true,
            "confirm": true
        }),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    let vid_done = wait_task(&mut s, vid_task);
    assert_eq!(vid_done["status"], "completed", "{vid_done}");
    assert_eq!(vid_done["model_id"], "generic-video-v1");
    let vid_got = call(
        &mut s,
        Access::default(),
        "node_get",
        json!({"node_id": vid_node}),
    )
    .unwrap();
    assert_eq!(
        vid_got["takes"][0]["generation"]["model"],
        "generic-video-v1"
    );
    {
        let log = posts.lock().unwrap();
        assert_eq!(log[2].0, "/api/v1/videos/generations");
        assert_eq!(log[2].1["model"], "generic-video-v1");
        assert_eq!(log[2].1["seconds"], 5);
        assert_eq!(log[2].1["resolution"], "1080p");
        assert_eq!(log[2].1["aspect_ratio"], "16:9");
        assert_eq!(log[2].1["generate_audio"], true);
    }

    // 4. Masked edits: inpaint & panorama plans quote exact model; real inpaint submits resolved model.
    let inpaint_plan = call(
        &mut s,
        gen_access(),
        "generation_plan",
        json!({
            "node_id": img_node,
            "capability": "inpaint",
            "prompt": "PRIVATE_MASK_PROMPT",
        }),
    )
    .unwrap();
    assert_eq!(inpaint_plan["model"], "generic-image-v1");
    assert_eq!(inpaint_plan["estimate"]["amount"], 0.03);
    assert!(inpaint_plan["charge"].as_str().unwrap().contains("蒙版"));
    assert_no_leaks(
        &inpaint_plan,
        &p,
        &server.url,
        "PRIVATE_MASK_PROMPT",
        &env.base,
    );

    let pano_plan = call(
        &mut s,
        gen_access(),
        "generation_plan",
        json!({
            "node_id": img_node,
            "capability": "panorama",
            "prompt": "",
        }),
    )
    .unwrap();
    assert_eq!(pano_plan["model"], "generic-image-v1");
    assert_eq!(pano_plan["estimate"]["amount"], 0.03);

    // Reject extra parameters and wrong model on masked plans.
    for bad in [
        json!({"node_id": img_node, "capability": "inpaint", "prompt": "x", "model": "generic-video-v1"}),
        json!({"node_id": img_node, "capability": "inpaint", "prompt": "x", "aspect_ratio": "16:9"}),
        json!({"node_id": img_node, "capability": "inpaint", "prompt": "x", "resolution": "2K"}),
        json!({"node_id": img_node, "capability": "inpaint", "prompt": "x", "generate_audio": true}),
    ] {
        assert!(call(&mut s, gen_access(), "generation_plan", bad).is_err());
    }

    let inpaint_task = call(
        &mut s,
        gen_access(),
        "image_retouch",
        json!({
            "node_id": img_node,
            "mode": "inpaint",
            "prompt": "fix corner",
            "strokes": [{"points": [[0.2, 0.2], [0.4, 0.4]], "diameter": 0.2}],
            "confirm": true
        }),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    let inpaint_done = wait_task(&mut s, inpaint_task);
    assert_eq!(inpaint_done["status"], "completed", "{inpaint_done}");
    assert_eq!(inpaint_done["model_id"], "generic-image-v1");
    let retouched_node = inpaint_done["node_id"].as_u64().unwrap();
    let retouched = call(
        &mut s,
        Access::default(),
        "node_get",
        json!({"node_id": retouched_node}),
    )
    .unwrap();
    assert_eq!(retouched["generation"]["model"], "generic-image-v1");
    assert_eq!(posts.lock().unwrap()[3].1["model"], "generic-image-v1");
    assert!(posts.lock().unwrap()[3].1["mask"].is_string());
}

#[test]
fn invalid_combos_mixed_services_and_profile_defaults_rejected_before_submit() {
    let env = IsolatedEnv::new("reject");
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_s = hits.clone();
    let server = spawn_mock(move |_, _, _| {
        hits_s.fetch_add(1, Ordering::SeqCst);
        (
            500,
            "application/json",
            br#"{"error":"must not hit"}"#.to_vec(),
        )
    });

    let mut mixed = plugin_profile("mixed", &server.url);
    mixed.seconds = Some(10); // Profile default is 10s, which is illegal with 1080p!
    let mut chat_m = ModelEntry::new("chat-1".into(), ModelModality::Text);
    chat_m.capabilities = vec![Capability::Chat];
    let mut img_a = ModelEntry::new("img-a".into(), ModelModality::Image);
    img_a.capabilities = vec![Capability::Image, Capability::Edit];
    let mut img_b = ModelEntry::new("img-b".into(), ModelModality::Image);
    img_b.capabilities = vec![Capability::Image, Capability::Edit];
    let mut vid_no_toggle = ModelEntry::new("vid-plain".into(), ModelModality::Video);
    vid_no_toggle.capabilities = vec![Capability::Video];
    vid_no_toggle.audio_control = AudioControl::AlwaysOn;
    vid_no_toggle.durations = vec![5, 10];
    mixed.models.push(chat_m);
    mixed.models.push(img_a);
    mixed.models.push(img_b);
    mixed.models.push(vid_no_toggle);
    mixed.model = "chat-1".into(); // Mixed service defaults to chat modality!
    mixed.sync_capabilities_from_models();

    let proj = env.base.join("proj");
    let mut s = Session::open(proj).unwrap();
    s.services = Catalogue::new(Settings {
        version: 1,
        services: vec![mixed],
        defaults: BTreeMap::new(),
    })
    .unwrap();

    let img = s.create(Kind::Image, [0., 0.], "图", "").unwrap();
    let vid = s.create(Kind::Video, [300., 0.], "视频", "").unwrap();
    let ref_img = import_png(&mut s, &solid_png([9, 9, 9, 255]));

    // Default model is chat-1 -> image/video plan & submit MUST reject without explicit model.
    for (tool, args) in [
        ("generation_plan", json!({"node_id": img, "prompt": "hi"})),
        (
            "image_generate",
            json!({"node_id": img, "prompt": "hi", "confirm": true}),
        ),
        ("generation_plan", json!({"node_id": vid, "prompt": "hi"})),
        (
            "video_generate",
            json!({"node_id": vid, "prompt": "hi", "confirm": true}),
        ),
        (
            "generation_plan",
            json!({"node_id": img, "prompt": "hi", "model": "chat-1"}),
        ),
        (
            "generation_plan",
            json!({"node_id": img, "prompt": "hi", "model": "generic-speech-v1"}),
        ),
        (
            "generation_plan",
            json!({"node_id": img, "prompt": "hi", "model": "generic-video-v1"}),
        ),
        (
            "image_generate",
            json!({"node_id": img, "prompt": "hi", "model": "generic-image-v1", "aspect_ratio": "9:16", "resolution": "2K", "confirm": true}),
        ),
        (
            "image_generate",
            json!({"node_id": img, "prompt": "hi", "model": "generic-image-v1", "reference_ids": [ref_img], "aspect_ratio": "9:16", "resolution": "1K", "confirm": true}),
        ),
        (
            "generation_plan",
            json!({"node_id": img, "prompt": "hi", "model": "generic-image-v1", "aspect_ratio": "   "}),
        ),
        (
            "generation_plan",
            json!({"node_id": img, "prompt": "hi", "model": "generic-image-v1", "resolution": ""}),
        ),
        (
            "generation_plan",
            json!({"node_id": img, "prompt": "hi", "model": "generic-image-v1", "resolution": "1K\n2K"}),
        ),
        (
            "image_generate",
            json!({"node_id": img, "prompt": "hi", "model": "generic-image-v1", "generate_audio": true, "confirm": true}),
        ),
        (
            "video_generate",
            json!({"node_id": vid, "prompt": "hi", "model": "vid-plain", "seconds": 5, "generate_audio": false, "confirm": true}),
        ),
        (
            "video_generate",
            json!({"node_id": vid, "prompt": "hi", "model": "generic-video-v1", "seconds": 10, "resolution": "1080p", "aspect_ratio": "16:9", "confirm": true}),
        ),
        (
            "video_generate",
            json!({"node_id": vid, "prompt": "hi", "model": "generic-video-v1", "seconds": 5, "resolution": "1080p", "aspect_ratio": "1:1", "confirm": true}),
        ),
        (
            "video_generate",
            json!({"node_id": vid, "prompt": "hi", "model": "generic-video-v1", "resolution": "1080p", "confirm": true}),
        ),
    ] {
        let err = call(&mut s, gen_access(), tool, args).unwrap_err();
        assert!(!err.is_empty());
    }
    for bad_model in ["chat-1", "generic-speech-v1", "generic-video-v1"] {
        let err = call(
            &mut s,
            gen_access(),
            "generation_plan",
            json!({"node_id": img, "prompt": "hi", "model": bad_model}),
        )
        .unwrap_err();
        assert!(
            err.contains("服务未声明此模型或不支持该能力"),
            "{bad_model}: {err}"
        );
    }

    // Check explicit ambiguous default when profile.model is cleared with multiple image models.
    let mut ambig = s.services.profiles()[0].clone();
    ambig.model.clear();
    s.services = Catalogue::new(Settings {
        version: 1,
        services: vec![ambig],
        defaults: BTreeMap::new(),
    })
    .unwrap();
    let err = call(
        &mut s,
        gen_access(),
        "generation_plan",
        json!({"node_id": img, "prompt": "hi"}),
    )
    .unwrap_err();
    assert!(err.contains("多个"), "{err}");

    // Tampered plugin is rejected by Catalogue validation and provider_quote directly.
    let mut tampered = plugin_profile("tampered", &server.url);
    tampered.plugin.as_mut().unwrap().source.push(' ');
    let err = Catalogue::new(Settings {
        version: 1,
        services: vec![tampered.clone()],
        defaults: BTreeMap::new(),
    })
    .err()
    .expect("tampered plugin must fail validation");
    assert!(err.contains("SHA-256"), "{err}");
    assert!(
        paida_core::generation::provider_quote(
            &tampered,
            &json!({"model": "generic-image-v1", "capability": "image"}),
            &std::sync::atomic::AtomicBool::new(false),
        )
        .is_err()
    );

    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

#[test]
fn null_quote_legacy_profiles_comfyui_and_idempotency_compatibility() {
    let env = IsolatedEnv::new("legacy");
    let null_js = r#"globalThis.paida = {
      apiVersion: 1,
      id: "null-quote",
      name: "No Quote Provider",
      models: [{ id: "nq-img", modality: "image", capabilities: ["image"] }],
      modelsRequest: function() { return { path: "models", method: "GET" }; },
      parseModels: function() { return []; },
      parameters: function() { return { model: "nq-img" }; },
      estimate: function() { return null; },
      submit: function() { return { path: "images", method: "POST", body: { prompt: "x" } }; },
      poll: function(i) { return { path: "t/" + i.taskId, method: "GET" }; },
      parse: function() { return { state: "failed" }; }
    };"#;
    let mut nq = install_plugin(null_js.into(), "nq-svc".into()).unwrap();
    nq.base_url = "https://example.invalid/v1".into();

    let mut oa = Profile::new(Driver::Openai, "oa-v1".into());
    oa.name = "Legacy OpenAI".into();
    oa.base_url = "https://example.invalid/v1".into();
    oa.model = "legacy-img-v1".into();
    oa.capabilities = vec![Capability::Image];

    let mut comfy = Profile::new(Driver::Comfyui, "comfy-v1".into());
    comfy.name = "Local Comfy".into();
    comfy.base_url = "http://127.0.0.1:8188/api".into();
    comfy.capabilities = vec![Capability::Image];
    comfy.workflow = Some(
        Workflow::import(json!({
            "1": { "class_type": "CLIPTextEncode", "inputs": { "text": "{{prompt}}" } },
            "2": { "class_type": "SaveImage", "inputs": { "images": ["1", 0] } }
        }))
        .unwrap(),
    );

    let proj = env.base.join("proj");
    let mut s = Session::open(proj).unwrap();
    s.services = Catalogue::new(Settings {
        version: 1,
        services: vec![nq, oa, comfy],
        defaults: BTreeMap::new(),
    })
    .unwrap();
    let img = s.create(Kind::Image, [0., 0.], "图", "").unwrap();

    // Plugin returning null estimate emits explicit JSON null (never free).
    let nq_plan = call(
        &mut s,
        gen_access(),
        "generation_plan",
        json!({"node_id": img, "prompt": "hi", "service_id": "nq-svc"}),
    )
    .unwrap();
    assert_eq!(nq_plan["model"], "nq-img");
    assert!(nq_plan.get("estimate").is_some() && nq_plan["estimate"].is_null());
    assert_eq!(nq_plan["charge"], "由外部服务计费，拍嗒无法预估金额");

    // Legacy OpenAI single profile keeps model ID and null estimate.
    let oa_plan = call(
        &mut s,
        gen_access(),
        "generation_plan",
        json!({"node_id": img, "prompt": "hi", "service_id": "oa-v1"}),
    )
    .unwrap();
    assert_eq!(oa_plan["model"], "legacy-img-v1");
    assert!(oa_plan.get("estimate").is_some() && oa_plan["estimate"].is_null());
    assert_eq!(oa_plan["charge"], "由外部服务计费，拍嗒无法预估金额");

    // Legacy ComfyUI with empty profile.model emits model: null and estimate: null.
    let comfy_plan = call(
        &mut s,
        gen_access(),
        "generation_plan",
        json!({"node_id": img, "prompt": "hi", "service_id": "comfy-v1"}),
    )
    .unwrap();
    assert!(comfy_plan.get("model").is_some() && comfy_plan["model"].is_null());
    assert!(comfy_plan.get("estimate").is_some() && comfy_plan["estimate"].is_null());

    // Idempotency: legacy key matches extras=None; differing extras produce distinct keys.
    let base_k = idempotency_key(
        "svc",
        "m",
        Capability::Video,
        "p",
        None,
        Some(5),
        Some(1),
        &[],
    );
    let compat_k = idempotency_key_with_extras(
        "svc",
        "m",
        Capability::Video,
        "p",
        None,
        Some(5),
        Some(1),
        &[],
        None,
        None,
        None,
    );
    let k_1080 = idempotency_key_with_extras(
        "svc",
        "m",
        Capability::Video,
        "p",
        None,
        Some(5),
        Some(1),
        &[],
        Some("16:9"),
        Some("1080p"),
        Some(false),
    );
    let k_audio = idempotency_key_with_extras(
        "svc",
        "m",
        Capability::Video,
        "p",
        None,
        Some(5),
        Some(1),
        &[],
        Some("16:9"),
        Some("1080p"),
        Some(true),
    );
    assert_eq!(base_k, compat_k);
    assert_ne!(base_k, k_1080);
    assert_ne!(k_1080, k_audio);

    let src = PluginSource::new(EXAMPLE_JS.to_owned()).unwrap();
    assert!(!format!("{src:?}").contains("globalThis.paida"));
}

#[test]
fn concurrent_video_tasks_with_distinct_extras_do_not_collide() {
    let env = IsolatedEnv::new("concurrent");
    let mp4 = Arc::new(synth_mp4(&env.base, "c.mp4"));
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    let mp4_s = mp4.clone();
    let seen_s = seen.clone();
    let server = spawn_mock(move |method, target, body| {
        if method == "POST" && target == "/api/v1/videos/generations" {
            let v: Value = serde_json::from_slice(body).unwrap();
            seen_s.lock().unwrap().push(v);
            return (200, "video/mp4", mp4_s.as_ref().clone());
        }
        (404, "application/json", br#"{}"#.to_vec())
    });

    let mut s = Session::open(env.base.join("proj")).unwrap();
    s.services = Catalogue::new(Settings {
        version: 1,
        services: vec![plugin_profile("vid-c", &server.url)],
        defaults: BTreeMap::new(),
    })
    .unwrap();
    let vid = s.create(Kind::Video, [0., 0.], "视频", "").unwrap();
    let t1 = call(
        &mut s,
        gen_access(),
        "video_generate",
        json!({
            "node_id": vid, "prompt": "same prompt", "model": "generic-video-v1",
            "seconds": 5, "resolution": "720p", "aspect_ratio": "16:9",
            "generate_audio": false, "seed": 42, "confirm": true
        }),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    let t2 = call(
        &mut s,
        gen_access(),
        "video_generate",
        json!({
            "node_id": vid, "prompt": "same prompt", "model": "generic-video-v1",
            "seconds": 5, "resolution": "1080p", "aspect_ratio": "16:9",
            "generate_audio": true, "seed": 42, "confirm": true
        }),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    assert_ne!(t1, t2);
    let first = wait_task(&mut s, t1);
    let second = wait_task(&mut s, t2);
    assert_eq!(
        first["status"], "completed",
        "720p: {first}, 1080p: {second}"
    );
    assert_eq!(
        second["status"], "completed",
        "720p: {first}, 1080p: {second}"
    );
    assert_eq!(seen.lock().unwrap().len(), 2);
}

#[test]
fn mcp_schema_permissions_consent_and_operation_count_regression() {
    let all = catalogue(full_access());
    assert_eq!(all.len(), 87);
    for name in ["generation_plan", "image_generate", "video_generate"] {
        let spec = all.iter().find(|s| s.name == name).unwrap();
        assert_eq!(spec.permission, Permission::Generation);
        assert_eq!(spec.input_schema["additionalProperties"], false);
        let props = spec.input_schema["properties"].as_object().unwrap();
        for field in ["aspect_ratio", "resolution", "generate_audio"] {
            assert!(props.contains_key(field), "{name} missing {field}");
        }
        let req: Vec<&str> = spec.input_schema["required"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        for field in ["aspect_ratio", "resolution", "generate_audio"] {
            assert!(!req.contains(&field), "{name} must keep {field} optional");
        }
    }

    for write in [false, true] {
        for allow_generation in [false, true] {
            let access = Access {
                write,
                allow_generation,
                ..Default::default()
            };
            let allowed = write && allow_generation;
            let list = catalogue(access);
            for name in ["generation_plan", "image_generate", "video_generate"] {
                assert_eq!(list.iter().any(|s| s.name == name), allowed);
            }
            assert_eq!(
                Request::parse(access, "generation_plan", json!({"node_id": 1})).is_ok(),
                allowed
            );
            for name in ["image_generate", "video_generate"] {
                for confirm in [false, true] {
                    assert_eq!(
                        Request::parse(
                            access,
                            name,
                            json!({
                                "node_id": 1,
                                "prompt": "p",
                                "aspect_ratio": "16:9",
                                "resolution": "1080p",
                                "generate_audio": true,
                                "confirm": confirm
                            })
                        )
                        .is_ok(),
                        allowed && confirm
                    );
                    let typed = Generate {
                        if_input_fingerprint: None,
                        node_id: 1,
                        prompt: "p".into(),
                        service_id: None,
                        model: None,
                        reference_ids: None,
                        text_reference_ids: Vec::new(),
                        video_reference_ids: vec![],
                        audio_reference_ids: vec![],
                        video_mode: None,
                        size: None,
                        seconds: None,
                        aspect_ratio: Some("16:9".into()),
                        resolution: Some("1080p".into()),
                        generate_audio: Some(true),
                        seed: None,
                        confirm,
                        ..Default::default()
                    };
                    let op = if name == "video_generate" {
                        Operation::Generate(typed)
                    } else {
                        Operation::ImageGenerate(typed)
                    };
                    assert_eq!(
                        Request::checked(access, op, None).is_ok(),
                        allowed && confirm
                    );
                }
            }
        }
    }

    // Unknown/unsafe fields rejected.
    assert!(
        Request::parse(
            gen_access(),
            "generation_plan",
            json!({"node_id": 1, "api_key": SYNTHETIC_SECRET})
        )
        .is_err()
    );
    assert!(
        Request::parse(
            gen_access(),
            "video_generate",
            json!({"node_id": 1, "prompt": "p", "confirm": true, "host_path": "/tmp"})
        )
        .is_err()
    );

    // Host commit for generation_plan does not mark revised or queue a task.
    let env = IsolatedEnv::new("host-plan");
    let server = spawn_mock(|_, _, _| (500, "application/json", br#"{}"#.to_vec()));
    let mut s = Session::open(env.base.join("proj")).unwrap();
    s.services = Catalogue::new(Settings {
        version: 1,
        services: vec![plugin_profile("p-host", &server.url)],
        defaults: BTreeMap::new(),
    })
    .unwrap();
    let vid = s.create(Kind::Video, [0., 0.], "视频", "").unwrap();
    let req = Request::parse(
        gen_access(),
        "generation_plan",
        json!({"node_id": vid, "prompt": "p", "seconds": 5, "resolution": "720p", "generate_audio": true}),
    )
    .unwrap();
    let Reply::Applied { value, changes } = host::commit(&mut s, req).unwrap() else {
        panic!("unexpected reply");
    };
    assert!(changes.queued.is_none());
    assert!(!changes.revised);
    assert_eq!(value["estimate"]["amount"], 0.45);
}
