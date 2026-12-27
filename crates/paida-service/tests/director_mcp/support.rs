//! Shared loopback fixtures and isolated environment helpers for `director_mcp`.
use paida_core::{
    generation::{
        Capability, Catalogue, Credential, Driver, ModelEntry, ModelModality, Profile, Settings,
        TextModel, chat::ChatProtocol,
    },
    project::uid,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub const SYNTH_KEY: &str = "mock-director-mcp-key-03";
static ENV_LOCK: Mutex<()> = Mutex::new(());

pub struct IsolatedEnv {
    pub base: PathBuf,
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl IsolatedEnv {
    pub fn new(tag: &str) -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let base = std::env::temp_dir().join(format!("paida-dir-mcp-{tag}-{}", uid()));
        fs::create_dir_all(&base).unwrap();
        fs::write(
            base.join("generation.json"),
            br#"{"version":1,"services":[],"defaults":{}}"#,
        )
        .unwrap();
        unsafe {
            std::env::set_var("PAIDA_DIALOGUE_DB", base.join("dialogue.db"));
            std::env::set_var("PAIDA_GENERATION_CONFIG", base.join("generation.json"));
            std::env::set_var("PAIDA_TASK_JOURNAL_PATH", base.join("tasks.json"));
            std::env::set_var("PAIDA_RECEIPTS_PATH", base.join("receipts.json"));
            std::env::set_var("PAIDA_NO_KEYCHAIN", "1");
            std::env::set_var("PAIDA_DIR_MCP_KEY", SYNTH_KEY);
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
            std::env::remove_var("PAIDA_DIALOGUE_DB");
            std::env::remove_var("PAIDA_GENERATION_CONFIG");
            std::env::remove_var("PAIDA_TASK_JOURNAL_PATH");
            std::env::remove_var("PAIDA_RECEIPTS_PATH");
            std::env::remove_var("PAIDA_NO_KEYCHAIN");
            std::env::remove_var("PAIDA_DIR_MCP_KEY");
        }
        let _ = fs::remove_dir_all(&self.base);
    }
}

pub enum MockPlan {
    Text(&'static str),
    ToolCall {
        call_id: &'static str,
        name: &'static str,
        arguments: Value,
    },
    HangFirst,
}

pub struct MockChat {
    pub base_url: String,
    pub bodies: Arc<Mutex<Vec<Value>>>,
    pub hits: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

impl MockChat {
    pub fn start(plans: Vec<MockPlan>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let hits = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let queue = Arc::new(Mutex::new(VecDeque::from(plans)));
        let (bodies_c, hits_c, stop_c) = (bodies.clone(), hits.clone(), stop.clone());
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if stop_c.load(Ordering::Acquire) {
                    break;
                }
                let plan = queue
                    .lock()
                    .unwrap()
                    .pop_front()
                    .unwrap_or(MockPlan::Text("ok"));
                let (bodies, hits, stop) = (bodies_c.clone(), hits_c.clone(), stop_c.clone());
                thread::spawn(move || handle_client(stream, plan, bodies, hits, stop));
            }
        });
        Self {
            base_url: format!("http://{addr}"),
            bodies,
            hits,
            stop,
        }
    }
}

fn handle_client(
    mut s: TcpStream,
    plan: MockPlan,
    bodies: Arc<Mutex<Vec<Value>>>,
    hits: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
) {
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
                        let body: Value = serde_json::from_slice(&buf[pos + 4..pos + 4 + cl])
                            .unwrap_or(Value::Null);
                        bodies.lock().unwrap().push(body);
                        hits.fetch_add(1, Ordering::SeqCst);
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }
    match plan {
        MockPlan::Text(text) => {
            let body = format!(
                "data: {}\n\ndata: {{\"choices\":[{{\"index\":0,\"delta\":{{}},\"finish_reason\":\"stop\"}}]}}\n\ndata: [DONE]\n\n",
                json!({"choices":[{"index":0,"delta":{"content":text}}]})
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes());
            let _ = s.flush();
        }
        MockPlan::ToolCall {
            call_id,
            name,
            arguments,
        } => {
            let c1 = json!({
                "choices": [{
                    "index": 0,
                    "delta": {
                        "tool_calls": [{
                            "index": 0,
                            "id": call_id,
                            "type": "function",
                            "function": {
                                "name": name,
                                "arguments": arguments.to_string(),
                            }
                        }]
                    }
                }]
            });
            let body = format!(
                "data: {c1}\n\ndata: {{\"choices\":[{{\"index\":0,\"delta\":{{}},\"finish_reason\":\"tool_calls\"}}]}}\n\ndata: [DONE]\n\n"
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes());
            let _ = s.flush();
        }
        MockPlan::HangFirst => {
            let first = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"开始\"}}]}\n\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{first}"
            );
            let _ = s.write_all(resp.as_bytes());
            let _ = s.flush();
            let deadline = Instant::now() + Duration::from_secs(5);
            while !stop.load(Ordering::Acquire) && Instant::now() < deadline {
                let mut probe = [0u8; 1];
                let _ = s.set_read_timeout(Some(Duration::from_millis(50)));
                if matches!(s.read(&mut probe), Ok(0)) {
                    break;
                }
            }
        }
    }
}

