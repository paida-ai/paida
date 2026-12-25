use super::*;

#[test]
fn reasoning_tokens_stream_compat_and_usage_events() {
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
    let cc = |usage: Value| {
        format!(
            "data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"ok\"}},\"finish_reason\":\"stop\"}}]}}\n\ndata: {{\"choices\":[],\"usage\":{usage}}}\n\ndata: [DONE]\n\n"
        )
        .into_bytes()
    };
    let resp = |usage: Value| {
        format!(
            "event: response.completed\ndata: {{\"type\":\"response.completed\",\"response\":{{\"status\":\"completed\",\"output\":[{{\"type\":\"reasoning\",\"id\":\"rs_0\"}},{{\"type\":\"message\",\"id\":\"m1\",\"content\":[{{\"type\":\"output_text\",\"text\":\"ok\"}}]}}],\"usage\":{usage}}}}}\n\n"
        )
        .into_bytes()
    };
    let server = MockServer::spawn(vec![
        (
            head.into(),
            vec![cc(
                json!({"prompt_tokens":100,"completion_tokens":20,"prompt_tokens_details":{"cached_tokens":30},"completion_tokens_details":{"reasoning_tokens":12}}),
            )],
        ),
        (
            head.into(),
            vec![cc(
                json!({"prompt_tokens":10,"completion_tokens":5,"completion_tokens_details":{"reasoning_tokens":"bad"}}),
            )],
        ),
        (
            head.into(),
            vec![cc(
                json!({"prompt_tokens":8,"completion_tokens":4,"reasoning_tokens":0}),
            )],
        ),
        (
            head.into(),
            vec![resp(
                json!({"input_tokens":50,"output_tokens":10,"input_tokens_details":{"cached_tokens":20},"output_tokens_details":{"reasoning_tokens":7}}),
            )],
        ),
        (
            head.into(),
            vec![resp(
                json!({"input_tokens":12,"output_tokens":10,"output_tokens_details":{"reasoning_tokens":11}}),
            )],
        ),
    ]);
    let p = chat_profile(server.addr.clone(), "", None);
    let req = ChatRequest {
        model: "m".into(),
        system: None,
        messages: vec![ChatMessage::user_text("hi")],
        tools: vec![],
        max_output_tokens: None,
        temperature: None,
        reasoning: None,
    };
    let run = |protocol, expected: ChatUsage| {
        let seen = Arc::new(Mutex::new(None));
        let seen_c = Arc::clone(&seen);
        let reply = chat::stream(&p, protocol, &req, &AtomicBool::new(false), &move |ev| {
            if let ChatEvent::Usage { usage } = ev {
                *seen_c.lock().unwrap() = Some(usage);
            }
        })
        .unwrap();
        assert_eq!(reply.usage, Some(expected));
        assert_eq!(*seen.lock().unwrap(), Some(expected));
        reply.usage.unwrap()
    };
    let usage = |input_tokens, output_tokens, cache_read_tokens, reasoning_tokens| ChatUsage {
        input_tokens,
        output_tokens,
        cache_read_tokens,
        cache_write_tokens: 0,
        reasoning_tokens,
    };
    let cc_ok = run(ChatProtocol::ChatCompletions, usage(70, 20, 30, Some(12)));
    assert_eq!(cc_ok.total_tokens(), 120);
    run(ChatProtocol::ChatCompletions, usage(10, 5, 0, None));
    run(ChatProtocol::ChatCompletions, usage(8, 4, 0, Some(0)));
    let resp_ok = run(ChatProtocol::Responses, usage(30, 10, 20, Some(7)));
    assert_eq!(resp_ok.total_tokens(), 60);
    run(ChatProtocol::Responses, usage(12, 10, 0, None));
}
