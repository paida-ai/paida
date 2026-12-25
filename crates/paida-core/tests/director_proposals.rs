//! Loopback integration tests for Director proposal approval, rejection,
//! previewing, undo atomicity, selection invariance, stale/deleted/duplicate
//! detection, persistence failure non-duplication, and project reopen isolation.
use image::{ImageFormat, Rgba, RgbaImage};
use paida_core::{
    Session,
    canvas::{Id, Kind},
    conversations::{Delivery, Message, Proposal, Role, Store, Thread},
    director::{SendTurn, preview_proposal},
    generation::{
        Capability, Catalogue, Credential, Driver, ModelEntry, ModelModality, Profile, Settings,
        TextModel, chat::ChatProtocol,
    },
    project::uid,
    video::Clip,
};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fs,
    io::{Cursor, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const ENV_DB: &str = "PAIDA_DIALOGUE_DB";
const ENV_KEY: &str = "PAIDA_DIRECTOR_PROP_KEY";
const SYNTHETIC_KEY: &str = "loopback-dummy-prop-0002";

fn env_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

struct TestEnv {
    base: PathBuf,
    db: PathBuf,
    prev_db: Option<std::ffi::OsString>,
    prev_key: Option<std::ffi::OsString>,
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl TestEnv {
    fn new(label: &str) -> Self {
        let guard = env_lock();
        let base = std::env::temp_dir().join(format!("paida-director-prop-{label}-{}", uid()));
        fs::create_dir_all(&base).unwrap();
        let db = base.join("device").join("conversations.sqlite");
        let prev_db = std::env::var_os(ENV_DB);
        let prev_key = std::env::var_os(ENV_KEY);
        // SAFETY: serialized by `env_lock()` within this test binary process.
        unsafe {
            std::env::set_var(ENV_DB, &db);
            std::env::set_var(ENV_KEY, SYNTHETIC_KEY);
        }
        Self {
            base,
            db,
            prev_db,
            prev_key,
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
        #[cfg(unix)]
        if self.db.exists() {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.db, fs::Permissions::from_mode(0o600));
        }
        // SAFETY: serialized by `env_lock()` within this test binary process.
        unsafe {
            match &self.prev_db {
                Some(v) => std::env::set_var(ENV_DB, v),
                None => std::env::remove_var(ENV_DB),
            }
            match &self.prev_key {
                Some(v) => std::env::set_var(ENV_KEY, v),
                None => std::env::remove_var(ENV_KEY),
            }
        }
        let _ = fs::remove_dir_all(&self.base);
    }
}

struct MockServer {
    base_url: String,
    req_count: Arc<Mutex<usize>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockServer {
    fn start(tool_replies: Vec<Vec<(String, String, Value)>>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let req_count = Arc::new(Mutex::new(0usize));
        let req_bg = Arc::clone(&req_count);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let queue = Arc::new(Mutex::new(VecDeque::from(tool_replies)));

        let handle = thread::spawn(move || {
            while !stop_bg.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream.set_nonblocking(false).unwrap();
                        drain_http_req(&mut stream);
                        *req_bg.lock().unwrap() += 1;
                        let calls = queue.lock().unwrap().pop_front().unwrap_or_default();
                        write_tool_sse(&mut stream, calls);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            base_url: format!("http://{addr}"),
            req_count,
            stop,
            handle: Some(handle),
        }
    }

    fn requests(&self) -> usize {
        *self.req_count.lock().unwrap()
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

fn drain_http_req(stream: &mut TcpStream) {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let head_end = loop {
        let n = stream.read(&mut tmp).unwrap();
        assert!(n > 0);
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]);
    let content_len: usize = head
        .split("\r\n")
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse().ok())
                .flatten()
        })
        .unwrap_or(0);
    let mut body_len = buf.len() - (head_end + 4);
    while body_len < content_len {
        let n = stream.read(&mut tmp).unwrap();
        assert!(n > 0);
        body_len += n;
    }
}

fn write_tool_sse(stream: &mut TcpStream, calls: Vec<(String, String, Value)>) {
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(
        b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"\xe5\xb7\xb2\xe7\x94\x9f\xe6\x88\x90\xe6\x8f\x90\xe6\xa1\x88\"}}]}\n\n",
    );
    for (idx, (id, name, args)) in calls.into_iter().enumerate() {
        let raw = serde_json::to_string(&args).unwrap();
        let line = format!(
            "data: {}\n\n",
            json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":idx,"id":id,"type":"function","function":{"name":name,"arguments":raw}}]}}]})
        );
        let _ = stream.write_all(line.as_bytes());
    }
    let _ = stream.write_all(
        b"data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
    );
    let _ = stream.write_all(b"data: [DONE]\n\n");
    let _ = stream.flush();
}

fn tools_catalogue(base_url: &str) -> Catalogue {
    let mut profile = Profile::new(Driver::Openai, "svc-tools".into());
    profile.name = "工具测试服务".into();
    profile.base_url = base_url.into();
    profile.model = "director-v1".into();
    profile.capabilities = vec![Capability::Chat];
    profile.credential = Some(Credential::Env(ENV_KEY.into()));
    profile.timeout_seconds = 10;
    let mut entry = ModelEntry::new("director-v1".into(), ModelModality::Text);
    entry.text_model = Some(TextModel {
        protocol: ChatProtocol::ChatCompletions,
        supports_vision: false,
        supports_tools: true,
        context_window: Some(32_768),
        max_output_tokens: Some(1024),
        advanced: None,
    });
    profile.models = vec![entry];
    let mut defaults = std::collections::BTreeMap::new();
    defaults.insert(Capability::Chat, "svc-tools".into());
    Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults,
    })
    .unwrap()
}

