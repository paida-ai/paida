//! Loopback integration tests for headless Director service streaming,
//! wire protocols, explicit media opt-in, multi-turn history, and cancellation.
//! Uses synthetic env keys and an isolated `PAIDA_DIALOGUE_DB` file only.
use image::{ImageFormat, Rgba, RgbaImage};
use paida_core::{
    Session,
    canvas::{Id, Kind},
    conversations::{Delivery, Role},
    director::SendTurn,
    generation::{
        Capability, Catalogue, Credential, Driver, ModelEntry, ModelModality, Profile, Settings,
        TextModel, chat::ChatProtocol,
    },
    project::uid,
    video::Clip,
};
use schemars::schema_for;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    io::{Cursor, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const ENV_DB: &str = "PAIDA_DIALOGUE_DB";
const ENV_KEY: &str = "PAIDA_DIRECTOR_TEST_KEY";
const SYNTHETIC_KEY: &str = "loopback-dummy-value-0001";

fn env_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

struct TestEnv {
    base: PathBuf,
    prev_db: Option<std::ffi::OsString>,
    prev_key: Option<std::ffi::OsString>,
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl TestEnv {
    fn new(label: &str) -> Self {
        let guard = env_lock();
        let base = std::env::temp_dir().join(format!("paida-director-{label}-{}", uid()));
        fs::create_dir_all(&base).unwrap();
        let db = base.join("device").join("conversations.sqlite");
        let prev_db = std::env::var_os(ENV_DB);
        let prev_key = std::env::var_os(ENV_KEY);
        // SAFETY: serialized by `env_lock()` within this test binary process.
        unsafe {
            std::env::set_var(ENV_DB, &db);
            std::env::set_var(ENV_KEY, SYNTHETIC_KEY);
        }
        Self {
            base,
            prev_db,
            prev_key,
            _guard: guard,
        }
    }

    fn open_session(&self, name: &str) -> Session {
        let dir = self.base.join(name);
        fs::create_dir_all(&dir).unwrap();
        Session::open(dir).unwrap()
    }
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        // SAFETY: serialized by `env_lock()` within this test binary process.
        unsafe {
            match &self.prev_db {
                Some(v) => std::env::set_var(ENV_DB, v),
                None => std::env::remove_var(ENV_DB),
            }
            match &self.prev_key {
                Some(v) => std::env::set_var(ENV_KEY, v),
                None => std::env::remove_var(ENV_KEY),
            }
        }
        let _ = fs::remove_dir_all(&self.base);
    }
}

#[derive(Clone)]
struct CapturedReq {
    target: String,
    headers: HashMap<String, String>,
    body: Value,
}

impl CapturedReq {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

enum MockReply {
    SseChunks {
        chunks: Vec<Vec<u8>>,
        delay: Duration,
    },
    Status {
        code: u16,
        body: String,
    },
    HangAfterFirst {
        first: Vec<u8>,
    },
}

struct MockServer {
    base_url: String,
    captured: Arc<Mutex<Vec<CapturedReq>>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockServer {
    fn start(replies: Vec<MockReply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let captured = Arc::new(Mutex::new(Vec::new()));
        let captured_bg = Arc::clone(&captured);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let queue = Arc::new(Mutex::new(std::collections::VecDeque::from(replies)));

        let handle = thread::spawn(move || {
            let mut conns = Vec::new();
            while !stop_bg.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        // Some operating systems inherit the listener's nonblocking flag.
                        stream.set_nonblocking(false).unwrap();
                        let captured_conn = Arc::clone(&captured_bg);
                        let queue_conn = Arc::clone(&queue);
                        let stop_conn = Arc::clone(&stop_bg);
                        conns.push(thread::spawn(move || {
                            let req = read_http_req(&mut stream);
                            captured_conn.lock().unwrap().push(req);
                            let reply = queue_conn.lock().unwrap().pop_front();
                            if let Some(reply) = reply {
                                write_mock_reply(&mut stream, reply, &stop_conn);
                            } else {
                                write_mock_reply(
                                    &mut stream,
                                    MockReply::Status {
                                        code: 500,
                                        body: r#"{"error":"unexpected request"}"#.into(),
                                    },
                                    &stop_conn,
                                );
                            }
                        }));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
            for conn in conns {
                let _ = conn.join();
            }
        });

        Self {
            base_url: format!("http://{addr}"),
            captured,
            stop,
            handle: Some(handle),
        }
    }

    fn requests(&self) -> Vec<CapturedReq> {
        self.captured.lock().unwrap().clone()
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn read_http_req(stream: &mut TcpStream) -> CapturedReq {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let head_end = loop {
        let n = stream.read(&mut tmp).unwrap();
        assert!(n > 0, "eof before headers");
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let first = lines.next().unwrap();
    let target = first.split_whitespace().nth(1).unwrap().to_owned();
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }
    let content_len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < content_len {
        let n = stream.read(&mut tmp).unwrap();
        assert!(n > 0, "eof before body");
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(content_len);
    CapturedReq {
        target,
        headers,
        body: serde_json::from_slice(&body).unwrap_or(Value::Null),
    }
}

fn write_mock_reply(stream: &mut TcpStream, reply: MockReply, stop: &AtomicBool) {
    match reply {
        MockReply::SseChunks { chunks, delay } => {
            let head =
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
            if stream.write_all(head.as_bytes()).is_err() {
                return;
            }
            for chunk in chunks {
                if stop.load(Ordering::Acquire) || stream.write_all(&chunk).is_err() {
                    return;
                }
                let _ = stream.flush();
                if !delay.is_zero() {
                    thread::sleep(delay);
                }
            }
        }
        MockReply::Status { code, body } => {
            let resp = format!(
                "HTTP/1.1 {code} ERR\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
        MockReply::HangAfterFirst { first } => {
            let head =
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
            if stream.write_all(head.as_bytes()).is_err()
                || stream.write_all(&first).is_err()
                || stream.flush().is_err()
            {
                return;
            }
            let deadline = Instant::now() + Duration::from_secs(10);
            while !stop.load(Ordering::Acquire) && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(15));
            }
        }
    }
}

fn chat_catalogue(
    svc_id: &str,
    base_url: &str,
    model_id: &str,
    protocol: ChatProtocol,
    vision: bool,
    tools: bool,
) -> Catalogue {
    let mut profile = Profile::new(Driver::Openai, svc_id.into());
    profile.name = "测试对话服务".into();
    profile.base_url = base_url.into();
    profile.model = model_id.into();
    profile.capabilities = vec![Capability::Chat];
    profile.auth_header = match protocol {
        ChatProtocol::AnthropicMessages => "x-api-key".into(),
        ChatProtocol::ChatCompletions | ChatProtocol::Responses => "Authorization".into(),
    };
    profile.credential = Some(Credential::Env(ENV_KEY.into()));
    profile.timeout_seconds = 10;
    let mut entry = ModelEntry::new(model_id.into(), ModelModality::Text);
    entry.text_model = Some(TextModel {
        protocol,
        supports_vision: vision,
        supports_tools: tools,
        context_window: Some(32_768),
        max_output_tokens: Some(1024),
        advanced: None,
    });
    profile.models = vec![entry];
    let mut defaults = std::collections::BTreeMap::new();
    defaults.insert(Capability::Chat, svc_id.into());
    Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults,
    })
    .unwrap()
}

fn image_only_catalogue(base_url: &str) -> Catalogue {
    let mut profile = Profile::new(Driver::Openai, "img-only".into());
    profile.name = "仅生图服务".into();
    profile.base_url = base_url.into();
    profile.model = "img-model-v1".into();
    profile.capabilities = vec![Capability::Image];
    Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults: Default::default(),
    })
    .unwrap()
}

fn write_png(root: &Path, rel: &str, w: u32, h: u32, color: [u8; 4]) -> PathBuf {
    let full = root.join(rel);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    let img = RgbaImage::from_pixel(w, h, Rgba(color));
    let mut buf = Vec::new();
    img.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
        .unwrap();
    fs::write(&full, buf).unwrap();
    PathBuf::from(rel)
}

fn wait_until_idle(session: &mut Session) -> bool {
    let mut saw_change = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while session.director_busy() {
        if session.director_tick() {
            saw_change = true;
        }
        if Instant::now() >= deadline {
            panic!("director turn timed out waiting for idle");
        }
        thread::sleep(Duration::from_millis(5));
    }
    if session.director_tick() {
        saw_change = true;
    }
    saw_change
}

fn sse_completions_text(parts: &[&str]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for p in parts {
        out.push(
            format!(
                "data: {}\n\n",
                json!({"choices":[{"index":0,"delta":{"content":p}}]})
            )
            .into_bytes(),
        );
    }
    out.push(
        b"data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n".to_vec(),
    );
    out.push(b"data: [DONE]\n\n".to_vec());
    out
}

fn sse_responses_text(parts: &[&str]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for p in parts {
        out.push(
            format!(
                "event: response.output_text.delta\ndata: {}\n\n",
                json!({"type":"response.output_text.delta","delta":p})
            )
            .into_bytes(),
        );
    }
    out.push(
        b"event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"output\":[]}}\n\n"
            .to_vec(),
    );
    out
}

fn sse_anthropic_text(parts: &[&str]) -> Vec<Vec<u8>> {
    let mut out = vec![
        b"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-test\",\"usage\":{\"input_tokens\":5,\"output_tokens\":0}}}\n\n".to_vec(),
        b"event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n".to_vec(),
    ];
    for p in parts {
        out.push(
            format!(
                "event: content_block_delta\ndata: {}\n\n",
                json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":p}})
            )
            .into_bytes(),
        );
    }
    out.push(
        b"event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n"
            .to_vec(),
    );
    out.push(b"event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":4}}\n\n".to_vec());
    out.push(b"event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n".to_vec());
    out
}

fn sse_tool_call(protocol: ChatProtocol, call_id: &str, name: &str, args: &Value) -> Vec<Vec<u8>> {
    let raw_args = serde_json::to_string(args).unwrap();
    match protocol {
        ChatProtocol::ChatCompletions => vec![
            format!(
                "data: {}\n\n",
                json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":call_id,"type":"function","function":{"name":name,"arguments":raw_args}}]}}]})
            )
            .into_bytes(),
            b"data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n".to_vec(),
            b"data: [DONE]\n\n".to_vec(),
        ],
        ChatProtocol::Responses => vec![
            format!(
                "event: response.output_item.done\ndata: {}\n\n",
                json!({"type":"response.output_item.done","item":{"type":"function_call","call_id":call_id,"name":name,"arguments":raw_args}})
            )
            .into_bytes(),
            b"event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\",\"output\":[]}}\n\n".to_vec(),
        ],
        ChatProtocol::AnthropicMessages => vec![
            b"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-test\",\"usage\":{\"input_tokens\":5,\"output_tokens\":0}}}\n\n".to_vec(),
            format!(
                "event: content_block_start\ndata: {}\n\n",
                json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":call_id,"name":name,"input":{}}})
            )
            .into_bytes(),
            format!(
                "event: content_block_delta\ndata: {}\n\n",
                json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":raw_args}})
            )
            .into_bytes(),
            b"event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n".to_vec(),
            b"event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":6}}\n\n".to_vec(),
            b"event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n".to_vec(),
        ],
    }
}

