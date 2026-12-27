//! Integration tests for `audio_plan` and `audio_generate` across the
//! command bus, host bridge, HTTP API, and MCP server with full auth matrix.
use paida_core::{
    Session,
    audio::AudioCapability,
    canvas::Kind,
    generation::{
        Capability, Catalogue, Credential, Driver, ModelEntry, ModelModality, Profile, Settings,
    },
    media,
    project::uid,
};
use paida_service::{
    Access, Endpoint, Operation, Permission, catalogue,
    dispatch::{self, Request},
    host::{self, Reply},
    operations::{AudioGenerate, AudioPlan},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct IsolatedEnv {
    base: PathBuf,
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl IsolatedEnv {
    fn new(tag: &str) -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let base = std::env::temp_dir().join(format!("paida-svc-audio-jobs-{tag}-{}", uid()));
        fs::create_dir_all(&base).unwrap();
        unsafe {
            std::env::set_var("PAIDA_TASK_JOURNAL_PATH", base.join("tasks.json"));
            std::env::set_var("PAIDA_RECEIPTS_PATH", base.join("receipts.json"));
            std::env::set_var("PAIDA_SVC_AUDIO_KEY", "mock-svc-audio-placeholder-02");
        }
        Self {
            base,
            _guard: guard,
        }
    }
}

impl Drop for IsolatedEnv {
    fn drop(&mut self) {
        unsafe {
            std::env::remove_var("PAIDA_TASK_JOURNAL_PATH");
            std::env::remove_var("PAIDA_RECEIPTS_PATH");
            std::env::remove_var("PAIDA_SVC_AUDIO_KEY");
        }
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn gen_access() -> Access {
    Access {
        write: true,
        allow_generation: true,
        ..Default::default()
    }
}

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

fn synth_wav(dir: &Path, name: &str) -> Vec<u8> {
    let out = dir.join(name);
    media::capture(
        Command::new(media::binary("ffmpeg"))
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=520:duration=0.35",
                "-ac",
                "1",
                "-ar",
                "24000",
                "-c:a",
                "pcm_s16le",
                "-y",
            ])
            .arg(&out),
    )
    .unwrap();
    fs::read(&out).unwrap()
}

fn spawn_mock(wav: Vec<u8>, hits: Arc<AtomicUsize>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let wav = Arc::new(wav);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let wav = wav.clone();
            let hits = hits.clone();
            thread::spawn(move || {
                let mut s = stream;
                let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    match s.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&chunk[..n]);
                            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                let head = String::from_utf8_lossy(&buf[..pos]).to_string();
                                let cl = head
                                    .lines()
                                    .find_map(|l| {
                                        let (k, v) = l.split_once(':')?;
                                        k.eq_ignore_ascii_case("content-length")
                                            .then(|| v.trim().parse::<usize>().ok())
                                            .flatten()
                                    })
                                    .unwrap_or(0);
                                if buf.len() >= pos + 4 + cl {
                                    break;
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
                let raw = String::from_utf8_lossy(&buf);
                let (status, ctype, payload) = if raw.starts_with("POST /audio/speech ") {
                    hits.fetch_add(1, Ordering::SeqCst);
                    (200, "audio/wav", wav.as_ref().clone())
                } else {
                    (404, "application/json", br#"{}"#.to_vec())
                };
                let resp = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = s.write_all(resp.as_bytes());
                let _ = s.write_all(&payload);
                let _ = s.flush();
            });
        }
    });
    format!("http://{addr}")
}

fn speech_catalogue(base_url: String) -> Catalogue {
    let mut profile = Profile::new(Driver::Openai, "svc-speech".into());
    profile.name = "Speech Mock".into();
    profile.base_url = base_url;
    profile.model = "tts-v1".into();
    profile.capabilities = vec![Capability::Speech];
    profile.credential = Some(Credential::Env("PAIDA_SVC_AUDIO_KEY".into()));
    let mut model = ModelEntry::new("tts-v1".into(), ModelModality::Audio);
    model.capabilities = vec![Capability::Speech];
    model.voices = vec!["alloy".into(), "echo".into()];
    profile.models = vec![model];
    let mut defaults = BTreeMap::new();
    defaults.insert(Capability::Speech, "svc-speech".into());
    Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults,
    })
    .unwrap()
}

fn call(session: &mut Session, access: Access, name: &str, args: Value) -> Result<Value, String> {
    dispatch::execute(session, Request::parse(access, name, args)?)
}

