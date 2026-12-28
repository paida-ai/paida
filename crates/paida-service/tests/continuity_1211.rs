//! Studio 12.11 black-box & protocol regression suite for `paida-service`:
//! 83-tool permission matrix (all 11 combinations), HTTP 422 `if_revision` and
//! read-only denials, `--read-media` enforcement for anchors and media-bearing
//! continuity packs, loopback Tela wire verification (mixed anchors + `match` +
//! `0.23mp` + `keyframe_until` + `prompt_neg` with ZERO `negative_prompt`),
//! A7 cross-canvas costume variants, `video_retake_prepare(anchored_reference)`,
//! and `propose_generation` passthrough.
#[allow(dead_code)]
#[path = "director_mcp/support.rs"]
mod director_support;
#[allow(dead_code)]
#[path = "media_plan/support.rs"]
mod media;
#[allow(dead_code)]
#[path = "workflow_generation/fixture.rs"]
mod workflow_fixture;

use base64::{Engine, engine::general_purpose::STANDARD};
use director_support::{IsolatedEnv as DirectorEnv, MockChat, MockPlan, chat_catalogue};
use media::{call, full_access, gen_access, import_png, solid_png, spawn_mock, synth_mp4, wait_task};
use paida_core::{
    Session,
    canvas::ProjectKind,
    generation::{Catalogue, Profile, Settings},
    media as core_media,
};
use paida_service::{
    Access, Permission, catalogue,
    dispatch::{self, Request},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    process::Command,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const NEW_READ_OPS: &[&str] = &["continuity_pack_list"];
const NEW_WRITE_OPS: &[&str] = &[
    "continuity_pack_create",
    "continuity_pack_update",
    "continuity_pack_delete",
    "asset_variant_create",
];

fn write_access() -> Access {
    Access {
        write: true,
        ..Default::default()
    }
}

fn tela_profile(base_url: &str, cfg: Option<f32>) -> Profile {
    let mut profile = workflow_fixture::tela(base_url);
    let tela = profile.models[0].tela.as_mut().unwrap();
    tela.cfg = cfg;
    tela.default_negative_prompt = "watermark".into();
    profile
}

fn synth_24fps_mp4(dir: &std::path::Path, name: &str, color: &str) -> Vec<u8> {
    let out = dir.join(name);
    let mut cmd = Command::new(core_media::binary("ffmpeg"));
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        &format!("color=c={color}:s=80x64:r=24:d=1"),
        "-an",
        "-c:v",
        "libx264",
        "-bf",
        "0",
        "-threads",
        "1",
        "-g",
        "12",
        "-pix_fmt",
        "yuv420p",
    ])
    .arg(&out);
    core_media::capture_bounded(&mut cmd, Duration::from_secs(30), None).unwrap();
    fs::read(&out).unwrap()
}

