//! Resilience, cancellation, redaction, no-retry, and model discovery tests
//! using isolated loopback sockets only.
use paida_generation::chat::{self, ChatMessage, ChatProtocol, ChatRequest};
use paida_generation::{Credential, Driver, Profile};
use serde_json::json;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const FAKE_KEY: &str = "fake-resilience-token-value-112233";
static NEXT_ID: AtomicUsize = AtomicUsize::new(1000);

struct TempSecret {
    path: PathBuf,
}

impl TempSecret {
    fn new(value: &str) -> Self {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/chat-test-secrets");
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

fn read_request_line_and_headers(stream: &mut TcpStream) -> (String, HashMap<String, String>) {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut tmp).unwrap();
        if n == 0 {
            return (String::new(), HashMap::new());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let mut lines = head.split("\r\n");
    let first = lines.next().unwrap_or("").to_owned();
    let target = first.split_whitespace().nth(1).unwrap_or("").to_owned();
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
    let mut body_len = buf.len() - (header_end + 4);
    while body_len < content_len {
        let Ok(n) = stream.read(&mut tmp) else { break };
        if n == 0 {
            break;
        }
        body_len += n;
    }
    (target, headers)
}

fn profile(
    base_url: String,
    auth_header: &str,
    cred: Option<Credential>,
    timeout_secs: u64,
) -> Profile {
    let mut p = Profile::new(Driver::Custom, "resilience".into());
    p.name = "Resilience".into();
    p.base_url = base_url;
    p.auth_header = auth_header.into();
    p.credential = cred;
    p.capabilities = vec![];
    p.timeout_seconds = timeout_secs;
    p
}

fn simple_req() -> ChatRequest {
    ChatRequest {
        model: "m".into(),
        system: None,
        messages: vec![ChatMessage::user_text("hi")],
        tools: vec![],
        max_output_tokens: None,
        temperature: None,
        reasoning: None,
    }
}

#[test]
fn cancel_before_start_never_reads_missing_credential() {
    let mut p = profile("http://127.0.0.1:9".into(), "", None, 5);
    p.credential = Some(Credential::File(PathBuf::from("/nonexistent/paida/key")));
    let err = chat::stream(
        &p,
        ChatProtocol::ChatCompletions,
        &simple_req(),
        &AtomicBool::new(true),
        &|_| panic!("must not emit"),
    )
    .unwrap_err();
    assert!(err.contains("停止"));
}

#[test]
fn cancel_while_stalled_before_headers_and_mid_sse() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let release = Arc::new(AtomicBool::new(false));
    let rel_clone = Arc::clone(&release);
    listener.set_nonblocking(true).unwrap();
    let handle = thread::spawn(move || {
        let mut workers = Vec::new();
        for idx in 0..2 {
            let mut s = loop {
                if rel_clone.load(Ordering::Acquire) {
                    return;
                }
                match listener.accept() {
                    Ok((s, _)) => {
                        let _ = s.set_nonblocking(false);
                        break s;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => return,
                }
            };
            let rel_w = Arc::clone(&rel_clone);
            workers.push(thread::spawn(move || {
                let _ = read_request_line_and_headers(&mut s);
                if idx == 1 {
                    let _ = s.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"first\"}}]}\n\n",
                    );
                    let _ = s.flush();
                }
                while !rel_w.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(10));
                }
                drop(s);
            }));
        }
        for w in workers {
            let _ = w.join();
        }
    });

    let p = profile(addr, "", None, 30);

    let stop1 = Arc::new(AtomicBool::new(false));
    let stop1_t = Arc::clone(&stop1);
    let t1 = thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        stop1_t.store(true, Ordering::Release);
    });
    let start = Instant::now();
    let err1 = chat::stream(
        &p,
        ChatProtocol::ChatCompletions,
        &simple_req(),
        &stop1,
        &|_| {},
    )
    .unwrap_err();
    assert!(err1.contains("停止"));
    assert!(start.elapsed() < Duration::from_secs(3));
    t1.join().unwrap();

    let stop2 = Arc::new(AtomicBool::new(false));
    let stop2_t = Arc::clone(&stop2);
    let got_delta = Arc::new(AtomicBool::new(false));
    let got_delta_c = Arc::clone(&got_delta);
    let start2 = Instant::now();
    let err2 = chat::stream(
        &p,
        ChatProtocol::ChatCompletions,
        &simple_req(),
        &stop2,
        &move |_| {
            got_delta_c.store(true, Ordering::Release);
            stop2_t.store(true, Ordering::Release);
        },
    )
    .unwrap_err();
    assert!(got_delta.load(Ordering::Acquire));
    assert!(err2.contains("停止"));
    assert!(start2.elapsed() < Duration::from_secs(3));

    release.store(true, Ordering::Release);
    handle.join().unwrap();
}

