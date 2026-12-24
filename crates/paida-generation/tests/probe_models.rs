//! Loopback tests for per-model text connectivity probing (`chat::probe_model`)
//! and Anthropic-compatible `/v1/models` discovery via `probe_catalog`.
use paida_generation::chat::{self, ChatProtocol};
use paida_generation::{
    Capability, Credential, Driver, ModelEntry, ModelModality, Profile, TextModel, install_plugin,
    probe_catalog,
};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const FAKE_KEY: &str = "fake-probe-secret-value-123456";
static NEXT_ID: AtomicUsize = AtomicUsize::new(1);

struct TempSecret {
    path: PathBuf,
}

impl TempSecret {
    fn new(value: &str) -> Self {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/probe-test-secrets");
        fs::create_dir_all(&dir).unwrap();
        let n = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("secret-{}-{n}.txt", std::process::id()));
        fs::write(&path, value).unwrap();
        Self { path }
    }

    fn credential(&self) -> Credential {
        Credential::File(self.path.clone())
    }
}

impl Drop for TempSecret {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[derive(Clone, Debug)]
struct CapturedRequest {
    method: String,
    target: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

impl CapturedRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }
}

fn read_http_request(stream: &mut TcpStream) -> CapturedRequest {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut tmp).unwrap();
        assert!(n > 0, "client closed before sending headers");
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let mut lines = head.split("\r\n");
    let first = lines.next().unwrap();
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap().to_owned();
    let target = parts.next().unwrap().to_owned();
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
    let mut body = buf[header_end + 4..].to_vec();
    while body.len() < content_len {
        let n = stream.read(&mut tmp).unwrap();
        assert!(n > 0, "client closed before finishing request body");
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(content_len);
    CapturedRequest {
        method,
        target,
        headers,
        body,
    }
}

