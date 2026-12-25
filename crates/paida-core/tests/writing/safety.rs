//! Safety regressions: in-flight drift rejection, cancel/late-chunk races,
//! incomplete/refusal/blank/tool-call/server failures, and cross-canvas reopen isolation.
use super::support::{
    Gate, MockReply, MockServer, TempDir, req_args, sse_complete, sse_data, sse_delta, sse_finish,
    text_catalogue, wait_idle, wait_preview,
};
use paida_core::{
    Session,
    canvas::{Kind, ProjectKind},
    generation::chat::ChatUsage,
};
use serde_json::json;
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[test]
fn in_flight_manual_edit_and_referenced_input_changes_never_overwrite() {
    let tmp = TempDir::new("drift");
    let g_body = Gate::new();
    let g_unlink = Gate::new();
    let g_edit_ref = Gate::new();
    let g_reconnect = Gate::new();
    let gated = |gate: &Arc<Gate>| MockReply::GatedSse {
        first: vec![sse_delta("新稿", Some("writer-v1"))],
        gate: Arc::clone(gate),
        rest: sse_finish("stop", None),
    };
    let server = MockServer::start(vec![
        gated(&g_body),
        gated(&g_unlink),
        gated(&g_edit_ref),
        gated(&g_reconnect),
    ]);

    let mut session = tmp.open_session("proj");
    session.services = text_catalogue(&server.base_url, false);
    let up_a = session
        .create(Kind::Text, [0., 0.], "参考A", "参考内容A")
        .unwrap();
    let up_b = session
        .create(Kind::Text, [0., 200.], "参考B", "参考内容B")
        .unwrap();
    let target = session
        .create(Kind::Text, [360., 80.], "目标", "初始正文")
        .unwrap();
    session.link(up_a, target, true).unwrap();

    // 1. Manual edit to target body during generation blocks write-back.
    let t1 = session
        .generate_text(req_args(target, "改写", vec![up_a]))
        .unwrap();
    wait_preview(&mut session, target, "新稿");
    session
        .edit_text(target, None, Some("手动修改的正文".into()))
        .unwrap();
    let rev_after_manual = session.revision;
    g_body.release();
    wait_idle(&mut session);
    assert_eq!(session.node(target).unwrap().prompt, "手动修改的正文");
    assert_eq!(session.text_generation_status(t1).unwrap().status, "failed");
    assert_eq!(session.revision, rev_after_manual);
    assert!(session.undo());
    assert_eq!(session.node(target).unwrap().prompt, "初始正文");

    // 2. Disconnecting referenced upstream during generation blocks write-back.
    let t2 = session
        .generate_text(req_args(target, "改写", vec![up_a]))
        .unwrap();
    wait_preview(&mut session, target, "新稿");
    session.link(up_a, target, false).unwrap();
    let rev_after_unlink = session.revision;
    g_unlink.release();
    wait_idle(&mut session);
    assert_eq!(session.node(target).unwrap().prompt, "初始正文");
    assert_eq!(session.text_generation_status(t2).unwrap().status, "failed");
    assert_eq!(session.revision, rev_after_unlink);
    session.link(up_a, target, true).unwrap();

    // 3. Editing referenced upstream content during generation blocks write-back.
    let t3 = session
        .generate_text(req_args(target, "改写", vec![up_a]))
        .unwrap();
    wait_preview(&mut session, target, "新稿");
    session
        .edit_text(up_a, None, Some("被改写的参考A".into()))
        .unwrap();
    let rev_after_ref_edit = session.revision;
    g_edit_ref.release();
    wait_idle(&mut session);
    assert_eq!(session.node(target).unwrap().prompt, "初始正文");
    assert_eq!(session.text_generation_status(t3).unwrap().status, "failed");
    assert_eq!(session.revision, rev_after_ref_edit);

    // 4. Reconnecting referenced upstream to another node blocks write-back.
    let t4 = session
        .generate_text(req_args(target, "改写", vec![up_a]))
        .unwrap();
    wait_preview(&mut session, target, "新稿");
    session.reconnect(up_a, target, up_b, target).unwrap();
    let rev_after_reconnect = session.revision;
    g_reconnect.release();
    wait_idle(&mut session);
    assert_eq!(session.node(target).unwrap().prompt, "初始正文");
    assert_eq!(session.text_generation_status(t4).unwrap().status, "failed");
    assert_eq!(session.revision, rev_after_reconnect);
}

