//! Integration and loopback HTTP/MCP authorization tests for Director
//! operations (`director_send`, `director_stop`, `director_history`,
//! `director_thread`, `director_decide`, `director_current`) and `audio_player`.
#[path = "director_mcp/support.rs"]
mod support;

use paida_core::{
    Session,
    audio::{AudioAsset, AudioCapability},
    canvas::Kind,
    project::{MEDIA, uid},
};
use paida_service::{
    Access, Endpoint, Options, Permission, catalogue,
    dispatch::{self, Request},
};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    ffi::OsString,
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
#[cfg(feature = "http")]
use support::{
    IsolatedEnv, MockChat, MockPlan, SYNTH_KEY, chat_catalogue, http_request, link_port,
    parse_mcp_json, write_png,
};

const DIRECTOR_OPS: [&str; 6] = [
    "director_send",
    "director_stop",
    "director_history",
    "director_thread",
    "director_decide",
    "director_current",
];

fn full_access() -> Access {
    Access {
        write: true,
        read_media: true,
        allow_generation: true,
        allow_director: true,
        allow_copy: true,
        desktop: true,
    }
}

fn director_text_access() -> Access {
    Access {
        write: true,
        allow_generation: true,
        allow_director: true,
        ..Default::default()
    }
}

fn director_media_access() -> Access {
    Access {
        write: true,
        read_media: true,
        allow_generation: true,
        allow_director: true,
        ..Default::default()
    }
}

fn parse_opts(args: &[&str], desktop: bool) -> Result<Options, String> {
    Options::parse(args.iter().map(OsString::from), desktop)
}