fn write_png(root: &Path, rel: &str, color: [u8; 4]) -> PathBuf {
    let full = root.join(rel);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    let img = RgbaImage::from_pixel(16, 16, Rgba(color));
    let mut buf = Vec::new();
    img.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
        .unwrap();
    fs::write(&full, buf).unwrap();
    PathBuf::from(rel)
}

fn wait_idle(session: &mut Session) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while session.director_busy() {
        session.director_tick();
        assert!(Instant::now() < deadline, "director turn timed out");
        thread::sleep(Duration::from_millis(5));
    }
    session.director_tick();
}

fn send_tools(prompt: &str, refs: Vec<Id>) -> SendTurn {
    SendTurn {
        thread_id: None,
        service: None,
        model: None,
        prompt: prompt.into(),
        references: refs,
        include_images: false,
        tools: true,
        reasoning_level: None,
        confirm: true,
    }
}

#[test]
fn draft_nodes_approve_ignores_selection_change_and_undoes_in_one_step() {
    let env = TestEnv::new("draft-undo");
    let server = MockServer::start(vec![vec![(
        "call_draft_1".into(),
        "draft_nodes".into(),
        json!({
            "nodes": [
                {"kind":"image","title":"角色 A","prompt":"长风衣少年","inputs":[1],"role":"character"},
                {"kind":"video","title":"镜头 A","prompt":"雨中奔跑","inputs":[1]}
            ]
        }),
    )]]);
    let mut session = env.open_session("proj");
    session.services = tools_catalogue(&server.base_url);
    let src_id = session
        .create(Kind::Text, [100., 100.], "剧本", "少年雨夜奔跑")
        .unwrap();
    let other_id = session
        .create(Kind::Text, [900., 900.], "无关节点", "不要改我")
        .unwrap();
    assert_eq!(src_id, 1);

    let tid = session
        .director_send(send_tools("拆分草稿节点", vec![src_id]))
        .unwrap();
    wait_idle(&mut session);
    let thread = session.director_current().unwrap();
    let user_refs = thread.messages[0].refs.clone();
    let assistant_msg = &thread.messages[1];
    let msg_id = assistant_msg.id;
    let proposal = assistant_msg.proposals[0].clone();

    let preview = preview_proposal(&session.board, &session.root, &user_refs, &proposal);
    assert!(preview.valid);
    assert_eq!(preview.drafts.len(), 2);
    assert_eq!(preview.drafts[0].title, "角色 A");

    // Change selection to unrelated node before approving.
    session.selected = vec![other_id];
    let nodes_before = session.board.nodes.len();
    let links_before = session.board.link_count();

    let affected = session
        .director_decide(tid, msg_id, "call_draft_1", true)
        .unwrap();
    assert_eq!(affected.len(), 2);
    assert_eq!(session.board.nodes.len(), nodes_before + 2);
    assert_eq!(session.board.link_count(), links_before + 2);
    for &nid in &affected {
        assert_eq!(session.board.inputs(nid), vec![src_id]);
        assert!(session.board.get(nid).unwrap().pos[0] > 100.);
    }
    assert_eq!(session.board.get(other_id).unwrap().prompt, "不要改我");
    assert_eq!(server.requests(), 1, "approval must not call network");

    // Duplicate approve must fail cleanly without creating nodes again.
    assert!(
        session
            .director_decide(tid, msg_id, "call_draft_1", true)
            .is_err()
    );
    assert_eq!(session.board.nodes.len(), nodes_before + 2);

    // Entire drafted group + links undo as one transaction.
    assert!(session.undo());
    assert_eq!(session.board.nodes.len(), nodes_before);
    assert_eq!(session.board.link_count(), links_before);

    // Manual edit after approval triggers no network call.
    session
        .edit_text(other_id, None, Some("手动编辑".into()))
        .unwrap();
    assert_eq!(server.requests(), 1);
    let saved = session.director_thread(tid).unwrap();
    assert_eq!(saved.messages[1].proposals[0].status, "executed");
    assert_eq!(saved.messages[2].role, Role::Tool);
}

