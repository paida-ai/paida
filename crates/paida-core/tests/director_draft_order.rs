//! Headless integration tests for deterministic, ordered, non-overlapping
//! placement of Director `draft_nodes` proposals across occupied canvases,
//! mixed sizes, multiple anchor groups, unanchored center clusters, world
//! bounds, atomic failures, camera invariance, `Session::beside` invariance,
//! and single-step undo/redo. Uses `conversations::Store` directly with zero
//! sockets, network calls, or credentials.
use paida_core::{
    Session,
    canvas::{AssetRole, Id, Kind, Node, Point, Viewport},
    conversations::{Delivery, Message, Proposal, Reference, Role, Store, Thread},
    director::preview_proposal,
    generation::sha256_hex,
    project::uid,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

const ENV_DB: &str = "PAIDA_DIALOGUE_DB";
const PAD_X: f32 = 26.;
const PAD_TOP: f32 = 52.;
const PAD_BOTTOM: f32 = 20.;
const STACK_GAP: f32 = PAD_TOP + PAD_BOTTOM;
const ANCHOR_GAP_X: f32 = 88.;
const CANVAS_LIMIT: f32 = 10_000_000.;

fn env_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

struct TestEnv {
    base: PathBuf,
    prev_db: Option<std::ffi::OsString>,
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl TestEnv {
    fn new(label: &str) -> Self {
        let guard = env_lock();
        let base = std::env::temp_dir().join(format!("paida-director-order-{label}-{}", uid()));
        fs::create_dir_all(&base).unwrap();
        let db = base.join("device").join("conversations.sqlite");
        let prev_db = std::env::var_os(ENV_DB);
        // SAFETY: serialized by `env_lock()` within this test binary process.
        unsafe {
            std::env::set_var(ENV_DB, &db);
        }
        Self {
            base,
            prev_db,
            _guard: guard,
        }
    }

    fn open_session(&self, name: &str) -> Session {
        let dir = self.base.join(name);
        fs::create_dir_all(&dir).unwrap();
        Session::open(dir).unwrap()
    }
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        // SAFETY: serialized by `env_lock()` within this test binary process.
        unsafe {
            match &self.prev_db {
                Some(v) => std::env::set_var(ENV_DB, v),
                None => std::env::remove_var(ENV_DB),
            }
        }
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn role_str(role: AssetRole) -> &'static str {
    match role {
        AssetRole::Plain => "plain",
        AssetRole::Character => "character",
        AssetRole::Scene => "scene",
        AssetRole::Prop => "prop",
        AssetRole::Script => "script",
        AssetRole::Dialogue => "dialogue",
        AssetRole::Note => "note",
        AssetRole::Storyboard => "storyboard",
    }
}

fn text_ref(session: &Session, id: Id) -> Reference {
    let node = session.board.get(id).unwrap();
    assert_eq!(node.kind, Kind::Text);
    let payload = serde_json::to_vec(&json!({
        "domain": "paida-director-ref-v1",
        "id": node.id,
        "kind": "text",
        "role": role_str(node.role()),
        "title": node.title,
        "prompt": node.prompt,
        "asset": Value::Null,
    }))
    .unwrap();
    Reference {
        node_id: id,
        title: node.title.clone(),
        kind: "text".into(),
        version: format!("sha256:{}", sha256_hex(&payload)),
    }
}

fn seed_and_approve(
    session: &mut Session,
    ref_ids: &[Id],
    call_id: &str,
    nodes_json: Value,
) -> (u64, u64, Result<Vec<Id>, String>) {
    let refs: Vec<Reference> = ref_ids.iter().map(|&id| text_ref(session, id)).collect();
    let proposal = Proposal {
        call_id: call_id.into(),
        name: "draft_nodes".into(),
        arguments: json!({ "nodes": nodes_json }),
        status: "pending".into(),
    };
    let preview = preview_proposal(&session.board, &session.root, &refs, &proposal);
    assert!(
        preview.valid,
        "unexpected invalid preview: {:?}",
        preview.issue
    );

    let mut thread = Thread::new(
        "顺序测试".into(),
        "offline-fixture".into(),
        "fixture-v1".into(),
    );
    let mut user_msg = Message::new(Role::User, "生成有序草稿".into());
    user_msg.refs = refs;
    user_msg.state = Delivery::Complete;
    let mut assistant_msg = Message::new(Role::Assistant, "提案".into());
    assistant_msg.state = Delivery::Complete;
    assistant_msg.proposals.push(proposal);
    let msg_id = assistant_msg.id;
    thread.messages.push(user_msg);
    thread.messages.push(assistant_msg);

    let store = Store::for_project(&session.root).unwrap();
    store.save(&mut thread).unwrap();
    let tid = thread.id;
    session.director_open(tid).unwrap();
    let result = session.director_decide(tid, msg_id, call_id, true);
    (tid, msg_id, result)
}

fn assert_no_footprint_overlap(nodes: &BTreeMap<Id, Node>) {
    let items: Vec<&Node> = nodes.values().collect();
    for i in 0..items.len() {
        for j in (i + 1)..items.len() {
            let a = items[i];
            let b = items[j];
            let x_overlap = a.pos[0] < b.pos[0] + b.size[0] + 2. * PAD_X
                && a.pos[0] + a.size[0] > b.pos[0] - 2. * PAD_X;
            let y_overlap = a.pos[1] < b.pos[1] + b.size[1] + STACK_GAP
                && a.pos[1] + a.size[1] > b.pos[1] - STACK_GAP;
            assert!(
                !(x_overlap && y_overlap),
                "node {} ({:?}, {:?}) overlaps clearance of node {} ({:?}, {:?})",
                a.id,
                a.pos,
                a.size,
                b.id,
                b.pos,
                b.size
            );
        }
    }
}

fn assert_ordered_stack(session: &Session, ids: &[Id]) {
    let first = session.board.get(ids[0]).unwrap();
    for pair in ids.windows(2) {
        let upper = session.board.get(pair[0]).unwrap();
        let lower = session.board.get(pair[1]).unwrap();
        assert_eq!(upper.pos[0], first.pos[0], "stack must share left edge");
        assert_eq!(lower.pos[0], first.pos[0], "stack must share left edge");
        assert!(
            upper.pos[1] < lower.pos[1],
            "expected {} above {}, got {:?} vs {:?}",
            upper.title,
            lower.title,
            upper.pos,
            lower.pos
        );
        let gap = lower.pos[1] - (upper.pos[1] + upper.size[1]);
        assert!(
            (gap - STACK_GAP).abs() < 0.5,
            "expected contiguous gap {STACK_GAP}, got {gap}"
        );
    }
}

#[test]
fn same_anchor_occupied_preserves_order_and_single_undo_redo() {
    let env = TestEnv::new("same-anchor");
    let mut session = env.open_session("proj");
    let text = Kind::Text.default_size();
    let src = session
        .create(Kind::Text, [100., 500.], "剧本·车站", "第一场")
        .unwrap();
    let x0 = 100. + text[0] + ANCHOR_GAP_X;
    let stack_h = text[1] * 3. + STACK_GAP * 2.;
    let y0 = 500. + (text[1] - stack_h) * 0.5;
    let blocker_mid = session
        .create(Kind::Image, [x0, 520.], "驶近", "占用 row 0")
        .unwrap();
    let blocker_low = session
        .create(
            Kind::Text,
            [x0, y0 + stack_h + STACK_GAP],
            "占用下方",
            "占用 row 1",
        )
        .unwrap();
    let unrelated = session
        .create(Kind::Text, [1400., 900.], "无关节点", "保持原位")
        .unwrap();
    let before_view = session.board.view;
    let before_positions: BTreeMap<Id, Point> = session
        .board
        .nodes
        .iter()
        .map(|(&id, n)| (id, n.pos))
        .collect();
    let links_before = session.board.link_count();

    let (_, _, res) = seed_and_approve(
        &mut session,
        &[src],
        "call_shots",
        json!([
            {"kind":"text","title":"镜头 1 · 远景","prompt":"雨夜车站","inputs":[src]},
            {"kind":"text","title":"镜头 2 · 侧脸","prompt":"车窗灯光","inputs":[src]},
            {"kind":"text","title":"镜头 3 · 特写","prompt":"眼神停留","inputs":[src]}
        ]),
    );
    let created = res.unwrap();
    assert_eq!(created.len(), 3);
    assert!(created[0] < created[1] && created[1] < created[2]);
    assert_eq!(
        session.board.get(created[0]).unwrap().title,
        "镜头 1 · 远景"
    );
    assert_eq!(
        session.board.get(created[1]).unwrap().title,
        "镜头 2 · 侧脸"
    );
    assert_eq!(
        session.board.get(created[2]).unwrap().title,
        "镜头 3 · 特写"
    );
    for &id in &created {
        assert!(session.board.get(id).unwrap().pos[0] > 100. + text[0]);
        assert_eq!(session.board.inputs(id), vec![src]);
    }
    assert_ordered_stack(&session, &created);
    assert_no_footprint_overlap(&session.board.nodes);
    for (id, pos) in &before_positions {
        assert_eq!(session.board.get(*id).unwrap().pos, *pos);
    }
    assert_eq!(session.board.get(blocker_mid).unwrap().title, "驶近");
    assert_eq!(session.board.get(blocker_low).unwrap().title, "占用下方");
    assert_eq!(session.board.get(unrelated).unwrap().prompt, "保持原位");
    assert_eq!(session.board.view, before_view);
    assert_eq!(session.board.link_count(), links_before + 3);

    let approved_pos: Vec<Point> = created
        .iter()
        .map(|&id| session.board.get(id).unwrap().pos)
        .collect();

    assert!(session.undo());
    assert_eq!(session.board.nodes.len(), before_positions.len());
    assert_eq!(session.board.link_count(), links_before);
    for (id, pos) in &before_positions {
        assert_eq!(session.board.get(*id).unwrap().pos, *pos);
    }

    assert!(session.redo());
    assert_eq!(session.board.nodes.len(), before_positions.len() + 3);
    assert_eq!(session.board.link_count(), links_before + 3);
    for (&id, &pos) in created.iter().zip(&approved_pos) {
        assert_eq!(session.board.get(id).unwrap().pos, pos);
        assert_eq!(session.board.inputs(id), vec![src]);
    }
}

#[test]
fn mixed_sizes_same_anchor_and_interleaved_groups_do_not_overlap() {
    let env = TestEnv::new("mixed-groups");
    let mut session = env.open_session("proj");
    let a1 = session
        .create(Kind::Text, [100., 100.], "锚点 1", "剧本")
        .unwrap();
    let a2 = session
        .create(Kind::Text, [100., 340.], "锚点 2", "场景")
        .unwrap();
    let existing = session
        .create(Kind::Image, [440., 120.], "现有画面", "占位")
        .unwrap();
    let before_view = session.board.view;
    let existing_pos = session.board.get(existing).unwrap().pos;

    let (_, _, res) = seed_and_approve(
        &mut session,
        &[a1, a2],
        "call_mix",
        json!([
            {"kind":"text","title":"镜头 1","prompt":"p1","inputs":[a1]},
            {"kind":"image","title":"参考 1","prompt":"p2","inputs":[a2]},
            {"kind":"video","title":"镜头 2","prompt":"p3","inputs":[a1]},
            {"kind":"text","title":"镜头 3","prompt":"p4","inputs":[a1, a2]},
            {"kind":"text","title":"参考 2","prompt":"p5","inputs":[a2]}
        ]),
    );
    let ids = res.unwrap();
    assert_eq!(ids.len(), 5);
    assert!(ids.windows(2).all(|w| w[0] < w[1]));

    assert_ordered_stack(&session, &[ids[0], ids[2], ids[3]]);
    assert_ordered_stack(&session, &[ids[1], ids[4]]);
    assert_no_footprint_overlap(&session.board.nodes);
    assert_eq!(session.board.inputs(ids[0]), vec![a1]);
    assert_eq!(session.board.inputs(ids[1]), vec![a2]);
    assert_eq!(session.board.inputs(ids[2]), vec![a1]);
    assert_eq!(session.board.inputs(ids[3]), vec![a1, a2]);
    assert_eq!(session.board.inputs(ids[4]), vec![a2]);
    assert_eq!(session.board.get(existing).unwrap().pos, existing_pos);
    assert_eq!(session.board.view, before_view);

    assert!(session.undo());
    assert_eq!(session.board.nodes.len(), 3);
    assert_eq!(session.board.link_count(), 0);
    assert!(session.redo());
    assert_eq!(session.board.nodes.len(), 8);
    assert_eq!(session.board.link_count(), 6);
    assert_no_footprint_overlap(&session.board.nodes);
}

#[test]
fn selection_change_and_duplicate_approve_are_guarded() {
    let env = TestEnv::new("selection-dup");
    let mut session = env.open_session("proj");
    let src = session
        .create(Kind::Text, [100., 100.], "剧本", "少年雨夜奔跑")
        .unwrap();
    let other = session
        .create(Kind::Text, [900., 900.], "无关节点", "不要改我")
        .unwrap();
    session.selected = vec![other];

    let (tid, msg_id, res) = seed_and_approve(
        &mut session,
        &[src],
        "call_draft_1",
        json!([
            {"kind":"image","title":"角色 A","prompt":"长风衣少年","inputs":[src],"role":"character"},
            {"kind":"video","title":"镜头 A","prompt":"雨中奔跑","inputs":[src]}
        ]),
    );
    let ids = res.unwrap();
    assert_eq!(ids.len(), 2);
    assert_ordered_stack(&session, &ids);
    assert_no_footprint_overlap(&session.board.nodes);
    assert_eq!(session.board.get(other).unwrap().prompt, "不要改我");
    assert!(
        session
            .director_decide(tid, msg_id, "call_draft_1", true)
            .is_err()
    );
    assert_eq!(session.board.nodes.len(), 4);
}

#[test]
fn no_anchor_center_cluster_avoids_existing_and_preserves_camera() {
    let env = TestEnv::new("center");
    let mut session = env.open_session("proj");
    session.board.view = Viewport {
        offset: [-300., -150.],
        zoom: 0.8,
    };
    let center = session.board.view.world(session.viewport.center());
    let img = Kind::Image.default_size();
    let blocker = session
        .create(
            Kind::Image,
            [center[0] - img[0] * 0.5, center[1] - img[1] * 0.5],
            "中心节点",
            "不要重叠",
        )
        .unwrap();
    let before_view = session.board.view;
    let blocker_pos = session.board.get(blocker).unwrap().pos;

    let (_, _, res) = seed_and_approve(
        &mut session,
        &[],
        "call_center",
        json!([
            {"kind":"text","title":"想法 1","prompt":"p1","inputs":[]},
            {"kind":"image","title":"想法 2","prompt":"p2","inputs":[]},
            {"kind":"video","title":"想法 3","prompt":"p3","inputs":[]}
        ]),
    );
    let ids = res.unwrap();
    assert_eq!(ids.len(), 3);
    assert!(ids.windows(2).all(|w| w[0] < w[1]));
    assert_ordered_stack(&session, &ids);
    assert_no_footprint_overlap(&session.board.nodes);
    for &id in &ids {
        assert!(session.board.inputs(id).is_empty());
    }
    assert_eq!(session.board.get(blocker).unwrap().pos, blocker_pos);
    assert_eq!(session.board.view, before_view);

    assert!(session.undo());
    assert_eq!(session.board.nodes.len(), 1);
    assert!(session.redo());
    assert_eq!(session.board.nodes.len(), 4);
    assert_ordered_stack(&session, &ids);
}

#[test]
fn boundary_overflow_fails_atomically_without_partial_nodes() {
    let env = TestEnv::new("bounds");
    let mut session = env.open_session("proj");
    let anchor = session
        .create(Kind::Text, [CANVAS_LIMIT - 200., 0.], "边界锚点", "贴边")
        .unwrap();
    let unrelated = session
        .create(Kind::Text, [0., 0.], "安全节点", "不受影响")
        .unwrap();
    let nodes_before = session.board.nodes.len();
    let links_before = session.board.link_count();
    let view_before = session.board.view;
    let rev_before = session.revision;
    let can_undo_before = session.can_undo();

    let (_, _, res) = seed_and_approve(
        &mut session,
        &[anchor],
        "call_oom",
        json!([
            {"kind":"text","title":"越界 1","prompt":"p1","inputs":[anchor]},
            {"kind":"text","title":"越界 2","prompt":"p2","inputs":[anchor]}
        ]),
    );
    let err = res.unwrap_err();
    assert!(err.contains("空间不足"));
    assert_eq!(session.board.nodes.len(), nodes_before);
    assert_eq!(session.board.link_count(), links_before);
    assert_eq!(session.board.get(unrelated).unwrap().prompt, "不受影响");
    assert_eq!(session.board.view, view_before);
    assert_eq!(session.revision, rev_before);
    assert_eq!(session.can_undo(), can_undo_before);
    let prop = &session.director_current().unwrap().messages[1].proposals[0];
    assert_eq!(prop.status, "failed");
}

#[test]
fn fallback_ref_anchor_orders_unlinked_drafts_beside_ref() {
    let env = TestEnv::new("fallback");
    let mut session = env.open_session("proj");
    let text = Kind::Text.default_size();
    let src = session
        .create(Kind::Text, [100., 100.], "引用节点", "上下文")
        .unwrap();
    let x0 = 100. + text[0] + ANCHOR_GAP_X;
    session
        .create(Kind::Text, [x0, 100.], "占位", "挡住默认行")
        .unwrap();

    let (_, _, res) = seed_and_approve(
        &mut session,
        &[src],
        "call_fb",
        json!([
            {"kind":"text","title":"草稿 1","prompt":"p1","inputs":[]},
            {"kind":"text","title":"草稿 2","prompt":"p2","inputs":[]}
        ]),
    );
    let ids = res.unwrap();
    assert_eq!(ids.len(), 2);
    assert!(ids[0] < ids[1]);
    assert_ordered_stack(&session, &ids);
    assert_no_footprint_overlap(&session.board.nodes);
    for &id in &ids {
        assert!(session.board.get(id).unwrap().pos[0] > 100. + text[0]);
        assert!(session.board.inputs(id).is_empty());
    }
}

#[test]
fn session_beside_keeps_alternating_slot_semantics() {
    let mut session = Session::default();
    let text = Kind::Text.default_size();
    let src = session.create(Kind::Text, [100., 200.], "源", "").unwrap();
    let first = session.beside(src, text).unwrap();
    assert_eq!(first[1], 200.);
    session.create(Kind::Text, first, "r0", "").unwrap();

    let second = session.beside(src, text).unwrap();
    assert!(second[1] > 200., "beside still tries row +1 before row -1");
    session.create(Kind::Text, second, "r1", "").unwrap();

    let third = session.beside(src, text).unwrap();
    assert!(third[1] < 200., "beside still alternates to row -1 next");
}
