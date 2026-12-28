//! Studio 12.12 black-box & protocol regression suite for `paida-service`:
//! 87/84-tool permission matrix (all 11 combinations), schema hardening,
//! `audio_player` range/filter validation, read-only & `if_revision` 422 HTTP
//! denials, `--read-media` & `confirm=false` & v3 `if_input_fingerprint` guards,
//! plus loopback Mock Tela, end-to-end dialogue mix/retake, and Director flows.
#[allow(dead_code)]
#[path = "director_mcp/support.rs"]
mod director_support;
#[allow(dead_code)]
#[path = "media_plan/support.rs"]
mod media;
#[allow(dead_code)]
#[path = "workflow_generation/fixture.rs"]
mod workflow_fixture;

#[path = "dialogue_1212/flows.rs"]
mod flows;

use base64::{Engine, engine::general_purpose::STANDARD};
use director_support::IsolatedEnv as DirectorEnv;
use media::{call, full_access, import_png, solid_png, spawn_mock, wait_task};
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
    path::Path,
    process::Command,
    sync::{Arc, Mutex},
    time::Duration,
};

const NEW_READ_OPS: &[&str] = &["voice_cast_list"];
const NEW_WRITE_OPS: &[&str] = &[
    "dialogue_track_update",
    "dialogue_prepare_audio",
    "video_dialogue_mix",
];

pub(crate) fn write_access() -> Access {
    Access {
        write: true,
        ..Default::default()
    }
}

pub(crate) fn gen_media_access() -> Access {
    Access {
        write: true,
        read_media: true,
        allow_generation: true,
        ..Default::default()
    }
}

pub(crate) fn tela_profile(base_url: &str, cfg: Option<f32>, force_reference_audio: bool) -> Profile {
    let mut profile = workflow_fixture::tela(base_url);
    let tela = profile.models[0].tela.as_mut().unwrap();
    tela.cfg = cfg;
    tela.force_reference_audio = force_reference_audio;
    tela.default_negative_prompt = "watermark".into();
    profile
}

pub(crate) fn synth_wav(dir: &Path, name: &str, freq_hz: u32, secs: f32) -> Vec<u8> {
    let out = dir.join(name);
    let mut cmd = Command::new(core_media::binary("ffmpeg"));
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        &format!("sine=frequency={freq_hz}:duration={secs:.2}"),
        "-ar",
        "44100",
        "-ac",
        "1",
        "-c:a",
        "pcm_s16le",
        "-y",
    ])
    .arg(&out);
    core_media::capture_bounded(&mut cmd, Duration::from_secs(30), None).unwrap();
    fs::read(&out).unwrap()
}

pub(crate) fn synth_24fps_mp4(
    dir: &Path,
    name: &str,
    color: &str,
    freq_hz: Option<u32>,
    secs: f32,
) -> Vec<u8> {
    let out = dir.join(name);
    let mut cmd = Command::new(core_media::binary("ffmpeg"));
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        &format!("color=c={color}:s=80x64:r=24:d={secs:.2}"),
    ]);
    if let Some(hz) = freq_hz {
        cmd.args([
            "-f",
            "lavfi",
            "-i",
            &format!("sine=frequency={hz}:sample_rate=48000:duration={secs:.2}"),
            "-c:a",
            "aac",
            "-ar",
            "48000",
            "-ac",
            "2",
            "-b:a",
            "128k",
        ]);
    } else {
        cmd.arg("-an");
    }
    cmd.args([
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
        "-y",
    ])
    .arg(&out);
    core_media::capture_bounded(&mut cmd, Duration::from_secs(30), None).unwrap();
    fs::read(&out).unwrap()
}