#[test]
fn stale_deleted_and_duplicate_proposals_are_rejected() {
    let env = TestEnv::new("stale");
    let server = MockServer::start(vec![
        vec![
            (
                "call_r1".into(),
                "revise_prompt".into(),
                json!({"node_id": 1, "prompt": "版本 A", "title": "剧本 A"}),
            ),
            (
                "call_r2".into(),
                "revise_prompt".into(),
                json!({"node_id": 1, "prompt": "版本 B", "title": "剧本 B"}),
            ),
        ],
        vec![(
            "call_vid".into(),
            "revise_prompt".into(),
            json!({"node_id": 2, "prompt": "基于旧主片修改"}),
        )],
        vec![(
            "call_img".into(),
            "revise_prompt".into(),
            json!({"node_id": 3, "prompt": "基于旧图片修改"}),
        )],
        vec![(
            "call_oos".into(),
            "revise_prompt".into(),
            json!({"node_id": 2, "prompt": "越权修改"}),
        )],
    ]);

    let mut session = env.open_session("proj-stale");
    session.services = tools_catalogue(&server.base_url);
    let text_id = session
        .create(Kind::Text, [0., 0.], "剧本", "初稿")
        .unwrap();
    let vid_id = session
        .create(Kind::Video, [300., 0.], "视频", "原提示词")
        .unwrap();
    let c1 = Clip::new(
        11,
        PathBuf::from("episodes/ep01/assets/v1.mp4"),
        [640, 360],
        3.0,
    );
    let c2 = Clip::new(
        22,
        PathBuf::from("episodes/ep01/assets/v2.mp4"),
        [640, 360],
        4.0,
    );
    session.board.receive(vid_id, c1);
    session.board.receive(vid_id, c2);
    let img_rel = write_png(
        &session.root,
        "episodes/ep01/assets/pic.png",
        [10, 20, 30, 255],
    );
    let img_id = session
        .create(Kind::Image, [600., 0.], "原图", "原描述")
        .unwrap();
    session.board.nodes.get_mut(&img_id).unwrap().image = Some(img_rel.clone());

    // 1. Two revise proposals targeting same node: first succeeds, second sees stale fingerprint.
    let tid1 = session
        .director_send(send_tools("修改剧本", vec![text_id]))
        .unwrap();
    wait_idle(&mut session);
    let m1 = session.director_current().unwrap().messages[1].id;
    let p_preview = preview_proposal(
        &session.board,
        &session.root,
        &session.director_current().unwrap().messages[0].refs,
        &session.director_current().unwrap().messages[1].proposals[0],
    );
    assert!(p_preview.valid);
    assert_eq!(p_preview.targets[0].old_prompt, "初稿");
    assert_eq!(p_preview.targets[0].new_prompt, "版本 A");
    assert_eq!(
        session.director_decide(tid1, m1, "call_r1", true).unwrap(),
        vec![text_id]
    );
    assert!(session.director_decide(tid1, m1, "call_r2", true).is_err());
    assert_eq!(session.board.get(text_id).unwrap().prompt, "版本 A");

    // 2. Switching video main take invalidates proposal.
    let tid2 = session
        .director_send(send_tools("改视频词", vec![vid_id]))
        .unwrap();
    wait_idle(&mut session);
    let m2 = session.director_current().unwrap().messages[1].id;
    assert!(session.choose(vid_id, 22));
    assert!(session.director_decide(tid2, m2, "call_vid", true).is_err());
    assert_eq!(session.board.get(vid_id).unwrap().prompt, "原提示词");

    // 3. Overwriting referenced image bytes invalidates proposal.
    let tid3 = session
        .director_send(send_tools("改图词", vec![img_id]))
        .unwrap();
    wait_idle(&mut session);
    let m3 = session.director_current().unwrap().messages[1].id;
    write_png(
        &session.root,
        img_rel.to_str().unwrap(),
        [250, 200, 10, 255],
    );
    let stale_preview = preview_proposal(
        &session.board,
        &session.root,
        &session.director_current().unwrap().messages[0].refs,
        &session.director_current().unwrap().messages[1].proposals[0],
    );
    assert!(!stale_preview.valid);
    assert_eq!(stale_preview.stale_refs, vec![img_id]);
    assert!(session.director_decide(tid3, m3, "call_img", true).is_err());

    // 4. Out-of-scope proposal targeting unreferenced node is rejected during turn.
    session
        .director_send(send_tools("只看剧本", vec![text_id]))
        .unwrap();
    wait_idle(&mut session);
    let last = session.director_current().unwrap().messages.last().unwrap();
    assert_eq!(last.state, Delivery::Failed);
    assert!(last.proposals.is_empty());

    // 5. Deleting a referenced node rejects rejection? No, approval rejects, rejection still records.
    session.delete(&[text_id]).unwrap();
    assert!(
        session
            .director_decide(tid2, m2, "call_vid", false)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn persistence_failure_and_interrupted_reopen_prevent_duplication() {
    let env = TestEnv::new("persist");
    let server = MockServer::start(vec![vec![(
        "call_once".into(),
        "draft_nodes".into(),
        json!({"nodes":[{"kind":"text","title":"唯一节点","prompt":"内容","inputs":[]}]}),
    )]]);
    let mut session = env.open_session("proj-a");
    session.services = tools_catalogue(&server.base_url);
    let tid = session
        .director_send(send_tools("新建草稿", vec![]))
        .unwrap();
    wait_idle(&mut session);
    let msg_id = session.director_current().unwrap().messages[1].id;
    let initial_nodes = session.board.nodes.len();

    // Make SQLite read-only so Phase 1 CAS persistence fails BEFORE canvas mutation.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&env.db, fs::Permissions::from_mode(0o400)).unwrap();
        assert!(
            session
                .director_decide(tid, msg_id, "call_once", true)
                .is_err()
        );
        assert_eq!(session.board.nodes.len(), initial_nodes);
        fs::set_permissions(&env.db, fs::Permissions::from_mode(0o600)).unwrap();
    }

    // Now approval succeeds once; second call is rejected.
    let created = session
        .director_decide(tid, msg_id, "call_once", true)
        .unwrap();
    assert_eq!(created.len(), 1);
    assert_eq!(session.board.nodes.len(), initial_nodes + 1);
    assert!(
        session
            .director_decide(tid, msg_id, "call_once", true)
            .is_err()
    );
    assert_eq!(session.board.nodes.len(), initial_nodes + 1);

    // Manually persisted `approved` (simulating Phase 3 crash) blocks replay on reopen.
    let store = Store::for_project(&session.root).unwrap();
    let mut crash_thread = Thread::new("崩溃测试".into(), "svc-tools".into(), "director-v1".into());
    crash_thread
        .messages
        .push(Message::new(Role::User, "hi".into()));
    let mut crash_msg = Message::new(Role::Assistant, String::new());
    crash_msg.state = Delivery::Complete;
    crash_msg.proposals.push(Proposal {
        call_id: "call_claimed".into(),
        name: "draft_nodes".into(),
        arguments: json!({"nodes":[{"kind":"text","title":"不可重复","prompt":"p","inputs":[]}]}),
        status: "approved".into(),
    });
    let crash_mid = crash_msg.id;
    crash_thread.messages.push(crash_msg);
    store.save(&mut crash_thread).unwrap();

    // Manually persisted `streaming` reads back as Interrupted and refuses decide.
    let mut stream_thread = Thread::new("流中断".into(), "svc-tools".into(), "director-v1".into());
    stream_thread
        .messages
        .push(Message::new(Role::User, "hi".into()));
    let mut stream_msg = Message::new(Role::Assistant, "半截".into());
    stream_msg.state = Delivery::Streaming;
    stream_msg.proposals.push(Proposal {
        call_id: "call_half".into(),
        name: "draft_nodes".into(),
        arguments: json!({"nodes":[{"kind":"text","title":"半截","prompt":"p","inputs":[]}]}),
        status: "pending".into(),
    });
    let stream_mid = stream_msg.id;
    stream_thread.messages.push(stream_msg);
    store.save(&mut stream_thread).unwrap();

    let proj_a_root = session.root.clone();
    drop(session);

    // Project B cannot see Project A threads.
    let proj_b = env.open_session("proj-b");
    assert!(proj_b.director_history().unwrap().is_empty());
    assert!(proj_b.director_thread(tid).is_err());
    drop(proj_b);

    // Reopening Project A performs zero network calls and blocks replay.
    let mut reopened = Session::open(proj_a_root).unwrap();
    assert_eq!(reopened.director_history().unwrap().len(), 3);
    reopened.director_open(crash_thread.id).unwrap();
    assert!(
        reopened
            .director_decide(crash_thread.id, crash_mid, "call_claimed", true)
            .is_err()
    );
    reopened.director_open(stream_thread.id).unwrap();
    assert_eq!(
        reopened.director_current().unwrap().messages[1].state,
        Delivery::Interrupted
    );
    assert!(
        reopened
            .director_decide(stream_thread.id, stream_mid, "call_half", true)
            .is_err()
    );
    assert_eq!(server.requests(), 1);
}

#[test]
fn a_draft_without_references_keeps_its_canvas_even_after_reopen() {
    let env = TestEnv::new("pages");
    let server = MockServer::start(vec![vec![(
        "call_draft_canvas".into(),
        "draft_nodes".into(),
        json!({"nodes":[{"kind":"text","title":"角色小传","prompt":"在站台等车","inputs":[]}]}),
    )]]);
    let mut session = Session::create_project(
        &env.base.join("projects"),
        paida_core::canvas::ProjectKind::Drama,
    )
    .unwrap();
    session.services = tools_catalogue(&server.base_url);
    let actors = session.create_canvas("角色").unwrap();
    let tid = session
        .director_send(send_tools("列出人物", vec![]))
        .unwrap();
    let scenes = session.create_canvas("场景").unwrap();
    wait_idle(&mut session);
    let msg = &session.director_current().unwrap().messages[1];
    assert_eq!(msg.canvas_id, Some(actors));
    let mid = msg.id;
    let dir = session.root.clone();
    session.flush().unwrap();
    drop(session);

    let mut reopened = Session::open(dir).unwrap();
    let history = reopened.director_thread(tid).unwrap();
    assert_eq!(history.messages[1].canvas_id, Some(actors));
    let proposal = &history.messages[1].proposals[0];
    let preview = paida_core::director::preview_on_canvas(
        &reopened.board,
        &reopened.root,
        &[],
        proposal,
        actors,
    );
    assert!(!preview.valid);
    assert!(preview.issue.unwrap().contains("角色"));
    let err = reopened
        .director_decide(tid, mid, "call_draft_canvas", true)
        .unwrap_err();
    assert!(err.contains("角色"));
    assert_eq!(reopened.board.active_canvas_id(), scenes);
    assert!(reopened.board.nodes.is_empty());
    assert_eq!(
        reopened.director_thread(tid).unwrap().messages[1].proposals[0].status,
        "pending"
    );

    reopened.switch_canvas(actors).unwrap();
    let ids = reopened
        .director_decide(tid, mid, "call_draft_canvas", true)
        .unwrap();
    assert_eq!(ids.len(), 1);
    assert_eq!(reopened.node(ids[0]).unwrap().title, "角色小传");
    reopened.switch_canvas(scenes).unwrap();
    assert!(reopened.board.nodes.is_empty());
    assert_eq!(server.requests(), 1);
}