fn wait_task(session: &mut Session, task_id: u64) -> Value {
    let start = Instant::now();
    loop {
        session.collect_media();
        let receipt = call(
            session,
            Access::default(),
            "task_get",
            json!({"task_id": task_id}),
        )
        .unwrap();
        let status = receipt["status"].as_str().unwrap();
        if !matches!(status, "running" | "stopping") {
            return receipt;
        }
        assert!(start.elapsed() < Duration::from_secs(20));
        thread::sleep(Duration::from_millis(15));
    }
}

#[test]
fn audio_operations_auth_matrix_schema_and_explicit_refusal() {
    let all = catalogue(full_access());
    for name in ["audio_plan", "audio_generate"] {
        let spec = all.iter().find(|s| s.name == name).unwrap();
        assert_eq!(spec.permission, Permission::Generation);
        assert_eq!(spec.input_schema["additionalProperties"], false);
        let props = spec.input_schema["properties"].as_object().unwrap();
        for field in [
            "node_id",
            "prompt",
            "service",
            "model",
            "capability",
            "voice",
            "seconds",
            "request_id",
        ] {
            assert!(props.contains_key(field), "{name} missing {field}");
        }
        assert_eq!(props.contains_key("confirm"), name == "audio_generate");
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
            for name in ["audio_plan", "audio_generate"] {
                assert_eq!(list.iter().any(|s| s.name == name), allowed);
            }
            let plan_res = Request::parse(
                access,
                "audio_plan",
                json!({"node_id": 1, "prompt": "hi", "capability": "speech"}),
            );
            assert_eq!(plan_res.is_ok(), allowed);

            let typed_plan = Operation::AudioPlan(AudioPlan {
                node_id: 1,
                prompt: "hi".into(),
                service: None,
                model: None,
                capability: AudioCapability::Speech,
                voice: None,
                seconds: None,
                request_id: None,
            });
            assert_eq!(Request::checked(access, typed_plan, None).is_ok(), allowed);

            for confirm in [false, true] {
                let gen_res = Request::parse(
                    access,
                    "audio_generate",
                    json!({
                        "node_id": 1,
                        "prompt": "hi",
                        "capability": "speech",
                        "confirm": confirm
                    }),
                );
                assert_eq!(gen_res.is_ok(), allowed && confirm);

                let typed_gen = Operation::AudioGenerate(AudioGenerate {
                    node_id: 1,
                    prompt: "hi".into(),
                    service: None,
                    model: None,
                    capability: AudioCapability::Speech,
                    voice: None,
                    seconds: None,
                    request_id: None,
                    confirm,
                });
                assert_eq!(
                    Request::checked(access, typed_gen, None).is_ok(),
                    allowed && confirm
                );
            }
        }
    }

    // Reject unknown / unsafe fields.
    for (name, bad) in [
        (
            "audio_plan",
            json!({"node_id": 1, "prompt": "hi", "capability": "speech", "host_path": "/tmp"}),
        ),
        (
            "audio_plan",
            json!({"node_id": 1, "prompt": "hi", "capability": "speech", "confirm": true}),
        ),
        (
            "audio_generate",
            json!({"node_id": 1, "prompt": "hi", "capability": "speech", "confirm": true, "references": [1]}),
        ),
    ] {
        assert!(Request::parse(gen_access(), name, bad).is_err(), "{name}");
    }
}