fn send(prompt: &str, refs: Vec<Id>) -> SendTurn {
    SendTurn {
        thread_id: None,
        service: None,
        model: None,
        prompt: prompt.into(),
        references: refs,
        include_images: false,
        tools: false,
        reasoning_level: None,
        confirm: true,
    }
}

#[test]
fn send_turn_schema_is_closed_and_preserves_an_explicit_refusal() {
    let schema = serde_json::to_value(schema_for!(SendTurn)).unwrap();
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(schema["properties"]["confirm"]["default"], true);
    let mut data = json!({
        "prompt": "hi",
        "references": [],
        "include_images": false,
        "tools": false
    });
    assert!(
        serde_json::from_value::<SendTurn>(data.clone())
            .unwrap()
            .confirm
    );
    data["confirm"] = json!(false);
    assert!(
        !serde_json::from_value::<SendTurn>(data.clone())
            .unwrap()
            .confirm
    );
    data["confirm"] = json!(null);
    assert!(serde_json::from_value::<SendTurn>(data.clone()).is_err());
    data["confirm"] = json!(true);
    data["extra"] = json!(1);
    assert!(serde_json::from_value::<SendTurn>(data).is_err());
}

#[test]
fn pre_dispatch_guards_prevent_unintended_requests() {
    let env = TestEnv::new("guards");
    let server = MockServer::start(vec![]);
    let mut no_project = Session::default();
    assert!(no_project.director_send(send("hi", vec![])).is_err());

    let mut session = env.open_session("proj");
    session.services = image_only_catalogue(&server.base_url);
    assert!(session.director_send(send("聊聊分镜", vec![])).is_err());

    session.services = chat_catalogue(
        "chat-basic",
        &server.base_url,
        "text-v1",
        ChatProtocol::ChatCompletions,
        false,
        false,
    );
    let mut unconfirmed = send("聊聊分镜", vec![]);
    unconfirmed.confirm = false;
    assert!(session.director_send(unconfirmed).is_err());

    let mut want_vision = send("看图", vec![]);
    want_vision.include_images = true;
    assert!(session.director_send(want_vision).is_err());

    let mut want_tools = send("提议节点", vec![]);
    want_tools.tools = true;
    assert!(session.director_send(want_tools).is_err());

    let txt = session
        .create(Kind::Text, [0., 0.], "剧本", "雨夜")
        .unwrap();
    assert!(
        session
            .director_send(send("重复引用", vec![txt, txt]))
            .is_err()
    );
    assert!(session.director_send(send("不存在", vec![999])).is_err());
    assert!(session.director_send(send("   ", vec![])).is_err());
    assert!(
        session
            .director_send(send("Authorization: secret-value", vec![]))
            .is_err()
    );
    assert!(server.requests().is_empty());
    assert!(session.director_current().is_none());
    assert!(!session.director_busy());
}

