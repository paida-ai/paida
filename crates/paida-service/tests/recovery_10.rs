//! Phase 10 integration tests: task journal persistence, concurrent video
//! candidates with out-of-order completion, read-only GET recovery across
//! restarts, drift refusal vs attach_as_new, account_hash enforcement,
//! task_dismiss, model validation, and zero secret/URL/path leakage.
use paida_core::{
    Session,
    canvas::Kind,
    generation::{
        Capability, Catalogue, Credential, Driver, ModelEntry, ModelModality, ModelSource, Profile,
        ReceiptStatus, ReceiptStore, Settings, account_hash,
    },
    jobs::{JournalEntry, TaskJournal, TaskScope, project_key},
    project::uid,
};
use paida_service::{
    Access,
    dispatch::{self, Request},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn full_gen_access() -> Access {
    Access {
        write: true,
        read_media: true,
        allow_generation: true,
        allow_director: false,
        allow_copy: false,
        desktop: false,
    }
}

fn call(session: &mut Session, access: Access, tool: &str, args: Value) -> Result<Value, String> {
    dispatch::execute(session, Request::parse(access, tool, args)?)
}

fn sample_mp4() -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../samples/window.mp4");
    fs::read(path).expect("samples/window.mp4 must exist")
}

fn sample_png() -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../samples/window.jpg");
    fs::read(path).expect("samples/window.jpg must exist")
}

fn wait_idle(session: &mut Session) {
    let start = Instant::now();
    while session.busy() {
        session.collect_media();
        assert!(start.elapsed() < Duration::from_secs(20), "task timed out");
        thread::sleep(Duration::from_millis(20));
    }
    session.collect_media();
}

struct IsolatedEnv {
    base: PathBuf,
    journal_path: PathBuf,
    receipts_path: PathBuf,
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl IsolatedEnv {
    fn new(tag: &str) -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let base = std::env::temp_dir().join(format!("paida-r10-{tag}-{}", uid()));
        fs::create_dir_all(&base).unwrap();
        let journal_path = base.join("tasks.json");
        let receipts_path = base.join("receipts.json");
        unsafe {
            std::env::set_var("PAIDA_TASK_JOURNAL_PATH", &journal_path);
            std::env::set_var("PAIDA_RECEIPTS_PATH", &receipts_path);
            std::env::set_var("PAIDA_MOCK_API_KEY_10", "sk-test-secret-paida-10");
        }
        Self {
            base,
            journal_path,
            receipts_path,
            _guard: guard,
        }
    }

    fn open_project(&self, name: &str) -> (PathBuf, Session) {
        let dir = self.base.join(name);
        let session = Session::open(dir.clone()).unwrap();
        (dir, session)
    }
}

impl Drop for IsolatedEnv {
    fn drop(&mut self) {
        unsafe {
            std::env::remove_var("PAIDA_TASK_JOURNAL_PATH");
            std::env::remove_var("PAIDA_RECEIPTS_PATH");
            std::env::remove_var("PAIDA_MOCK_API_KEY_10");
        }
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn spawn_mock<F>(handler: F) -> String
where
    F: Fn(&str, &str) -> (u16, &'static str, Vec<(&'static str, String)>, Vec<u8>)
        + Send
        + Sync
        + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handler = Arc::new(handler);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let h = handler.clone();
            thread::spawn(move || {
                let mut s = stream;
                let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    match s.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            buf.extend_from_slice(&chunk[..n]);
                            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                let head = String::from_utf8_lossy(&buf[..pos]).to_string();
                                let cl = head
                                    .lines()
                                    .find_map(|l| {
                                        let (k, v) = l.split_once(':')?;
                                        k.eq_ignore_ascii_case("content-length")
                                            .then(|| v.trim().parse::<usize>().ok())
                                            .flatten()
                                    })
                                    .unwrap_or(0);
                                if buf.len() >= pos + 4 + cl {
                                    break;
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
                if buf.is_empty() {
                    return;
                }
                let raw = String::from_utf8_lossy(&buf);
                let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
                let (status, ctype, headers, payload) = h(head, body);
                let reason = match status {
                    200 => "OK",
                    202 => "Accepted",
                    400 => "Bad Request",
                    404 => "Not Found",
                    503 => "Service Unavailable",
                    _ => "Status",
                };
                let mut resp = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n",
                    payload.len()
                );
                for (k, v) in headers {
                    resp.push_str(&format!("{k}: {v}\r\n"));
                }
                resp.push_str("\r\n");
                let _ = s.write_all(resp.as_bytes());
                let _ = s.write_all(&payload);
                let _ = s.flush();
            });
        }
    });
    format!("http://{addr}")
}