#[test]
fn audio_plan_and_generate_through_host_command_bus_and_reopen() {
    let env = IsolatedEnv::new("host");
    let wav = synth_wav(&env.base, "host.wav");
    let hits = Arc::new(AtomicUsize::new(0));
    let mock_url = spawn_mock(wav, hits.clone());

    let proj = env.base.join("proj");
    let audio_id;
    let second_id;
    {
        let mut s = Session::open(proj.clone()).unwrap();
        s.services = speech_catalogue(mock_url.clone());
        audio_id = s.create(Kind::Audio, [0., 0.], "旁白", "").unwrap();

        let plan_req = Request::parse(
            gen_access(),
            "audio_plan",
            json!({
                "node_id": audio_id,
                "prompt": "欢迎来到拍嗒",
                "capability": "speech",
                "voice": "echo"
            }),
        )
        .unwrap();
        let Reply::Applied {
            value: plan,
            changes,
        } = host::commit(&mut s, plan_req).unwrap()
        else {
            panic!("unexpected playback reply");
        };
        assert!(changes.queued.is_none());
        assert!(!changes.revised);
        assert_eq!(plan["service_id"], "svc-speech");
        assert_eq!(plan["model"], "tts-v1");
        assert_eq!(plan["voices"], json!(["alloy", "echo"]));
        assert_eq!(hits.load(Ordering::SeqCst), 0);

        // Negative: audio_plan fails clearly on wrong capability/provider.
        assert!(
            call(
                &mut s,
                gen_access(),
                "audio_plan",
                json!({
                    "node_id": audio_id,
                    "prompt": "drums",
                    "capability": "music"
                }),
            )
            .is_err()
        );

        let gen_req = Request::parse(
            gen_access(),
            "audio_generate",
            json!({
                "node_id": audio_id,
                "prompt": "欢迎来到拍嗒",
                "capability": "speech",
                "voice": "echo",
                "request_id": "svc-req-1",
                "confirm": true
            }),
        )
        .unwrap();
        let Reply::Applied {
            value: queued,
            changes,
        } = host::commit(&mut s, gen_req).unwrap()
        else {
            panic!("unexpected playback reply");
        };
        let task_id = changes.queued.unwrap();
        assert_eq!(queued["task_id"], task_id);
        assert_eq!(queued["status"], "queued");

        let done = wait_task(&mut s, task_id);
        assert_eq!(done["status"], "completed", "{done}");
        assert_eq!(done["node_id"], audio_id);
        assert_eq!(done["kind"], "speech");
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        // node_get / task_list expose safe metadata without leaking URL, key, or path.
        let got = call(
            &mut s,
            Access::default(),
            "node_get",
            json!({"node_id": audio_id}),
        )
        .unwrap();
        let list = call(&mut s, Access::default(), "task_list", json!({})).unwrap();
        let blob = format!("{plan}{got}{list}");
        assert!(!blob.contains(&mock_url));
        assert!(!blob.contains("mock-svc-audio-placeholder-02"));
        assert!(!blob.contains(&env.base.to_string_lossy().to_string()));
        assert_eq!(got["audio"]["capability"], "speech");
        assert_eq!(got["audio"]["generation"]["model"], "tts-v1");

        // Second generate without request_id creates linked sibling without overwriting first.
        let t2 = call(
            &mut s,
            gen_access(),
            "audio_generate",
            json!({
                "node_id": audio_id,
                "prompt": "第二句",
                "capability": "speech",
                "voice": "alloy",
                "confirm": true
            }),
        )
        .unwrap()["task_id"]
            .as_u64()
            .unwrap();
        let done2 = wait_task(&mut s, t2);
        assert_eq!(done2["status"], "completed", "{done2}");
        second_id = done2["node_id"].as_u64().unwrap();
        assert_ne!(second_id, audio_id);

        assert!(s.undo());
        assert!(s.node(second_id).is_err());
        assert!(s.node(audio_id).unwrap().audio.is_some());
        assert!(s.redo());
        assert!(s.node(second_id).is_ok());

        call(&mut s, gen_access(), "project_save", json!({})).unwrap();
    }

    let reopened = Session::open(proj).unwrap();
    assert!(reopened.node(audio_id).unwrap().audio.is_some());
    assert!(reopened.node(second_id).unwrap().audio.is_some());
}