struct MockServer {
    addr: String,
    captured: Arc<Mutex<Vec<CapturedRequest>>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockServer {
    fn spawn(responses: Vec<(String, Vec<u8>)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = format!("http://{}", listener.local_addr().unwrap());
        listener.set_nonblocking(true).unwrap();
        let captured = Arc::new(Mutex::new(Vec::new()));
        let cap_clone = Arc::clone(&captured);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            for (head, body) in responses {
                let mut stream = loop {
                    if stop_clone.load(Ordering::Acquire) {
                        return;
                    }
                    match listener.accept() {
                        Ok((s, _)) => break s,
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => return,
                    }
                };
                let _ = stream.set_nonblocking(false);
                let req = read_http_request(&mut stream);
                cap_clone.lock().unwrap().push(req);
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
                let _ = stream.flush();
            }
        });
        Self {
            addr,
            captured,
            stop,
            handle: Some(handle),
        }
    }

    fn requests(&self) -> Vec<CapturedRequest> {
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

fn json_resp(status: &str, value: Value) -> (String, Vec<u8>) {
    let body = serde_json::to_vec(&value).unwrap();
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    (head, body)
}

fn sse_resp(payload: &str) -> (String, Vec<u8>) {
    let head =
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
            .to_owned();
    (head, payload.as_bytes().to_vec())
}

#[test]
fn probe_model_hits_all_protocols_with_clamped_budget_and_redacts_errors() {
    let secret = TempSecret::new(FAKE_KEY);
    let server = MockServer::spawn(vec![
        sse_resp("data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n"),
        json_resp(
            "200 OK",
            json!({
                "status": "completed",
                "model": "resp-probe",
                "output": [{ "type": "message", "id": "m1", "content": [{ "type": "output_text", "text": "ok" }] }]
            }),
        ),
        json_resp(
            "200 OK",
            json!({
                "model": "claude-probe",
                "stop_reason": "end_turn",
                "content": [{ "type": "text", "text": "ok" }]
            }),
        ),
        json_resp(
            "200 OK",
            json!({
                "model": "zero-budget",
                "choices": [{ "index": 0, "message": { "role": "assistant", "content": "ok" }, "finish_reason": "stop" }]
            }),
        ),
        json_resp(
            "401 Unauthorized",
            json!({ "error": { "message": format!("bad key {FAKE_KEY}") } }),
        ),
        json_resp(
            "404 Not Found",
            json!({ "error": { "message": format!("model missing {FAKE_KEY}") } }),
        ),
        json_resp(
            "401 Unauthorized",
            json!({ "error": { "message": "echoed temp-probe-secret-789" } }),
        ),
    ]);

    let mut p = Profile::new(Driver::Openai, "probe-svc".into());
    p.name = "探活服务".into();
    p.base_url = format!("{}/v1", server.addr);
    p.capabilities = vec![Capability::Chat];
    p.credential = Some(secret.credential());
    p.timeout_seconds = 10;
    let stop = AtomicBool::new(false);

    // Output limit > 64 is clamped to 64.
    chat::probe_model(&p, ChatProtocol::ChatCompletions, "gpt-probe", Some(4096), None, &stop)
        .unwrap();
    // Smaller output limit stays <= model's max_output_tokens.
    chat::probe_model(&p, ChatProtocol::Responses, "resp-probe", Some(16), None, &stop).unwrap();
    // Temporary key override works for Anthropic messages (default max_output_tokens 64).
    p.auth_header = "x-api-key".into();
    chat::probe_model(
        &p,
        ChatProtocol::AnthropicMessages,
        "claude-probe",
        None,
        Some("temp-probe-key-999"),
        &stop,
    )
    .unwrap();
    // Output limit 0 clamps to 1.
    chat::probe_model(
        &p,
        ChatProtocol::ChatCompletions,
        "zero-budget",
        Some(0),
        None,
        &stop,
    )
    .unwrap();

    let err_401 = chat::probe_model(
        &p,
        ChatProtocol::ChatCompletions,
        "gpt-probe",
        Some(32),
        None,
        &stop,
    )
    .unwrap_err();
    assert!(err_401.contains("401"), "expected 401 in {err_401}");
    assert!(!err_401.contains(FAKE_KEY));

    let err_404 = chat::probe_model(
        &p,
        ChatProtocol::ChatCompletions,
        "missing-model",
        Some(32),
        None,
        &stop,
    )
    .unwrap_err();
    assert!(err_404.contains("404"), "expected 404 in {err_404}");
    assert!(!err_404.contains(FAKE_KEY));

    // Echoed temporary_key must be redacted from returned error message.
    let err_temp = chat::probe_model(
        &p,
        ChatProtocol::ChatCompletions,
        "gpt-probe",
        Some(32),
        Some("temp-probe-secret-789"),
        &stop,
    )
    .unwrap_err();
    assert!(err_temp.contains("401"), "expected 401 in {err_temp}");
    assert!(!err_temp.contains("temp-probe-secret-789"));

    // Blank model_id rejects locally without sending any request.
    let count_before_blank = server.requests().len();
    assert!(
        chat::probe_model(&p, ChatProtocol::ChatCompletions, "   ", Some(32), None, &stop)
            .is_err()
    );
    assert_eq!(server.requests().len(), count_before_blank);

    // Disabled profile rejects locally without sending any request.
    p.enabled = false;
    let count_before = server.requests().len();
    assert!(
        chat::probe_model(&p, ChatProtocol::ChatCompletions, "gpt-probe", Some(32), None, &stop)
            .is_err()
    );
    assert_eq!(server.requests().len(), count_before);

    let reqs = server.requests();
    assert_eq!(reqs.len(), 7);

    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].target, "/v1/chat/completions");
    assert_eq!(reqs[0].json()["max_tokens"], 64);
    assert_eq!(reqs[0].json()["messages"][1]["content"], "hi");
    assert!(reqs[0].json().get("tools").is_none());

    assert_eq!(reqs[1].target, "/v1/responses");
    assert_eq!(reqs[1].json()["max_output_tokens"], 16);

    assert_eq!(reqs[2].target, "/v1/messages");
    assert_eq!(reqs[2].header("anthropic-version"), Some("2023-06-01"));
    assert_eq!(reqs[2].header("x-api-key"), Some("temp-probe-key-999"));
    assert_eq!(reqs[2].json()["max_tokens"], 64);

    assert_eq!(reqs[3].target, "/v1/chat/completions");
    assert_eq!(reqs[3].json()["max_tokens"], 1);
}