fn video_catalogue(base_url: String, multi_model: bool) -> Catalogue {
    let mut profile = Profile::new(Driver::Openai, "mock-svc".into());
    profile.name = "Mock Video".into();
    profile.base_url = base_url;
    profile.model = "vid-v1".into();
    profile.capabilities = vec![
        Capability::Video,
        Capability::ImageToVideo,
        Capability::Image,
    ];
    profile.poll_ms = 50;
    profile.credential = Some(Credential::Env("PAIDA_MOCK_API_KEY_10".into()));
    if multi_model {
        profile.models = vec![
            ModelEntry {
                id: "vid-v1".into(),
                label: "视频 V1".into(),
                modality: ModelModality::Video,
                source: ModelSource::Manual,
                capabilities: vec![Capability::Video, Capability::ImageToVideo],
                ..ModelEntry::new(String::new(), ModelModality::Video)
            },
            ModelEntry {
                id: "img-only".into(),
                label: "仅图片".into(),
                modality: ModelModality::Image,
                source: ModelSource::Manual,
                capabilities: vec![Capability::Image],
                ..ModelEntry::new(String::new(), ModelModality::Image)
            },
        ];
    }
    let mut defaults = BTreeMap::new();
    defaults.insert(Capability::Video, "mock-svc".into());
    defaults.insert(Capability::ImageToVideo, "mock-svc".into());
    defaults.insert(Capability::Image, "mock-svc".into());
    Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults,
    })
    .unwrap()
}

