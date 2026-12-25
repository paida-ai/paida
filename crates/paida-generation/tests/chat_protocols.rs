//! Loopback integration tests for OpenAI Chat Completions, OpenAI Responses,
//! and Anthropic Messages wire protocols. No real network or credentials used.
use paida_generation::chat::{
    self, ChatEvent, ChatImage, ChatMessage, ChatPart, ChatProtocol, ChatRequest, ChatRole,
    ChatUsage, FinishReason, ImageMime, ToolCall, ToolDefinition, ToolResult,
};
use paida_generation::{Credential, Driver, Profile};
use schemars::schema_for;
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

const FAKE_KEY: &str = "fake-test-credential-value-987654";
const MIN_PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x01";
const MIN_JPEG: &[u8] = b"\xFF\xD8\xFF\xE0\x00\x10JFIF\x00\x01";

static NEXT_ID: AtomicUsize = AtomicUsize::new(1);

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
    fn spawn(responses: Vec<(String, Vec<Vec<u8>>)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = format!("http://{}", listener.local_addr().unwrap());
        listener.set_nonblocking(true).unwrap();
        let captured = Arc::new(Mutex::new(Vec::new()));
        let cap_clone = Arc::clone(&captured);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            for (head, chunks) in responses {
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
                let _ = stream.flush();
                for chunk in chunks {
                    if stream.write_all(&chunk).is_err() {
                        break;
                    }
                    let _ = stream.flush();
                    thread::sleep(Duration::from_millis(2));
                }
            }
        });
        Self {
            addr,
            captured,
            stop,
            handle: Some(handle),
        }
    }

    fn take_requests(&self) -> Vec<CapturedRequest> {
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

fn chat_profile(base_url: String, auth_header: &str, cred: Option<Credential>) -> Profile {
    let mut p = Profile::new(Driver::Custom, "chat-test".into());
    p.name = "Chat Test".into();
    p.base_url = base_url;
    p.auth_header = auth_header.into();
    p.credential = cred;
    // Deliberately clear media capabilities to prove chat transport does not require them.
    p.capabilities = vec![];
    p.timeout_seconds = 10;
    p
}

fn sample_tool() -> ToolDefinition {
    ToolDefinition {
        name: "lookup_scene".into(),
        description: "Find scene details".into(),
        parameters: json!({
            "type": "object",
            "properties": { "id": { "type": "string" } },
            "required": ["id"]
        }),
    }
}

fn sample_request(model: &str) -> ChatRequest {
    ChatRequest {
        model: model.into(),
        system: Some("你是编剧助手".into()),
        messages: vec![
            ChatMessage {
                role: ChatRole::User,
                parts: vec![
                    ChatPart::Text {
                        text: "看图并查场次".into(),
                    },
                    ChatPart::Image(ChatImage::png(MIN_PNG.to_vec())),
                    ChatPart::Image(ChatImage::jpeg(MIN_JPEG.to_vec())),
                ],
            },
            ChatMessage {
                role: ChatRole::Assistant,
                parts: vec![
                    ChatPart::Text {
                        text: "先查询一下".into(),
                    },
                    ChatPart::ToolCall(ToolCall {
                        id: "call_prev".into(),
                        name: "lookup_scene".into(),
                        arguments: json!({ "id": "s1" }),
                    }),
                ],
            },
            ChatMessage::tool_result(ToolResult {
                call_id: "call_prev".into(),
                name: "lookup_scene".into(),
                content: "雨夜电车".into(),
                is_error: true,
            }),
        ],
        tools: vec![sample_tool()],
        max_output_tokens: Some(256),
        temperature: Some(0.5),
        reasoning: None,
    }
}

#[test]
fn chat_protocol_serde_schema_and_image_debug_safety() {
    assert_eq!(
        serde_json::to_string(&ChatProtocol::ChatCompletions).unwrap(),
        "\"chat_completions\""
    );
    assert_eq!(
        serde_json::to_string(&ChatProtocol::Responses).unwrap(),
        "\"responses\""
    );
    assert_eq!(
        serde_json::to_string(&ChatProtocol::AnthropicMessages).unwrap(),
        "\"anthropic_messages\""
    );
    let _ = schema_for!(ChatProtocol);
    let _ = schema_for!(ChatRequest);
    let _ = schema_for!(ChatEvent);
    let _ = schema_for!(chat::ChatReply);
    let _ = schema_for!(chat::DiscoveredModel);

    let img = ChatImage::from_bytes(MIN_PNG.to_vec()).unwrap();
    assert_eq!(img.mime, ImageMime::Png);
    let dbg = format!("{img:?}");
    assert!(dbg.contains("bytes_len"));
    assert!(!dbg.contains("IHDR"));
    let roundtrip: ChatImage = serde_json::from_str(&serde_json::to_string(&img).unwrap()).unwrap();
    assert_eq!(roundtrip, img);
}

#[test]
fn openai_completions_paths_auth_body_fragmented_utf8_and_tools() {
    let secret = TempSecret::new(FAKE_KEY);
    // Build SSE with multi-line data, CRLF, split 3-byte Chinese chars, tool call, and trailing usage.
    let c1 = b"event: message\r\ndata: {\"model\":\"gpt-test\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"\xE4\xBD";
    let c2 = b"\xA0\xE5\xA5\xBD\"}}]}\r";
    let c3 = b"\n\r\ndata: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"tc1\",\"type\":\"function\",\"function\":{\"name\":\"lookup_\",\"arguments\":\"{\\\"id\\\":\\\"\"}}]}}]}\n\n";
    let c4 = b"data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"name\":\"scene\",\"arguments\":\"s2\\\"}\"}}]}}]}\n\n";
    let c5 = b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"\"},\"finish_reason\":\"tool_calls\"}],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":5}}\r\n\r\n";
    let c6 = b"data: {\"choices\":[],\"usage\":{\"prompt_tokens\":100,\"completion_tokens\":20,\"prompt_tokens_details\":{\"cached_tokens\":30,\"cache_write_tokens\":10}}}\n\n";
    let c7 = b"data: [DONE]\n\n";

    let sse_head =
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
            .to_owned();
    let server = MockServer::spawn(vec![
        (sse_head.clone(), vec![c1.to_vec(), c2.to_vec(), c3.to_vec(), c4.to_vec(), c5.to_vec(), c6.to_vec(), c7.to_vec()]),
        (sse_head.clone(), vec![b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_vec()]),
        (sse_head, vec![b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"gw\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_vec()]),
    ]);

    let p = chat_profile(
        server.addr.clone(),
        "X-Gateway-Key",
        Some(secret.credential()),
    );
    let events = Arc::new(Mutex::new(Vec::new()));
    let ev_clone = Arc::clone(&events);
    let reply = chat::stream(
        &p,
        ChatProtocol::ChatCompletions,
        &sample_request("test-chat-model"),
        &AtomicBool::new(false),
        &move |ev| ev_clone.lock().unwrap().push(ev),
    )
    .unwrap();

    assert_eq!(reply.text, "你好");
    assert_eq!(reply.model.as_deref(), Some("gpt-test"));
    assert_eq!(reply.finish_reason, FinishReason::ToolCalls);
    assert_eq!(reply.dropped_tool_calls, 0);
    assert_eq!(reply.tool_calls.len(), 1);
    assert_eq!(reply.tool_calls[0].id, "tc1");
    assert_eq!(reply.tool_calls[0].name, "lookup_scene");
    assert_eq!(reply.tool_calls[0].arguments, json!({ "id": "s2" }));
    assert_eq!(
        reply.usage,
        Some(ChatUsage {
            input_tokens: 60,
            output_tokens: 20,
            cache_read_tokens: 30,
            cache_write_tokens: 10,
            reasoning_tokens: None,
        })
    );
    assert!(events.lock().unwrap().iter().any(|e| matches!(
        e,
        ChatEvent::Done {
            finish_reason: FinishReason::ToolCalls
        }
    )));

    // Verify /v1 is not doubled when present, and gateway prefixes work without injecting /v1.
    let p_v1 = chat_profile(
        format!("{}/v1/", server.addr),
        "",
        Some(secret.credential()),
    );
    chat::stream(
        &p_v1,
        ChatProtocol::ChatCompletions,
        &ChatRequest {
            model: "m".into(),
            system: None,
            messages: vec![ChatMessage::user_text("hi")],
            tools: vec![],
            max_output_tokens: None,
            temperature: None,
            reasoning: None,
        },
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();

    let p_gw = chat_profile(
        format!("{}/proxy/custom", server.addr),
        "Authorization",
        Some(secret.credential()),
    );
    chat::stream(
        &p_gw,
        ChatProtocol::ChatCompletions,
        &ChatRequest {
            model: "m".into(),
            system: None,
            messages: vec![ChatMessage::user_text("hi")],
            tools: vec![],
            max_output_tokens: None,
            temperature: None,
            reasoning: None,
        },
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();

    let reqs = server.take_requests();
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].target, "/v1/chat/completions");
    assert_eq!(reqs[0].header("x-gateway-key"), Some(FAKE_KEY));
    assert!(reqs[0].header("authorization").is_none());
    let body = reqs[0].json();
    assert_eq!(body["model"], "test-chat-model");
    assert_eq!(body["stream"], true);
    assert_eq!(body["stream_options"]["include_usage"], true);
    assert_eq!(body["max_tokens"], 256);
    assert_eq!(body["temperature"], 0.5);
    assert_eq!(
        body["messages"][0],
        json!({ "role": "system", "content": "你是编剧助手" })
    );
    assert!(
        body["messages"][1]["content"][1]["image_url"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    assert!(
        body["messages"][1]["content"][2]["image_url"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/jpeg;base64,")
    );
    assert_eq!(
        body["messages"][2]["tool_calls"][0]["function"]["arguments"],
        "{\"id\":\"s1\"}"
    );
    assert_eq!(body["messages"][3]["role"], "tool");
    assert_eq!(body["messages"][3]["tool_call_id"], "call_prev");
    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["tools"][0]["function"]["name"], "lookup_scene");

    assert_eq!(reqs[1].target, "/v1/chat/completions");
    assert_eq!(
        reqs[1].header("authorization"),
        Some(format!("Bearer {FAKE_KEY}").as_str())
    );
    assert_eq!(reqs[2].target, "/proxy/custom/chat/completions");
}

#[test]
fn openai_completions_drops_malformed_and_length_cut_tool_calls_and_handles_json() {
    let bad_stream = concat!(
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"refusal\":\"cannot comply\"}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"bad1\",\"type\":\"function\",\"function\":{\"name\":\"lookup_scene\",\"arguments\":\"{broken\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":1,\"id\":\"bad2\",\"type\":\"function\",\"function\":{\"name\":\"lookup_scene\",\"arguments\":\"[1,2,3]\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":2,\"id\":\"good\",\"type\":\"function\",\"function\":{\"name\":\"lookup_scene\",\"arguments\":\"{\\\"id\\\":\\\"ok\\\"}\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
        "data: [DONE]\n\n"
    );
    let cut_stream = concat!(
        "data: {\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"cut1\",\"type\":\"function\",\"function\":{\"name\":\"lookup_scene\",\"arguments\":\"{\\\"id\\\":\\\"s1\\\"}\"}}]}}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"length\"}]}\n\n",
        "data: [DONE]\n\n"
    );
    let json_body = json!({
        "model": "gpt-json",
        "choices": [{
            "index": 0,
            "message": { "role": "assistant", "content": "plain reply" },
            "finish_reason": "stop"
        }],
        "usage": { "prompt_tokens": 12, "completion_tokens": 4 }
    })
    .to_string();

    let sse_head =
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
            .to_owned();
    let json_head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        json_body.len()
    );
    let server = MockServer::spawn(vec![
        (sse_head.clone(), vec![bad_stream.as_bytes().to_vec()]),
        (sse_head, vec![cut_stream.as_bytes().to_vec()]),
        (json_head, vec![json_body.into_bytes()]),
    ]);
    let p = chat_profile(server.addr.clone(), "", None);
    let req = ChatRequest {
        model: "m".into(),
        system: None,
        messages: vec![ChatMessage::user_text("test")],
        tools: vec![sample_tool()],
        max_output_tokens: None,
        temperature: None,
        reasoning: None,
    };

    let events = Arc::new(Mutex::new(Vec::new()));
    let ev_clone = Arc::clone(&events);
    let r1 = chat::stream(
        &p,
        ChatProtocol::ChatCompletions,
        &req,
        &AtomicBool::new(false),
        &move |e| ev_clone.lock().unwrap().push(e),
    )
    .unwrap();
    assert_eq!(r1.refusal.as_deref(), Some("cannot comply"));
    assert_eq!(r1.dropped_tool_calls, 2);
    assert_eq!(r1.tool_calls.len(), 1);
    assert_eq!(r1.tool_calls[0].id, "good");

    let r2 = chat::stream(
        &p,
        ChatProtocol::ChatCompletions,
        &req,
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    assert_eq!(r2.finish_reason, FinishReason::Length);
    assert!(r2.tool_calls.is_empty());
    assert_eq!(r2.dropped_tool_calls, 1);

    let r3 = chat::stream(
        &p,
        ChatProtocol::ChatCompletions,
        &req,
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    assert_eq!(r3.text, "plain reply");
    assert_eq!(r3.model.as_deref(), Some("gpt-json"));
    assert_eq!(r3.usage.unwrap().input_tokens, 12);
}

#[test]
fn openai_responses_sse_no_duplication_and_final_object() {
    let secret = TempSecret::new(FAKE_KEY);
    // Stream includes a reasoning item shifting the message index in response.completed.
    let sse = concat!(
        "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"model\":\"resp-model\"}}\n\n",
        "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"item_id\":\"msg_1\",\"output_index\":1,\"delta\":\"你好\"}\n\n",
        "event: response.output_text.done\ndata: {\"type\":\"response.output_text.done\",\"item_id\":\"msg_1\",\"output_index\":1,\"text\":\"你好\"}\n\n",
        "event: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"output_index\":2,\"item\":{\"id\":\"fc_1\",\"type\":\"function_call\",\"call_id\":\"call_1\",\"name\":\"lookup_scene\",\"arguments\":\"\"}}\n\n",
        "event: response.function_call_arguments.delta\ndata: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"fc_1\",\"output_index\":2,\"delta\":\"{\\\"id\\\":\\\"s9\\\"}\"}\n\n",
        "event: response.output_item.done\ndata: {\"type\":\"response.output_item.done\",\"output_index\":2,\"item\":{\"id\":\"fc_1\",\"type\":\"function_call\",\"status\":\"completed\",\"call_id\":\"call_1\",\"name\":\"lookup_scene\",\"arguments\":\"{\\\"id\\\":\\\"s9\\\"}\"}}\n\n",
        "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"id\":\"r1\",\"status\":\"completed\",\"model\":\"resp-model\",\"output\":[{\"type\":\"reasoning\",\"id\":\"rs_0\"},{\"type\":\"message\",\"id\":\"msg_1\",\"content\":[{\"type\":\"output_text\",\"text\":\"你好\"}]},{\"type\":\"function_call\",\"id\":\"fc_1\",\"status\":\"completed\",\"call_id\":\"call_1\",\"name\":\"lookup_scene\",\"arguments\":\"{\\\"id\\\":\\\"s9\\\"}\"}],\"usage\":{\"input_tokens\":50,\"output_tokens\":10,\"input_tokens_details\":{\"cached_tokens\":20}}}}\n\n"
    );
    let incomplete_sse = concat!(
        "data: {\"type\":\"response.output_item.added\",\"output_index\":0,\"item\":{\"id\":\"fc_inc\",\"type\":\"function_call\",\"call_id\":\"call_inc\",\"name\":\"lookup_scene\",\"arguments\":\"\"}}\n\n",
        "data: {\"type\":\"response.function_call_arguments.delta\",\"output_index\":0,\"delta\":\"{\\\"id\\\":\\\"\"}\n\n",
        "data: {\"type\":\"response.incomplete\",\"response\":{\"status\":\"incomplete\",\"incomplete_details\":{\"reason\":\"max_output_tokens\"},\"output\":[{\"type\":\"function_call\",\"status\":\"incomplete\",\"call_id\":\"call_inc\",\"name\":\"lookup_scene\",\"arguments\":\"{\\\"id\\\":\\\"\"}],\"usage\":{\"input_tokens\":10,\"output_tokens\":5}}}\n\n"
    );
    let direct_json = json!({
        "status": "completed",
        "model": "resp-direct",
        "output": [{
            "type": "message",
            "id": "msg_d",
            "content": [{ "type": "output_text", "text": "直接对象返回" }]
        }],
        "usage": { "input_tokens": 8, "output_tokens": 3 }
    })
    .to_string();

    let sse_head =
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
            .to_owned();
    let json_head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        direct_json.len()
    );
    let server = MockServer::spawn(vec![
        (sse_head.clone(), vec![sse.as_bytes().to_vec()]),
        (sse_head, vec![incomplete_sse.as_bytes().to_vec()]),
        (json_head, vec![direct_json.into_bytes()]),
    ]);

    let p = chat_profile(
        format!("{}/gw/v1", server.addr),
        "",
        Some(secret.credential()),
    );
    let r1 = chat::stream(
        &p,
        ChatProtocol::Responses,
        &sample_request("resp-model"),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    assert_eq!(r1.text, "你好");
    assert_eq!(r1.tool_calls.len(), 1);
    assert_eq!(r1.tool_calls[0].id, "call_1");
    assert_eq!(r1.tool_calls[0].arguments, json!({ "id": "s9" }));
    assert_eq!(r1.finish_reason, FinishReason::ToolCalls);
    assert_eq!(r1.usage.unwrap().input_tokens, 30);
    assert_eq!(r1.usage.unwrap().cache_read_tokens, 20);
    assert_eq!(r1.usage.unwrap().reasoning_tokens, None);

    let r2 = chat::stream(
        &p,
        ChatProtocol::Responses,
        &sample_request("resp-model"),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    assert_eq!(r2.finish_reason, FinishReason::Length);
    assert!(r2.tool_calls.is_empty());
    assert_eq!(r2.dropped_tool_calls, 1);

    let r3 = chat::stream(
        &p,
        ChatProtocol::Responses,
        &sample_request("resp-model"),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    assert_eq!(r3.text, "直接对象返回");
    assert_eq!(r3.finish_reason, FinishReason::Stop);

    let reqs = server.take_requests();
    assert_eq!(reqs[0].target, "/gw/v1/responses");
    assert_eq!(
        reqs[0].header("authorization"),
        Some(format!("Bearer {FAKE_KEY}").as_str())
    );
    let body = reqs[0].json();
    assert_eq!(body["instructions"], "你是编剧助手");
    assert_eq!(body["max_output_tokens"], 256);
    assert_eq!(body["tools"][0]["name"], "lookup_scene");
    assert!(body["tools"][0].get("function").is_none());
    assert_eq!(body["input"][0]["content"][1]["type"], "input_image");
    assert!(body["input"][0]["content"][1]["image_url"].is_string());
    assert_eq!(body["input"][3]["type"], "function_call_output");
    assert_eq!(body["input"][3]["call_id"], "call_prev");
}

#[test]
fn anthropic_messages_auth_default_bearer_override_sse_and_nonstream() {
    let secret = TempSecret::new(FAKE_KEY);
    let sse = concat!(
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-test\",\"usage\":{\"input_tokens\":40,\"output_tokens\":1,\"cache_read_input_tokens\":5,\"cache_creation_input_tokens\":2}}}\n\n",
        "event: ping\ndata: {\"type\":\"ping\"}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"secret thought\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"more\"}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"text\",\"text\":\"答案：\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"完成\"}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"tool_use\",\"id\":\"tu_1\",\"name\":\"lookup_scene\",\"input\":{}}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"id\\\":\\\"a1\\\"}\"}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":2}\n\n",
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"input_tokens\":null,\"output_tokens\":18}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
    );
    let nonstream = json!({
        "model": "claude-fallback",
        "stop_reason": "refusal",
        "content": [{ "type": "text", "text": "无法处理" }],
        "usage": { "input_tokens": 9, "output_tokens": 2 }
    })
    .to_string();

    let sse_head =
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
            .to_owned();
    let json_head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        nonstream.len()
    );
    let server = MockServer::spawn(vec![
        (sse_head, vec![sse.as_bytes().to_vec()]),
        (json_head, vec![nonstream.into_bytes()]),
    ]);

    // Default Anthropic auth uses x-api-key when auth_header is empty; strips duplicate /v1.
    let p_default = chat_profile(
        format!("{}/gw/v1", server.addr),
        "",
        Some(secret.credential()),
    );
    let r1 = chat::stream(
        &p_default,
        ChatProtocol::AnthropicMessages,
        &sample_request("claude-test"),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    assert_eq!(r1.text, "答案：完成");
    assert_eq!(r1.tool_calls.len(), 1);
    assert_eq!(r1.tool_calls[0].id, "tu_1");
    assert_eq!(r1.tool_calls[0].arguments, json!({ "id": "a1" }));
    assert_eq!(r1.finish_reason, FinishReason::ToolCalls);
    assert_eq!(
        r1.usage,
        Some(ChatUsage {
            input_tokens: 40,
            output_tokens: 18,
            cache_read_tokens: 5,
            cache_write_tokens: 2,
            reasoning_tokens: None,
        })
    );

    // Explicit Authorization header overrides Anthropic default to Bearer auth.
    let p_bearer = chat_profile(
        format!("{}/gw", server.addr),
        "Authorization",
        Some(secret.credential()),
    );
    let r2 = chat::stream(
        &p_bearer,
        ChatProtocol::AnthropicMessages,
        &sample_request("claude-test"),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    assert_eq!(r2.text, "无法处理");
    assert_eq!(r2.finish_reason, FinishReason::ContentFilter);
    assert_eq!(r2.model.as_deref(), Some("claude-fallback"));
    assert_eq!(r2.usage.unwrap().reasoning_tokens, None);

    let reqs = server.take_requests();
    assert_eq!(reqs[0].target, "/gw/v1/messages");
    assert_eq!(reqs[0].header("anthropic-version"), Some("2023-06-01"));
    assert_eq!(reqs[0].header("x-api-key"), Some(FAKE_KEY));
    assert!(reqs[0].header("authorization").is_none());
    let body = reqs[0].json();
    assert_eq!(body["system"], "你是编剧助手");
    assert_eq!(body["max_tokens"], 256);
    assert_eq!(body["tools"][0]["input_schema"]["type"], "object");
    assert_eq!(
        body["messages"][0]["content"][1]["source"]["type"],
        "base64"
    );
    assert_eq!(
        body["messages"][0]["content"][1]["source"]["media_type"],
        "image/png"
    );
    assert_eq!(body["messages"][2]["role"], "user");
    assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
    assert_eq!(body["messages"][2]["content"][0]["is_error"], true);

    assert_eq!(reqs[1].target, "/gw/v1/messages");
    assert_eq!(reqs[1].header("anthropic-version"), Some("2023-06-01"));
    assert_eq!(
        reqs[1].header("authorization"),
        Some(format!("Bearer {FAKE_KEY}").as_str())
    );
    assert!(reqs[1].header("x-api-key").is_none());
}

#[test]
fn anthropic_zero_arg_tool_and_truncated_tool_and_responses_failed() {
    let secret = TempSecret::new(FAKE_KEY);
    let ant_zero_arg = concat!(
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-z\",\"usage\":{\"input_tokens\":5,\"output_tokens\":1}}}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"tu_zero\",\"name\":\"lookup_scene\",\"input\":{}}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":4}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
    );
    let ant_cut = concat!(
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-z\",\"usage\":{\"input_tokens\":5,\"output_tokens\":1}}}\n\n",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"tu_cut\",\"name\":\"lookup_scene\",\"input\":{}}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"id\\\":\"}}\n\n",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"max_tokens\"},\"usage\":{\"output_tokens\":8}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
    );
    let resp_failed = json!({
        "status": "failed",
        "error": { "message": format!("upstream fail at https://hidden.example {FAKE_KEY}") }
    })
    .to_string();

    let sse_head =
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
            .to_owned();
    let json_head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        resp_failed.len()
    );
    let server = MockServer::spawn(vec![
        (sse_head.clone(), vec![ant_zero_arg.as_bytes().to_vec()]),
        (sse_head, vec![ant_cut.as_bytes().to_vec()]),
        (json_head, vec![resp_failed.into_bytes()]),
    ]);
    let p = chat_profile(server.addr.clone(), "", Some(secret.credential()));
    let r_zero = chat::stream(
        &p,
        ChatProtocol::AnthropicMessages,
        &sample_request("claude-z"),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    assert_eq!(r_zero.tool_calls.len(), 1);
    assert_eq!(r_zero.tool_calls[0].id, "tu_zero");
    assert_eq!(r_zero.tool_calls[0].arguments, json!({}));

    let r_cut = chat::stream(
        &p,
        ChatProtocol::AnthropicMessages,
        &sample_request("claude-z"),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    assert!(r_cut.tool_calls.is_empty());
    assert_eq!(r_cut.dropped_tool_calls, 1);
    assert_eq!(r_cut.finish_reason, FinishReason::Length);

    let err = chat::stream(
        &p,
        ChatProtocol::Responses,
        &sample_request("resp-z"),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap_err();
    assert!(!err.contains(FAKE_KEY));
    assert!(!err.contains("hidden.example"));
}

#[test]
fn validation_rejects_bad_images_endpoints_and_insecure_credential_transport() {
    let secret = TempSecret::new(FAKE_KEY);
    let mut p = chat_profile("http://127.0.0.1:9".into(), "", None);
    let bad_img = ChatRequest {
        model: "m".into(),
        system: None,
        messages: vec![ChatMessage {
            role: ChatRole::User,
            parts: vec![ChatPart::Image(ChatImage::png(
                b"https://evil.example/a.png".to_vec(),
            ))],
        }],
        tools: vec![],
        max_output_tokens: None,
        temperature: None,
        reasoning: None,
    };
    assert!(
        chat::stream(
            &p,
            ChatProtocol::ChatCompletions,
            &bad_img,
            &AtomicBool::new(false),
            &|_| {}
        )
        .is_err()
    );

    let mismatched_img = ChatRequest {
        model: "m".into(),
        system: None,
        messages: vec![ChatMessage {
            role: ChatRole::User,
            parts: vec![ChatPart::Image(ChatImage::jpeg(MIN_PNG.to_vec()))],
        }],
        tools: vec![],
        max_output_tokens: None,
        temperature: None,
        reasoning: None,
    };
    assert!(
        chat::stream(
            &p,
            ChatProtocol::ChatCompletions,
            &mismatched_img,
            &AtomicBool::new(false),
            &|_| {}
        )
        .is_err()
    );

    let leading_assistant = ChatRequest {
        model: "m".into(),
        system: None,
        messages: vec![ChatMessage::assistant_text("hello")],
        tools: vec![],
        max_output_tokens: None,
        temperature: None,
        reasoning: None,
    };
    assert!(
        chat::stream(
            &p,
            ChatProtocol::AnthropicMessages,
            &leading_assistant,
            &AtomicBool::new(false),
            &|_| {}
        )
        .is_err()
    );

    let ok_req = ChatRequest {
        model: "m".into(),
        system: None,
        messages: vec![ChatMessage::user_text("hi")],
        tools: vec![],
        max_output_tokens: None,
        temperature: None,
        reasoning: None,
    };
    p.base_url = "https://example.invalid/v1/chat/completions".into();
    assert!(
        chat::stream(
            &p,
            ChatProtocol::ChatCompletions,
            &ok_req,
            &AtomicBool::new(false),
            &|_| {}
        )
        .is_err()
    );

    p.base_url = "http://remote.invalid".into();
    p.credential = Some(secret.credential());
    assert!(
        chat::stream(
            &p,
            ChatProtocol::ChatCompletions,
            &ok_req,
            &AtomicBool::new(false),
            &|_| {}
        )
        .is_err()
    );
}

#[path = "chat_protocols/usage.rs"]
mod usage;