#[test]
fn cancel_and_late_chunks_race_never_write_back() {
    let tmp = TempDir::new("cancel-race");
    let gate = Gate::new();
    let server = MockServer::start(vec![
        MockReply::GatedSse {
            first: vec![sse_delta("开头", Some("writer-v1"))],
            gate: Arc::clone(&gate),
            rest: {
                let mut r = vec![sse_delta("迟到片段", None)];
                r.extend(sse_finish(
                    "stop",
                    Some(json!({"prompt_tokens": 12, "completion_tokens": 6})),
                ));
                r
            },
        },
        MockReply::Sse {
            chunks: sse_complete(
                &["已完成但已取消"],
                "writer-v1",
                Some(json!({"prompt_tokens": 9, "completion_tokens": 5})),
            ),
        },
    ]);

    let mut session = tmp.open_session("proj");
    session.services = text_catalogue(&server.base_url, false);
    let target = session
        .create(Kind::Text, [0., 0.], "稿件", "保留的原文")
        .unwrap();
    let rev0 = session.revision;

    // A. Cancel mid-stream, then push late SSE chunks + finish_reason: stop + [DONE].
    let t1 = session
        .generate_text(req_args(target, "续写", vec![]))
        .unwrap();
    assert!(
        session
            .generate_text(req_args(target, "重复提交", vec![]))
            .is_err()
    );
    wait_preview(&mut session, target, "开头");
    assert!(session.jobs.cancel(t1));
    assert_eq!(
        session.text_generation_status(t1).unwrap().status,
        "stopping"
    );
    gate.release();
    wait_idle(&mut session);

    let s1 = session.text_generation_status(t1).unwrap();
    assert_eq!(s1.status, "cancelled");
    assert_eq!(s1.usage, None);
    assert_eq!(session.jobs.receipt(t1).unwrap().status, "cancelled");
    assert_eq!(session.jobs.text_task(target), None);
    assert_eq!(session.jobs.text_preview(target), None);
    assert_eq!(session.node(target).unwrap().prompt, "保留的原文");
    assert_eq!(session.revision, rev0);
    assert!(!session.jobs.cancel(t1));

    // B. Worker finishes and enqueues Done before cancel() runs, then collect_media().
    let wakes = Arc::new(AtomicUsize::new(0));
    let wakes_bg = Arc::clone(&wakes);
    session.wake = Some(Arc::new(move || {
        wakes_bg.fetch_add(1, Ordering::AcqRel);
    }));
    let t2 = session
        .generate_text(req_args(target, "竞态续写", vec![]))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while wakes.load(Ordering::Acquire) < 2 {
        assert!(
            Instant::now() < deadline,
            "worker did not enqueue completion"
        );
        thread::sleep(Duration::from_millis(2));
    }
    assert!(session.jobs.cancel(t2));
    session.collect_media();

    let s2 = session.text_generation_status(t2).unwrap();
    assert_eq!(s2.status, "cancelled");
    assert_eq!(s2.usage, None);
    assert_eq!(session.jobs.receipt(t2).unwrap().status, "cancelled");
    assert_eq!(session.node(target).unwrap().prompt, "保留的原文");
    assert_eq!(session.revision, rev0);

    // Only the initial node creation should sit on the undo stack.
    assert!(session.undo());
    assert!(session.board.get(target).is_none());
}