#[test]
fn probe_catalog_sends_anthropic_version_and_parses_display_name() {
    let secret = TempSecret::new(FAKE_KEY);
    let server = MockServer::spawn(vec![
        json_resp(
            "200 OK",
            json!({
                "data": [
                    { "id": "claude-sonnet-4", "display_name": "Claude Sonnet 4", "owned_by": "anthropic" },
                    { "id": "claude-haiku-4", "display_name": "   " }
                ]
            }),
        ),
        json_resp(
            "200 OK",
            json!({
                "data": [
                    { "id": "claude-via-model", "display_name": "Via Model Protocol" }
                ]
            }),
        ),
        json_resp(
            "200 OK",
            json!({
                "data": [
                    { "id": "gpt-plain" }
                ]
            }),
        ),
    ]);

    let mut p_key = Profile::new(Driver::Openai, "ant-key".into());
    p_key.name = "Anthropic Key".into();
    p_key.base_url = format!("{}/v1", server.addr);
    p_key.auth_header = "x-api-key".into();
    p_key.capabilities = vec![Capability::Chat];
    p_key.credential = Some(secret.credential());
    let probed_key = probe_catalog(&p_key, None).unwrap();
    assert_eq!(probed_key.models.len(), 2);
    assert_eq!(probed_key.models[0].id, "claude-sonnet-4");
    assert_eq!(
        probed_key.models[0].display_name.as_deref(),
        Some("Claude Sonnet 4")
    );
    assert_eq!(probed_key.models[0].owned_by.as_deref(), Some("anthropic"));
    assert_eq!(probed_key.models[1].display_name, None);

    let mut p_model = Profile::new(Driver::Openai, "ant-model".into());
    p_model.name = "Anthropic Model".into();
    p_model.base_url = format!("{}/v1", server.addr);
    p_model.capabilities = vec![Capability::Chat];
    p_model.credential = Some(secret.credential());
    let mut m = ModelEntry::new("claude-via-model".into(), ModelModality::Text);
    m.text_model = Some(TextModel {
        protocol: ChatProtocol::AnthropicMessages,
        ..Default::default()
    });
    p_model.models = vec![m];
    let probed_model = probe_catalog(&p_model, None).unwrap();
    assert_eq!(
        probed_model.models[0].display_name.as_deref(),
        Some("Via Model Protocol")
    );

    // Disabled Anthropic model must not trigger the anthropic-version header.
    let mut p_disabled_ant = Profile::new(Driver::Openai, "ant-disabled-model".into());
    p_disabled_ant.name = "Disabled Anthropic Model".into();
    p_disabled_ant.base_url = format!("{}/v1", server.addr);
    p_disabled_ant.capabilities = vec![Capability::Chat];
    p_disabled_ant.credential = Some(secret.credential());
    let mut m_off = ModelEntry::new("claude-disabled".into(), ModelModality::Text);
    m_off.enabled = false;
    m_off.text_model = Some(TextModel {
        protocol: ChatProtocol::AnthropicMessages,
        ..Default::default()
    });
    p_disabled_ant.models = vec![m_off];
    let probed_plain = probe_catalog(&p_disabled_ant, None).unwrap();
    assert_eq!(probed_plain.models[0].id, "gpt-plain");

    let reqs = server.requests();
    assert_eq!(reqs.len(), 3);
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(reqs[0].target, "/v1/models");
    assert_eq!(reqs[0].header("x-api-key"), Some(FAKE_KEY));
    assert_eq!(reqs[0].header("anthropic-version"), Some("2023-06-01"));
    assert_eq!(reqs[1].target, "/v1/models");
    assert_eq!(reqs[1].header("anthropic-version"), Some("2023-06-01"));
    assert_eq!(reqs[2].target, "/v1/models");
    assert_eq!(reqs[2].header("anthropic-version"), None);
}

#[test]
fn probe_catalog_trims_plugin_display_name() {
    let plugin_src = r#"globalThis.paida = {
        apiVersion: 1,
        id: "trim-test-plugin",
        name: "Trim Test Plugin",
        models: [
            { id: "m-init", label: "Init Model", modality: "image", capabilities: ["image"] }
        ],
        modelsRequest() { return { method: "GET", path: "models" }; },
        parseModels(input) { return input.data.data; },
        parameters() { return {}; },
        estimate() { return null; },
        submit() { return { method: "POST", path: "gen", body: {} }; },
        poll(id) { return { method: "GET", path: "jobs/" + id }; },
        parse() { return { state: "pending" }; }
    };"#;

    let server = MockServer::spawn(vec![json_resp(
        "200 OK",
        json!({
            "data": [
                { "id": "plug-trimmed", "label": "  Trimmed Plugin Label  ", "modality": "image", "capabilities": ["image"] },
                { "id": "plug-blank", "label": "   ", "modality": "image", "capabilities": ["image"] }
            ]
        }),
    )]);

    let mut p = install_plugin(plugin_src.to_owned(), "plug-trim".into()).unwrap();
    p.base_url = server.addr.clone();
    p.timeout_seconds = 10;

    let probed = probe_catalog(&p, None).unwrap();
    assert_eq!(probed.models.len(), 2);
    assert_eq!(probed.models[0].id, "plug-trimmed");
    assert_eq!(
        probed.models[0].display_name.as_deref(),
        Some("Trimmed Plugin Label")
    );
    assert_eq!(probed.models[1].id, "plug-blank");
    assert_eq!(probed.models[1].display_name, None);
}