#[test]
fn all_three_protocols_stream_multi_turn_and_replay_tool_results() {
    let env = TestEnv::new("protocols");
    for (label, protocol, expected_path, auth_header, expected_auth) in [
        (
            "completions",
            ChatProtocol::ChatCompletions,
            "/v1/chat/completions",
            "authorization",
            format!("Bearer {SYNTHETIC_KEY}"),
        ),
        (
            "responses",
            ChatProtocol::Responses,
            "/v1/responses",
            "authorization",
            format!("Bearer {SYNTHETIC_KEY}"),
        ),
        (
            "anthropic",
            ChatProtocol::AnthropicMessages,
            "/v1/messages",
            "x-api-key",
            SYNTHETIC_KEY.to_owned(),
        ),
    ] {
        let mut txt_chunks = match protocol {
            ChatProtocol::ChatCompletions => sse_completions_text(&["第一幕", "：雨夜", "开镜"]),
            ChatProtocol::Responses => sse_responses_text(&["第一幕", "：雨夜", "开镜"]),
            ChatProtocol::AnthropicMessages => sse_anthropic_text(&["第一幕", "：雨夜", "开镜"]),
        };
        // Split a multi-byte UTF-8 character across raw transport writes.
        if let Some((idx, mid_pos)) = txt_chunks.iter().enumerate().find_map(|(i, c)| {
            c.windows(3)
                .position(|w| w == "雨".as_bytes())
                .map(|p| (i, p))
        }) {
            let tail = txt_chunks[idx].split_off(mid_pos + 1);
            txt_chunks.insert(idx + 1, tail);
        }
        let follow_chunks = match protocol {
            ChatProtocol::ChatCompletions => sse_completions_text(&["已收到反馈"]),
            ChatProtocol::Responses => sse_responses_text(&["已收到反馈"]),
            ChatProtocol::AnthropicMessages => sse_anthropic_text(&["已收到反馈"]),
        };
        let server = MockServer::start(vec![
            MockReply::SseChunks {
                chunks: txt_chunks,
                delay: Duration::from_millis(5),
            },
            MockReply::SseChunks {
                chunks: sse_tool_call(
                    protocol,
                    "call_revise_1",
                    "revise_prompt",
                    &json!({"node_id": 1, "prompt": "雨夜长镜头，霓虹反光", "title": "剧本 01"}),
                ),
                delay: Duration::from_millis(2),
            },
            MockReply::SseChunks {
                chunks: follow_chunks,
                delay: Duration::from_millis(2),
            },
        ]);

        let mut session = env.open_session(&format!("proj-{label}"));
        let wakes = Arc::new(AtomicUsize::new(0));
        let wakes_bg = Arc::clone(&wakes);
        session.wake = Some(Arc::new(move || {
            wakes_bg.fetch_add(1, Ordering::Relaxed);
        }));
        session.services = chat_catalogue(
            "svc-chat",
            &server.base_url,
            "model-chat-v1",
            protocol,
            false,
            true,
        );
        let node_id = session
            .create(Kind::Text, [10., 20.], "剧本 01", "初稿")
            .unwrap();
        assert_eq!(node_id, 1);

        // Turn 1: streaming Chinese text
        let tid = session
            .director_send(send("请润色剧本", vec![node_id]))
            .unwrap();
        assert!(session.director_busy());
        assert!(session.director_open(tid).is_err());
        assert!(session.director_new().is_err());
        assert!(wait_until_idle(&mut session));
        assert!(!session.director_tick());
        assert!(wakes.load(Ordering::Relaxed) >= 2);
        let cur = session.director_current().unwrap();
        assert_eq!(cur.id, tid);
        assert_eq!(cur.messages.last().unwrap().text, "第一幕：雨夜开镜");
        assert_eq!(cur.messages.last().unwrap().state, Delivery::Complete);
        assert!(session.director_error().is_none());

        // Turn 2: tool proposal
        let mut t2 = send("帮我改写提示词", vec![node_id]);
        t2.thread_id = Some(tid);
        t2.tools = true;
        assert_eq!(session.director_send(t2).unwrap(), tid);
        wait_until_idle(&mut session);
        let assistant_msg_id = session
            .director_current()
            .unwrap()
            .messages
            .last()
            .unwrap()
            .id;
        let prop = &session
            .director_current()
            .unwrap()
            .messages
            .last()
            .unwrap()
            .proposals[0];
        assert_eq!(prop.call_id, "call_revise_1");
        assert_eq!(prop.status, "pending");

        // Reject proposal to generate a persisted Role::Tool outcome.
        assert!(
            session
                .director_decide(tid, assistant_msg_id, "call_revise_1", false)
                .unwrap()
                .is_empty()
        );

        // Turn 3: follow-up sends structured ToolCall + ToolResult history across protocol.
        let mut t3 = send("好，那换一种方案", vec![node_id]);
        t3.thread_id = Some(tid);
        t3.tools = true;
        assert_eq!(session.director_send(t3).unwrap(), tid);
        wait_until_idle(&mut session);
        assert_eq!(
            session
                .director_current()
                .unwrap()
                .messages
                .last()
                .unwrap()
                .text,
            "已收到反馈"
        );

        let reqs = server.requests();
        assert_eq!(reqs.len(), 3);
        for req in &reqs {
            assert_eq!(req.target, expected_path);
            assert_eq!(req.header(auth_header), Some(expected_auth.as_str()));
        }
        let body3 = serde_json::to_string(&reqs[2].body).unwrap();
        assert!(
            body3.contains("call_revise_1"),
            "missing tool call replay for {label}: {body3}"
        );
        assert!(
            body3.contains("rejected"),
            "missing tool result replay for {label}: {body3}"
        );
        assert!(!body3.contains(SYNTHETIC_KEY));

        // History & thread lookup without changing selection
        let history = session.director_history().unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].id, tid);
        session.director_new().unwrap();
        assert!(session.director_current().is_none());
        let fetched = session.director_thread(tid).unwrap();
        assert_eq!(fetched.id, tid);
        assert!(session.director_current().is_none());
        session.director_open(tid).unwrap();
        assert_eq!(session.director_current().unwrap().id, tid);
        assert_eq!(server.requests().len(), 3);
    }
}

