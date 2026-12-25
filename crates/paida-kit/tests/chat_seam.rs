//! Standalone tests for `paida-kit` exercising the object-safe
//! `ProviderEndpoint` seam, lazy secret reading, SSE/JSON protocols,
//! model discovery, and error sanitization without `paida-generation`.
use paida_kit::chat::{
    self, ChatEvent, ChatMessage, ChatProtocol, ChatRequest, FinishReason, ProviderEndpoint,
};
use paida_kit::errors::{
    ErrorKind, GenError, classify_network_error, probe_hint, redact_error_body,
};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use zeroize::Zeroizing;

struct StubEndpoint {
    enabled: bool,
    base_url: String,
    auth_header: String,
    timeout_seconds: u64,
    secret: Option<String>,
    secret_reads: Arc<AtomicUsize>,
}

impl ProviderEndpoint for StubEndpoint {
    fn enabled(&self) -> bool {
        self.enabled
    }

    fn base_url(&self) -> &str {
        &self.base_url
    }

    fn auth_header(&self) -> &str {
        &self.auth_header
    }

    fn timeout_seconds(&self) -> u64 {
        self.timeout_seconds
    }

    fn read_secret(&self) -> Result<Option<Zeroizing<String>>, String> {
        self.secret_reads.fetch_add(1, Ordering::SeqCst);
        Ok(self.secret.clone().map(Zeroizing::new))
    }
}

fn req() -> ChatRequest {
    ChatRequest {
        model: "demo-model".into(),
        system: None,
        messages: vec![ChatMessage::user_text("你好")],
        tools: vec![],
        max_output_tokens: None,
        temperature: None,
        reasoning: None,
    }
}

fn spawn_sse_server(chunks: Vec<Vec<u8>>) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut buf = [0u8; 4096];
        let mut head = Vec::new();
        while !head.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = stream.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            head.extend_from_slice(&buf[..n]);
        }
        stream
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
            )
            .unwrap();
        for chunk in chunks {
            stream.write_all(&chunk).unwrap();
            stream.flush().unwrap();
            thread::sleep(Duration::from_millis(5));
        }
        String::from_utf8_lossy(&head).into_owned()
    });
    (format!("http://{addr}"), handle)
}

#[test]
fn endpoint_trait_is_object_safe_and_reads_secret_lazily() {
    let stop = AtomicBool::new(false);
    let reads = Arc::new(AtomicUsize::new(0));

    let disabled = StubEndpoint {
        enabled: false,
        base_url: "http://127.0.0.1:9".into(),
        auth_header: String::new(),
        timeout_seconds: 10,
        secret: Some("fake-unit-value-12345".into()),
        secret_reads: Arc::clone(&reads),
    };
    let dyn_disabled: &dyn ProviderEndpoint = &disabled;
    assert!(
        chat::stream(
            dyn_disabled,
            ChatProtocol::ChatCompletions,
            &req(),
            &stop,
            &|_| {}
        )
        .is_err()
    );
    assert_eq!(reads.load(Ordering::SeqCst), 0);

    let bad_timeout = StubEndpoint {
        enabled: true,
        base_url: "http://127.0.0.1:9".into(),
        auth_header: String::new(),
        timeout_seconds: 0,
        secret: Some("fake-unit-value-12345".into()),
        secret_reads: Arc::clone(&reads),
    };
    assert!(chat::models(&bad_timeout, ChatProtocol::Responses, &stop).is_err());
    assert_eq!(reads.load(Ordering::SeqCst), 0);

    let bad_url = StubEndpoint {
        enabled: true,
        base_url: "http://127.0.0.1:9/v1/chat/completions".into(),
        auth_header: String::new(),
        timeout_seconds: 10,
        secret: Some("fake-unit-value-12345".into()),
        secret_reads: Arc::clone(&reads),
    };
    assert!(chat::models(&bad_url, ChatProtocol::AnthropicMessages, &stop).is_err());
    assert_eq!(reads.load(Ordering::SeqCst), 0);
}

#[test]
fn stream_via_dyn_endpoint_handles_split_utf8_cjk_chunks() {
    let frame = concat!(
        "data: {\"model\":\"demo-model\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"镜\"}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"头\"}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
        "data: [DONE]\n\n"
    )
    .as_bytes()
    .to_vec();
    let split = frame.iter().position(|&b| b == 0xE9).unwrap() + 1;
    let (base_url, handle) =
        spawn_sse_server(vec![frame[..split].to_vec(), frame[split..].to_vec()]);

    let reads = Arc::new(AtomicUsize::new(0));
    let ep = StubEndpoint {
        enabled: true,
        base_url,
        auth_header: String::new(),
        timeout_seconds: 5,
        secret: Some("fake-seam-val-778899".into()),
        secret_reads: Arc::clone(&reads),
    };
    let events = Mutex::new(Vec::new());
    let stop = AtomicBool::new(false);
    let reply = chat::stream(&ep, ChatProtocol::ChatCompletions, &req(), &stop, &|ev| {
        events.lock().unwrap().push(ev)
    })
    .unwrap();
    let raw_req = handle.join().unwrap();

    assert_eq!(reads.load(Ordering::SeqCst), 1);
    assert!(raw_req.contains("POST /v1/chat/completions "));
    assert!(
        raw_req
            .to_ascii_lowercase()
            .contains("authorization: bearer fake-seam-val-778899")
    );
    assert_eq!(reply.text, "镜头");
    assert_eq!(reply.finish_reason, FinishReason::Stop);
    assert!(events.lock().unwrap().iter().any(|ev| matches!(
        ev,
        ChatEvent::Done {
            finish_reason: FinishReason::Stop
        }
    )));
}

#[test]
fn errors_redact_secret_and_classify_network_failures() {
    let err = GenError::rejected("bad_req", "invalid");
    assert_eq!(err.kind, ErrorKind::Rejected);
    assert!(err.can_retry());

    let (code, summary) = redact_error_body(
        br#"{"error":{"code":"auth_err","message":"bad fake-redaction-9988 from /Users/alice/k.txt"}}"#,
        Some("fake-redaction-9988"),
    );
    assert_eq!(code.as_deref(), Some("auth_err"));
    assert!(!summary.contains("fake-redaction-9988"));
    assert!(summary.contains("[REDACTED]"));
    assert!(summary.contains("[PATH]"));

    assert_eq!(
        classify_network_error("connection refused").0,
        "connection_refused"
    );
    assert!(probe_hint(401).contains("401"));
}