#[cfg(feature = "http")]
fn http_request(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&Value>,
    accept: &str,
    session_id: Option<&str>,
) -> (u16, Option<String>, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let payload = body
        .map(|b| serde_json::to_vec(b).unwrap())
        .unwrap_or_default();
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: {accept}\r\nConnection: close\r\n"
    );
    if let Some(tok) = token {
        req.push_str(&format!("Authorization: Bearer {tok}\r\n"));
    }
    if let Some(sid) = session_id {
        req.push_str(&format!("Mcp-Session-Id: {sid}\r\n"));
    }
    if body.is_some() {
        req.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            payload.len()
        ));
    }
    req.push_str("\r\n");
    // A denied request can receive its response before the body is read.
    // Write the small fixture as one request so the server cannot close
    // between separate header/body writes and reset this TCP connection.
    let mut request = req.into_bytes();
    request.extend_from_slice(&payload);
    stream.write_all(&request).unwrap();
    stream.flush().unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let header_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..header_end]).into_owned();
    let resp_body = if header_end + 4 <= raw.len() {
        &raw[header_end + 4..]
    } else {
        &[]
    };
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(0);
    let sid = head.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.eq_ignore_ascii_case("mcp-session-id")
            .then(|| v.trim().to_owned())
    });
    let chunked = head.lines().any(|l| {
        l.split_once(':').is_some_and(|(k, v)| {
            k.eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
        })
    });
    let decoded_bytes = if chunked {
        let mut out = Vec::new();
        let mut rest = resp_body;
        while let Some(pos) = rest.windows(2).position(|w| w == b"\r\n") {
            let len_line = String::from_utf8_lossy(&rest[..pos]);
            let len_hex = len_line.split(';').next().unwrap_or("").trim();
            let size = usize::from_str_radix(len_hex, 16).unwrap_or(0);
            if size == 0 {
                break;
            }
            let start = pos + 2;
            let end = start.saturating_add(size).min(rest.len());
            out.extend_from_slice(&rest[start..end]);
            rest = if end + 2 <= rest.len() {
                &rest[end + 2..]
            } else {
                &[]
            };
        }
        out
    } else {
        resp_body.to_vec()
    };
    (
        status,
        sid,
        String::from_utf8_lossy(&decoded_bytes).into_owned(),
    )
}

#[cfg(feature = "http")]
fn parse_mcp_json(body: &str) -> Value {
    if let Some(json_str) = body
        .lines()
        .filter_map(|l| l.strip_prefix("data:"))
        .map(str::trim)
        .find(|s| s.starts_with('{'))
    {
        return serde_json::from_str(json_str).unwrap();
    }
    serde_json::from_str(body).unwrap_or_else(|e| panic!("bad mcp json {e}: {body:?}"))
}