#[test]
fn explicit_media_opt_in_excludes_unrelated_nodes_and_raw_paths() {
    let env = TestEnv::new("media");
    let server = MockServer::start(vec![
        MockReply::SseChunks {
            chunks: sse_completions_text(&["无图回复"]),
            delay: Duration::ZERO,
        },
        MockReply::SseChunks {
            chunks: sse_completions_text(&["看图回复"]),
            delay: Duration::ZERO,
        },
        MockReply::SseChunks {
            chunks: sse_completions_text(&["主片已切换"]),
            delay: Duration::ZERO,
        },
    ]);
    let mut session = env.open_session("proj-media");
    session.services = chat_catalogue(
        "svc-vision",
        &server.base_url,
        "vision-v1",
        ChatProtocol::ChatCompletions,
        true,
        false,
    );

    let img_rel = write_png(
        &session.root,
        "episodes/ep01/assets/hero.png",
        1600,
        900,
        [200, 80, 40, 255],
    );
    let img_id = session
        .create(Kind::Image, [0., 0.], "主角设定", "红衣剑客")
        .unwrap();
    let img_node = session.board.nodes.get_mut(&img_id).unwrap();
    img_node.image = Some(img_rel);
    img_node.generation = Some(paida_core::render::Origin {
        service_id: "SECRET_ORIGIN_SVC".into(),
        model: Some("SECRET_ORIGIN_MODEL".into()),
        capability: Capability::Image,
        references: vec![],
        text_reference_ids: Vec::new(),
        workflow: None,
        seed: Some(7),
        continuity: None,
    });

    let vid_id = session
        .create(Kind::Video, [300., 0.], "主镜头", "慢推镜头")
        .unwrap();
    let clip_file = PathBuf::from("episodes/ep01/assets/shot1.mp4");
    let clip = Clip::new(101, clip_file.clone(), [1280, 720], 4.0);
    let clip2 = Clip::new(
        102,
        PathBuf::from("episodes/ep01/assets/shot2.mp4"),
        [1280, 720],
        5.0,
    );
    write_png(
        &session.root,
        clip.poster().to_str().unwrap(),
        64,
        64,
        [20, 120, 220, 255],
    );
    write_png(
        &session.root,
        clip2.poster().to_str().unwrap(),
        64,
        64,
        [220, 20, 60, 255],
    );
    session.board.receive(vid_id, clip);
    session.board.receive(vid_id, clip2);

    // Unrelated node must NEVER enter payload.
    let _unrelated = session
        .create(
            Kind::Text,
            [700., 0.],
            "机密备忘录",
            "UNRELATED_SECRET_NODE_TEXT",
        )
        .unwrap();

    // Pass refs out of order to verify deterministic ascending sort.
    let tid = session
        .director_send(send("仅看元数据", vec![vid_id, img_id]))
        .unwrap();
    wait_until_idle(&mut session);
    let user_refs = &session.director_current().unwrap().messages[0].refs;
    assert_eq!(
        user_refs.iter().map(|r| r.node_id).collect::<Vec<_>>(),
        vec![img_id, vid_id]
    );

    let mut with_img = send("请分析构图", vec![vid_id, img_id]);
    with_img.thread_id = Some(tid);
    with_img.include_images = true;
    session.director_send(with_img).unwrap();
    wait_until_idle(&mut session);

    let reqs = server.requests();
    assert_eq!(reqs.len(), 2);
    let body_no_img = serde_json::to_string(&reqs[0].body).unwrap();
    assert!(!body_no_img.contains("image_url"));
    assert!(!body_no_img.contains("UNRELATED_SECRET_NODE_TEXT"));
    assert!(!body_no_img.contains("SECRET_ORIGIN_SVC"));
    assert!(!body_no_img.contains("episodes/ep01/assets"));
    assert!(!body_no_img.contains(session.root.to_str().unwrap()));

    let body_with_img = serde_json::to_string(&reqs[1].body).unwrap();
    let img_count = body_with_img.matches("data:image/").count();
    assert_eq!(img_count, 2, "expected still image + current video poster");
    assert!(!body_with_img.contains("UNRELATED_SECRET_NODE_TEXT"));
    assert!(!body_with_img.contains("SECRET_ORIGIN_MODEL"));
    assert!(!body_with_img.contains("episodes/ep01/assets"));
    assert!(!body_with_img.contains("hero.png"));
    assert!(!body_with_img.contains("shot1.poster.png"));

    // Switching video main take updates the recorded source revision fingerprint.
    let fp_before = session.director_current().unwrap().messages[0].refs[1]
        .version
        .clone();
    assert!(session.choose(vid_id, 102));
    let mut after_switch = send("换主片后确认", vec![vid_id]);
    after_switch.thread_id = Some(tid);
    session.director_send(after_switch).unwrap();
    wait_until_idle(&mut session);
    let fp_after = &session.director_current().unwrap().messages[4].refs[0].version;
    assert_ne!(&fp_before, fp_after);
}