#[test]
fn concurrent_video_candidates_complete_out_of_order_and_reject_duplicate_key() {
    let env = IsolatedEnv::new("concurrent");
    let mp4 = Arc::new(sample_mp4());
    let take2_served = Arc::new(AtomicBool::new(false));
    let t2_flag = take2_served.clone();
    let mp4_c = mp4.clone();
    let mock_url = spawn_mock(move |head, body| {
        let line = head.lines().next().unwrap_or("");
        if line.starts_with("POST /v1/videos") {
            let id = if body.contains("shot-one") {
                "job_take1"
            } else {
                "job_take2"
            };
            (
                202,
                "application/json",
                vec![],
                format!(r#"{{"id":"{id}","status":"queued"}}"#).into_bytes(),
            )
        } else if line.starts_with("GET /v1/videos/job_take1 ") {
            if t2_flag.load(Ordering::Acquire) {
                (
                    200,
                    "application/json",
                    vec![],
                    br#"{"id":"job_take1","status":"succeeded"}"#.to_vec(),
                )
            } else {
                (
                    200,
                    "application/json",
                    vec![],
                    br#"{"id":"job_take1","status":"in_progress"}"#.to_vec(),
                )
            }
        } else if line.starts_with("GET /v1/videos/job_take2 ") {
            (
                200,
                "application/json",
                vec![],
                br#"{"id":"job_take2","status":"succeeded"}"#.to_vec(),
            )
        } else if line.starts_with("GET /v1/videos/job_take2/content ") {
            (200, "video/mp4", vec![], mp4_c.as_ref().clone())
        } else if line.starts_with("GET /v1/videos/job_take1/content ") {
            (200, "video/mp4", vec![], mp4_c.as_ref().clone())
        } else {
            (404, "application/json", vec![], br#"{}"#.to_vec())
        }
    });

    let (_, mut s) = env.open_project("proj");
    s.services = video_catalogue(mock_url, true);
    let node_id = s.create(Kind::Video, [0., 0.], "镜头", "").unwrap();
    let access = full_gen_access();

    let t1 = call(
        &mut s,
        access,
        "video_generate",
        json!({"node_id": node_id, "prompt": "shot-one", "model": "vid-v1", "confirm": true}),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    let t2 = call(
        &mut s,
        access,
        "video_generate",
        json!({"node_id": node_id, "prompt": "shot-two", "model": "vid-v1", "confirm": true}),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();

    // Same idempotency_key on the same video node while in flight must be rejected.
    let dup = call(
        &mut s,
        access,
        "video_generate",
        json!({"node_id": node_id, "prompt": "shot-one", "model": "vid-v1", "confirm": true}),
    )
    .unwrap_err();
    assert!(
        dup.contains("相同参数的任务正在执行"),
        "unexpected dup err: {dup}"
    );

    let node_busy = call(
        &mut s,
        Access::default(),
        "node_get",
        json!({"node_id": node_id}),
    )
    .unwrap();
    assert_eq!(node_busy["pending_tasks"], 2);

    // Release take 1 only after take 2 is actually committed to node.roll.
    let start = Instant::now();
    while s.node(node_id).unwrap().roll.is_empty() {
        s.collect_media();
        assert!(
            start.elapsed() < Duration::from_secs(15),
            "take 2 timed out"
        );
        thread::sleep(Duration::from_millis(15));
    }
    take2_served.store(true, Ordering::Release);
    wait_idle(&mut s);

    let r1 = call(
        &mut s,
        Access::default(),
        "task_get",
        json!({"task_id": t1}),
    )
    .unwrap();
    let r2 = call(
        &mut s,
        Access::default(),
        "task_get",
        json!({"task_id": t2}),
    )
    .unwrap();
    assert_eq!(r1["status"], "completed", "{r1}");
    assert_eq!(r2["status"], "completed", "{r2}");

    let take1 = r1["take_id"].as_u64().unwrap();
    let take2 = r2["take_id"].as_u64().unwrap();
    let node = s.node(node_id).unwrap();
    assert_eq!(node.roll.len(), 2);
    // Take 2 finished first, so main_take stays take2 when take1 arrives later.
    assert_eq!(node.roll.main().unwrap().id, take2);
    assert_eq!(
        node.roll
            .clip(take1)
            .unwrap()
            .generation
            .as_ref()
            .unwrap()
            .model
            .as_deref(),
        Some("vid-v1")
    );
    assert_eq!(
        node.roll
            .clip(take2)
            .unwrap()
            .generation
            .as_ref()
            .unwrap()
            .model
            .as_deref(),
        Some("vid-v1")
    );

    // Undo cleanly reverts take1 then take2.
    assert!(s.undo());
    assert_eq!(s.node(node_id).unwrap().roll.len(), 1);
    assert!(s.undo());
    assert_eq!(s.node(node_id).unwrap().roll.len(), 0);
}

#[test]
fn restart_recovery_uses_get_only_isolates_projects_and_guards_secrets() {
    let env = IsolatedEnv::new("recover");
    let mp4 = Arc::new(sample_mp4());
    let posts = Arc::new(AtomicUsize::new(0));
    let phase = Arc::new(AtomicUsize::new(0)); // 0 = 503 outage, 1 = in_progress, 2 = succeeded
    let posts_c = posts.clone();
    let phase_c = phase.clone();
    let mp4_c = mp4.clone();
    let mock_url = spawn_mock(move |head, _| {
        let line = head.lines().next().unwrap_or("");
        if line.starts_with("POST /v1/videos") {
            posts_c.fetch_add(1, Ordering::SeqCst);
            (
                202,
                "application/json",
                vec![],
                br#"{"id":"job_rec_1","status":"queued"}"#.to_vec(),
            )
        } else if line.starts_with("GET /v1/videos/job_rec_1 ") {
            match phase_c.load(Ordering::Acquire) {
                0 => (
                    503,
                    "application/json",
                    vec![("Retry-After", "1".into())],
                    br#"{"error":"down"}"#.to_vec(),
                ),
                1 => (
                    200,
                    "application/json",
                    vec![],
                    br#"{"id":"job_rec_1","status":"in_progress"}"#.to_vec(),
                ),
                _ => (
                    200,
                    "application/json",
                    vec![],
                    br#"{"id":"job_rec_1","status":"succeeded"}"#.to_vec(),
                ),
            }
        } else if line.starts_with("GET /v1/videos/job_rec_1/content ") {
            (200, "video/mp4", vec![], mp4_c.as_ref().clone())
        } else {
            (404, "application/json", vec![], br#"{}"#.to_vec())
        }
    });

    let access = full_gen_access();
    let (dir_a, mut s_a) = env.open_project("proj-a");
    s_a.services = video_catalogue(mock_url.clone(), false);
    let node_a = s_a.create(Kind::Video, [0., 0.], "镜头A", "").unwrap();
    let orig_task = call(
        &mut s_a,
        access,
        "video_generate",
        json!({"node_id": node_a, "prompt": "rainy night", "confirm": true}),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    wait_idle(&mut s_a);
    assert_eq!(posts.load(Ordering::SeqCst), 1);
    let status_a = call(
        &mut s_a,
        Access::default(),
        "task_get",
        json!({"task_id": orig_task}),
    )
    .unwrap();
    assert_eq!(status_a["status"], "needs_reconciliation", "{status_a}");
    assert_eq!(status_a["recoverable"], true);
    s_a.flush().unwrap();
    drop(s_a);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&env.journal_path)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
    }

    // Project B cannot see project A's task or reconcile it.
    let (_dir_b, mut s_b) = env.open_project("proj-b");
    s_b.services = video_catalogue(mock_url.clone(), false);
    let list_b = call(&mut s_b, Access::default(), "task_list", json!({})).unwrap();
    assert_eq!(list_b["tasks"].as_array().unwrap().len(), 0);
    assert_eq!(list_b["recoverable_count"], 0);
    assert!(
        call(
            &mut s_b,
            access,
            "task_reconcile",
            json!({"task_id": orig_task})
        )
        .is_err()
    );
    drop(s_b);

    // Reopen project A: task visible with ZERO new POSTs.
    let mut s_a2 = Session::open(dir_a.clone()).unwrap();
    s_a2.services = video_catalogue(mock_url.clone(), false);
    let list_a = call(
        &mut s_a2,
        Access::default(),
        "task_list",
        json!({"recoverable_only": true}),
    )
    .unwrap();
    assert_eq!(list_a["recoverable_count"], 1);
    assert_eq!(list_a["tasks"][0]["task_id"], orig_task);
    assert_eq!(posts.load(Ordering::SeqCst), 1);

    // Read-only permission cannot call task_reconcile.
    assert!(
        call(
            &mut s_a2,
            Access::default(),
            "task_reconcile",
            json!({"task_id": orig_task})
        )
        .is_err()
    );

    // Add an existing take to confirm recovery preserves main_take.
    let existing_rel = PathBuf::from(paida_core::project::MEDIA).join("existing.mp4");
    fs::write(dir_a.join(&existing_rel), mp4.as_ref()).unwrap();
    assert!(s_a2.board.receive(
        node_a,
        paida_core::video::Clip::new(42, existing_rel, [320, 180], 1.0)
    ));
    assert_eq!(s_a2.node(node_a).unwrap().roll.main().unwrap().id, 42);

    // Phase 1: remote still running -> pending status, node_id = None, recoverable = true.
    phase.store(1, Ordering::Release);
    let poll_task = call(
        &mut s_a2,
        access,
        "task_reconcile",
        json!({"task_id": orig_task}),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    wait_idle(&mut s_a2);
    let poll_res = call(
        &mut s_a2,
        Access::default(),
        "task_get",
        json!({"task_id": poll_task}),
    )
    .unwrap();
    assert_eq!(poll_res["status"], "pending", "{poll_res}");
    assert!(poll_res["node_id"].is_null());
    assert_eq!(poll_res["recoverable"], true);
    assert_eq!(posts.load(Ordering::SeqCst), 1);
    for args in [json!({}), json!({"recoverable_only": true})] {
        let listed = call(&mut s_a2, Access::default(), "task_list", args).unwrap();
        assert_eq!(listed["recoverable_count"], 1, "{listed}");
        assert_eq!(listed["tasks"].as_array().unwrap().len(), 1);
        assert_eq!(listed["tasks"][0]["task_id"], orig_task);
    }
    let state = call(&mut s_a2, Access::default(), "canvas_state", json!({})).unwrap();
    assert_eq!(state["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(state["tasks"][0]["task_id"], orig_task);

    // The status of a single poll is not a second owner of the provider receipt.
    let before_dismiss = fs::read(&env.receipts_path).unwrap();
    let removed = call(
        &mut s_a2,
        access,
        "task_dismiss",
        json!({"task_id": poll_task}),
    )
    .unwrap();
    assert_eq!(removed["dismissed"], true);
    assert!(s_a2.jobs.receipt(poll_task).is_none());
    assert_eq!(before_dismiss, fs::read(&env.receipts_path).unwrap());
    let next_poll = call(
        &mut s_a2,
        access,
        "task_reconcile",
        json!({"task_id": orig_task}),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    wait_idle(&mut s_a2);
    assert_eq!(s_a2.jobs.receipt(next_poll).unwrap().status, "pending");
    assert_eq!(s_a2.list_tasks(true, true).len(), 1);

    // Phase 2: remote succeeded -> GET fetches real MP4 and attaches without changing main_take.
    phase.store(2, Ordering::Release);
    let done_task = call(
        &mut s_a2,
        access,
        "task_reconcile",
        json!({"task_id": orig_task}),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    wait_idle(&mut s_a2);
    let done_res = call(
        &mut s_a2,
        Access::default(),
        "task_get",
        json!({"task_id": done_task}),
    )
    .unwrap();
    assert_eq!(done_res["status"], "completed", "{done_res}");
    assert_eq!(done_res["node_id"], node_a);
    assert_eq!(posts.load(Ordering::SeqCst), 1, "reconcile must never POST");
    assert_eq!(s_a2.node(node_a).unwrap().roll.len(), 2);
    assert_eq!(s_a2.node(node_a).unwrap().roll.main().unwrap().id, 42);
    let src_after = call(
        &mut s_a2,
        Access::default(),
        "task_get",
        json!({"task_id": orig_task}),
    )
    .unwrap();
    assert_eq!(src_after["status"], "completed");
    assert_eq!(src_after["recoverable"], false);
    let remaining = call(
        &mut s_a2,
        Access::default(),
        "task_list",
        json!({"recoverable_only": true}),
    )
    .unwrap();
    assert_eq!(remaining["tasks"], json!([]));
    assert_eq!(remaining["recoverable_count"], 0);
    assert_eq!(s_a2.list_tasks(true, false).len(), 1);
    assert!(s_a2.list_tasks(false, false).is_empty());
    assert!(s_a2.jobs.recoverable_for(node_a).is_empty());
    assert_eq!(s_a2.jobs.receipt(done_task).unwrap().status, "completed");

    // Verify no URL, API key, or host path leaks anywhere.
    let canvas_json =
        fs::read_to_string(dir_a.join("episodes/ep01/canvases/main.canvas.json")).unwrap();
    let canvas_state = call(&mut s_a2, Access::default(), "canvas_state", json!({}))
        .unwrap()
        .to_string();
    let task_list = call(&mut s_a2, Access::default(), "task_list", json!({}))
        .unwrap()
        .to_string();
    let task_get = call(
        &mut s_a2,
        Access::default(),
        "task_get",
        json!({"task_id": orig_task}),
    )
    .unwrap()
    .to_string();
    let journal_raw = fs::read_to_string(&env.journal_path).unwrap();
    let receipts_raw = fs::read_to_string(&env.receipts_path).unwrap();
    let host_marker = env.base.to_string_lossy().to_string();
    for (name, blob) in [
        ("main.canvas.json", canvas_json),
        ("canvas_state", canvas_state),
        ("task_list", task_list),
        ("task_get", task_get),
        ("tasks.json", journal_raw),
        ("receipts.json", receipts_raw),
    ] {
        assert!(!blob.contains(&mock_url), "{name} leaked mock URL");
        assert!(
            !blob.contains("sk-test-secret-paida-10"),
            "{name} leaked API key"
        );
        assert!(!blob.contains(&host_marker), "{name} leaked host path");
    }
}

#[path = "recovery_10/persisted.rs"]
mod persisted;