#[test]
fn incomplete_refusal_blank_tool_call_and_server_failures_preserve_original() {
    let tmp = TempDir::new("failures");
    let raw_500 = "SECRET_RAW_500 http://internal.invalid/secret";
    let raw_401 = "SECRET_RAW_401_TOKEN";
    let tool_delta = |id: &str, args: &str| {
        sse_data(json!({
            "choices": [{
                "index": 0,
                "delta": {
                    "tool_calls": [{
                        "index": 0,
                        "id": id,
                        "type": "function",
                        "function": {"name": "revise_prompt", "arguments": args}
                    }]
                }
            }]
        }))
    };
    let mut len_chunks = vec![sse_delta("被截断", Some("https://evil.example/m"))];
    len_chunks.extend(sse_finish(
        "length",
        Some(json!({"prompt_tokens": 10, "completion_tokens": 8})),
    ));
    let mut refusal_chunks = vec![sse_data(json!({
        "choices": [{"index": 0, "delta": {"refusal": "不能协助"}}]
    }))];
    refusal_chunks.extend(sse_finish("stop", None));
    let mut filter_chunks = vec![sse_delta("过滤内容", None)];
    filter_chunks.extend(sse_finish("content_filter", None));
    let mut tool_stop_chunks = vec![tool_delta("call_1", r#"{"node_id":1}"#)];
    tool_stop_chunks.extend(sse_finish("tool_calls", None));
    let mut tool_disguised = vec![tool_delta("call_2", r#"{"node_id":1}"#)];
    tool_disguised.extend(sse_finish("stop", None));
    let mut tool_bad_args = vec![tool_delta("call_3", "{broken-json")];
    tool_bad_args.extend(sse_finish("stop", None));

    let cases = [
        ("length", MockReply::Sse { chunks: len_chunks }),
        (
            "refusal",
            MockReply::Sse {
                chunks: refusal_chunks,
            },
        ),
        (
            "content_filter",
            MockReply::Sse {
                chunks: filter_chunks,
            },
        ),
        (
            "blank",
            MockReply::Sse {
                chunks: sse_complete(&["   \n\t  "], "writer-v1", None),
            },
        ),
        (
            "tool_calls",
            MockReply::Sse {
                chunks: tool_stop_chunks,
            },
        ),
        (
            "tool_on_stop",
            MockReply::Sse {
                chunks: tool_disguised,
            },
        ),
        (
            "dropped_tool",
            MockReply::Sse {
                chunks: tool_bad_args,
            },
        ),
        (
            "truncated_sse",
            MockReply::Sse {
                chunks: vec![sse_delta("半截正文", None)],
            },
        ),
        (
            "http_500",
            MockReply::Status {
                code: 500,
                body: format!(r#"{{"error":"{raw_500}"}}"#),
            },
        ),
        (
            "http_401",
            MockReply::Status {
                code: 401,
                body: format!(r#"{{"error":"{raw_401}"}}"#),
            },
        ),
    ];
    let expected_count = cases.len();
    let labels: Vec<&str> = cases.iter().map(|(l, _)| *l).collect();
    let replies: Vec<MockReply> = cases.into_iter().map(|(_, r)| r).collect();
    let server = MockServer::start(replies);

    let mut session = tmp.open_session("proj");
    session.services = text_catalogue(&server.base_url, false);
    let target = session
        .create(Kind::Text, [0., 0.], "原卡", "原始文本")
        .unwrap();
    let rev0 = session.revision;

    for label in labels {
        let task = session
            .generate_text(req_args(target, "改写", vec![]))
            .unwrap();
        wait_idle(&mut session);

        let status = session.text_generation_status(task).unwrap();
        let receipt = session.jobs.receipt(task).unwrap();
        assert_eq!(status.status, "failed", "case {label}");
        assert_eq!(receipt.status, "failed", "case {label}");
        assert_eq!(session.jobs.text_task(target), None, "case {label}");
        assert_eq!(
            session.node(target).unwrap().prompt,
            "原始文本",
            "case {label}"
        );
        assert_eq!(session.revision, rev0, "case {label}");
        assert!(!receipt.message.contains(raw_500), "case {label}");
        assert!(
            !receipt.message.contains("internal.invalid"),
            "case {label}"
        );
        assert!(!receipt.message.contains(raw_401), "case {label}");

        if label == "length" {
            assert_eq!(status.response_model, None);
            assert_eq!(
                status.usage,
                Some(ChatUsage {
                    input_tokens: 10,
                    output_tokens: 8,
                    cache_read_tokens: 0,
                    cache_write_tokens: 0,
                    reasoning_tokens: None,
                })
            );
        } else if label == "http_401" {
            assert_eq!(
                receipt.message,
                "文本服务拒绝访问，请检查模型授权。已保留原文"
            );
        }
    }
    assert_eq!(server.requests().len(), expected_count);
}

#[test]
fn cross_canvas_same_node_id_and_reopen_isolation() {
    let tmp = TempDir::new("cross-canvas");

    // A. Two independent projects both using node id 1 concurrently.
    let gate_a = Gate::new();
    let gate_b = Gate::new();
    let srv_a = MockServer::start(vec![MockReply::GatedSse {
        first: vec![sse_delta("A新", Some("writer-v1"))],
        gate: Arc::clone(&gate_a),
        rest: {
            let mut r = vec![sse_delta("稿", None)];
            r.extend(sse_finish("stop", None));
            r
        },
    }]);
    let srv_b = MockServer::start(vec![MockReply::GatedSse {
        first: vec![sse_delta("B新", Some("writer-v1"))],
        gate: Arc::clone(&gate_b),
        rest: {
            let mut r = vec![sse_delta("稿", None)];
            r.extend(sse_finish("stop", None));
            r
        },
    }]);

    let mut sa = tmp.open_session("proj-a");
    let mut sb = tmp.open_session("proj-b");
    let root_a = sa.root.clone();
    let root_b = sb.root.clone();
    sa.services = text_catalogue(&srv_a.base_url, false);
    sb.services = text_catalogue(&srv_b.base_url, false);
    let id_a = sa.create(Kind::Text, [0., 0.], "卡A", "A初稿").unwrap();
    let id_b = sb.create(Kind::Text, [0., 0.], "卡B", "B初稿").unwrap();
    assert_eq!(id_a, 1);
    assert_eq!(id_b, 1);

    let ta = sa.generate_text(req_args(id_a, "写A", vec![])).unwrap();
    let tb = sb.generate_text(req_args(id_b, "写B", vec![])).unwrap();
    wait_preview(&mut sa, id_a, "A新");
    wait_preview(&mut sb, id_b, "B新");
    assert!(sa.text_generation_status(tb).is_err());
    assert!(sb.text_generation_status(ta).is_err());

    gate_a.release();
    gate_b.release();
    wait_idle(&mut sa);
    wait_idle(&mut sb);
    assert_eq!(sa.node(1).unwrap().prompt, "A新稿");
    assert_eq!(sb.node(1).unwrap().prompt, "B新稿");
    drop(sa);
    drop(sb);

    let reopened_a = Session::open(root_a).unwrap();
    let reopened_b = Session::open(root_b).unwrap();
    assert_eq!(reopened_a.node(1).unwrap().prompt, "A新稿");
    assert_eq!(reopened_b.node(1).unwrap().prompt, "B新稿");
    assert_eq!(reopened_a.jobs.text_task(1), None);
    assert!(reopened_a.text_generation_status(ta).is_err());
    assert!(reopened_a.jobs.receipts().next().is_none());
    drop(reopened_a);
    drop(reopened_b);

    // B. Multi-canvas Drama project: result returns to origin canvas; drop mid-stream keeps disk clean.
    let gate_c = Gate::new();
    let gate_drop = Gate::new();
    let srv_c = MockServer::start(vec![
        MockReply::GatedSse {
            first: vec![sse_delta("跨页", Some("writer-v1"))],
            gate: Arc::clone(&gate_c),
            rest: {
                let mut r = vec![sse_delta("正文", None)];
                r.extend(sse_finish("stop", None));
                r
            },
        },
        MockReply::GatedSse {
            first: vec![sse_delta("掉线前片段", Some("writer-v1"))],
            gate: Arc::clone(&gate_drop),
            rest: sse_finish("stop", None),
        },
    ]);

    let mut drama = Session::create_project(&tmp.0, ProjectKind::Drama).unwrap();
    let drama_root = drama.root.clone();
    drama.services = text_catalogue(&srv_c.base_url, false);
    let n0 = drama.create(Kind::Text, [0., 0.], "主卡", "主稿").unwrap();
    let page1 = drama.create_canvas("分镜").unwrap();
    let n1 = drama
        .create(Kind::Text, [20., 20.], "副卡", "分镜选中")
        .unwrap();
    drama.switch_canvas(0).unwrap();

    let tc = drama.generate_text(req_args(n0, "续写", vec![])).unwrap();
    wait_preview(&mut drama, n0, "跨页");
    drama.switch_canvas(page1).unwrap();
    drama.selected = vec![n1];
    assert!(drama.delete_canvas(0, "主画布").is_err());

    gate_c.release();
    wait_idle(&mut drama);
    assert_eq!(drama.board.active_canvas_id(), page1);
    assert_eq!(drama.selected, vec![n1]);
    assert_eq!(drama.node(n1).unwrap().prompt, "分镜选中");
    assert_eq!(drama.text_generation_status(tc).unwrap().canvas_id, 0);

    drama.switch_canvas(0).unwrap();
    assert_eq!(drama.node(n0).unwrap().prompt, "跨页正文");
    assert!(drama.undo());
    assert_eq!(drama.node(n0).unwrap().prompt, "主稿");
    assert!(drama.redo());
    assert_eq!(drama.node(n0).unwrap().prompt, "跨页正文");

    drama.generate_text(req_args(n0, "中断", vec![])).unwrap();
    wait_preview(&mut drama, n0, "掉线前片段");
    drop(drama);

    let resumed = Session::open(drama_root).unwrap();
    assert_eq!(resumed.node(n0).unwrap().prompt, "跨页正文");
    assert_eq!(resumed.jobs.text_task(n0), None);
    assert!(resumed.jobs.receipts().next().is_none());
}
