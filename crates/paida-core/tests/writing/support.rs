//! Shared loopback mock HTTP server, deterministic stream gates, temp project
//! directories, and SSE payload helpers for `tests/writing`.
use paida_core::{
    Session,
    canvas::Id,
    generation::{
        Capability, Catalogue, Driver, ModelEntry, ModelModality, Profile, Settings, TextModel,
        chat::ChatProtocol,
    },
    project::uid,
    writing::GenerateText,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub(super) struct TempDir(pub(super) PathBuf);

impl TempDir {
    pub(super) fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!("paida-writing-{label}-{}", uid()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub(super) fn open_session(&self, name: &str) -> Session {
        let dir = self.0.join(name);
        fs::create_dir_all(&dir).unwrap();
        Session::open(dir).unwrap()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) struct Gate {
    open: Mutex<bool>,
    cv: Condvar,
}

impl Gate {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self {
            open: Mutex::new(false),
            cv: Condvar::new(),
        })
    }

    pub(super) fn release(&self) {
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        *open = true;
        self.cv.notify_all();
    }

    fn wait(&self, stop: &AtomicBool) {
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        let deadline = Instant::now() + Duration::from_secs(5);
        while !*open && !stop.load(Ordering::Acquire) {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            let (guard, _) = self
                .cv
                .wait_timeout(open, remaining.min(Duration::from_millis(25)))
                .unwrap_or_else(|e| e.into_inner());
            open = guard;
        }
    }
}

pub(super) struct CapturedReq {
    pub(super) target: String,
    pub(super) headers: HashMap<String, String>,
    pub(super) body: Value,
}

pub(super) enum MockReply {
    Sse {
        chunks: Vec<Vec<u8>>,
    },
    GatedSse {
        first: Vec<Vec<u8>>,
        gate: Arc<Gate>,
        rest: Vec<Vec<u8>>,
    },
    Status {
        code: u16,
        body: String,
    },
}

pub(super) struct MockServer {
    pub(super) base_url: String,
    captured: Arc<Mutex<Vec<CapturedReq>>>,
    gates: Vec<Arc<Gate>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockServer {
    pub(super) fn start(replies: Vec<MockReply>) -> Self {
        let gates = replies
            .iter()
            .filter_map(|r| match r {
                MockReply::GatedSse { gate, .. } => Some(Arc::clone(gate)),
                _ => None,
            })
            .collect();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let captured = Arc::new(Mutex::new(Vec::new()));
        let captured_bg = Arc::clone(&captured);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let queue = Arc::new(Mutex::new(VecDeque::from(replies)));

        let handle = thread::spawn(move || {
            let mut conns = Vec::new();
            while !stop_bg.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        // Some platforms inherit the listener's nonblocking mode.
                        stream.set_nonblocking(false).unwrap();
                        let captured_conn = Arc::clone(&captured_bg);
                        let queue_conn = Arc::clone(&queue);
                        let stop_conn = Arc::clone(&stop_bg);
                        conns.push(thread::spawn(move || {
                            let Some(req) = read_http_req(&mut stream) else {
                                return;
                            };
                            captured_conn.lock().unwrap().push(req);
                            let reply = queue_conn.lock().unwrap().pop_front().unwrap_or(
                                MockReply::Status {
                                    code: 500,
                                    body: r#"{"error":"unexpected request"}"#.into(),
                                },
                            );
                            write_mock_reply(&mut stream, reply, &stop_conn);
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
            gates,
            stop,
            handle: Some(handle),
        }
    }

    pub(super) fn requests(&self) -> Vec<CapturedReq> {
        let guard = self.captured.lock().unwrap();
        guard
            .iter()
            .map(|r| CapturedReq {
                target: r.target.clone(),
                headers: r.headers.clone(),
                body: r.body.clone(),
            })
            .collect()
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        for gate in &self.gates {
            gate.release();
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn read_http_req(stream: &mut TcpStream) -> Option<CapturedReq> {
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let head_end = loop {
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let target = lines.next()?.split_whitespace().nth(1)?.to_owned();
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
        let n = stream.read(&mut tmp).ok()?;
        if n == 0 {
            return None;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(content_len);
    Some(CapturedReq {
        target,
        headers,
        body: serde_json::from_slice(&body).unwrap_or(Value::Null),
    })
}

fn write_chunks(stream: &mut TcpStream, chunks: Vec<Vec<u8>>, stop: &AtomicBool) -> bool {
    for chunk in chunks {
        if stop.load(Ordering::Acquire) || stream.write_all(&chunk).is_err() {
            return false;
        }
        if stream.flush().is_err() {
            return false;
        }
    }
    true
}

fn write_mock_reply(stream: &mut TcpStream, reply: MockReply, stop: &AtomicBool) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let sse_head =
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
    match reply {
        MockReply::Sse { chunks } => {
            if stream.write_all(sse_head.as_bytes()).is_ok() {
                write_chunks(stream, chunks, stop);
            }
        }
        MockReply::GatedSse { first, gate, rest } => {
            if stream.write_all(sse_head.as_bytes()).is_ok() && write_chunks(stream, first, stop) {
                gate.wait(stop);
                if !stop.load(Ordering::Acquire) {
                    write_chunks(stream, rest, stop);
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
    }
}

pub(super) fn text_catalogue(base_url: &str, vision: bool) -> Catalogue {
    let mut profile = Profile::new(Driver::Openai, "svc-text".into());
    profile.name = "测试文本服务".into();
    profile.base_url = base_url.into();
    profile.model = "writer-v1".into();
    profile.capabilities = vec![Capability::Chat];
    profile.auth_header = "Authorization".into();
    profile.credential = None;
    profile.timeout_seconds = 5;
    let mut entry = ModelEntry::new("writer-v1".into(), ModelModality::Text);
    entry.text_model = Some(TextModel {
        protocol: ChatProtocol::ChatCompletions,
        supports_vision: vision,
        supports_tools: false,
        context_window: Some(32_768),
        max_output_tokens: Some(1024),
        advanced: None,
    });
    profile.models = vec![entry];
    let mut defaults = BTreeMap::new();
    defaults.insert(Capability::Chat, "svc-text".into());
    Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults,
    })
    .unwrap()
}

pub(super) fn req_args(node_id: Id, instruction: &str, references: Vec<Id>) -> GenerateText {
    GenerateText {
        node_id,
        instruction: instruction.into(),
        references,
        confirm: true,
        ..GenerateText::default()
    }
}

pub(super) fn sse_data(payload: Value) -> Vec<u8> {
    format!("data: {payload}\n\n").into_bytes()
}

pub(super) fn sse_delta(text: &str, model: Option<&str>) -> Vec<u8> {
    let mut body = json!({"choices": [{"index": 0, "delta": {"content": text}}]});
    if let Some(m) = model {
        body["model"] = json!(m);
    }
    sse_data(body)
}

pub(super) fn sse_finish(reason: &str, usage: Option<Value>) -> Vec<Vec<u8>> {
    let mut out = vec![sse_data(json!({
        "choices": [{"index": 0, "delta": {}, "finish_reason": reason}]
    }))];
    if let Some(u) = usage {
        out.push(sse_data(json!({"choices": [], "usage": u})));
    }
    out.push(b"data: [DONE]\n\n".to_vec());
    out
}

pub(super) fn sse_complete(parts: &[&str], model: &str, usage: Option<Value>) -> Vec<Vec<u8>> {
    let mut chunks: Vec<Vec<u8>> = parts
        .iter()
        .enumerate()
        .map(|(i, p)| sse_delta(p, (i == 0).then_some(model)))
        .collect();
    chunks.extend(sse_finish("stop", usage));
    chunks
}

pub(super) fn wait_preview(session: &mut Session, node: Id, expected: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        session.collect_media();
        if session
            .jobs
            .text_preview(node)
            .is_some_and(|text| text.contains(expected))
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "preview did not reach {expected:?}; busy={}, preview={:?}, receipt={:?}",
            session.busy(),
            session.jobs.text_preview(node),
            session
                .jobs
                .receipts()
                .next()
                .map(|r| (r.status, &r.message)),
        );
        thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn wait_idle(session: &mut Session) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while session.busy() {
        session.collect_media();
        assert!(Instant::now() < deadline, "text generation timed out");
        thread::sleep(Duration::from_millis(5));
    }
    session.collect_media();
}

pub(super) fn has_sqlite_file(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if has_sqlite_file(&path) {
                return true;
            }
        } else if matches!(
            path.extension().and_then(|s| s.to_str()),
            Some("sqlite" | "db")
        ) {
            return true;
        }
    }
    false
}
