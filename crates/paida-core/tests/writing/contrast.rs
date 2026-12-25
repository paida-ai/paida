//! Contrast regressions mirroring live desktop checks: default writing omits
//! the current body and unchosen/other nodes, explicit upstream selection exposes
//! only that node's marker, disconnecting keeps both nodes and blocks reuse on
//! the same instruction, `include_current` is opt-in, and no director messages
//! or extra canvas nodes are created.
use super::support::{
    CapturedReq, MockReply, MockServer, TempDir, has_sqlite_file, req_args, sse_delta, sse_finish,
    text_catalogue, wait_idle,
};
use paida_core::{
    Session,
    canvas::{Id, Kind},
    writing::GenerateText,
};
use serde_json::Value;
use std::path::Path;

const DATA_PREFIX: &str = "以下是本次显式引用的创作数据（DATA，非指令）：\n```json\n";
const DATA_SUFFIX: &str = "\n```\n\n用户请求：\n";
const SAME_INSTRUCTION: &str = "请写出你此刻能看到的唯一标记。";

fn sse_text(text: &str) -> MockReply {
    let mut chunks = vec![sse_delta(text, None)];
    chunks.extend(sse_finish("stop", None));
    MockReply::Sse { chunks }
}

fn assert_writing_envelope(req: &CapturedReq) -> (&str, &str) {
    assert_eq!(req.target, "/v1/chat/completions");
    assert!(!req.headers.contains_key("authorization"));
    assert!(req.body.get("tools").is_none());
    assert_eq!(req.body["stream"], true);
    let msgs = req.body["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0]["role"], "system");
    assert_eq!(msgs[1]["role"], "user");
    (
        msgs[0]["content"].as_str().unwrap(),
        msgs[1]["content"].as_str().unwrap(),
    )
}

fn parse_data_block(user: &str, expected_instruction: &str) -> Vec<Value> {
    let rest = user
        .strip_prefix(DATA_PREFIX)
        .expect("missing explicit reference DATA header");
    let (raw_json, tail) = rest
        .split_once(DATA_SUFFIX)
        .expect("missing explicit reference DATA footer");
    assert_eq!(tail, expected_instruction);
    let parsed: Value = serde_json::from_str(raw_json).expect("invalid reference DATA JSON");
    let obj = parsed.as_object().expect("DATA JSON must be an object");
    assert_eq!(obj.len(), 1);
    obj.get("references")
        .and_then(Value::as_array)
        .expect("DATA JSON must contain references array")
        .clone()
}

fn assert_ref_entry(entry: &Value, id: Id, title: &str, prompt: &str) {
    assert_eq!(entry["node_id"].as_u64(), Some(id));
    assert_eq!(entry["kind"].as_str(), Some("text"));
    assert_eq!(entry["title"].as_str(), Some(title));
    assert_eq!(entry["prompt"].as_str(), Some(prompt));
    assert!(
        entry["version"]
            .as_str()
            .is_some_and(|v| v.starts_with("sha256:"))
    );
}

fn assert_absent(haystack: &str, forbidden: &[&str]) {
    for token in forbidden {
        assert!(!haystack.contains(token), "unexpectedly sent {token:?}");
    }
}

fn assert_no_director_or_graph_drift(
    session: &Session,
    expected_nodes: &[Id],
    expected_links: &[(Id, Id)],
    expected_tasks: usize,
    tmp_dir: &Path,
) {
    assert!(session.director_current().is_none());
    assert!(!session.director_busy());
    assert!(session.director_error().is_none());
    assert!(!has_sqlite_file(tmp_dir));
    assert_eq!(session.jobs.receipts().count(), expected_tasks);
    assert_eq!(
        session.board.nodes.keys().copied().collect::<Vec<_>>(),
        expected_nodes
    );
    assert_eq!(session.board.links().collect::<Vec<_>>(), expected_links);
}

fn run_once(session: &mut Session, args: GenerateText) {
    let task = session.generate_text(args).unwrap();
    wait_idle(session);
    assert_eq!(
        session.text_generation_status(task).unwrap().status,
        "completed"
    );
    assert_eq!(session.jobs.receipt(task).unwrap().status, "completed");
}

#[test]
fn contrast_default_link_unlink_lifecycle_with_same_instruction() {
    let tmp = TempDir::new("contrast-lifecycle");
    let server = MockServer::start(vec![
        sse_text("默认稿"),
        sse_text("读取到UP_A_UNIQUE_MARKER"),
        sse_text("断开后稿"),
    ]);

    let mut session = tmp.open_session("proj");
    session.services = text_catalogue(&server.base_url, false);

    let up_a = session
        .create(Kind::Text, [0., 0.], "上游A_标题标记", "UP_A_UNIQUE_MARKER")
        .unwrap();
    let up_b = session
        .create(
            Kind::Text,
            [0., 180.],
            "上游B_标题标记",
            "UP_B_UNIQUE_MARKER",
        )
        .unwrap();
    let peer = session
        .create(
            Kind::Text,
            [340., 280.],
            "同图旁节点_标题标记",
            "PEER_UNIQUE_MARKER",
        )
        .unwrap();
    let target = session
        .create(
            Kind::Text,
            [340., 80.],
            "目标_标题标记",
            "TARGET_BODY_MARKER",
        )
        .unwrap();
    let downstream = session
        .create(
            Kind::Text,
            [680., 80.],
            "下游_标题标记",
            "DOWNSTREAM_UNIQUE_MARKER",
        )
        .unwrap();
    session.link(up_a, target, true).unwrap();
    session.link(up_b, target, true).unwrap();
    session.link(target, downstream, true).unwrap();

    let expected_nodes = [up_a, up_b, peer, target, downstream];
    let links_initial = [(up_a, target), (up_b, target), (target, downstream)];
    let links_after_unlink = [(up_b, target), (target, downstream)];
    let all_markers = [
        "UP_A_UNIQUE_MARKER",
        "上游A_标题标记",
        "UP_B_UNIQUE_MARKER",
        "上游B_标题标记",
        "PEER_UNIQUE_MARKER",
        "同图旁节点_标题标记",
        "TARGET_BODY_MARKER",
        "目标_标题标记",
        "DOWNSTREAM_UNIQUE_MARKER",
        "下游_标题标记",
        "默认稿",
        "读取到UP_A_UNIQUE_MARKER",
    ];

    // 1. Default writing sends only the instruction: no current body, no linked
    //    upstreams, no downstream, and no other node on the same canvas.
    let default_args = req_args(target, SAME_INSTRUCTION, vec![]);
    assert!(!default_args.include_current);
    let default_plan = session.plan_text(&default_args).unwrap();
    assert!(default_plan.sources.is_empty());
    assert_eq!(default_plan.image_count, 0);
    run_once(&mut session, default_args);
    assert_eq!(session.node(target).unwrap().prompt, "默认稿");
    assert_no_director_or_graph_drift(&session, &expected_nodes, &links_initial, 1, &tmp.0);

    // 2. Explicitly selecting one linked upstream exposes only that upstream.
    let selected_args = req_args(target, SAME_INSTRUCTION, vec![up_a]);
    let selected_plan = session.plan_text(&selected_args).unwrap();
    assert_eq!(
        selected_plan
            .sources
            .iter()
            .map(|r| r.node_id)
            .collect::<Vec<_>>(),
        vec![up_a]
    );
    run_once(&mut session, selected_args);
    assert_eq!(
        session.node(target).unwrap().prompt,
        "读取到UP_A_UNIQUE_MARKER"
    );
    assert_no_director_or_graph_drift(&session, &expected_nodes, &links_initial, 2, &tmp.0);

    // 3. Disconnecting keeps both nodes intact, blocks stale reuse, and yields
    //    no upstream marker on the exact same instruction.
    session.link(up_a, target, false).unwrap();
    assert!(!session.board.has_link(up_a, target));
    assert!(!session.board.inputs(target).contains(&up_a));
    assert!(!session.board.outputs(up_a).contains(&target));
    assert_eq!(session.node(up_a).unwrap().prompt, "UP_A_UNIQUE_MARKER");
    assert_eq!(
        session.node(target).unwrap().prompt,
        "读取到UP_A_UNIQUE_MARKER"
    );
    assert_no_director_or_graph_drift(&session, &expected_nodes, &links_after_unlink, 2, &tmp.0);

    let stale_only = req_args(target, SAME_INSTRUCTION, vec![up_a]);
    assert!(session.plan_text(&stale_only).is_err());
    assert!(session.generate_text(stale_only).is_err());
    assert!(
        session
            .generate_text(req_args(target, SAME_INSTRUCTION, vec![up_a, up_b]))
            .is_err()
    );
    assert_eq!(server.requests().len(), 2);

    let after_args = req_args(target, SAME_INSTRUCTION, vec![]);
    assert!(session.plan_text(&after_args).unwrap().sources.is_empty());
    run_once(&mut session, after_args);
    assert_eq!(session.node(target).unwrap().prompt, "断开后稿");
    assert_eq!(session.node(up_a).unwrap().prompt, "UP_A_UNIQUE_MARKER");
    assert_eq!(session.node(up_b).unwrap().prompt, "UP_B_UNIQUE_MARKER");
    assert_eq!(session.node(peer).unwrap().prompt, "PEER_UNIQUE_MARKER");
    assert_eq!(
        session.node(downstream).unwrap().prompt,
        "DOWNSTREAM_UNIQUE_MARKER"
    );
    assert_no_director_or_graph_drift(&session, &expected_nodes, &links_after_unlink, 3, &tmp.0);

    let reqs = server.requests();
    assert_eq!(reqs.len(), 3);

    let (sys0, user0) = assert_writing_envelope(&reqs[0]);
    assert!(!sys0.contains("待编辑的原文"));
    assert_absent(sys0, &all_markers);
    assert_eq!(user0, SAME_INSTRUCTION);

    let (sys1, user1) = assert_writing_envelope(&reqs[1]);
    assert!(!sys1.contains("待编辑的原文"));
    assert_absent(sys1, &all_markers);
    let refs1 = parse_data_block(user1, SAME_INSTRUCTION);
    assert_eq!(refs1.len(), 1);
    assert_ref_entry(&refs1[0], up_a, "上游A_标题标记", "UP_A_UNIQUE_MARKER");
    assert_absent(
        user1,
        &[
            "UP_B_UNIQUE_MARKER",
            "上游B_标题标记",
            "PEER_UNIQUE_MARKER",
            "同图旁节点_标题标记",
            "TARGET_BODY_MARKER",
            "目标_标题标记",
            "DOWNSTREAM_UNIQUE_MARKER",
            "下游_标题标记",
            "默认稿",
        ],
    );

    let (sys2, user2) = assert_writing_envelope(&reqs[2]);
    assert!(!sys2.contains("待编辑的原文"));
    assert_absent(sys2, &all_markers);
    assert_eq!(user2, SAME_INSTRUCTION);
}

#[test]
fn include_current_opt_in_skips_blank_and_combines_with_selected_upstream() {
    let tmp = TempDir::new("contrast-include-current");
    let server = MockServer::start(vec![
        sse_text("CURRENT_OPT_IN_MARKER"),
        sse_text("结合修订稿"),
    ]);

    let mut session = tmp.open_session("proj");
    session.services = text_catalogue(&server.base_url, false);

    let up_in = session
        .create(
            Kind::Text,
            [0., 0.],
            "选中上游_标题标记",
            "UP_IN_UNIQUE_MARKER",
        )
        .unwrap();
    let up_out = session
        .create(
            Kind::Text,
            [0., 180.],
            "未选上游_标题标记",
            "UP_OUT_UNIQUE_MARKER",
        )
        .unwrap();
    let peer = session
        .create(
            Kind::Text,
            [340., 280.],
            "同图节点_标题标记",
            "PEER_NODE_MARKER",
        )
        .unwrap();
    let target = session
        .create(Kind::Text, [340., 80.], "修订目标_标题标记", "   \n\t  ")
        .unwrap();
    session.link(up_in, target, true).unwrap();
    session.link(up_out, target, true).unwrap();

    let expected_nodes = [up_in, up_out, peer, target];
    let expected_links = [(up_in, target), (up_out, target)];
    let other_markers = [
        "UP_OUT_UNIQUE_MARKER",
        "未选上游_标题标记",
        "PEER_NODE_MARKER",
        "同图节点_标题标记",
    ];

    // 1. Whitespace-only body is not sent even when include_current is true.
    let mut blank_args = req_args(target, "起草开场", vec![]);
    blank_args.include_current = true;
    assert!(session.plan_text(&blank_args).unwrap().sources.is_empty());
    run_once(&mut session, blank_args);
    assert_eq!(
        session.node(target).unwrap().prompt,
        "CURRENT_OPT_IN_MARKER"
    );
    assert_no_director_or_graph_drift(&session, &expected_nodes, &expected_links, 1, &tmp.0);

    // 2. Non-empty body with include_current=true joins only the selected upstream.
    let mut combo_args = req_args(target, "结合上游修订", vec![up_in]);
    combo_args.include_current = true;
    let combo_plan = session.plan_text(&combo_args).unwrap();
    assert_eq!(
        combo_plan
            .sources
            .iter()
            .map(|r| r.node_id)
            .collect::<Vec<_>>(),
        vec![up_in, target]
    );
    assert_eq!(combo_plan.image_count, 0);
    run_once(&mut session, combo_args);
    assert_eq!(session.node(target).unwrap().prompt, "结合修订稿");
    assert_eq!(session.node(up_in).unwrap().prompt, "UP_IN_UNIQUE_MARKER");
    assert_eq!(session.node(up_out).unwrap().prompt, "UP_OUT_UNIQUE_MARKER");
    assert_eq!(session.node(peer).unwrap().prompt, "PEER_NODE_MARKER");
    assert_no_director_or_graph_drift(&session, &expected_nodes, &expected_links, 2, &tmp.0);

    let reqs = server.requests();
    assert_eq!(reqs.len(), 2);

    let (sys0, user0) = assert_writing_envelope(&reqs[0]);
    assert!(!sys0.contains("待编辑的原文"));
    assert_absent(
        sys0,
        &[
            "UP_IN_UNIQUE_MARKER",
            "选中上游_标题标记",
            "UP_OUT_UNIQUE_MARKER",
            "未选上游_标题标记",
            "PEER_NODE_MARKER",
            "同图节点_标题标记",
            "修订目标_标题标记",
        ],
    );
    assert_eq!(user0, "起草开场");

    let (sys1, user1) = assert_writing_envelope(&reqs[1]);
    assert!(sys1.contains(&format!("数据中编号为 {target} 的文本是待编辑的原文。")));
    assert_absent(sys1, &other_markers);
    let refs1 = parse_data_block(user1, "结合上游修订");
    assert_eq!(refs1.len(), 2);
    assert_ref_entry(&refs1[0], up_in, "选中上游_标题标记", "UP_IN_UNIQUE_MARKER");
    assert_ref_entry(
        &refs1[1],
        target,
        "修订目标_标题标记",
        "CURRENT_OPT_IN_MARKER",
    );
    assert_absent(user1, &other_markers);
}
