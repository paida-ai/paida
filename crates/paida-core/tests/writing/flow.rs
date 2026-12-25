//! Normal streaming flow, usage/status privacy, upstream reference scoping,
//! target-node binding across selection and moves, and undo/redo ordering.
use super::support::{
    Gate, MockReply, MockServer, TempDir, has_sqlite_file, req_args, sse_complete, sse_delta,
    sse_finish, text_catalogue, wait_idle, wait_preview,
};
use paida_core::{Session, canvas::Kind, generation::chat::ChatUsage};
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[test]
fn pre_dispatch_guards_and_upstream_reference_scoping() {
    let tmp = TempDir::new("guards-scope");
    let gate = Gate::new();
    let mut rest = vec![sse_delta("落幕\n", None)];
    if let Some(pos) = rest[0].windows(3).position(|w| w == "落".as_bytes()) {
        let tail = rest[0].split_off(pos + 1);
        rest.insert(1, tail);
    }
    rest.extend(sse_finish(
        "stop",
        Some(json!({
            "prompt_tokens": 120,
            "completion_tokens": 35,
            "prompt_tokens_details": {"cached_tokens": 20},
            "completion_tokens_details": {"reasoning_tokens": 7}
        })),
    ));
    let server = MockServer::start(vec![
        MockReply::GatedSse {
            first: vec![sse_delta("  雨夜", Some("writer-resp-v2"))],
            gate: Arc::clone(&gate),
            rest,
        },
        MockReply::Sse {
            chunks: sse_complete(&["修订稿"], "writer-resp-v2", None),
        },
    ]);

    let mut unopened = Session::default();
    assert!(unopened.plan_text(&req_args(1, "写一句", vec![])).is_err());
    assert!(
        unopened
            .generate_text(req_args(1, "写一句", vec![]))
            .is_err()
    );

    let mut session = tmp.open_session("proj");
    session.services = text_catalogue(&server.base_url, false);
    let wakes = Arc::new(AtomicUsize::new(0));
    let wakes_bg = Arc::clone(&wakes);
    session.wake = Some(Arc::new(move || {
        wakes_bg.fetch_add(1, Ordering::Relaxed);
    }));

    let up_in = session
        .create(Kind::Text, [0., 0.], "采纳上游", "INCLUDED_UPSTREAM_MARKER")
        .unwrap();
    let up_out = session
        .create(
            Kind::Text,
            [0., 180.],
            "未选上游",
            "OMITTED_UPSTREAM_MARKER",
        )
        .unwrap();
    let target = session
        .create(Kind::Text, [340., 80.], "目标", "ORIGINAL_TARGET_MARKER")
        .unwrap();
    let unrelated = session
        .create(Kind::Text, [340., 300.], "无关", "UNCONNECTED_MARKER")
        .unwrap();
    let downstream = session
        .create(Kind::Text, [680., 80.], "下游", "DOWNSTREAM_MARKER")
        .unwrap();
    let image = session
        .create(Kind::Image, [680., 300.], "图片", "IMG")
        .unwrap();
    session.link(up_in, target, true).unwrap();
    session.link(up_out, target, true).unwrap();
    session.link(target, downstream, true).unwrap();

    // Pre-dispatch checks never touch the network.
    let mut unconfirmed = req_args(target, "SECRET_INSTRUCTION_TEXT", vec![up_in]);
    unconfirmed.confirm = false;
    let plan = session.plan_text(&unconfirmed).unwrap();
    assert_eq!(plan.canvas_id, 0);
    assert_eq!(plan.node_id, target);
    assert_eq!(plan.service, "svc-text");
    assert_eq!(plan.model, "writer-v1");
    assert_eq!(
        plan.sources.iter().map(|r| r.node_id).collect::<Vec<_>>(),
        vec![up_in]
    );
    assert_eq!(plan.image_count, 0);
    assert!(session.generate_text(unconfirmed).is_err());

    let mut want_images = req_args(target, "看图", vec![up_in]);
    want_images.include_images = true;
    for bad in [
        req_args(image, "写", vec![]),
        req_args(target, "   ", vec![]),
        req_args(target, "自引用", vec![target]),
        req_args(target, "无关", vec![unrelated]),
        req_args(target, "下游", vec![downstream]),
        req_args(target, "缺失", vec![999_999]),
        req_args(target, "重复", vec![up_in, up_in]),
        want_images,
    ] {
        assert!(session.generate_text(bad).is_err());
    }
    assert!(server.requests().is_empty());

    // Stream normal SSE chunks with explicit upstream reference scoping.
    let task = session
        .generate_text(req_args(target, "SECRET_INSTRUCTION_TEXT", vec![up_in]))
        .unwrap();
    assert_eq!(session.jobs.text_task(target), Some(task));
    assert!(session.director_current().is_none());
    assert!(!session.director_busy());
    wait_preview(&mut session, target, "雨夜");
    assert_eq!(
        session.node(target).unwrap().prompt,
        "ORIGINAL_TARGET_MARKER"
    );
    gate.release();
    wait_idle(&mut session);

    assert_eq!(session.node(target).unwrap().prompt, "雨夜落幕");
    assert_eq!(session.jobs.text_task(target), None);
    assert_eq!(session.jobs.text_preview(target), None);
    assert!(wakes.load(Ordering::Relaxed) >= 2);
    assert!(session.director_current().is_none());
    assert!(!session.director_busy());
    assert!(session.director_error().is_none());
    assert!(!has_sqlite_file(&tmp.0));

    let status = session.text_generation_status(task).unwrap();
    assert_eq!(status.task_id, task);
    assert_eq!(status.node_id, target);
    assert_eq!(status.canvas_id, 0);
    assert_eq!(status.status, "completed");
    assert_eq!(status.model, "writer-v1");
    assert_eq!(status.reasoning_level, None);
    assert_eq!(status.response_model.as_deref(), Some("writer-resp-v2"));
    assert_eq!(
        status.usage,
        Some(ChatUsage {
            input_tokens: 100,
            output_tokens: 35,
            cache_read_tokens: 20,
            cache_write_tokens: 0,
            reasoning_tokens: Some(7),
        })
    );
    assert!(status.first_text_ms.is_some());
    let status_json = serde_json::to_string(&status).unwrap();
    for secret in [
        "SECRET_INSTRUCTION_TEXT",
        "INCLUDED_UPSTREAM_MARKER",
        "ORIGINAL_TARGET_MARKER",
        "雨夜",
        "落幕",
        server.base_url.as_str(),
    ] {
        assert!(!status_json.contains(secret), "status leaked {secret}");
    }
    let receipt = session.jobs.receipt(task).unwrap();
    assert_eq!(receipt.status, "completed");
    assert_eq!(receipt.kind, Some("text"));
    assert_eq!(receipt.service_id.as_deref(), Some("svc-text"));
    assert_eq!(receipt.model_id.as_deref(), Some("writer-v1"));
    assert_eq!(receipt.percent, Some(100));

    // Explicit opt-in with include_current includes the target body as data.
    let mut with_current = req_args(target, "精简", vec![]);
    with_current.include_current = true;
    let task2 = session.generate_text(with_current).unwrap();
    wait_idle(&mut session);
    assert_eq!(
        session.text_generation_status(task2).unwrap().status,
        "completed"
    );
    assert_eq!(session.node(target).unwrap().prompt, "修订稿");

    let reqs = server.requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].target, "/v1/chat/completions");
    assert!(!reqs[0].headers.contains_key("authorization"));
    assert!(reqs[0].body.get("tools").is_none());
    assert_eq!(reqs[0].body["stream"], true);
    assert_eq!(reqs[0].body["stream_options"]["include_usage"], true);

    let msgs0 = reqs[0].body["messages"].as_array().unwrap();
    assert_eq!(msgs0.len(), 2);
    assert_eq!(msgs0[0]["role"], "system");
    assert_eq!(msgs0[1]["role"], "user");
    let sys0 = msgs0[0]["content"].as_str().unwrap();
    assert!(sys0.contains("禁止调用工具"));
    assert!(!sys0.contains("待编辑的原文"));
    assert!(!sys0.contains("导演创作顾问"));
    assert!(!sys0.contains("draft_nodes"));
    assert!(!sys0.contains("revise_prompt"));
    let user0 = msgs0[1]["content"].as_str().unwrap();
    assert!(user0.contains("INCLUDED_UPSTREAM_MARKER"));
    assert!(user0.contains("SECRET_INSTRUCTION_TEXT"));
    for forbidden in [
        "OMITTED_UPSTREAM_MARKER",
        "UNCONNECTED_MARKER",
        "DOWNSTREAM_MARKER",
        "ORIGINAL_TARGET_MARKER",
        "episodes/ep01",
    ] {
        assert!(!user0.contains(forbidden), "payload leaked {forbidden}");
    }
    assert!(!user0.contains(session.root.to_str().unwrap()));

    let msgs1 = reqs[1].body["messages"].as_array().unwrap();
    assert_eq!(msgs1.len(), 2);
    assert!(
        msgs1[0]["content"]
            .as_str()
            .unwrap()
            .contains(&format!("数据中编号为 {target} 的文本是待编辑的原文。"))
    );
    assert!(msgs1[1]["content"].as_str().unwrap().contains("雨夜落幕"));
}