#[test]
fn director_and_audio_player_auth_matrix_discovery_and_cli_options() {
    let all = catalogue(full_access());
    let again = catalogue(full_access());
    assert_eq!(all.len(), 70);
    assert_eq!(
        all.iter()
            .map(|s| (s.name, &s.input_schema))
            .collect::<Vec<_>>(),
        again
            .iter()
            .map(|s| (s.name, &s.input_schema))
            .collect::<Vec<_>>()
    );

    let names: HashSet<&str> = all.iter().map(|s| s.name).collect();
    for forbidden in [
        "generation_configure",
        "settings_get",
        "credential_get",
        "connection_test",
        "plugin_install",
        "probe_service",
        "provider_save",
    ] {
        assert!(!names.contains(forbidden), "unexpected tool {forbidden}");
    }
    for name in DIRECTOR_OPS {
        let spec = all.iter().find(|s| s.name == name).unwrap();
        assert_eq!(spec.permission, Permission::Director);
        assert_eq!(spec.input_schema["type"], "object");
        assert_eq!(spec.input_schema["additionalProperties"], false);
    }
    let audio_spec = all.iter().find(|s| s.name == "audio_player").unwrap();
    assert_eq!(audio_spec.permission, Permission::Display);
    assert_eq!(audio_spec.input_schema["additionalProperties"], false);
    assert_eq!(
        audio_spec.input_schema["$defs"]["AudioPlayerAction"]["enum"],
        json!(["status", "play", "pause", "stop", "seek"])
    );

    for write in [false, true] {
        for read_media in [false, true] {
            for allow_generation in [false, true] {
                for allow_director in [false, true] {
                    for desktop in [false, true] {
                        let a = Access {
                            write,
                            read_media,
                            allow_generation,
                            allow_director,
                            allow_copy: false,
                            desktop,
                        };
                        let list = catalogue(a);
                        let dir_ok = write && allow_generation && allow_director;
                        let disp_ok = write && desktop;
                        for op in DIRECTOR_OPS {
                            assert_eq!(list.iter().any(|s| s.name == op), dir_ok, "{op} {a:?}");
                        }
                        assert_eq!(list.iter().any(|s| s.name == "audio_player"), disp_ok);
                        assert_eq!(
                            Request::parse(a, "director_history", json!({})).is_ok(),
                            dir_ok
                        );
                        assert_eq!(
                            Request::parse(
                                a,
                                "director_send",
                                json!({"prompt":"hi","confirm":true})
                            )
                            .is_ok(),
                            dir_ok
                        );
                        assert_eq!(
                            Request::parse(
                                a,
                                "director_send",
                                json!({"prompt":"hi","include_images":true,"confirm":true})
                            )
                            .is_ok(),
                            dir_ok && read_media
                        );
                        assert_eq!(
                            Request::parse(a, "audio_player", json!({"action":"status"})).is_ok(),
                            disp_ok
                        );
                    }
                }
            }
        }
    }

    assert!(
        Request::parse(
            director_media_access(),
            "director_send",
            json!({"prompt":"hi"})
        )
        .is_err()
    );
    assert!(
        Request::parse(
            director_media_access(),
            "director_send",
            json!({"prompt":"hi","confirm":false})
        )
        .is_err()
    );
    assert!(
        Request::parse(
            director_text_access(),
            "director_send",
            json!({"prompt":"hi","include_images":true,"confirm":true})
        )
        .is_err()
    );
    assert!(
        Request::parse(
            director_media_access(),
            "director_send",
            json!({"prompt":"hi","confirm":true,"host_path":"/etc/passwd"})
        )
        .is_err()
    );
    assert!(
        Request::parse(
            director_media_access(),
            "director_decide",
            json!({"thread_id":1,"message_id":2,"call_id":"c1"})
        )
        .is_err()
    );
    assert!(
        Request::parse(
            director_media_access(),
            "director_decide",
            json!({"thread_id":1,"message_id":2,"call_id":"c1","approve":true})
        )
        .is_ok()
    );
    for bad_audio in [
        json!({"action":"play","path":"/tmp/a.wav"}),
        json!({"action":"expand"}),
        json!({"action":"next_frame"}),
        json!({"action":"status","data_base64":"UklGR"}),
    ] {
        assert!(Request::parse(full_access(), "audio_player", bad_audio).is_err());
    }

    let mut preview = Session::default();
    let err = dispatch::execute(
        &mut preview,
        Request::parse(full_access(), "audio_player", json!({"action":"status"})).unwrap(),
    )
    .unwrap_err();
    assert!(err.contains("未连接桌面播放器"), "{err}");

    let dir = std::env::temp_dir().join(format!("paida-cli-dir-{}", uid()));
    fs::create_dir_all(&dir).unwrap();
    let p = dir.to_str().unwrap();
    assert!(parse_opts(&["--project", p, "--allow-director"], false).is_err());
    assert!(parse_opts(&["--project", p, "--write", "--allow-director"], false).is_err());
    assert!(
        parse_opts(
            &["--project", p, "--allow-generation", "--allow-director"],
            false
        )
        .is_err()
    );
    let default_gen =
        parse_opts(&["--project", p, "--write", "--allow-generation"], false).unwrap();
    assert!(!default_gen.access.allow_director);
    let granted = parse_opts(
        &[
            "--project",
            p,
            "--write",
            "--allow-generation",
            "--allow-director",
        ],
        false,
    )
    .unwrap();
    assert!(
        granted.access.allow_director
            && granted.access.allow_generation
            && !granted.access.read_media
    );
    let _ = fs::remove_dir_all(dir);
}