#[cfg(feature = "http")]
#[test]
fn http_and_mcp_enforce_auth_and_execute_audio_plan_and_generate() {
    let env = IsolatedEnv::new("http-mcp");
    let wav = synth_wav(&env.base, "http.wav");
    let hits = Arc::new(AtomicUsize::new(0));
    let mock_url = spawn_mock(wav, hits.clone());

    let mut session = Session::open(env.base.join("proj")).unwrap();
    session.services = speech_catalogue(mock_url);
    let audio_id = session.create(Kind::Audio, [0., 0.], "对白", "").unwrap();

    // 1. Write-only LocalLink denies both tools over HTTP and MCP.
    let (ro_ep, _ro_rx) = Endpoint::new(
        Access {
            write: true,
            ..Default::default()
        },
        None,
    );
    let ro_link = paida_service::LocalLink::open(ro_ep).unwrap();
    let ro_port: u16 = ro_link
        .url
        .trim_start_matches("http://127.0.0.1:")
        .trim_end_matches("/mcp")
        .parse()
        .unwrap();
    let (unauth_status, _, _) = http_request(
        ro_port,
        "GET",
        "/v1/operations",
        None,
        None,
        "application/json",
        None,
    );
    assert_eq!(unauth_status, 401);
    let (unauth_mcp, _, _) = http_request(
        ro_port,
        "POST",
        "/mcp",
        None,
        Some(&json!({"jsonrpc": "2.0", "id": 0, "method": "tools/list"})),
        "application/json, text/event-stream",
        None,
    );
    assert_eq!(unauth_mcp, 401);
    let (ops_status, _, ops_body) = http_request(
        ro_port,
        "GET",
        "/v1/operations",
        Some(ro_link.token()),
        None,
        "application/json",
        None,
    );
    assert_eq!(ops_status, 200);
    assert!(!ops_body.contains("audio_plan") && !ops_body.contains("audio_generate"));
    let (denied_plan, _, _) = http_request(
        ro_port,
        "POST",
        "/v1/operations/audio_plan",
        Some(ro_link.token()),
        Some(&json!({"node_id": audio_id, "prompt": "hi", "capability": "speech"})),
        "application/json",
        None,
    );
    assert_eq!(denied_plan, 422);
    let (denied_gen, _, _) = http_request(
        ro_port,
        "POST",
        "/v1/operations/audio_generate",
        Some(ro_link.token()),
        Some(
            &json!({"node_id": audio_id, "prompt": "hi", "capability": "speech", "confirm": true}),
        ),
        "application/json",
        None,
    );
    assert_eq!(denied_gen, 422);
    drop(ro_link);

    // 2. Generation-enabled LocalLink runs real owner thread for HTTP + MCP.
    let (ep, inbox) = Endpoint::new(gen_access(), None);
    let link = paida_service::LocalLink::open(ep).unwrap();
    let port: u16 = link
        .url
        .trim_start_matches("http://127.0.0.1:")
        .trim_end_matches("/mcp")
        .parse()
        .unwrap();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_c = stop.clone();
    let owner = thread::spawn(move || {
        while !stop_c.load(Ordering::Acquire) {
            session.collect_media();
            if let Ok(env) = inbox.recv_timeout(Duration::from_millis(25)) {
                env.respond(|req| dispatch::execute(&mut session, req));
            }
        }
        session
    });

    let tok = link.token();
    let (s_plan, _, b_plan) = http_request(
        port,
        "POST",
        "/v1/operations/audio_plan",
        Some(tok),
        Some(&json!({"node_id": audio_id, "prompt": "HTTP 语音", "capability": "speech"})),
        "application/json",
        None,
    );
    assert_eq!(s_plan, 200, "{b_plan}");
    let plan_val: Value = serde_json::from_str(&b_plan).unwrap();
    assert_eq!(plan_val["model"], "tts-v1");
    assert_eq!(plan_val["confirmation_required"], false);

    let (s_noconfirm, _, b_noconfirm) = http_request(
        port,
        "POST",
        "/v1/operations/audio_generate",
        Some(tok),
        Some(
            &json!({"node_id": audio_id, "prompt": "HTTP 语音", "capability": "speech", "confirm": false}),
        ),
        "application/json",
        None,
    );
    assert_eq!(s_noconfirm, 422, "{b_noconfirm}");
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    // MCP initialize + tools/list + tools/call over /mcp.
    let (s_init, sid, b_init) = http_request(
        port,
        "POST",
        "/mcp",
        Some(tok),
        Some(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {"name": "paida-test", "version": "1"}
            }
        })),
        "application/json, text/event-stream",
        None,
    );
    assert_eq!(s_init, 200, "{b_init}");
    let (s_list, _, b_list) = http_request(
        port,
        "POST",
        "/mcp",
        Some(tok),
        Some(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})),
        "application/json, text/event-stream",
        sid.as_deref(),
    );
    assert_eq!(s_list, 200, "{b_list}");
    assert!(b_list.contains("audio_plan") && b_list.contains("audio_generate"));

    let (s_mcp_nc, _, b_mcp_nc) = http_request(
        port,
        "POST",
        "/mcp",
        Some(tok),
        Some(&json!({
            "jsonrpc": "2.0",
            "id": 25,
            "method": "tools/call",
            "params": {
                "name": "audio_generate",
                "arguments": {
                    "node_id": audio_id,
                    "prompt": "MCP 明确拒绝",
                    "capability": "speech",
                    "confirm": false
                }
            }
        })),
        "application/json, text/event-stream",
        sid.as_deref(),
    );
    assert_eq!(s_mcp_nc, 200, "{b_mcp_nc}");
    let mcp_nc = parse_mcp_json(&b_mcp_nc);
    assert_eq!(mcp_nc["result"]["isError"], true);
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    let (s_call, _, b_call) = http_request(
        port,
        "POST",
        "/mcp",
        Some(tok),
        Some(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "audio_generate",
                "arguments": {
                    "node_id": audio_id,
                    "prompt": "MCP 语音",
                    "capability": "speech"
                }
            }
        })),
        "application/json, text/event-stream",
        sid.as_deref(),
    );
    assert_eq!(s_call, 200, "{b_call}");
    let call_val = parse_mcp_json(&b_call);
    let task_id = call_val["result"]["structuredContent"]["task_id"]
        .as_u64()
        .unwrap();

    let start = Instant::now();
    loop {
        let (st, _, body) = http_request(
            port,
            "POST",
            "/v1/operations/task_get",
            Some(tok),
            Some(&json!({"task_id": task_id})),
            "application/json",
            None,
        );
        assert_eq!(st, 200, "{body}");
        let v: Value = serde_json::from_str(&body).unwrap();
        if v["status"] == "completed" {
            assert_eq!(v["node_id"], audio_id);
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "mcp audio timed out: {v}"
        );
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    stop.store(true, Ordering::Release);
    let final_session = owner.join().unwrap();
    assert!(final_session.node(audio_id).unwrap().audio.is_some());
}