impl Drop for MockChat {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

pub fn chat_catalogue(base_url: &str) -> Catalogue {
    let mut profile = Profile::new(Driver::Openai, "chat-dir".into());
    profile.name = "Director MCP Mock".into();
    profile.base_url = base_url.to_owned();
    profile.model = "director-v1".into();
    profile.capabilities = vec![Capability::Chat];
    profile.credential = Some(Credential::Env("PAIDA_DIR_MCP_KEY".into()));
    let mut model = ModelEntry::new("director-v1".into(), ModelModality::Text);
    model.capabilities = vec![Capability::Chat];
    model.text_model = Some(TextModel {
        protocol: ChatProtocol::ChatCompletions,
        supports_tools: true,
        supports_vision: true,
        context_window: Some(32_000),
        max_output_tokens: Some(1024),
        advanced: None,
    });
    profile.models = vec![model];
    let mut defaults = BTreeMap::new();
    defaults.insert(Capability::Chat, "chat-dir".into());
    Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults,
    })
    .unwrap()
}

pub fn write_png(root: &Path, rel: &str) {
    let full = root.join(rel);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    let sample = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../samples/window.poster.png");
    fs::copy(sample, full).unwrap();
}

#[cfg(feature = "http")]
pub fn http_request(
    port: u16,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&Value>,
    accept: &str,
    sid: Option<&str>,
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
    if let Some(s) = sid {
        req.push_str(&format!("Mcp-Session-Id: {s}\r\n"));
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
    let end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..end]).into_owned();
    let body_raw = if end + 4 <= raw.len() {
        &raw[end + 4..]
    } else {
        &[]
    };
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(0);
    let session_id = head.lines().find_map(|l| {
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
    let decoded = if chunked {
        let mut out = Vec::new();
        let mut rest = body_raw;
        while let Some(pos) = rest.windows(2).position(|w| w == b"\r\n") {
            let sz = usize::from_str_radix(
                String::from_utf8_lossy(&rest[..pos])
                    .split(';')
                    .next()
                    .unwrap_or("")
                    .trim(),
                16,
            )
            .unwrap_or(0);
            if sz == 0 {
                break;
            }
            let st = pos + 2;
            let en = (st + sz).min(rest.len());
            out.extend_from_slice(&rest[st..en]);
            rest = if en + 2 <= rest.len() {
                &rest[en + 2..]
            } else {
                &[]
            };
        }
        out
    } else {
        body_raw.to_vec()
    };
    (
        status,
        session_id,
        String::from_utf8_lossy(&decoded).into_owned(),
    )
}

#[cfg(feature = "http")]
pub fn parse_mcp_json(body: &str) -> Value {
    if let Some(s) = body
        .lines()
        .filter_map(|l| l.strip_prefix("data:"))
        .map(str::trim)
        .find(|s| s.starts_with('{'))
    {
        return serde_json::from_str(s).unwrap();
    }
    serde_json::from_str(body).unwrap_or_else(|e| panic!("bad mcp json {e}: {body:?}"))
}

#[cfg(feature = "http")]
pub fn link_port(link: &paida_service::LocalLink) -> u16 {
    link.url
        .trim_start_matches("http://127.0.0.1:")
        .trim_end_matches("/mcp")
        .parse()
        .unwrap()
}
