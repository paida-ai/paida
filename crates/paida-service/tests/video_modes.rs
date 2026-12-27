//! MCP/service integration tests for video modes: `first_last_frame` and `reference_to_video`.
#[allow(dead_code)]
#[path = "media_plan/support.rs"]
mod support;

use paida_core::{
    Session,
    canvas::Kind,
    generation::{Capability, Catalogue, Credential, Driver, Profile, Settings},
};
use paida_service::{Access, dispatch::Request, host};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use support::*;

fn open_with_tela_video_modes(env: &IsolatedEnv, base_url: &str) -> Session {
    let mut profile = Profile::new(Driver::Tela, "tela-vm".into());
    profile.name = "Tela Video Modes".into();
    profile.base_url = base_url.to_owned();
    profile.model = "singularity-v3".into();
    profile.capabilities = vec![
        Capability::Image,
        Capability::Edit,
        Capability::Video,
        Capability::ImageToVideo,
        Capability::FirstLastFrame,
        Capability::ReferenceToVideo,
    ];
    profile.poll_ms = 50;
    profile.credential = Some(Credential::Env(SECRET_ENV.into()));
    let defaults = profile
        .capabilities
        .iter()
        .map(|&c| (c, "tela-vm".into()))
        .collect();
    let mut session = Session::open(env.base.join("proj")).unwrap();
    session.services = Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults,
    })
    .unwrap();
    session
}

#[test]
fn planning_and_submission_describe_the_same_reference_mode_in_the_tool_schema() {
    let tools = paida_service::catalogue(gen_access());
    for name in ["generation_plan", "video_generate"] {
        let spec = tools.iter().find(|tool| tool.name == name).unwrap();
        let mode = &spec.input_schema["properties"]["video_mode"];
        let description = mode["description"].as_str().unwrap();
        assert!(description.contains("全能参考用 `reference`"));
        assert!(description.contains("首尾帧用 `first_last_frame`"));
    }
}