#[test]
fn timeout_on_stalled_server_and_no_retries() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_c = Arc::clone(&hits);
    let release = Arc::new(AtomicBool::new(false));
    let rel_c = Arc::clone(&release);
    listener.set_nonblocking(true).unwrap();
    let handle = thread::spawn(move || {
        let mut s = loop {
            if rel_c.load(Ordering::Acquire) {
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
        let _ = s.set_nonblocking(false);
        hits_c.fetch_add(1, Ordering::SeqCst);
        let _ = read_request_line_and_headers(&mut s);
        while !rel_c.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(10));
        }
    });

    let p = profile(addr, "", None, 1);
    let start = Instant::now();
    let err = chat::stream(
        &p,
        ChatProtocol::ChatCompletions,
        &simple_req(),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap_err();
    assert!(err.contains("超时"));
    assert!(start.elapsed() < Duration::from_secs(4));
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    release.store(true, Ordering::Release);
    handle.join().unwrap();
}

#[test]
fn redirect_refused_and_errors_redact_secret_and_url_without_retry() {
    let secret = TempSecret::new(FAKE_KEY);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_c = Arc::clone(&hits);
    let handle = thread::spawn(move || {
        let replies = vec![
            format!("HTTP/1.1 302 Found\r\nLocation: https://evil.example/steal?k={FAKE_KEY}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
            format!(
                "HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{{\"error\":{{\"message\":\"bad call to https://internal.secret/v1 with {FAKE_KEY}\"}}}}"
            ),
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {{\"error\":{{\"message\":\"boom at https://secret.example token={FAKE_KEY}\"}}}}\n\n"
            ),
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"half\"}}]}\n\n".to_owned(),
        ];
        for reply in replies {
            let (mut s, _) = listener.accept().unwrap();
            hits_c.fetch_add(1, Ordering::SeqCst);
            let _ = read_request_line_and_headers(&mut s);
            let _ = s.write_all(reply.as_bytes());
            let _ = s.flush();
        }
    });

    let p = profile(addr, "", Some(secret.credential()), 5);

    let e1 = chat::stream(
        &p,
        ChatProtocol::ChatCompletions,
        &simple_req(),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap_err();
    assert!(e1.contains("重定向"));
    assert!(!e1.contains(FAKE_KEY));
    assert!(!e1.contains("evil.example"));

    let e2 = chat::stream(
        &p,
        ChatProtocol::ChatCompletions,
        &simple_req(),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap_err();
    assert!(e2.contains("HTTP 500"));
    assert!(!e2.contains(FAKE_KEY));
    assert!(!e2.contains("internal.secret"));

    let e3 = chat::stream(
        &p,
        ChatProtocol::ChatCompletions,
        &simple_req(),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap_err();
    assert!(!e3.contains(FAKE_KEY));
    assert!(!e3.contains("secret.example"));

    let e4 = chat::stream(
        &p,
        ChatProtocol::ChatCompletions,
        &simple_req(),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap_err();
    assert!(e4.contains("不完整"));

    assert_eq!(hits.load(Ordering::SeqCst), 4);
    handle.join().unwrap();
}

#[test]
fn oversized_sse_line_is_rejected() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let _ = read_request_line_and_headers(&mut s);
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: ");
        let chunk = vec![b'a'; 64 * 1024];
        for _ in 0..40 {
            if s.write_all(&chunk).is_err() {
                break;
            }
        }
    });
    let p = profile(addr, "", None, 5);
    let err = chat::stream(
        &p,
        ChatProtocol::ChatCompletions,
        &simple_req(),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap_err();
    assert!(err.contains("大小限制"));
    handle.join().unwrap();
}

#[test]
fn models_discovery_anthropic_pagination_metadata_and_filtering() {
    let secret = TempSecret::new(FAKE_KEY);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_c = Arc::clone(&seen);
    let handle = thread::spawn(move || {
        let pages = vec![
            json!({
                "data": [
                    {
                        "id": "claude-rich",
                        "display_name": "Claude Rich",
                        "context_window": 200000,
                        "max_output_tokens": 64000,
                        "capabilities": { "tools": true, "vision": { "supported": true } },
                        "owned_by": "anthropic"
                    },
                    {
                        "id": "text-embedding-3-large",
                        "display_name": "Embedding"
                    },
                    {
                        "id": "whisper-1",
                        "display_name": "Whisper"
                    }
                ],
                "has_more": true,
                "last_id": "cur_1"
            }),
            json!({
                "data": [
                    {
                        "id": "claude-bare",
                        "display_name": "Claude Bare"
                    },
                    {
                        "id": "image-only-model",
                        "architecture": { "output_modalities": ["image"] }
                    },
                    {
                        "id": "openrouter-style",
                        "context_length": 128000,
                        "top_provider": { "max_completion_tokens": 16384 },
                        "supported_parameters": ["temperature", "tools"],
                        "architecture": { "input_modalities": ["text", "image"], "output_modalities": ["text"] }
                    }
                ],
                "has_more": true,
                "last_id": "cur_2"
            }),
            json!({
                "data": [
                    {
                        "id": "dall-e-3"
                    },
                    {
                        "id": "gpt-image-1"
                    },
                    {
                        "id": "rerank-v3"
                    },
                    {
                        "id": "custom-chat",
                        "mode": "chat",
                        "supported_parameters": ["temperature"]
                    }
                ],
                "has_more": false,
                "last_id": null
            }),
        ];
        for page in pages {
            let (mut s, _) = listener.accept().unwrap();
            let req = read_request_line_and_headers(&mut s);
            seen_c.lock().unwrap().push(req);
            let body = page.to_string();
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(body.as_bytes());
        }
    });

    let p = profile(format!("{addr}/gw/v1"), "", Some(secret.credential()), 5);
    let models =
        chat::models(&p, ChatProtocol::AnthropicMessages, &AtomicBool::new(false)).unwrap();
    assert_eq!(models.len(), 4);

    assert_eq!(models[0].id, "claude-rich");
    assert_eq!(models[0].label, "Claude Rich");
    assert_eq!(models[0].context_window, Some(200000));
    assert_eq!(models[0].max_output_tokens, Some(64000));
    assert_eq!(models[0].supports_tools, Some(true));
    assert_eq!(models[0].supports_vision, Some(true));
    assert_eq!(models[0].owned_by.as_deref(), Some("anthropic"));

    // Must not guess capabilities from the model ID.
    assert_eq!(models[1].id, "claude-bare");
    assert_eq!(models[1].context_window, None);
    assert_eq!(models[1].max_output_tokens, None);
    assert_eq!(models[1].supports_tools, None);
    assert_eq!(models[1].supports_vision, None);

    assert_eq!(models[2].id, "openrouter-style");
    assert_eq!(models[2].context_window, Some(128000));
    assert_eq!(models[2].max_output_tokens, Some(16384));
    assert_eq!(models[2].supports_tools, Some(true));
    assert_eq!(models[2].supports_vision, Some(true));

    assert_eq!(models[3].id, "custom-chat");
    assert_eq!(models[3].supports_tools, Some(false));
    assert_eq!(models[3].supports_vision, None);

    let reqs = seen.lock().unwrap();
    assert_eq!(reqs[0].0, "/gw/v1/models?limit=1000");
    assert_eq!(
        reqs[0].1.get("anthropic-version").map(String::as_str),
        Some("2023-06-01")
    );
    assert_eq!(
        reqs[0].1.get("x-api-key").map(String::as_str),
        Some(FAKE_KEY)
    );
    assert_eq!(reqs[1].0, "/gw/v1/models?limit=1000&after_id=cur_1");
    assert_eq!(reqs[2].0, "/gw/v1/models?limit=1000&after_id=cur_2");
    handle.join().unwrap();
}

#[test]
fn models_discovery_rejects_bad_cursors_and_filters_non_chat_gemini_compat() {
    let secret = TempSecret::new(FAKE_KEY);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        let replies = vec![
            // Anthropic missing cursor when has_more is true.
            json!({ "data": [{ "id": "m1" }], "has_more": true }),
            // Anthropic duplicate cursor cycle.
            json!({ "data": [{ "id": "m1" }], "has_more": true, "last_id": "dup" }),
            json!({ "data": [{ "id": "m2" }], "has_more": true, "last_id": "dup" }),
            // OpenAI-compatible gateway filtering.
            json!({
                "data": [
                    { "id": "gemini-embed-x", "supportedGenerationMethods": ["embedContent"] },
                    { "id": "gemini-chat", "name": "models/gemini-chat", "supportedGenerationMethods": ["generateContent"] }
                ]
            }),
            // Secret reflected in model ID must be rejected.
            json!({ "data": [{ "id": FAKE_KEY }] }),
        ];
        for reply in replies {
            let (mut s, _) = listener.accept().unwrap();
            let _ = read_request_line_and_headers(&mut s);
            let body = reply.to_string();
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(body.as_bytes());
        }
    });

    let p_ant = profile(addr.clone(), "Authorization", Some(secret.credential()), 5);
    assert!(
        chat::models(
            &p_ant,
            ChatProtocol::AnthropicMessages,
            &AtomicBool::new(false)
        )
        .unwrap_err()
        .contains("游标")
    );
    assert!(
        chat::models(
            &p_ant,
            ChatProtocol::AnthropicMessages,
            &AtomicBool::new(false)
        )
        .unwrap_err()
        .contains("重复")
    );

    let p_oai = profile(format!("{addr}/gw"), "", Some(secret.credential()), 5);
    let list = chat::models(
        &p_oai,
        ChatProtocol::ChatCompletions,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "gemini-chat");
    assert_eq!(list[0].label, "gemini-chat");

    let e = chat::models(&p_oai, ChatProtocol::Responses, &AtomicBool::new(false)).unwrap_err();
    assert!(!e.contains(FAKE_KEY));
    handle.join().unwrap();
}

#[test]
fn models_discovery_cancel_before_start_never_reads_credential() {
    let mut p = profile("http://127.0.0.1:9".into(), "", None, 5);
    p.credential = Some(Credential::File(PathBuf::from("/nonexistent/paida/key")));
    let err =
        chat::models(&p, ChatProtocol::AnthropicMessages, &AtomicBool::new(true)).unwrap_err();
    assert!(err.contains("停止"));
}