pub(crate) fn import_audio(s: &mut Session, wav: &[u8]) -> u64 {
    let tid = call(
        s,
        full_access(),
        "media_import",
        json!({"extension": "wav", "data_base64": STANDARD.encode(wav)}),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    let done = wait_task(s, tid);
    assert_eq!(done["status"], "completed", "{done}");
    done["node_id"].as_u64().unwrap()
}

pub(crate) fn import_video(s: &mut Session, mp4: &[u8]) -> (u64, u64) {
    let tid = call(
        s,
        full_access(),
        "media_import",
        json!({"extension": "mp4", "data_base64": STANDARD.encode(mp4)}),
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
fn permission_matrix_87_84_schema_hardening_and_audio_player_validation() {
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

    let matrix: &[(Access, usize, usize)] = &[
        (Access::default(), 8, 8),
        (Access { read_media: true, ..Default::default() }, 9, 9),
        (Access { write: true, ..Default::default() }, 65, 68),
        (Access { write: true, read_media: true, ..Default::default() }, 66, 69),
        (Access { write: true, read_media: true, allow_copy: true, ..Default::default() }, 67, 70),
        (Access { write: true, allow_generation: true, ..Default::default() }, 72, 75),
        (Access { write: true, read_media: true, allow_generation: true, ..Default::default() }, 73, 76),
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
        (Access { write: true, allow_generation: true, allow_director: true, ..Default::default() }, 82, 85),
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
            catalogue(Access { desktop: false, ..base }).len(),
            headless_expected,
            "headless count mismatch for {base:?}"
        );
        assert_eq!(
            catalogue(Access { desktop: true, ..base }).len(),
            desktop_expected,
            "desktop count mismatch for {base:?}"
        );
    }

    // Schema hardening: deny_unknown_fields and zero provider/credential/path leaks.
    let names: HashSet<&str> = all.iter().map(|s| s.name).collect();
    for op in NEW_READ_OPS.iter().chain(NEW_WRITE_OPS.iter()) {
        assert!(names.contains(op), "missing new operation {op}");
    }
    let audited_ops = [
        "voice_cast_list",
        "dialogue_track_update",
        "dialogue_prepare_audio",
        "video_dialogue_mix",
        "generation_plan",
        "video_generate",
        "image_generate",
        "node_update",
        "video_retake_prepare",
        "audio_player",
    ];
    for op in audited_ops {
        let spec = all.iter().find(|s| s.name == op).unwrap();
        assert_eq!(spec.input_schema["additionalProperties"], false, "{op}");
        let raw_schema = spec.input_schema.to_string();
        for forbidden in [
            "\"audio_mode\"",
            "\"forced\"",
            "\"dub\"",
            "\"prompt_neg\"",
            "\"cfg\"",
            "\"host_path\"",
            "\"credential\"",
            "\"api_key\"",
            "\"base_url\"",
        ] {
            assert!(!raw_schema.contains(forbidden), "{op} leaked {forbidden}");
        }
        if let Some(props) = spec.input_schema.get("properties").and_then(Value::as_object) {
            assert!(!props.contains_key("path"), "{op} exposed path");
        }
    }

    let retake_spec = all.iter().find(|s| s.name == "video_retake").unwrap();
    let mode_def = &retake_spec.input_schema["$defs"]["RetakeAudioMode"];
    let mode_values: Vec<&str> = mode_def["oneOf"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v["const"].as_str())
        .collect();
    assert_eq!(mode_values, vec!["keep_original", "replace_window_from_patch"]);

    assert!(Request::parse(Access::default(), "voice_cast_list", json!({})).is_ok());
    assert!(Request::parse(Access::default(), "voice_cast_list", json!({"path": "/tmp"})).is_err());
    for (op, sample) in [
        ("dialogue_track_update", json!({"node_id": 1})),
        ("dialogue_prepare_audio", json!({"node_id": 1, "target_duration_ms": 1000})),
        ("video_dialogue_mix", json!({"node_id": 1, "take_id": 2})),
    ] {
        assert!(Request::parse(Access::default(), op, sample.clone()).is_err());
        let mut with_unknown = sample.clone();
        with_unknown["host_path"] = json!("/etc/passwd");
        assert!(Request::parse(write_access(), op, with_unknown).is_err());
        assert!(Request::parse(write_access(), op, sample).is_ok());
    }

    let desktop_write = Access { write: true, desktop: true, ..Default::default() };
    assert!(
        Request::parse(
            desktop_write,
            "audio_player",
            json!({"action": "play", "node_id": 1, "start_ms": 200, "end_ms": 1200, "phone_filter": true})
        )
        .is_ok()
    );
    for bad in [
        json!({"action": "play", "node_id": 1, "start_ms": 1200, "end_ms": 1200}),
        json!({"action": "play", "node_id": 1, "start_ms": 1500, "end_ms": 1200}),
        json!({"action": "play", "node_id": 1, "end_ms": 0}),
        json!({"action": "play", "node_id": 1, "end_ms": 600_001}),
        json!({"action": "pause", "node_id": 1, "start_ms": 100}),
        json!({"action": "stop", "phone_filter": true}),
        json!({"action": "status", "end_ms": 500}),
    ] {
        assert!(
            Request::parse(desktop_write, "audio_player", bad.clone()).is_err(),
            "audio_player must reject {bad}"
        );
    }
}

#[cfg(feature = "http")]
#[test]
fn http_422_conflicts_read_media_confirm_fingerprint_and_mask_guards() {
    let env = DirectorEnv::new("dialogue-guards");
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
        services: vec![tela_profile(&mock.url, Some(2.0), false)],
        defaults: Default::default(),
    })
    .unwrap();

    let img = import_png(&mut s, &solid_png([180, 120, 90, 255]));
    let wav = synth_wav(&env.base, "line.wav", 440, 1.0);
    let audio = import_audio(&mut s, &wav);
    let video = call(
        &mut s,
        write_access(),
        "node_create",
        json!({"kind": "video", "position": [320, 0], "title": "电话镜头", "inputs": [img, audio]}),
    )
    .unwrap()["node_id"]
        .as_u64()
        .unwrap();

    let gen_no_media = Access { write: true, allow_generation: true, ..Default::default() };
    for (op, payload) in [
        (
            "generation_plan",
            json!({"node_id": video, "prompt": "开口", "audio_reference_ids": [audio], "performance_mode": "lip_sync"}),
        ),
        (
            "generation_plan",
            json!({"node_id": video, "prompt": "开口", "performance_mode": "lip_sync"}),
        ),
        (
            "video_generate",
            json!({"node_id": video, "prompt": "引导", "audio_reference_ids": [audio], "performance_mode": "voice_guide", "confirm": true}),
        ),
    ] {
        let err = call(&mut s, gen_no_media, op, payload).unwrap_err();
        assert!(err.contains("--read-media"), "{op}: {err}");
    }

    let plan_ls = call(
        &mut s,
        gen_media_access(),
        "generation_plan",
        json!({
            "node_id": video, "prompt": "自然开口说话", "reference_ids": [img],
            "audio_reference_ids": [audio], "video_mode": "reference", "seconds": 2,
            "generate_audio": true, "performance_mode": "lip_sync"
        }),
    )
    .unwrap();
    let fp_ls = plan_ls["input_fingerprint"].as_str().unwrap().to_owned();
    let plan_win = call(
        &mut s,
        gen_media_access(),
        "generation_plan",
        json!({
            "node_id": video, "prompt": "自然开口说话", "reference_ids": [img],
            "audio_reference_ids": [audio], "video_mode": "reference", "seconds": 2,
            "generate_audio": true, "performance_mode": "lip_sync",
            "lip_sync_window": {"start_ms": 300, "end_ms": 1500}
        }),
    )
    .unwrap();
    let fp_win = plan_win["input_fingerprint"].as_str().unwrap().to_owned();
    assert_ne!(fp_ls, fp_win, "v3 fingerprint must vary with lip_sync_window");

    let err_confirm = call(
        &mut s,
        gen_media_access(),
        "video_generate",
        json!({
            "node_id": video, "prompt": "自然开口说话", "reference_ids": [img],
            "audio_reference_ids": [audio], "video_mode": "reference", "seconds": 2,
            "generate_audio": true, "performance_mode": "lip_sync",
            "if_input_fingerprint": fp_ls, "confirm": false
        }),
    )
    .unwrap_err();
    assert!(err_confirm.contains("confirm=false"), "{err_confirm}");

    let err_fp = call(
        &mut s,
        gen_media_access(),
        "video_generate",
        json!({
            "node_id": video, "prompt": "自然开口说话", "reference_ids": [img],
            "audio_reference_ids": [audio], "video_mode": "reference", "seconds": 2,
            "generate_audio": true, "performance_mode": "lip_sync",
            "lip_sync_window": {"start_ms": 300, "end_ms": 1500},
            "if_input_fingerprint": fp_ls, "confirm": true
        }),
    )
    .unwrap_err();
    assert!(err_fp.contains("预检") || err_fp.contains("改变"), "{err_fp}");

    for extra in [
        json!({"performance_mode": "lip_sync"}),
        json!({"lip_sync_window": {"start_ms": 100, "end_ms": 500}}),
    ] {
        let mut req = json!({"node_id": img, "capability": "inpaint", "prompt": "局部修补"});
        for (k, v) in extra.as_object().unwrap() {
            req[k] = v.clone();
        }
        let err = call(&mut s, gen_media_access(), "generation_plan", req).unwrap_err();
        assert!(err.contains("蒙版"), "{err}");
    }

    let (ep_ro, _rx_ro) = paida_service::Endpoint::new(Access::default(), None);
    let link_ro = paida_service::LocalLink::open(ep_ro).unwrap();
    for (op, payload) in [
        ("dialogue_track_update", json!({"node_id": video})),
        ("dialogue_prepare_audio", json!({"node_id": video, "target_duration_ms": 1000})),
        ("video_dialogue_mix", json!({"node_id": video, "take_id": 1})),
    ] {
        let (code, _, body) = director_support::http_request(
            director_support::link_port(&link_ro),
            "POST",
            &format!("/v1/operations/{op}"),
            Some(link_ro.token()),
            Some(&payload),
            "application/json",
            None,
        );
        assert_eq!(code, 422, "{op}: {body}");
        assert!(body.contains("未获此操作权限"), "{op}: {body}");
    }
    drop(link_ro);

    let (ep_w, rx_w) = paida_service::Endpoint::new(write_access(), None);
    let link_w = paida_service::LocalLink::open(ep_w).unwrap();
    let port_w = director_support::link_port(&link_w);
    let token_w = link_w.token().to_owned();
    let stale_rev = s.revision + 55;
    let client = std::thread::spawn(move || {
        director_support::http_request(
            port_w,
            "POST",
            "/v1/operations/dialogue_track_update",
            Some(&token_w),
            Some(&json!({"node_id": video, "if_revision": stale_rev})),
            "application/json",
            None,
        )
    });
    let env_msg = rx_w.recv_timeout(Duration::from_secs(5)).unwrap();
    env_msg.respond(|req| dispatch::execute(&mut s, req));
    let (code_422, _, body_422) = client.join().unwrap();
    assert_eq!(code_422, 422, "{body_422}");
    assert!(body_422.contains("变化"), "{body_422}");
    drop(link_w);

    assert_eq!(*hits.lock().unwrap(), 0, "guards must never hit network");
}