#[cfg(feature = "http")]
#[test]
fn director_mcp_http_loopback_lifecycle_security_and_isolation() {
    let env = IsolatedEnv::new("loopback");
    let proj_a = env.base.join("proj-a");
    let proj_b = env.base.join("proj-b");

    let mut session = Session::open(proj_a).unwrap();
    let text_id = session
        .create(Kind::Text, [0., 0.], "开场", "旧提示")
        .unwrap();
    let img_id = session
        .create(Kind::Image, [200., 0.], "海报", "站台")
        .unwrap();
    let img_rel = format!("{MEDIA}/still.png");
    write_png(&session.root, &img_rel);
    session.board.nodes.get_mut(&img_id).unwrap().image = Some(PathBuf::from(&img_rel));
    let audio_id = session
        .create(Kind::Audio, [400., 0.], "旁白", "轻声")
        .unwrap();
    let wav_rel = format!("{MEDIA}/narration.wav");
    let wav_path = session.root.join(&wav_rel);
    fs::create_dir_all(wav_path.parent().unwrap()).unwrap();
    fs::write(&wav_path, b"RIFFxxxxWAVE_SECRET_AUDIO_BYTES").unwrap();
    let mut asset = AudioAsset::new(7, PathBuf::from(&wav_rel), 3_500, vec![10, 200]);
    asset.capability = Some(AudioCapability::Speech);
    session.board.nodes.get_mut(&audio_id).unwrap().audio = Some(asset);

    let mock = MockChat::start(vec![
        MockPlan::Text("元数据已收到"),
        MockPlan::Text("图文已收到"),
        MockPlan::ToolCall {
            call_id: "call_rev_1",
            name: "revise_prompt",
            arguments: json!({"node_id": text_id, "prompt": "新提示词"}),
        },
        MockPlan::ToolCall {
            call_id: "call_stale_1",
            name: "revise_prompt",
            arguments: json!({"node_id": text_id, "prompt": "过期修改"}),
        },
        MockPlan::HangFirst,
    ]);
    session.services = chat_catalogue(&mock.base_url);

    // 1. Without allow_director, all director ops stay hidden and denied.
    let (ep_no_dir, _) = Endpoint::new(
        Access {
            write: true,
            allow_generation: true,
            ..Default::default()
        },
        None,
    );
    let link_no_dir = paida_service::LocalLink::open(ep_no_dir).unwrap();
    let p0 = link_port(&link_no_dir);
    let (st0, _, ops0) = http_request(
        p0,
        "GET",
        "/v1/operations",
        Some(link_no_dir.token()),
        None,
        "application/json",
        None,
    );
    assert_eq!(st0, 200);
    for op in DIRECTOR_OPS {
        assert!(!ops0.contains(op), "{op} leaked without allow_director");
    }
    let (deny0, _, _) = http_request(
        p0,
        "POST",
        "/v1/operations/director_history",
        Some(link_no_dir.token()),
        Some(&json!({})),
        "application/json",
        None,
    );
    assert_eq!(deny0, 422);
    drop(link_no_dir);

    // 2. With allow_director (NO read_media): history/current work, images denied.
    let (ep_txt, rx_txt) = Endpoint::new(director_text_access(), None);
    let link_txt = paida_service::LocalLink::open(ep_txt).unwrap();
    let p1 = link_port(&link_txt);
    let stop1 = Arc::new(AtomicBool::new(false));
    let stop1_c = stop1.clone();
    let owner1 = thread::spawn(move || {
        while !stop1_c.load(Ordering::Acquire) {
            session.director_tick();
            if let Ok(req) = rx_txt.recv_timeout(Duration::from_millis(20)) {
                req.respond(|r| dispatch::execute(&mut session, r));
            }
        }
        session
    });
    let tok1 = link_txt.token();
    let (sh, _, bh) = http_request(
        p1,
        "POST",
        "/v1/operations/director_history",
        Some(tok1),
        Some(&json!({})),
        "application/json",
        None,
    );
    assert_eq!(sh, 200, "{bh}");
    assert_eq!(
        serde_json::from_str::<Value>(&bh).unwrap()["threads"],
        json!([])
    );
    let (sc, _, bc) = http_request(
        p1,
        "POST",
        "/v1/operations/director_current",
        Some(tok1),
        Some(&json!({})),
        "application/json",
        None,
    );
    assert_eq!(sc, 200, "{bc}");
    let cur0: Value = serde_json::from_str(&bc).unwrap();
    assert_eq!(cur0["busy"], false);
    assert!(cur0["thread"].is_null());
    let (s_img_deny, _, _) = http_request(
        p1,
        "POST",
        "/v1/operations/director_send",
        Some(tok1),
        Some(&json!({"prompt":"看图","references":[img_id],"include_images":true,"confirm":true})),
        "application/json",
        None,
    );
    assert_eq!(s_img_deny, 422);
    assert_eq!(mock.hits.load(Ordering::SeqCst), 0);
    drop(link_txt);
    stop1.store(true, Ordering::Release);
    let mut session = owner1.join().unwrap();

    // 3. Full Director + read_media loopback session over MCP + REST.
    let (ep, inbox) = Endpoint::new(director_media_access(), None);
    let link = paida_service::LocalLink::open(ep).unwrap();
    let port = link_port(&link);
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = stop.clone();
    let owner = thread::spawn(move || {
        while !stop_c.load(Ordering::Acquire) {
            session.director_tick();
            if let Ok(req) = inbox.recv_timeout(Duration::from_millis(20)) {
                req.respond(|r| dispatch::execute(&mut session, r));
            }
        }
        session
    });
    let tok = link.token();

    let (si, sid, bi) = http_request(
        port,
        "POST",
        "/mcp",
        Some(tok),
        Some(&json!({
            "jsonrpc":"2.0","id":1,"method":"initialize",
            "params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"t","version":"1"}}
        })),
        "application/json, text/event-stream",
        None,
    );
    assert_eq!(si, 200, "{bi}");
    let (sl, _, bl) = http_request(
        port,
        "POST",
        "/mcp",
        Some(tok),
        Some(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})),
        "application/json, text/event-stream",
        sid.as_deref(),
    );
    assert_eq!(sl, 200, "{bl}");
    for op in DIRECTOR_OPS {
        assert!(bl.contains(op), "missing {op}");
    }

    let (_, _, b_nc) = http_request(
        port,
        "POST",
        "/mcp",
        Some(tok),
        Some(
            &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"director_send","arguments":{"prompt":"no","confirm":false}}}),
        ),
        "application/json, text/event-stream",
        sid.as_deref(),
    );
    assert_eq!(parse_mcp_json(&b_nc)["result"]["isError"], true);
    assert_eq!(mock.hits.load(Ordering::SeqCst), 0);

    let wait_cur = |expected_busy: bool| -> Value {
        let start = Instant::now();
        loop {
            let (st, _, b) = http_request(
                port,
                "POST",
                "/v1/operations/director_current",
                Some(tok),
                Some(&json!({})),
                "application/json",
                None,
            );
            assert_eq!(st, 200, "{b}");
            let v: Value = serde_json::from_str(&b).unwrap();
            if v["busy"] == expected_busy {
                return v;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "stuck: {v}");
            thread::sleep(Duration::from_millis(20));
        }
    };

    // Turn 1: Audio metadata only.
    let (s1, _, b1) = http_request(
        port,
        "POST",
        "/mcp",
        Some(tok),
        Some(
            &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"director_send","arguments":{"prompt":"检查旁白","references":[audio_id],"include_images":false,"confirm":true}}}),
        ),
        "application/json, text/event-stream",
        sid.as_deref(),
    );
    assert_eq!(s1, 200, "{b1}");
    let tid = parse_mcp_json(&b1)["result"]["structuredContent"]["thread_id"]
        .as_u64()
        .unwrap();
    let cur1 = wait_cur(false);
    assert_eq!(cur1["thread"]["id"], tid);
    assert!(
        cur1["thread"]["messages"][1]["text"]
            .as_str()
            .unwrap()
            .contains("元数据已收到")
    );

    // Turn 2: Mixed audio + image with include_images=true.
    let (s2, _, b2) = http_request(
        port,
        "POST",
        "/v1/operations/director_send",
        Some(tok),
        Some(
            &json!({"thread_id":tid,"prompt":"分析图文","references":[audio_id,img_id],"include_images":true,"confirm":true}),
        ),
        "application/json",
        None,
    );
    assert_eq!(s2, 200, "{b2}");
    let _cur2 = wait_cur(false);

    // Turn 3: Tool proposal -> explicit approve + replay denied.
    let (s3, _, b3) = http_request(
        port,
        "POST",
        "/v1/operations/director_send",
        Some(tok),
        Some(
            &json!({"thread_id":tid,"prompt":"修改提示","references":[text_id],"tools":true,"confirm":true}),
        ),
        "application/json",
        None,
    );
    assert_eq!(s3, 200, "{b3}");
    let cur3 = wait_cur(false);
    let msg3 = cur3["thread"]["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap();
    let mid3 = msg3["id"].as_u64().unwrap();
    assert_eq!(msg3["proposals"][0]["call_id"], "call_rev_1");

    for bad in [
        json!({"thread_id":tid,"message_id":mid3+1,"call_id":"call_rev_1","approve":true}),
        json!({"thread_id":tid,"message_id":mid3,"call_id":"wrong","approve":true}),
        json!({"thread_id":tid,"message_id":mid3,"call_id":"call_rev_1"}),
    ] {
        let (st, _, _) = http_request(
            port,
            "POST",
            "/v1/operations/director_decide",
            Some(tok),
            Some(&bad),
            "application/json",
            None,
        );
        assert_eq!(st, 422);
    }
    let (sd, _, bd) = http_request(
        port,
        "POST",
        "/v1/operations/director_decide",
        Some(tok),
        Some(&json!({"thread_id":tid,"message_id":mid3,"call_id":"call_rev_1","approve":true})),
        "application/json",
        None,
    );
    assert_eq!(sd, 200, "{bd}");
    assert_eq!(
        serde_json::from_str::<Value>(&bd).unwrap()["affected_nodes"],
        json!([text_id])
    );
    let (replay, _, _) = http_request(
        port,
        "POST",
        "/v1/operations/director_decide",
        Some(tok),
        Some(&json!({"thread_id":tid,"message_id":mid3,"call_id":"call_rev_1","approve":true})),
        "application/json",
        None,
    );
    assert_eq!(replay, 422);
    let (_, _, ng) = http_request(
        port,
        "POST",
        "/v1/operations/node_get",
        Some(tok),
        Some(&json!({"node_id":text_id})),
        "application/json",
        None,
    );
    assert_eq!(
        serde_json::from_str::<Value>(&ng).unwrap()["prompt"],
        "新提示词"
    );

    // Turn 4: Stale reference guard rejects decision after canvas mutation.
    let (s4, _, b4) = http_request(
        port,
        "POST",
        "/v1/operations/director_send",
        Some(tok),
        Some(
            &json!({"thread_id":tid,"prompt":"再改一次","references":[text_id],"tools":true,"confirm":true}),
        ),
        "application/json",
        None,
    );
    assert_eq!(s4, 200, "{b4}");
    let cur4 = wait_cur(false);
    let mid4 = cur4["thread"]["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let (su, _, _) = http_request(
        port,
        "POST",
        "/v1/operations/node_update",
        Some(tok),
        Some(&json!({"node_id":text_id,"prompt":"人工已改"})),
        "application/json",
        None,
    );
    assert_eq!(su, 200);
    let (stale, _, _) = http_request(
        port,
        "POST",
        "/v1/operations/director_decide",
        Some(tok),
        Some(&json!({"thread_id":tid,"message_id":mid4,"call_id":"call_stale_1","approve":true})),
        "application/json",
        None,
    );
    assert_eq!(stale, 422);

    // Turn 5: Cooperative stop cancels streaming turn.
    let (s5, _, b5) = http_request(
        port,
        "POST",
        "/v1/operations/director_send",
        Some(tok),
        Some(&json!({"prompt":"长回复","confirm":true})),
        "application/json",
        None,
    );
    assert_eq!(s5, 200, "{b5}");
    let tid5 = serde_json::from_str::<Value>(&b5).unwrap()["thread_id"]
        .as_u64()
        .unwrap();
    let wait_delta = Instant::now();
    loop {
        let (_, _, bc) = http_request(
            port,
            "POST",
            "/v1/operations/director_current",
            Some(tok),
            Some(&json!({})),
            "application/json",
            None,
        );
        let cur: Value = serde_json::from_str(&bc).unwrap();
        if cur["thread"]["messages"]
            .as_array()
            .and_then(|m| m.last())
            .and_then(|m| m["text"].as_str())
            .is_some_and(|t| t.contains("开始"))
        {
            break;
        }
        assert!(
            wait_delta.elapsed() < Duration::from_secs(5),
            "no delta: {cur}"
        );
        thread::sleep(Duration::from_millis(10));
    }
    let (ss, _, bs) = http_request(
        port,
        "POST",
        "/v1/operations/director_stop",
        Some(tok),
        Some(&json!({"thread_id":tid5})),
        "application/json",
        None,
    );
    assert_eq!(ss, 200, "{bs}");
    let cur5 = wait_cur(false);
    assert_eq!(
        cur5["thread"]["messages"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()["state"],
        "stopped"
    );

    // Viewing history / thread never triggers extra requests and leaks no secrets or paths.
    let hits_before = mock.hits.load(Ordering::SeqCst);
    let (sh2, _, bh2) = http_request(
        port,
        "POST",
        "/v1/operations/director_history",
        Some(tok),
        Some(&json!({})),
        "application/json",
        None,
    );
    assert_eq!(sh2, 200, "{bh2}");
    let (st2, _, bt2) = http_request(
        port,
        "POST",
        "/v1/operations/director_thread",
        Some(tok),
        Some(&json!({"thread_id":tid})),
        "application/json",
        None,
    );
    assert_eq!(st2, 200, "{bt2}");
    assert_eq!(mock.hits.load(Ordering::SeqCst), hits_before);
    for text in [&bh2, &bt2, &cur1.to_string(), &cur5.to_string()] {
        assert!(!text.contains(SYNTH_KEY));
        assert!(!text.contains(tok));
        assert!(!text.contains(&mock.base_url));
        assert!(!text.contains(&env.base.to_string_lossy().to_string()));
        assert!(!text.contains("SECRET_AUDIO_BYTES"));
    }

    let bodies = mock.bodies.lock().unwrap();
    assert_eq!(bodies.len(), 5);
    let b_t1 = bodies[0].to_string();
    let b_t2 = bodies[1].to_string();
    assert!(!b_t1.contains("SECRET_AUDIO_BYTES") && !b_t1.contains("data:image/"));
    assert!(!b_t2.contains("SECRET_AUDIO_BYTES") && b_t2.matches("data:image/").count() == 1);
    drop(bodies);

    // Cross-project isolation check on project B.
    let other = Session::open(proj_b).unwrap();
    assert!(other.director_history().unwrap().is_empty());
    assert!(other.director_thread(tid).is_err());

    drop(link);
    stop.store(true, Ordering::Release);
    let _ = owner.join().unwrap();
}

// The caller can pick a configured level, not an expression or arbitrary JSON.
// Confirm that the mapping survives the whole chain through the real encoder.
#[cfg(feature = "http")]
#[test]
fn reasoning_level_uses_local_configuration_and_preserves_director_consent() {
    use paida_core::generation::{Catalogue, Settings, TextAdvanced, TextField};
    let env = IsolatedEnv::new("reasoning");
    let mut session = Session::open(env.base.join("book")).unwrap();
    let mock = MockChat::start(vec![MockPlan::Text("收到"), MockPlan::Text("继续")]);
    let mut p = chat_catalogue(&mock.base_url).profiles()[0].clone();
    p.models[0].text_model.as_mut().unwrap().advanced = Some(TextAdvanced {
        reasoning_levels: vec!["low".into(), "high".into()],
        reasoning_mapping: r#"{"reasoning_effort": reasoningLevel == "high" ? "high" : "minimal"}"#
            .into(),
        manual: [TextField::Mapping].into(),
        ..Default::default()
    });
    let summary = p.summary();
    assert_eq!(
        summary["models"][0]["text_capabilities"]["reasoning_levels"],
        json!(["low", "high"])
    );
    assert!(!summary.to_string().contains("minimal"));
    session.services = Catalogue::new(Settings {
        services: vec![p],
        ..Default::default()
    })
    .unwrap();

    let command = |args| Request::parse(director_text_access(), "director_send", args);
    let request = json!({"prompt":"写一个分镜", "reasoning_level":"low","confirm":true});
    assert!(Request::parse(Access::default(), "director_send", request.clone()).is_err());
    for field in ["reasoning_mapping", "reasoning_effort", "body", "headers"] {
        let mut altered = request.clone();
        altered[field] = json!("override");
        assert!(command(altered).is_err());
    }
    assert!(command(json!({"prompt":"内容", "reasoning_level":"high","confirm":false})).is_err());
    let invalid =
        command(json!({"prompt":"内容", "reasoning_level":"unknown","confirm":true})).unwrap();
    assert!(
        dispatch::execute(&mut session, invalid)
            .unwrap_err()
            .contains("推理等级")
    );
    assert_eq!(mock.hits.load(Ordering::SeqCst), 0);
    assert!(session.director_current().is_none());
    for args in [request, json!({"prompt":"继续", "confirm":true})] {
        dispatch::execute(&mut session, command(args).unwrap()).unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while session.director_busy() {
            session.director_tick();
            assert!(Instant::now() < until);
            thread::sleep(Duration::from_millis(8));
        }
    }
    let sent = mock.bodies.lock().unwrap();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0]["reasoning_effort"], "minimal");
    assert_eq!(sent[0]["model"], "director-v1");
    assert!(sent[0]["messages"].is_array() && sent[0]["stream"] == true);
    assert!(sent[1].get("reasoning_effort").is_none());
    assert!(!sent[0].to_string().contains("reasoningLevel"));
}