#[test]
fn lands_on_origin_node_survives_move_and_supports_undo_redo() {
    let tmp = TempDir::new("target-move-undo");
    let gate = Gate::new();
    let server = MockServer::start(vec![MockReply::GatedSse {
        first: vec![sse_delta("草稿开头", Some("writer-v1"))],
        gate: Arc::clone(&gate),
        rest: {
            let mut r = vec![sse_delta("定稿", None)];
            r.extend(sse_finish("stop", None));
            r
        },
    }]);

    let mut session = tmp.open_session("proj");
    session.services = text_catalogue(&server.base_url, false);
    let target = session
        .create(Kind::Text, [10., 20.], "原文本", "原稿")
        .unwrap();
    let other = session
        .create(Kind::Text, [400., 20.], "其他", "其他节点")
        .unwrap();

    session
        .generate_text(req_args(target, "续写", vec![]))
        .unwrap();
    wait_preview(&mut session, target, "草稿开头");

    // Change selection, move the target node, and edit an unrelated node mid-flight.
    session.selected = vec![other];
    session.move_nodes(&[target], [150., 90.]).unwrap();
    session
        .edit_text(other, None, Some("改过的其他节点".into()))
        .unwrap();

    gate.release();
    wait_idle(&mut session);

    assert_eq!(session.selected, vec![other]);
    assert_eq!(session.node(target).unwrap().pos, [160., 110.]);
    assert_eq!(session.node(target).unwrap().prompt, "草稿开头定稿");
    assert_eq!(session.node(other).unwrap().prompt, "改过的其他节点");

    // Undo / redo order: generated text -> unrelated edit -> move.
    assert!(session.undo());
    assert_eq!(session.node(target).unwrap().prompt, "原稿");
    assert_eq!(session.node(target).unwrap().pos, [160., 110.]);
    assert_eq!(session.node(other).unwrap().prompt, "改过的其他节点");

    assert!(session.undo());
    assert_eq!(session.node(other).unwrap().prompt, "其他节点");
    assert!(session.undo());
    assert_eq!(session.node(target).unwrap().pos, [10., 20.]);

    assert!(session.redo());
    assert_eq!(session.node(target).unwrap().pos, [160., 110.]);
    assert!(session.redo());
    assert_eq!(session.node(other).unwrap().prompt, "改过的其他节点");
    assert!(session.redo());
    assert_eq!(session.node(target).unwrap().prompt, "草稿开头定稿");
}