fn import_video(s: &mut Session, bytes: &[u8]) -> (u64, u64) {
    let tid = call(
        s,
        full_access(),
        "media_import",
        json!({"extension": "mp4", "data_base64": STANDARD.encode(bytes)}),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    let done = wait_task(s, tid);
    assert_eq!(done["status"], "completed", "{done}");
    (
        done["node_id"].as_u64().unwrap(),
        done["take_id"].as_u64().unwrap(),
    )
}

#[test]
fn permission_matrix_all_11_combinations_and_schema_hardening() {
    let all = catalogue(full_access());
    assert_eq!(all.len(), 87);

    let mut by_perm: BTreeMap<&'static str, usize> = BTreeMap::new();
    for spec in &all {
        let key = match spec.permission {
            Permission::Read => "read",
            Permission::Write => "write",
            Permission::Media => "media",
            Permission::Generation => "generation",
            Permission::Director => "director",
            Permission::CopyProject => "copy_project",
            Permission::Display => "display",
        };
        *by_perm.entry(key).or_default() += 1;
    }
    assert_eq!(by_perm["read"], 8);
    assert_eq!(by_perm["write"], 57);
    assert_eq!(by_perm["media"], 1);
    assert_eq!(by_perm["generation"], 7);
    assert_eq!(by_perm["director"], 10);
    assert_eq!(by_perm["copy_project"], 1);
    assert_eq!(by_perm["display"], 3);

    // All 11 documented permission combinations across headless & desktop window.
    let matrix: &[(Access, usize, usize)] = &[
        (Access::default(), 8, 8),
        (
            Access {
                read_media: true,
                ..Default::default()
            },
            9,
            9,
        ),
        (
            Access {
                write: true,
                ..Default::default()
            },
            65,
            68,
        ),
        (
            Access {
                write: true,
                read_media: true,
                ..Default::default()
            },
            66,
            69,
        ),
        (
            Access {
                write: true,
                read_media: true,
                allow_copy: true,
                ..Default::default()
            },
            67,
            70,
        ),
        (
            Access {
                write: true,
                allow_generation: true,
                ..Default::default()
            },
            72,
            75,
        ),
        (
            Access {
                write: true,
                read_media: true,
                allow_generation: true,
                ..Default::default()
            },
            73,
            76,
        ),
        (
            Access {
                write: true,
                read_media: true,
                allow_copy: true,
                allow_generation: true,
                ..Default::default()
            },
            74,
            77,
        ),
        (
            Access {
                write: true,
                allow_generation: true,
                allow_director: true,
                ..Default::default()
            },
            82,
            85,
        ),
        (
            Access {
                write: true,
                read_media: true,
                allow_generation: true,
                allow_director: true,
                ..Default::default()
            },
            83,
            86,
        ),
        (
            Access {
                write: true,
                read_media: true,
                allow_copy: true,
                allow_generation: true,
                allow_director: true,
                desktop: false,
            },
            84,
            87,
        ),
    ];
    for &(base, headless_expected, desktop_expected) in matrix {
        assert_eq!(
            catalogue(Access {
                desktop: false,
                ..base
            })
            .len(),
            headless_expected,
            "headless count mismatch for {base:?}"
        );
        assert_eq!(
            catalogue(Access {
                desktop: true,
                ..base
            })
            .len(),
            desktop_expected,
            "desktop count mismatch for {base:?}"
        );
    }

    // Schema hardening: deny_unknown_fields + zero provider/credential/path leaks.
    let names: HashSet<&str> = all.iter().map(|s| s.name).collect();
    for op in NEW_READ_OPS.iter().chain(NEW_WRITE_OPS.iter()) {
        assert!(names.contains(op), "missing new operation {op}");
        let spec = all.iter().find(|s| s.name == *op).unwrap();
        assert_eq!(spec.input_schema["additionalProperties"], false, "{op}");
        if let Some(props) = spec.input_schema.get("properties").and_then(Value::as_object) {
            for forbidden in [
                "path",
                "host_path",
                "credential",
                "api_key",
                "base_url",
                "prompt_neg",
                "cfg",
                "keyframe_until",
                "guide_megapixels",
            ] {
                assert!(!props.contains_key(forbidden), "{op} exposed {forbidden}");
            }
        }
    }

    // Read-only denies all 4 write operations and allows continuity_pack_list.
    assert!(Request::parse(Access::default(), "continuity_pack_list", json!({})).is_ok());
    for (op, sample) in [
        ("continuity_pack_create", json!({"name": "p"})),
        ("continuity_pack_update", json!({"pack_id": 1})),
        ("continuity_pack_delete", json!({"pack_id": 1})),
        (
            "asset_variant_create",
            json!({"base_node_id": 1, "variant_label": "v2"}),
        ),
    ] {
        assert!(Request::parse(Access::default(), op, sample.clone()).is_err());
        let mut with_unknown = sample;
        with_unknown["host_path"] = json!("/etc/passwd");
        assert!(Request::parse(write_access(), op, with_unknown).is_err());
    }
}

#[cfg(feature = "http")]
#[test]
fn http_422_conflicts_readonly_denials_and_read_media_guards() {
    let env = DirectorEnv::new("http-guards");
    let root = env.base.join("drama");
    let mut s = Session::create_project(&root, ProjectKind::Drama).unwrap();
    let hits = Arc::new(Mutex::new(0usize));
    let hits_c = hits.clone();
    let mock = spawn_mock(move |_, _, _| {
        *hits_c.lock().unwrap() += 1;
        (500, "application/json", b"{}".to_vec())
    });
    s.services = Catalogue::new(Settings {
        version: 1,
        services: vec![tela_profile(&mock.url, Some(2.0))],
        defaults: Default::default(),
    })
    .unwrap();

    let hero = import_png(&mut s, &solid_png([180, 90, 70, 255]));
    call(
        &mut s,
        write_access(),
        "node_update",
        json!({"node_id": hero, "title": "林岚", "asset_role": "character"}),
    )
    .unwrap();
    let first = import_png(&mut s, &solid_png([40, 80, 120, 255]));
    let shot = call(
        &mut s,
        write_access(),
        "node_create",
        json!({"kind": "video", "position": [320., 80.], "inputs": [first]}),
    )
    .unwrap()["node_id"]
        .as_u64()
        .unwrap();

    // Media-bearing pack vs text-only pack.
    let media_pack = call(
        &mut s,
        write_access(),
        "continuity_pack_create",
        json!({"name": "含图锁定包", "character_node_ids": [hero]}),
    )
    .unwrap()["pack_id"]
        .as_u64()
        .unwrap();
    let text_pack = call(
        &mut s,
        write_access(),
        "continuity_pack_create",
        json!({"name": "纯文本画风包", "style_constraints": ["电影级冷色调"], "no_onscreen_text": true}),
    )
    .unwrap()["pack_id"]
        .as_u64()
        .unwrap();

    // Without --read-media: first_frame_id, last_frame_id, and media-bearing pack MUST fail.
    for op in ["generation_plan", "video_generate"] {
        let mut by_anchor = json!({
            "node_id": shot, "service_id": "local-tela", "model": "movie",
            "video_mode": "reference", "reference_ids": [], "first_frame_id": first, "prompt": "测试"
        });
        let mut by_pack = json!({
            "node_id": shot, "service_id": "local-tela", "model": "movie",
            "video_mode": "reference", "reference_ids": [], "continuity_pack_id": media_pack, "prompt": "测试"
        });
        if op == "video_generate" {
            by_anchor["confirm"] = json!(true);
            by_pack["confirm"] = json!(true);
        }
        let err_anchor = call(&mut s, gen_access(), op, by_anchor).unwrap_err();
        assert!(err_anchor.contains("--read-media"), "{op}: {err_anchor}");
        let err_pack = call(&mut s, gen_access(), op, by_pack).unwrap_err();
        assert!(err_pack.contains("--read-media"), "{op}: {err_pack}");
    }

    // Text-only pack (zero image/video/audio assets) IS permitted without --read-media for planning.
    let text_only_plan = call(
        &mut s,
        gen_access(),
        "generation_plan",
        json!({
            "node_id": shot, "service_id": "local-tela", "model": "movie",
            "video_mode": "reference", "reference_ids": [], "continuity_pack_id": text_pack,
            "prompt": "空镜雨夜"
        }),
    )
    .unwrap();
    assert_eq!(text_only_plan["continuity_pack_id"], text_pack);

    // Masked ops (inpaint/panorama) must reject continuity fields.
    let mask_err = call(
        &mut s,
        full_access(),
        "generation_plan",
        json!({
            "node_id": hero, "capability": "inpaint", "prompt": "修补",
            "continuity_pack_id": media_pack
        }),
    )
    .unwrap_err();
    assert!(mask_err.contains("蒙版"), "{mask_err}");

    // Real HTTP server: verify 422 on stale if_revision and 422 on read-only write attempt.
    let (ep_ro, _rx_ro) = paida_service::Endpoint::new(Access::default(), None);
    let link_ro = paida_service::LocalLink::open(ep_ro).unwrap();
    let (code_ro, _, body_ro) = director_support::http_request(
        director_support::link_port(&link_ro),
        "POST",
        "/v1/operations/continuity_pack_create",
        Some(link_ro.token()),
        Some(&json!({"name": "越权新建"})),
        "application/json",
        None,
    );
    assert_eq!(code_ro, 422, "{body_ro}");
    assert!(body_ro.contains("未获此操作权限"), "{body_ro}");
    drop(link_ro);

    let (ep_w, rx_w) = paida_service::Endpoint::new(write_access(), None);
    let link_w = paida_service::LocalLink::open(ep_w).unwrap();
    let port_w = director_support::link_port(&link_w);
    let token_w = link_w.token().to_owned();
    let stale_rev = s.revision + 99;
    let client_thread = std::thread::spawn(move || {
        director_support::http_request(
            port_w,
            "POST",
            "/v1/operations/continuity_pack_create",
            Some(&token_w),
            Some(&json!({"name": "版本冲突", "if_revision": stale_rev})),
            "application/json",
            None,
        )
    });
    let env_msg = rx_w.recv_timeout(Duration::from_secs(5)).unwrap();
    env_msg.respond(|req| dispatch::execute(&mut s, req));
    let (code_422, _, body_422) = client_thread.join().unwrap();
    assert_eq!(code_422, 422, "{body_422}");
    assert!(body_422.contains("变化"), "{body_422}");
    drop(link_w);

    assert_eq!(*hits.lock().unwrap(), 0, "guards must never touch provider");
}

#[test]
fn loopback_tela_mixed_anchors_a7_variant_pack_health_and_anchored_retake() {
    let env = DirectorEnv::new("tela-a7-retake");
    let root = env.base.join("drama-proj");
    let mut s = Session::create_project(&root, ProjectKind::Drama).unwrap();
    let returned_mp4 = synth_24fps_mp4(&env.base, "tela-returned.mp4", "blue");
    let mp4_c = returned_mp4.clone();
    let wire_log: Arc<Mutex<Vec<(String, Value)>>> = Arc::new(Mutex::new(Vec::new()));
    let log_c = wire_log.clone();
    let mock = spawn_mock(move |method, route, body| {
        assert_eq!((method, route), ("POST", "/v1/videos"));
        let parsed: Value = serde_json::from_slice(body).unwrap();
        assert!(
            parsed.get("negative_prompt").is_none(),
            "Tela MUST NEVER receive negative_prompt"
        );
        log_c.lock().unwrap().push((route.to_owned(), parsed));
        (200, "video/mp4", mp4_c.clone())
    });
    s.services = Catalogue::new(Settings {
        version: 1,
        services: vec![tela_profile(&mock.url, Some(2.0))],
        defaults: Default::default(),
    })
    .unwrap();

    // Episode 1 (canvas 0): Mother character card + prop + 3D stage.
    let hero_ep1 = import_png(&mut s, &solid_png([190, 85, 65, 255]));
    let bowl_ep1 = import_png(&mut s, &solid_png([210, 225, 240, 255]));
    call(
        &mut s,
        write_access(),
        "node_update",
        json!({
            "node_id": hero_ep1, "title": "林岚", "asset_role": "character",
            "asset_card": {
                "subject_key": "char-linlan",
                "variant_label": "灰外套 · 第一集",
                "locked_traits": ["圆框眼镜", "高马尾"],
                "variable_traits": ["灰色呢外套"]
            }
        }),
    )
    .unwrap();
    call(
        &mut s,
        write_access(),
        "node_update",
        json!({"node_id": bowl_ep1, "title": "蓝边瓷碗", "asset_role": "prop"}),
    )
    .unwrap();
    let hero_node = call(
        &mut s,
        Access::default(),
        "node_get",
        json!({"node_id": hero_ep1}),
    )
    .unwrap();
    assert_eq!(hero_node["asset_card"]["subject_key"], "char-linlan");
    let bowl_node = call(
        &mut s,
        Access::default(),
        "node_get",
        json!({"node_id": bowl_ep1}),
    )
    .unwrap();
    assert!(bowl_node.get("asset_card").is_none());

    // Mutual exclusion check: setting & clearing asset_card together must fail.
    assert!(
        call(
            &mut s,
            write_access(),
            "node_update",
            json!({
                "node_id": hero_ep1,
                "asset_card": {"subject_key": "char-linlan"},
                "clear_asset_card": true
            })
        )
        .is_err()
    );

    // Verify continuity_pack_create with stage_node_id auto-extracts 3D stage anchor (undoable).
    let stage = call(
        &mut s,
        write_access(),
        "stage_create",
        json!({"position": [50., 300.], "title": "厅堂片场", "template": "dialogue"}),
    )
    .unwrap()["node_id"]
        .as_u64()
        .unwrap();
    let stage_pack = call(
        &mut s,
        write_access(),
        "continuity_pack_create",
        json!({"name": "片场提取包", "stage_node_id": stage}),
    )
    .unwrap();
    assert_eq!(stage_pack["pack"]["stage_anchor"]["stage_node_id"], stage);
    assert_eq!(
        call(&mut s, write_access(), "canvas_undo", json!({})).unwrap()["changed"],
        true
    );
    assert_eq!(
        call(&mut s, Access::default(), "continuity_pack_list", json!({})).unwrap()["total"],
        0
    );

    // Episode 2 (canvas 1): A7 cross-canvas costume variant derived from Episode 1 mother card!
    let ep2 = call(&mut s, write_access(), "canvas_create", json!({"name": "第二集"}))
        .unwrap()["canvas_id"]
        .as_u64()
        .unwrap();
    let variant_reply = call(
        &mut s,
        write_access(),
        "asset_variant_create",
        json!({
            "base_node_id": hero_ep1,
            "variant_label": "红外套 · 第二集",
            "variable_traits": ["酒红色短外套"],
            "target_canvas_id": ep2
        }),
    )
    .unwrap();
    let hero_ep2 = variant_reply["node_id"].as_u64().unwrap();
    assert_eq!(variant_reply["canvas_id"], ep2);
    assert_eq!(variant_reply["asset_card"]["subject_key"], "char-linlan");
    assert_eq!(variant_reply["asset_card"]["base_node_id"], hero_ep1);
    assert_eq!(
        variant_reply["asset_card"]["locked_traits"],
        json!(["圆框眼镜", "高马尾"])
    );
    // Single-step undo + redo on variant creation.
    call(&mut s, write_access(), "canvas_undo", json!({})).unwrap();
    assert!(s.board.project_node(hero_ep2).is_none());
    call(&mut s, write_access(), "canvas_redo", json!({})).unwrap();
    assert!(s.board.project_node(hero_ep2).is_some());
    // Import image onto variant card & confirm Episode 1 mother card is untouched!
    let imp_tid = call(
        &mut s,
        full_access(),
        "media_import",
        json!({
            "node_id": hero_ep2, "extension": "png",
            "data_base64": STANDARD.encode(solid_png([210, 40, 50, 255]))
        }),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    assert_eq!(wait_task(&mut s, imp_tid)["status"], "completed");
    let mother_after = s.board.project_node(hero_ep1).unwrap();
    assert_eq!(
        mother_after
            .asset_card
            .as_deref()
            .unwrap()
            .variant_label
            .as_deref(),
        Some("灰外套 · 第一集")
    );

    // Create cross-canvas ContinuityPack (Ep2 character variant + Ep1 prop).
    let pack = call(
        &mut s,
        write_access(),
        "continuity_pack_create",
        json!({
            "name": "第二集弃碗锁定包",
            "character_node_ids": [hero_ep2],
            "prop_node_ids": [bowl_ep1],
            "style_constraints": ["冷白自然窗光"],
            "negative_prompt": "floating bowl",
            "no_onscreen_text": true
        }),
    )
    .unwrap();
    let pack_id = pack["pack_id"].as_u64().unwrap();

    // Check continuity_pack_list & canvas_state summaries + zero local paths.
    let listed = call(&mut s, Access::default(), "continuity_pack_list", json!({})).unwrap();
    assert_eq!(listed["total"], 1);
    let assets = listed["packs"][0]["assets"].as_array().unwrap();
    assert_eq!(assets.len(), 2);
    assert_eq!(assets[0]["status"], "live");
    assert_eq!(assets[0]["canvas_id"], ep2);
    assert_eq!(assets[0]["asset_role"], "character");
    assert_eq!(assets[0]["variant_label"], "红外套 · 第二集");
    assert_eq!(assets[1]["status"], "live");
    assert_eq!(assets[1]["canvas_id"], 0);
    assert_eq!(assets[1]["asset_role"], "prop");
    let listed_raw = listed.to_string();
    assert!(!listed_raw.contains(&root.to_string_lossy().to_string()));
    assert!(!listed_raw.contains("media/"));

    let state = call(&mut s, Access::default(), "canvas_state", json!({})).unwrap();
    assert_eq!(state["continuity_packs"][0]["id"], pack_id);
    assert_eq!(state["continuity_packs"][0]["healthy"], true);

    // Build Episode 2 shot with first/last anchors + 3D guide video + cross-canvas pack.
    let first = import_png(&mut s, &solid_png([50, 90, 120, 255]));
    let last = import_png(&mut s, &solid_png([120, 90, 50, 255]));
    let (guide_vid, _) = import_video(&mut s, &synth_mp4(&env.base, "guide3d.mp4"));
    let shot = call(
        &mut s,
        write_access(),
        "node_create",
        json!({"kind": "video", "position": [420., 60.], "title": "接镜补拍", "inputs": [first, last, guide_vid]}),
    )
    .unwrap()["node_id"]
        .as_u64()
        .unwrap();

    let prompt = format!(
        "@图片[{hero_ep2}] 沿 @视频[{guide_vid}] 护住 @图片[{bowl_ep1}]，由 @图片[{first}] 收到 @图片[{last}]"
    );
    let plan_args = json!({
        "node_id": shot, "service_id": "local-tela", "model": "movie",
        "video_mode": "reference", "reference_ids": [],
        "first_frame_id": first, "last_frame_id": last,
        "video_reference_ids": [guide_vid], "continuity_pack_id": pack_id,
        "anchor_strength": "balanced", "no_onscreen_text": true, "shot_scale": "中景",
        "prompt": prompt, "seconds": 2, "generate_audio": false, "seed": 42
    });
    let plan = call(&mut s, full_access(), "generation_plan", plan_args.clone()).unwrap();
    assert_eq!(plan["capability"], "reference_to_video");
    assert_eq!(plan["first_frame_id"], first);
    assert_eq!(plan["last_frame_id"], last);
    assert_eq!(plan["continuity_pack_id"], pack_id);
    assert_eq!(plan["anchor_strength"], "balanced");
    assert_eq!(plan["motion_guidance"], "balanced");
    assert_eq!(plan["cfg_active"], true);
    let fp = plan["input_fingerprint"].as_str().unwrap().to_owned();

    // confirm: false rejected, and mutated controls invalidate if_input_fingerprint (0 hits!).
    let mut gen_args = plan_args.clone();
    gen_args["if_input_fingerprint"] = json!(fp);
    let mut unconfirmed = gen_args.clone();
    unconfirmed["confirm"] = json!(false);
    assert!(
        call(&mut s, full_access(), "video_generate", unconfirmed)
            .unwrap_err()
            .contains("confirm=false")
    );
    let mut drifted = gen_args.clone();
    drifted["anchor_strength"] = json!("loose");
    assert!(
        call(&mut s, full_access(), "video_generate", drifted)
            .unwrap_err()
            .contains("重新预检")
    );
    assert!(wire_log.lock().unwrap().is_empty());

    // Submit with matching fingerprint -> verify exact Tela wire JSON!
    let tid = call(&mut s, full_access(), "video_generate", gen_args).unwrap()["task_id"]
        .as_u64()
        .unwrap();
    let done = wait_task(&mut s, tid);
    assert_eq!(done["status"], "completed", "{done}");
    let take_id = done["take_id"].as_u64().unwrap();

    let log = wire_log.lock().unwrap();
    assert_eq!(log.len(), 1);
    let body = &log[0].1;
    assert!(body.get("negative_prompt").is_none());
    let prompt_neg = body["prompt_neg"].as_str().unwrap();
    assert!(
        prompt_neg.contains("floating bowl") && prompt_neg.contains("subtitle"),
        "unexpected prompt_neg: {prompt_neg}"
    );
    assert_eq!(body["cfg"], json!(2.0));
    assert_eq!(body["keyframe_until"], json!(0.72));
    assert!(body["first_frame"].as_str().unwrap().starts_with("data:image/png;base64,"));
    assert!(body["last_frame"].as_str().unwrap().starts_with("data:image/png;base64,"));
    let refs = body["refs"].as_array().unwrap();
    assert_eq!(refs.len(), 2);
    assert_eq!(refs[0]["size"], json!("match"));
    assert_eq!(refs[1]["size"], json!("match"));
    let vids = body["videos"].as_array().unwrap();
    assert_eq!(vids.len(), 1);
    assert_eq!(vids[0]["size"], json!("0.23mp"));
    assert!(
        body["prompt"]
            .as_str()
            .unwrap()
            .contains("<Picture 1> 沿 <Video 1> 护住 <Picture 2>，由 <Picture 3> 收到 <Picture 4>")
    );
    drop(log);

    // Closed loop: video_retake_prepare(anchored_reference=true, inherit_continuity=true)!
    let retake_tid = call(
        &mut s,
        write_access(),
        "video_retake_prepare",
        json!({
            "node_id": shot, "take_id": take_id,
            "start": 4, "end": 18, "fps": 24,
            "first_frame": 3, "last_frame": 18,
            "anchored_reference": true,
            "inherit_continuity": true,
            "anchor_strength": "balanced",
            "prompt": "保持起收幅并局部改动作"
        }),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    let retake_done = wait_task(&mut s, retake_tid);
    assert_eq!(retake_done["status"], "completed", "{retake_done}");
    let retake_node_id = retake_done["node_id"].as_u64().unwrap();
    let retake_node = call(
        &mut s,
        Access::default(),
        "node_get",
        json!({"node_id": retake_node_id}),
    )
    .unwrap();
    assert_eq!(retake_node["shot"]["video_mode"], "reference");
    assert_eq!(retake_node["shot"]["continuity_pack_id"], pack_id);
    assert_eq!(retake_node["shot"]["anchor_strength"], "balanced");
    assert_eq!(retake_node["shot"]["no_onscreen_text"], true);
    assert_eq!(retake_node["shot"]["keyframes"].as_array().unwrap().len(), 2);
    assert_eq!(retake_node["retake_plan"]["node_id"], shot);

    // Update & delete pack: historical Origin.continuity stays immutable, nodes/media preserved, undoable!
    call(
        &mut s,
        write_access(),
        "continuity_pack_update",
        json!({"pack_id": pack_id, "name": "已改名锁定包"}),
    )
    .unwrap();
    let shot_after_update = call(&mut s, Access::default(), "node_get", json!({"node_id": shot}))
        .unwrap();
    assert_eq!(
        shot_after_update["takes"][0]["generation"]["continuity"]["pack_name"],
        "第二集弃碗锁定包"
    );

    // Delete Ep2 variant node to observe `missing`, then undo and delete pack (nodes stay intact).
    let ep3 = call(&mut s, write_access(), "canvas_create", json!({"name": "第三集"}))
        .unwrap()["canvas_id"]
        .as_u64()
        .unwrap();
    call(
        &mut s,
        write_access(),
        "canvas_delete",
        json!({"canvas_id": ep2, "confirm_name": "第二集"}),
    )
    .unwrap();
    let archived = call(&mut s, Access::default(), "continuity_pack_list", json!({})).unwrap();
    assert_eq!(archived["packs"][0]["healthy"], false);
    assert_eq!(archived["packs"][0]["assets"][0]["status"], "archived_canvas");
    call(&mut s, write_access(), "canvas_restore", json!({"canvas_id": ep2})).unwrap();
    let _ = ep3;

    let del = call(
        &mut s,
        write_access(),
        "continuity_pack_delete",
        json!({"pack_id": pack_id}),
    )
    .unwrap();
    assert_eq!(del["deleted"], true);
    assert!(s.board.project_node(hero_ep2).is_some());
    assert!(s.board.project_node(bowl_ep1).is_some());
    call(&mut s, write_access(), "canvas_undo", json!({})).unwrap();
    assert_eq!(
        call(&mut s, Access::default(), "continuity_pack_list", json!({})).unwrap()["total"],
        1
    );
}

#[test]
fn director_propose_generation_passes_through_continuity_and_enforces_read_media() {
    let env = DirectorEnv::new("dir-prop-cont");
    let root = env.base.join("dir-drama");
    let mut s = Session::create_project(&root, ProjectKind::Drama).unwrap();
    let hero = import_png(&mut s, &solid_png([160, 70, 50, 255]));
    let first = import_png(&mut s, &solid_png([40, 120, 180, 255]));
    call(
        &mut s,
        write_access(),
        "node_update",
        json!({"node_id": hero, "title": "林岚", "asset_role": "character"}),
    )
    .unwrap();
    let pack_id = call(
        &mut s,
        write_access(),
        "continuity_pack_create",
        json!({"name": "导演锁定包", "character_node_ids": [hero], "no_onscreen_text": true}),
    )
    .unwrap()["pack_id"]
        .as_u64()
        .unwrap();

    let proposal_args = json!({
        "kind": "video",
        "title": "过场镜头",
        "prompt": format!("参考@图片[{first}]稳步向前"),
        "reference_ids": [],
        "first_frame_id": first,
        "video_mode": "reference",
        "continuity_pack_id": pack_id,
        "anchor_strength": "balanced",
        "negative_prompt": "blurry hands",
        "no_onscreen_text": true,
        "shot_scale": "近景",
        "seconds": 2,
        "generate_audio": false
    });
    let chat = MockChat::start(vec![MockPlan::ToolCall {
        call_id: "cont_shot_1",
        name: "propose_generation",
        arguments: proposal_args,
    }]);
    let mock_tela = spawn_mock(|_, _, _| (500, "application/json", b"{}".to_vec()));
    let chat_profile = chat_catalogue(&chat.base_url).profiles()[0].clone();
    s.services = Catalogue::new(Settings {
        version: 1,
        services: vec![chat_profile, tela_profile(&mock_tela.url, Some(2.0))],
        defaults: Default::default(),
    })
    .unwrap();

    let sent = call(
        &mut s,
        full_access(),
        "director_send",
        json!({
            "prompt": "按锁定包起幅生成近景镜头",
            "references": [first],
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

    // Without --read-media, director_generation_plan must reject anchor/pack media.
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
            "thread_id": thread_id, "message_id": message_id, "call_id": "cont_shot_1",
            "service_id": "local-tela", "model": "movie"
        }),
    )
    .unwrap_err();
    assert!(err.contains("--read-media"), "{err}");

    // With full_access, preview and estimate faithfully pass through all new continuity fields!
    let reviewed = call(
        &mut s,
        full_access(),
        "director_generation_plan",
        json!({
            "thread_id": thread_id, "message_id": message_id, "call_id": "cont_shot_1",
            "service_id": "local-tela", "model": "movie"
        }),
    )
    .unwrap();
    assert_eq!(reviewed["preview"]["first_frame_id"], first);
    assert_eq!(reviewed["preview"]["continuity_pack_id"], pack_id);
    assert_eq!(reviewed["preview"]["anchor_strength"], "balanced");
    assert_eq!(reviewed["preview"]["negative_prompt"], "blurry hands");
    assert_eq!(reviewed["preview"]["no_onscreen_text"], true);
    assert_eq!(reviewed["preview"]["shot_scale"], "近景");
    assert_eq!(reviewed["estimate"]["first_frame_id"], first);
    assert_eq!(reviewed["estimate"]["continuity_pack_id"], pack_id);
    assert_eq!(reviewed["estimate"]["cfg_active"], true);
}
