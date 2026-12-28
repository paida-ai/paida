//! Loopback Mock Tela wire protocol tests, end-to-end dialogue prepare/mix &
//! retake audio replacement flows, and Director `propose_generation` checks.
use super::{
    director_support::{IsolatedEnv as DirectorEnv, MockChat, MockPlan, chat_catalogue},
    gen_media_access, import_audio, import_video,
    media::{call, full_access, import_png, solid_png, spawn_mock, wait_task},
    synth_24fps_mp4, synth_wav, tela_profile, write_access,
};
use paida_core::{
    Session,
    canvas::ProjectKind,
    generation::{Catalogue, Settings},
};
use paida_service::{Access, dispatch::Request, host};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[test]
fn loopback_mock_tela_hard_rejects_audio_mode_and_object_audios_across_modes() {
    let env = DirectorEnv::new("tela-dialogue-wire");
    let root = env.base.join("drama-wire");
    let mut s = Session::create_project(&root, ProjectKind::Drama).unwrap();
    let returned_mp4 = synth_24fps_mp4(&env.base, "tela-out.mp4", "blue", Some(440), 1.0);
    let mp4_c = returned_mp4.clone();
    let wire_log: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let violations: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let log_c = wire_log.clone();
    let viol_c = violations.clone();

    let mock = spawn_mock(move |method, route, body| {
        if (method, route) != ("POST", "/v1/videos") {
            return (404, "application/json", b"{}".to_vec());
        }
        let parsed: Value = serde_json::from_slice(body).unwrap();
        if parsed.get("audio_mode").is_some() || parsed.get("dub").is_some() {
            viol_c.lock().unwrap().push("forbidden audio_mode or dub key".into());
            return (400, "application/json", br#"{"error":"audio_mode forbidden"}"#.to_vec());
        }
        if let Some(audios) = parsed.get("audios") {
            let Some(arr) = audios.as_array() else {
                viol_c.lock().unwrap().push("audios not array".into());
                return (400, "application/json", br#"{"error":"audios must be array"}"#.to_vec());
            };
            for item in arr {
                if !item
                    .as_str()
                    .is_some_and(|u| u.starts_with("data:audio/wav;base64,"))
                {
                    viol_c.lock().unwrap().push(format!("non-string audio entry: {item}"));
                    return (
                        400,
                        "application/json",
                        br#"{"error":"audios[] must be pure WAV data URI"}"#.to_vec(),
                    );
                }
            }
        }
        log_c.lock().unwrap().push(parsed);
        (200, "video/mp4", mp4_c.clone())
    });

    // Enable force_reference_audio=true to prove VoiceGuide with 2 audios is NOT clamped to 1.
    s.services = Catalogue::new(Settings {
        version: 1,
        services: vec![tela_profile(&mock.url, Some(2.0), true)],
        defaults: Default::default(),
    })
    .unwrap();

    let hero = import_png(&mut s, &solid_png([190, 95, 70, 255]));
    let caller = import_png(&mut s, &solid_png([60, 120, 200, 255]));
    let a1 = import_audio(&mut s, &synth_wav(&env.base, "v1.wav", 440, 1.0));
    let a2 = import_audio(&mut s, &synth_wav(&env.base, "v2.wav", 660, 1.0));
    call(
        &mut s,
        write_access(),
        "node_update",
        json!({
            "node_id": hero, "title": "主角甲", "asset_role": "character",
            "asset_card": {"subject_key": "char-a", "voice_node_id": a1, "voice_label": "清朗中音"}
        }),
    )
    .unwrap();
    call(
        &mut s,
        write_access(),
        "node_update",
        json!({
            "node_id": caller, "title": "来电乙", "asset_role": "character",
            "asset_card": {
                "subject_key": "char-b",
                "voice_node_id": a2,
                "voice_default_delivery": "phone_line"
            }
        }),
    )
    .unwrap();

    let video = call(
        &mut s,
        write_access(),
        "node_create",
        json!({"kind": "video", "position": [400, 0], "title": "通话测试", "inputs": [hero, a1, a2]}),
    )
    .unwrap()["node_id"]
        .as_u64()
        .unwrap();
    call(
        &mut s,
        write_access(),
        "dialogue_track_update",
        json!({
            "node_id": video,
            "on_camera_node_ids": [hero],
            "lines": [{
                "speaker_node_id": caller,
                "delivery": "phone_line",
                "text": "秘密画外电话台词绝不可进正向词",
                "start_ms": 200,
                "end_ms": 1600,
                "audio_node_id": a2
            }]
        }),
    )
    .unwrap();

    let run_shot = |s: &mut Session, extra: Value| -> Value {
        let mut plan_args = json!({
            "node_id": video,
            "prompt": format!("参考@图片[{hero}]办公室接听电话"),
            "reference_ids": [hero],
            "video_mode": "reference",
            "seconds": 2
        });
        for (k, v) in extra.as_object().unwrap() {
            plan_args[k] = v.clone();
        }
        let planned = call(s, gen_media_access(), "generation_plan", plan_args.clone()).unwrap();
        let fp = planned["input_fingerprint"].as_str().unwrap().to_owned();
        plan_args["if_input_fingerprint"] = json!(fp);
        plan_args["confirm"] = json!(true);
        let q = call(s, gen_media_access(), "video_generate", plan_args).unwrap();
        let done = wait_task(s, q["task_id"].as_u64().unwrap());
        assert_eq!(done["status"], "completed", "{done}");
        planned
    };

    run_shot(
        &mut s,
        json!({"audio_reference_ids": [a1], "generate_audio": true, "performance_mode": "lip_sync"}),
    );
    run_shot(
        &mut s,
        json!({
            "audio_reference_ids": [a1], "generate_audio": true,
            "performance_mode": "lip_sync", "lip_sync_window": {"start_ms": 400, "end_ms": 1800}
        }),
    );
    run_shot(
        &mut s,
        json!({"audio_reference_ids": [a1, a2], "generate_audio": true, "performance_mode": "voice_guide"}),
    );

    assert!(
        call(
            &mut s,
            gen_media_access(),
            "generation_plan",
            json!({
                "node_id": video, "prompt": "静听电话", "reference_ids": [hero],
                "audio_reference_ids": [a2], "video_mode": "reference", "seconds": 2,
                "generate_audio": false, "performance_mode": "silent_listen"
            }),
        )
        .is_err()
    );
    run_shot(
        &mut s,
        json!({"audio_reference_ids": [], "generate_audio": false, "performance_mode": "silent_listen"}),
    );

    assert!(violations.lock().unwrap().is_empty(), "{:?}", violations.lock().unwrap());
    let posts = wire_log.lock().unwrap();
    assert_eq!(posts.len(), 4);

    assert_eq!(posts[0]["audio"], "forced");
    assert_eq!(posts[0]["audios"].as_array().unwrap().len(), 1);
    assert!(!posts[0]["prompt"].as_str().unwrap().contains("silent visual acting"));

    assert_eq!(posts[1]["audio"], "forced:400ms-1800ms");
    assert_eq!(posts[1]["audios"].as_array().unwrap().len(), 1);

    assert_eq!(posts[2]["audio"], "generate");
    assert_eq!(posts[2]["audios"].as_array().unwrap().len(), 2);

    assert_eq!(posts[3]["audio"], "none");
    assert!(posts[3].get("audios").is_none(), "SilentListen must omit audios[]");
    let silent_prompt = posts[3]["prompt"].as_str().unwrap();
    assert!(!silent_prompt.contains("秘密画外电话台词绝不可进正向词"));
    let silent_neg = posts[3]["prompt_neg"].as_str().unwrap().to_lowercase();
    assert!(
        silent_neg.contains("open mouth") && silent_neg.contains("talking"),
        "SilentListen must include anti-mouth-speaking baseline: {silent_neg}"
    );
}

#[test]
fn end_to_end_voice_cast_dialogue_mix_and_retake_replace_window_audio() {
    let env = DirectorEnv::new("dialogue-e2e");
    let root = env.base.join("drama-e2e");
    let mut s = Session::create_project(&root, ProjectKind::Drama).unwrap();

    let v_caller = import_audio(&mut s, &synth_wav(&env.base, "caller.wav", 800, 1.5));
    let v_listener = import_audio(&mut s, &synth_wav(&env.base, "listener.wav", 440, 1.5));
    let caller = import_png(&mut s, &solid_png([80, 110, 190, 255]));
    let listener = import_png(&mut s, &solid_png([190, 110, 80, 255]));
    call(
        &mut s,
        write_access(),
        "node_update",
        json!({
            "node_id": caller, "title": "来电人", "asset_role": "character",
            "asset_card": {
                "subject_key": "char-caller", "voice_node_id": v_caller,
                "voice_label": "偏沉稳电话嗓", "voice_default_delivery": "phone_line",
                "voice_tts_preset": "calm-low"
            }
        }),
    )
    .unwrap();
    call(
        &mut s,
        write_access(),
        "node_update",
        json!({
            "node_id": listener, "title": "接听主角", "asset_role": "character",
            "asset_card": {
                "subject_key": "char-listener", "voice_node_id": v_listener,
                "voice_label": "温软生活嗓", "voice_default_delivery": "speaking_on_camera",
                "voice_tts_preset": "warm-mid"
            }
        }),
    )
    .unwrap();

    let ep2 = call(&mut s, write_access(), "canvas_create", json!({"name": "第二集"})).unwrap()
        ["canvas_id"]
        .as_u64()
        .unwrap();
    call(&mut s, write_access(), "canvas_switch", json!({"canvas_id": 0})).unwrap();
    let variant = call(
        &mut s,
        write_access(),
        "asset_variant_create",
        json!({"base_node_id": listener, "target_canvas_id": ep2, "variant_label": "夜场外套"}),
    )
    .unwrap();
    assert_eq!(variant["asset_card"]["voice_node_id"], v_listener);
    assert_eq!(variant["asset_card"]["voice_label"], "温软生活嗓");
    assert_eq!(variant["asset_card"]["voice_default_delivery"], "speaking_on_camera");
    assert_eq!(variant["asset_card"]["voice_tts_preset"], "warm-mid");

    let st = call(&mut s, Access::default(), "canvas_state", json!({})).unwrap();
    assert_eq!(st["voice_cast_count"], 3);
    let cast = call(&mut s, Access::default(), "voice_cast_list", json!({})).unwrap();
    assert_eq!(cast["total_cast"], 3);
    assert_eq!(cast["total_audios"], 2);
    let cast_raw = cast.to_string();
    for secret in ["media/", "episodes/", "sha256", "sk-"] {
        assert!(!cast_raw.contains(secret), "voice_cast_list leaked {secret}");
    }

    let master_mp4 = synth_24fps_mp4(&env.base, "master.mp4", "navy", Some(260), 2.0);
    let patch_mp4 = synth_24fps_mp4(&env.base, "patch.mp4", "crimson", Some(920), 1.0);
    let (vid, take1) = import_video(&mut s, &master_mp4);
    let (patch_vid, patch_take) = import_video(&mut s, &patch_mp4);

    let req_track = Request::parse(
        write_access(),
        "dialogue_track_update",
        json!({
            "node_id": vid,
            "on_camera_node_ids": [listener],
            "lines": [{
                "speaker_node_id": caller, "delivery": "speaking_on_camera",
                "text": "我这就到会议室", "start_ms": 200, "end_ms": 900
            }]
        }),
    )
    .unwrap();
    let host::Reply::Applied { value: track_res, changes: track_changes } =
        host::commit(&mut s, req_track).unwrap()
    else {
        panic!("expected Applied reply");
    };
    assert!(track_changes.rebind_selection);
    assert!(
        track_res["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str().unwrap().contains("错配")),
        "expected A5 mismatch warning: {track_res}"
    );
    let line1_id = track_res["dialogue"]["lines"][0]["line_id"].as_u64().unwrap();

    let fixed = call(
        &mut s,
        write_access(),
        "dialogue_track_update",
        json!({
            "node_id": vid,
            "reassign_speaker": {
                "line_id": line1_id, "speaker_node_id": listener, "inherit_speaker_voice": true
            }
        }),
    )
    .unwrap();
    assert_eq!(fixed["dialogue"]["lines"][0]["speaker_node_id"], listener);
    assert_eq!(fixed["dialogue"]["lines"][0]["audio_node_id"], v_listener);
    assert!(fixed.get("warnings").is_none(), "{fixed}");

    call(&mut s, write_access(), "canvas_undo", json!({})).unwrap();
    assert_eq!(
        call(&mut s, Access::default(), "node_get", json!({"node_id": vid})).unwrap()["dialogue"]
            ["lines"][0]["speaker_node_id"],
        caller
    );
    call(&mut s, write_access(), "canvas_redo", json!({})).unwrap();

    call(
        &mut s,
        write_access(),
        "dialogue_track_update",
        json!({
            "node_id": vid,
            "upsert_line": {
                "speaker_node_id": caller, "delivery": "phone_line",
                "text": "文件已经放在桌面上了", "start_ms": 500, "end_ms": 1500
            }
        }),
    )
    .unwrap();

    let req_prep = Request::parse(
        write_access(),
        "dialogue_prepare_audio",
        json!({
            "node_id": vid, "line_ids": [line1_id], "target_duration_ms": 1500, "title": "对白驱动音"
        }),
    )
    .unwrap();
    let host::Reply::Applied { value: prep_q, changes: prep_changes } =
        host::commit(&mut s, req_prep).unwrap()
    else {
        panic!("expected Applied reply");
    };
    assert!(prep_changes.rebind_selection);
    let prep_done = wait_task(&mut s, prep_q["task_id"].as_u64().unwrap());
    assert_eq!(prep_done["status"], "completed", "{prep_done}");
    let prep_node = call(
        &mut s,
        Access::default(),
        "node_get",
        json!({"node_id": prep_done["node_id"]}),
    )
    .unwrap();
    assert_eq!(prep_node["kind"], "audio");
    assert_eq!(prep_node["audio_available"], true);

    let req_mix = Request::parse(
        write_access(),
        "video_dialogue_mix",
        json!({
            "node_id": vid, "take_id": take1,
            "include_original_audio": false, "phone_filter_enabled": true
        }),
    )
    .unwrap();
    let host::Reply::Applied { value: mix_q, changes: mix_changes } =
        host::commit(&mut s, req_mix).unwrap()
    else {
        panic!("expected Applied reply");
    };
    assert!(mix_changes.rebind_selection);
    let mix_done = wait_task(&mut s, mix_q["task_id"].as_u64().unwrap());
    assert_eq!(mix_done["status"], "completed", "{mix_done}");
    let mix_take = mix_done["take_id"].as_u64().unwrap();
    assert_ne!(mix_take, take1);

    let after_mix = call(&mut s, Access::default(), "node_get", json!({"node_id": vid})).unwrap();
    assert_eq!(after_mix["main_take"], take1);
    let mix_meta = &after_mix["takes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["take_id"] == mix_take)
        .unwrap()["dialogue_mix"];
    assert_eq!(mix_meta["source_take_id"], take1);
    assert_eq!(mix_meta["sample_rate"], 48_000);
    assert_eq!(mix_meta["copied_video"], true);
    assert!(mix_meta.get("source_sha256").is_none());
    let phone_line_meta = mix_meta["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["delivery"] == "phone_line")
        .unwrap();
    assert_eq!(phone_line_meta["start_sample"], 24_000);
    assert_eq!(phone_line_meta["phone_filtered"], true);

    let rp_q = call(
        &mut s,
        write_access(),
        "video_retake_prepare",
        json!({
            "node_id": vid, "take_id": take1, "start": 4, "end": 22, "fps": 24,
            "first_frame": 4, "last_frame": 21, "anchored_reference": true,
            "dialogue_line_id": line1_id, "lip_sync": true
        }),
    )
    .unwrap();
    let rp_done = wait_task(&mut s, rp_q["task_id"].as_u64().unwrap());
    assert_eq!(rp_done["status"], "completed", "{rp_done}");
    let draft = call(
        &mut s,
        Access::default(),
        "node_get",
        json!({"node_id": rp_done["node_id"]}),
    )
    .unwrap();
    assert_eq!(draft["retake_plan"]["dialogue_line_id"], line1_id);
    assert_eq!(draft["shot"]["performance_mode"], "lip_sync");

    let rt_q = call(
        &mut s,
        write_access(),
        "video_retake",
        json!({
            "node_id": vid, "take_id": take1, "patch_node_id": patch_vid,
            "patch_take_id": patch_take, "start": 12, "end": 24,
            "patch_start": 0, "patch_end": 12, "fps": 24, "fit": "exact",
            "audio_mode": "replace_window_from_patch"
        }),
    )
    .unwrap();
    let rt_done = wait_task(&mut s, rt_q["task_id"].as_u64().unwrap());
    assert_eq!(rt_done["status"], "completed", "{rt_done}");
    let retake_take = rt_done["take_id"].as_u64().unwrap();
    let after_retake = call(&mut s, Access::default(), "node_get", json!({"node_id": vid})).unwrap();
    assert_eq!(after_retake["main_take"], take1);
    let rt_entry = after_retake["takes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["take_id"] == retake_take)
        .unwrap();
    assert_eq!(rt_entry["retake"]["audio_mode"], "replace_window_from_patch");
    let raw_node = after_retake.to_string();
    assert!(!raw_node.contains("source_sha256") && !raw_node.contains("patch_sha256"));
}

#[test]
fn director_propose_generation_passes_through_performance_mode_and_lip_sync_window() {
    let env = DirectorEnv::new("director-dialogue");
    let root = env.base.join("drama-dir");
    let mut s = Session::create_project(&root, ProjectKind::Drama).unwrap();
    let hero = import_png(&mut s, &solid_png([160, 100, 80, 255]));
    let voice = import_audio(&mut s, &synth_wav(&env.base, "dir-voice.wav", 500, 1.2));

    let proposal_args = json!({
        "kind": "video",
        "title": "对白口型试拍",
        "prompt": format!("参考@图片[{hero}]配合@音频[{voice}]清晰开口"),
        "reference_ids": [hero],
        "audio_reference_ids": [voice],
        "video_mode": "reference",
        "performance_mode": "lip_sync",
        "lip_sync_window": {"start_ms": 200, "end_ms": 1200},
        "seconds": 2,
        "generate_audio": true
    });
    let chat = MockChat::start(vec![MockPlan::ToolCall {
        call_id: "dlg_shot_1",
        name: "propose_generation",
        arguments: proposal_args,
    }]);
    let mock_tela = spawn_mock(|_, _, _| (500, "application/json", b"{}".to_vec()));
    let chat_profile = chat_catalogue(&chat.base_url).profiles()[0].clone();
    s.services = Catalogue::new(Settings {
        version: 1,
        services: vec![chat_profile, tela_profile(&mock_tela.url, Some(2.0), false)],
        defaults: Default::default(),
    })
    .unwrap();

    let sent = call(
        &mut s,
        full_access(),
        "director_send",
        json!({
            "prompt": "帮我按角色图和配音拟一个口型同步试拍提案",
            "references": [hero, voice],
            "tools": true,
            "confirm": true
        }),
    )
    .unwrap();
    let thread_id = sent["thread_id"].as_u64().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let message_id = loop {
        let cur = call(&mut s, full_access(), "director_current", json!({})).unwrap();
        if cur["busy"] == false {
            let msgs = cur["thread"]["messages"].as_array().unwrap();
            break msgs
                .iter()
                .rev()
                .find(|m| !m["proposals"].as_array().unwrap().is_empty())
                .unwrap()["id"]
                .as_u64()
                .unwrap();
        }
        assert!(Instant::now() < deadline, "director timed out: {cur}");
        std::thread::sleep(Duration::from_millis(20));
    };

    let no_media_dir = Access {
        write: true,
        allow_generation: true,
        allow_director: true,
        ..Default::default()
    };
    let err = call(
        &mut s,
        no_media_dir,
        "director_generation_plan",
        json!({
            "thread_id": thread_id, "message_id": message_id, "call_id": "dlg_shot_1",
            "service_id": "local-tela", "model": "movie"
        }),
    )
    .unwrap_err();
    assert!(err.contains("--read-media"), "{err}");

    let reviewed = call(
        &mut s,
        full_access(),
        "director_generation_plan",
        json!({
            "thread_id": thread_id, "message_id": message_id, "call_id": "dlg_shot_1",
            "service_id": "local-tela", "model": "movie"
        }),
    )
    .unwrap();
    assert_eq!(reviewed["preview"]["performance_mode"], "lip_sync");
    assert_eq!(reviewed["preview"]["lip_sync_window"], json!({"start_ms": 200, "end_ms": 1200}));
    assert_eq!(reviewed["estimate"]["performance_mode"], "lip_sync");
    assert_eq!(reviewed["estimate"]["lip_sync_window"], json!({"start_ms": 200, "end_ms": 1200}));
}