#[test]
fn cancellation_error_no_retry_and_drop_safety() {
    let env = TestEnv::new("cancel");
    let server = MockServer::start(vec![
        MockReply::HangAfterFirst {
            first: b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"\xe5\xbc\x80\xe5\xa4\xb4\"}}]}\n\n".to_vec(),
        },
        MockReply::Status {
            code: 500,
            body: format!(r#"{{"error":"boom {SYNTHETIC_KEY}"}}"#),
        },
        MockReply::SseChunks {
            chunks: sse_tool_call(
                ChatProtocol::ChatCompletions,
                "call_sneaky",
                "draft_nodes",
                &json!({"nodes":[{"kind":"text","title":"越权","prompt":"p","inputs":[]}]}),
            ),
            delay: Duration::ZERO,
        },
        MockReply::HangAfterFirst {
            first: b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"drop\"}}]}\n\n".to_vec(),
        },
    ]);

    let mut session = env.open_session("proj-cancel");
    session.services = chat_catalogue(
        "svc-c",
        &server.base_url,
        "m1",
        ChatProtocol::ChatCompletions,
        false,
        false,
    );

    // 1. Cooperative cancel mid-stream
    let tid = session.director_send(send("慢慢写", vec![])).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !session
        .director_current()
        .and_then(|t| t.messages.last())
        .is_some_and(|m| m.text.contains("开头"))
    {
        session.director_tick();
        if Instant::now() >= deadline {
            panic!(
                "did not receive first delta: busy={}, err={:?}, msg={:?}, reqs={}",
                session.director_busy(),
                session.director_error(),
                session.director_current().and_then(|t| t.messages.last()),
                server.requests().len(),
            );
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert!(session.director_stop(tid + 1).is_err());
    assert!(session.director_send(send("并发拒绝", vec![])).is_err());
    let stop_started = Instant::now();
    session.director_stop(tid).unwrap();
    wait_until_idle(&mut session);
    assert!(stop_started.elapsed() < Duration::from_secs(2));
    let stopped_msg = session.director_current().unwrap().messages.last().unwrap();
    assert_eq!(stopped_msg.state, Delivery::Stopped);
    assert!(stopped_msg.proposals.is_empty());

    // 2. HTTP 500 does not retry and redacts synthetic key
    let tid2 = session.director_send(send("会失败", vec![])).unwrap();
    wait_until_idle(&mut session);
    let failed_msg = session.director_current().unwrap().messages.last().unwrap();
    assert_eq!(failed_msg.state, Delivery::Failed);
    let err = session.director_error().unwrap_or("");
    assert!(!err.contains(SYNTHETIC_KEY));
    assert_eq!(server.requests().len(), 2);
    let _ = tid2;

    // 3. Tool call when tools=false is intercepted
    session.director_send(send("禁止工具", vec![])).unwrap();
    wait_until_idle(&mut session);
    let intercepted = session.director_current().unwrap().messages.last().unwrap();
    assert_eq!(intercepted.state, Delivery::Failed);
    assert!(intercepted.proposals.is_empty());

    // 4. Dropping session mid-stream stops cleanly and never contaminates next project
    let drop_tid = session.director_send(send("关闭前", vec![])).unwrap();
    drop(session);

    let other = env.open_session("proj-other");
    assert!(other.director_current().is_none());
    assert!(other.director_history().unwrap().is_empty());
    assert!(other.director_thread(drop_tid).is_err());

    let reopened = env.open_session("proj-cancel");
    let reloaded = reopened.director_thread(drop_tid).unwrap();
    let last = reloaded.messages.last().unwrap();
    assert_ne!(last.state, Delivery::Streaming);
    assert!(last.role == Role::Assistant);
}