#[test]
fn first_last_frame_and_reference_to_video_plan_submit_and_persist_origin() {
    let env = IsolatedEnv::new("video-modes-happy");
    let mp4 = Arc::new(synth_mp4(&env.base, "clip.mp4"));
    let posts = Arc::new(Mutex::new(Vec::<(String, Value)>::new()));
    let (mp4_s, posts_s) = (mp4.clone(), posts.clone());
    let server = spawn_mock(move |method, target, body| {
        if method != "POST" {
            return (404, "application/json", br#"{}"#.to_vec());
        }
        let payload: Value = serde_json::from_slice(body).unwrap();
        posts_s.lock().unwrap().push((target.to_owned(), payload));
        (200, "video/mp4", mp4_s.as_ref().clone())
    });

    let mut s = open_with_tela_video_modes(&env, &server.url);
    let txt = s
        .create(Kind::Text, [0., 0.], "运镜", "Slow push-in across water.")
        .unwrap();
    let img_a = import_png(&mut s, &solid_png([210, 40, 36, 255]));
    let img_b = import_png(&mut s, &solid_png([30, 120, 210, 255]));
    let vid = s.create(Kind::Video, [420., 180.], "镜头", "").unwrap();
    s.link(txt, vid, true).unwrap();
    s.link(img_a, vid, true).unwrap();
    s.link(img_b, vid, true).unwrap();

    // 1. Preflight FirstLastFrame (no network POST).
    let fl_plan = call(
        &mut s,
        gen_access(),
        "generation_plan",
        json!({
            "node_id": vid,
            "prompt": "",
            "text_reference_ids": [txt],
            "reference_ids": [img_a, img_b],
            "video_mode": "first_last_frame",
            "seconds": 2
        }),
    )
    .unwrap();
    assert_eq!(fl_plan["capability"], "first_last_frame");
    assert_eq!(fl_plan["reference_ids"], json!([img_a, img_b]));
    assert_eq!(fl_plan["text_reference_ids"], json!([txt]));

    // 2. Preflight ReferenceToVideo with two images + @图片 mentions.
    let ref_plan = call(
        &mut s,
        gen_access(),
        "generation_plan",
        json!({
            "node_id": vid,
            "prompt": format!("Connect @图片[{img_b}] after @图片[{img_a}]"),
            "reference_ids": [img_a, img_b],
            "video_mode": "reference",
            "seconds": 2
        }),
    )
    .unwrap();
    assert_eq!(ref_plan["capability"], "reference_to_video");
    assert_eq!(ref_plan["reference_ids"], json!([img_a, img_b]));
    assert!(posts.lock().unwrap().is_empty());

    // 3. Execute FirstLastFrame -> sends first_frame + last_frame.
    let tid1 = call(
        &mut s,
        gen_access(),
        "video_generate",
        json!({
            "node_id": vid,
            "prompt": "",
            "text_reference_ids": [txt],
            "reference_ids": [img_a, img_b],
            "video_mode": "first_last_frame",
            "seconds": 2,
            "seed": 101,
            "confirm": true
        }),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    let done1 = wait_task(&mut s, tid1);
    assert_eq!(done1["status"], "completed", "{done1}");

    // 4. Execute swapped FirstLastFrame ([img_b, img_a]) -> swapped frames on wire.
    let tid2 = call(
        &mut s,
        gen_access(),
        "video_generate",
        json!({
            "node_id": vid,
            "prompt": "Reverse drift",
            "reference_ids": [img_b, img_a],
            "video_mode": "first_last_frame",
            "seconds": 2,
            "seed": 102,
            "confirm": true
        }),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    let done2 = wait_task(&mut s, tid2);
    assert_eq!(done2["status"], "completed", "{done2}");

    // 5. Execute ReferenceToVideo -> sends refs array and expanded <Picture 1>/<Picture 2>.
    let tid3 = call(
        &mut s,
        gen_access(),
        "video_generate",
        json!({
            "node_id": vid,
            "prompt": format!("From @图片[{img_a}] to @图片[{img_b}]"),
            "reference_ids": [img_a, img_b],
            "video_mode": "reference",
            "seconds": 2,
            "seed": 103,
            "confirm": true
        }),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    let done3 = wait_task(&mut s, tid3);
    assert_eq!(done3["status"], "completed", "{done3}");

    let log = posts.lock().unwrap();
    assert_eq!(log.len(), 3);
    assert_eq!(log[0].0, "/v1/videos");
    assert_eq!(log[0].1["prompt"], "Slow push-in across water.");
    let f0 = log[0].1["first_frame"].as_str().unwrap();
    let l0 = log[0].1["last_frame"].as_str().unwrap();
    assert!(f0.starts_with("data:image/png;base64,"));
    assert!(l0.starts_with("data:image/png;base64,"));
    assert_ne!(f0, l0);
    assert!(log[0].1.get("refs").is_none());

    // Swapped order sent l0 as first_frame and f0 as last_frame.
    assert_eq!(log[1].1["first_frame"].as_str().unwrap(), l0);
    assert_eq!(log[1].1["last_frame"].as_str().unwrap(), f0);

    // ReferenceToVideo sent refs array and expanded Tela mentions.
    assert_eq!(log[2].1["prompt"], "From <Picture 1> to <Picture 2>");
    let refs = log[2].1["refs"].as_array().unwrap();
    assert_eq!(refs.len(), 2);
    assert_eq!(refs[0].as_str().unwrap(), f0);
    assert_eq!(refs[1].as_str().unwrap(), l0);
    assert!(log[2].1.get("first_frame").is_none());
    assert!(log[2].1.get("last_frame").is_none());

    // Verify persisted take origins on node.
    let node = s.board.get(vid).unwrap();
    let clips: Vec<_> = node.roll.iter().collect();
    assert_eq!(clips.len(), 3);
    assert_eq!(
        clips[0].generation.as_ref().unwrap().capability,
        Capability::FirstLastFrame
    );
    assert_eq!(
        clips[0].generation.as_ref().unwrap().references,
        vec![img_a, img_b]
    );
    assert_eq!(
        clips[1].generation.as_ref().unwrap().references,
        vec![img_b, img_a]
    );
    assert_eq!(
        clips[2].generation.as_ref().unwrap().capability,
        Capability::ReferenceToVideo
    );
}

#[test]
fn video_modes_enforce_validation_permissions_confirmation_and_revision() {
    let env = IsolatedEnv::new("video-modes-guards");
    let posts = Arc::new(Mutex::new(Vec::<String>::new()));
    let posts_s = posts.clone();
    let server = spawn_mock(move |_, target, _| {
        posts_s.lock().unwrap().push(target.to_owned());
        (
            500,
            "application/json",
            br#"{"error":"must not run"}"#.to_vec(),
        )
    });

    let mut s = open_with_tela_video_modes(&env, &server.url);
    let img_a = import_png(&mut s, &solid_png([10, 20, 30, 255]));
    let img_b = import_png(&mut s, &solid_png([40, 50, 60, 255]));
    let img_c = import_png(&mut s, &solid_png([70, 80, 90, 255]));
    let vid = s.create(Kind::Video, [360., 120.], "镜头", "").unwrap();
    let img_node = s.create(Kind::Image, [360., 320.], "图", "").unwrap();
    for src in [img_a, img_b, img_c] {
        s.link(src, vid, true).unwrap();
    }

    // 0 images in first_last_frame rejected.
    let err0 = call(
        &mut s,
        gen_access(),
        "generation_plan",
        json!({"node_id": vid, "prompt": "x", "reference_ids": [], "video_mode": "first_last_frame"}),
    )
    .unwrap_err();
    assert!(err0.contains("首帧"), "{err0}");

    // 3 images in first_last_frame rejected.
    let err3 = call(
        &mut s,
        gen_access(),
        "generation_plan",
        json!({"node_id": vid, "prompt": "x", "reference_ids": [img_a, img_b, img_c], "video_mode": "first_last_frame"}),
    )
    .unwrap_err();
    assert!(err3.contains("2 张"), "{err3}");

    // video_mode on image node rejected.
    let err_img = call(
        &mut s,
        gen_access(),
        "image_generate",
        json!({"node_id": img_node, "prompt": "x", "video_mode": "first_last_frame", "confirm": true}),
    )
    .unwrap_err();
    assert!(err_img.contains("视频节点"), "{err_img}");

    // Unconfirmed video_generate rejected.
    let err_confirm = call(
        &mut s,
        gen_access(),
        "video_generate",
        json!({"node_id": vid, "prompt": "x", "reference_ids": [img_a, img_b], "video_mode": "first_last_frame", "confirm": false}),
    )
    .unwrap_err();
    assert!(err_confirm.contains("确认"), "{err_confirm}");

    // Read-only access rejected.
    let ro = Access::default();
    assert!(
        call(
            &mut s,
            ro,
            "video_generate",
            json!({"node_id": vid, "prompt": "x", "reference_ids": [img_a, img_b], "video_mode": "first_last_frame", "confirm": true}),
        )
        .is_err()
    );

    // Stale if_revision rejected.
    let stale_rev = s.revision.saturating_sub(1);
    let req = Request::parse(
        gen_access(),
        "video_generate",
        json!({
            "node_id": vid,
            "prompt": "x",
            "reference_ids": [img_a, img_b],
            "video_mode": "first_last_frame",
            "if_revision": stale_rev,
            "confirm": true
        }),
    )
    .unwrap();
    let err_rev = host::commit(&mut s, req).unwrap_err();
    assert!(
        err_rev.contains("变化") || err_rev.contains("版本"),
        "{err_rev}"
    );
    assert!(posts.lock().unwrap().is_empty());
}
