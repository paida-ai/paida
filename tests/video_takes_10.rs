//! Phase 10 desktop UI integration tests:
//! 1. Concurrent video batch preflight (model/duration/count=2), out-of-order return,
//!    main take preservation, compare view switching (A/B + 3-up grid), choose & undo.
//! 2. Interrupted task journal + receipts recovery via Tasks Center:
//!    zero POST on startup, warning badge on `tasks-menu` & `reconcile-badge-{id}`,
//!    read-only GET `task-reconcile-{id}` attaching real `samples/window.mp4` back to node,
//!    and `task-reconcile-new-{id}` when original node was deleted.
//! 3. Day/Night rendering & bounds checks across 840x560, 1280x800, 1360x850, 1370x932.
use paida::studio::{Studio, view};
use paida_core::jobs::{JournalEntry, TaskJournal, TaskScope, project_key};
use paida_generation::{
    AudioControl, Capability, Catalogue, Driver, ModelEntry, ModelModality, ModelSource, Profile,
    Receipt, ReceiptStatus, ReceiptStore, Settings, account_hash,
};
use rune::{Env, Runtime};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn tmp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("paida-vt10-{tag}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&d).unwrap();
    d
}

fn sample_mp4(name: &str) -> Vec<u8> {
    fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../samples")
            .join(name),
    )
    .unwrap()
}

struct MockReply {
    status: u16,
    ctype: &'static str,
    body: Vec<u8>,
}

fn mock_server<F>(handler: F) -> String
where
    F: Fn(&str, &str, &str) -> MockReply + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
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
                continue;
            }
            let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
                continue;
            };
            let head = String::from_utf8_lossy(&buf[..pos]).to_string();
            let body_str = String::from_utf8_lossy(&buf[pos + 4..]).to_string();
            let first = head.lines().next().unwrap_or("");
            let mut parts = first.split_whitespace();
            let method = parts.next().unwrap_or("");
            let path = parts.next().unwrap_or("");
            let reply = handler(method, path, &body_str);
            let reason = match reply.status {
                200 => "OK",
                202 => "Accepted",
                404 => "Not Found",
                _ => "Error",
            };
            let resp = format!(
                "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                reply.status,
                reply.ctype,
                reply.body.len()
            );
            let _ = s.write_all(resp.as_bytes());
            let _ = s.write_all(&reply.body);
            let _ = s.flush();
        }
    });
    format!("http://{addr}")
}

fn video_profile(base_url: String) -> Profile {
    let mut p = Profile::new(Driver::Openai, "mock-vid".into());
    p.name = "测试视频服务".into();
    p.base_url = base_url;
    p.model = "motion-a".into();
    p.capabilities = vec![Capability::Video, Capability::ImageToVideo];
    p.models = vec![
        ModelEntry {
            id: "motion-a".into(),
            label: "动态 A".into(),
            enabled: true,
            modality: ModelModality::Video,
            source: ModelSource::Manual,
            capabilities: vec![Capability::Video, Capability::ImageToVideo],
            audio_control: AudioControl::Unsupported,
            aspect_ratios: vec!["16:9".into()],
            resolutions: vec!["720p".into()],
            image_profiles: vec![],
            edit_profiles: vec![],
            durations: vec![4, 8],
            max_input_images: Some(2),
            max_input_videos: Some(0),
            text_model: None,
            voices: vec![],
            tela: None,
            video_profiles: vec![],
            unlisted: false,
        },
        ModelEntry {
            id: "motion-b".into(),
            label: "动态 B".into(),
            enabled: true,
            modality: ModelModality::Video,
            source: ModelSource::Manual,
            capabilities: vec![Capability::Video, Capability::ImageToVideo],
            audio_control: AudioControl::Unsupported,
            aspect_ratios: vec!["16:9".into()],
            resolutions: vec!["1080p".into()],
            image_profiles: vec![],
            edit_profiles: vec![],
            durations: vec![6, 10],
            max_input_images: Some(2),
            max_input_videos: Some(0),
            text_model: None,
            voices: vec![],
            tela: None,
            video_profiles: vec![],
            unlisted: false,
        },
    ];
    p
}

fn video_catalogue(base_url: String) -> Catalogue {
    Catalogue::new(Settings {
        version: 1,
        services: vec![video_profile(base_url)],
        defaults: [(Capability::Video, "mock-vid".into())]
            .into_iter()
            .collect(),
    })
    .unwrap()
}

struct EnvGuard {
    journal: Option<std::ffi::OsString>,
    receipts: Option<std::ffi::OsString>,
}

impl EnvGuard {
    fn set(journal: &PathBuf, receipts: &PathBuf) -> Self {
        let prev = Self {
            journal: std::env::var_os("PAIDA_TASK_JOURNAL_PATH"),
            receipts: std::env::var_os("PAIDA_RECEIPTS_PATH"),
        };
        unsafe {
            std::env::set_var("PAIDA_TASK_JOURNAL_PATH", journal);
            std::env::set_var("PAIDA_RECEIPTS_PATH", receipts);
        }
        prev
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        unsafe {
            match &self.journal {
                Some(v) => std::env::set_var("PAIDA_TASK_JOURNAL_PATH", v),
                None => std::env::remove_var("PAIDA_TASK_JOURNAL_PATH"),
            }
            match &self.receipts {
                Some(v) => std::env::set_var("PAIDA_RECEIPTS_PATH", v),
                None => std::env::remove_var("PAIDA_RECEIPTS_PATH"),
            }
        }
    }
}

fn click(rt: &mut Runtime<Studio>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing key {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
}

fn assert_inside(rt: &Runtime<Studio>, key: &str, size: (f32, f32)) {
    let [x, y, w, h] = rt
        .presented(key)
        .unwrap_or_else(|| panic!("missing key {key}"))
        .0;
    assert!(
        x >= -0.5 && y >= -0.5 && x + w <= size.0 + 0.5 && y + h <= size.1 + 0.5,
        "{key} out of bounds {size:?}: x={x} y={y} w={w} h={h}"
    );
}

fn step_until(
    rt: &mut Runtime<Studio>,
    limit: Duration,
    mut done: impl FnMut(&mut Runtime<Studio>) -> bool,
) {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        rt.state.collect_media();
        rt.invalidate();
        rt.frame(0.03);
        if done(rt) {
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
    panic!(
        "timed out waiting for async UI completion; busy={} msg={:?} receipts={:?}",
        rt.state.busy(),
        rt.state.media_message(),
        rt.state
            .jobs
            .receipts()
            .map(|r| (r.task_id, r.status, r.recoverable, r.message.as_str()))
            .collect::<Vec<_>>()
    );
}

#[test]
fn concurrent_video_batch_out_of_order_compare_choose_and_undo() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let root = tmp_dir("batch");
    let proj = root.join("proj");
    let jpath = root.join("tasks.json");
    let rpath = root.join("receipts.json");
    let _env = EnvGuard::set(&jpath, &rpath);

    let posts = Arc::new(AtomicUsize::new(0));
    let posts_srv = posts.clone();
    let seen_models = Arc::new(Mutex::new(Vec::<String>::new()));
    let models_srv = seen_models.clone();
    let first_polls = Arc::new(AtomicUsize::new(0));
    let first_polls_srv = first_polls.clone();
    let mp4_window = sample_mp4("window.mp4");
    let mp4_turn = sample_mp4("turn.mp4");

    let url = mock_server(move |method, path, body| match (method, path) {
        ("POST", "/v1/videos") => {
            let n = posts_srv.fetch_add(1, Ordering::SeqCst) + 1;
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(body)
                && let Some(m) = v.get("model").and_then(|x| x.as_str())
            {
                models_srv.lock().unwrap().push(m.to_owned());
            } else if body.contains("motion-b") {
                models_srv.lock().unwrap().push("motion-b".to_owned());
            } else if body.contains("motion-a") {
                models_srv.lock().unwrap().push("motion-a".to_owned());
            }
            let id = format!("job-{n}");
            MockReply {
                status: 202,
                ctype: "application/json",
                body: serde_json::json!({"id": id, "status": "queued"})
                    .to_string()
                    .into_bytes(),
            }
        }
        // Make job-1 slower than job-2 so take B arrives before take A.
        ("GET", "/v1/videos/job-1") => {
            let c = first_polls_srv.fetch_add(1, Ordering::SeqCst);
            let status = if c < 2 { "in_progress" } else { "completed" };
            MockReply {
                status: 200,
                ctype: "application/json",
                body: serde_json::json!({"id": "job-1", "status": status, "progress": 50})
                    .to_string()
                    .into_bytes(),
            }
        }
        ("GET", "/v1/videos/job-2") => MockReply {
            status: 200,
            ctype: "application/json",
            body: serde_json::json!({"id": "job-2", "status": "completed"})
                .to_string()
                .into_bytes(),
        },
        ("GET", "/v1/videos/job-1/content") => MockReply {
            status: 200,
            ctype: "video/mp4",
            body: mp4_window.clone(),
        },
        ("GET", "/v1/videos/job-2/content") => MockReply {
            status: 200,
            ctype: "video/mp4",
            body: mp4_turn.clone(),
        },
        _ => MockReply {
            status: 404,
            ctype: "application/json",
            body: br#"{}"#.to_vec(),
        },
    });

    let mut studio = Studio::open_project(proj).unwrap();
    studio.session.services = video_catalogue(url.clone());
    let vid = studio
        .session
        .create(
            paida::canvas::Kind::Video,
            [300., 220.],
            "镜头 A",
            "雨夜霓虹缓慢前推",
        )
        .unwrap();
    studio.session.selected = vec![vid];
    let size = (1360., 850.);
    let mut rt = Runtime::new(studio, view, size, Env::new(true, 1.));
    for _ in 0..3 {
        rt.frame(0.02);
    }

    // Open preflight, switch model to motion-b, pick 6s duration, batch count=2.
    click(&mut rt, "node-params-trigger");
    click(&mut rt, "node-generation-options");
    assert_inside(&rt, "generation-options", size);
    assert_inside(&rt, "review-model-next", size);
    click(&mut rt, "review-model-next");
    assert_inside(&rt, "review-sec-6", size);
    click(&mut rt, "review-sec-6");
    click(&mut rt, "review-count-2");
    assert!(rt.find("generation-options-submit").is_some());
    click(&mut rt, "generation-options-submit");

    step_until(&mut rt, Duration::from_secs(15), |rt| {
        !rt.state.busy() && rt.state.board.get(vid).unwrap().roll.len() == 2
    });
    assert_eq!(posts.load(Ordering::SeqCst), 2);
    assert_eq!(
        seen_models.lock().unwrap().as_slice(),
        &["motion-b", "motion-b"]
    );

    let takes: Vec<u64> = rt
        .state
        .board
        .get(vid)
        .unwrap()
        .roll
        .iter()
        .map(|c| c.id)
        .collect();
    let main_before = rt.state.board.get(vid).unwrap().roll.main().unwrap().id;
    let other_id = *takes.iter().find(|&&id| id != main_before).unwrap();
    // Main take remains the first arrived clip (never replaced by the later arrival).
    assert_eq!(main_before, takes[0]);

    // Open compare view via video-takes-{id} toolbar button.
    let takes_key = format!("video-takes-{vid}");
    assert_inside(&rt, &takes_key, size);
    click(&mut rt, &takes_key);
    for k in [
        "close-history",
        "compare-mode-ab",
        "compare-mode-grid",
        "compare-retake",
        "prev-take",
        "next-take",
        &format!("compare-strip-{main_before}"),
        &format!("compare-strip-{other_id}"),
        &format!("choose-{vid}-{other_id}"),
    ] {
        assert_inside(&rt, k, size);
    }

    // Switch to 3-up grid mode and back to A/B mode.
    click(&mut rt, "compare-mode-grid");
    assert!(rt.state.compare_grid);
    assert_inside(&rt, &format!("choose-{vid}-{other_id}"), size);
    click(&mut rt, "compare-mode-ab");
    assert!(!rt.state.compare_grid);

    // Choose the second take as main, verify, then undo back to original main.
    click(&mut rt, &format!("choose-{vid}-{other_id}"));
    assert_eq!(
        rt.state.board.get(vid).unwrap().roll.main().unwrap().id,
        other_id
    );
    // Existing `commands.rs` behavior closes compare on `Choose`.
    assert!(rt.state.compare.is_none());
    rt.state.undo();
    assert_eq!(
        rt.state.board.get(vid).unwrap().roll.main().unwrap().id,
        main_before
    );
    drop(rt);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn restart_recovery_zero_post_reconcile_original_and_attach_as_new() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let root = tmp_dir("recover");
    let proj = root.join("proj");
    let jpath = root.join("tasks.json");
    let rpath = root.join("receipts.json");
    let _env = EnvGuard::set(&jpath, &rpath);

    let posts = Arc::new(AtomicUsize::new(0));
    let gets = Arc::new(AtomicUsize::new(0));
    let posts_srv = posts.clone();
    let gets_srv = gets.clone();
    let mp4_window = sample_mp4("window.mp4");

    let url = mock_server(move |method, path, _| match (method, path) {
        ("POST", _) => {
            posts_srv.fetch_add(1, Ordering::SeqCst);
            MockReply {
                status: 500,
                ctype: "application/json",
                body: br#"{"error":"must never POST on recovery"}"#.to_vec(),
            }
        }
        ("GET", "/v1/videos/ext-rec-1") | ("GET", "/v1/videos/ext-rec-2") => {
            gets_srv.fetch_add(1, Ordering::SeqCst);
            MockReply {
                status: 200,
                ctype: "application/json",
                body: serde_json::json!({"id": path.rsplit('/').next().unwrap_or(""), "status": "completed"})
                    .to_string()
                    .into_bytes(),
            }
        }
        ("GET", "/v1/videos/ext-rec-1/content") | ("GET", "/v1/videos/ext-rec-2/content") => {
            gets_srv.fetch_add(1, Ordering::SeqCst);
            MockReply {
                status: 200,
                ctype: "video/mp4",
                body: mp4_window.clone(),
            }
        }
        _ => MockReply {
            status: 404,
            ctype: "application/json",
            body: br#"{}"#.to_vec(),
        },
    });

    // Seed project with one video node and one deleted-node reference.
    let mut seed = Studio::open_project(proj.clone()).unwrap();
    let keep_node = seed
        .session
        .create(
            paida::canvas::Kind::Video,
            [300., 220.],
            "待恢复镜头",
            "霓虹倒影",
        )
        .unwrap();
    let deleted_node = 9999u64;
    seed.session.flush().unwrap();
    let pkey = project_key(&seed.session.root);
    drop(seed);

    let acct = account_hash(&url, "Authorization", "none");
    let mut rstore = ReceiptStore {
        version: 1,
        receipts: Vec::new(),
    };
    for (ext, idem) in [("ext-rec-1", "idem-1"), ("ext-rec-2", "idem-2")] {
        rstore.upsert(Receipt {
            external_id: ext.into(),
            service_id: "mock-vid".into(),
            model: "motion-a".into(),
            driver: Driver::Openai,
            account_hash: acct.clone(),
            idempotency_key: idem.into(),
            status: ReceiptStatus::NeedsReconciliation,
            attempts: 1,
            consecutive_unknown: 1,
            needs_reconciliation: true,
            created_epoch_s: 10,
            updated_epoch_s: 10,
        });
    }
    rstore.save(&rpath).unwrap();

    let mut journal = TaskJournal::default();
    journal.upsert(JournalEntry {
        workflow: None,
        continuity: None,
        task_id: 7001,
        project_key: Some(pkey.clone()),
        scope: TaskScope::CanvasNode,
        node_id: Some(keep_node),
        kind: Some("video".into()),
        capability: Some(Capability::Video),
        service_id: "mock-vid".into(),
        model_id: Some("motion-a".into()),
        external_id: Some("ext-rec-1".into()),
        account_hash: Some(acct.clone()),
        idempotency_key: Some("idem-1".into()),
        prompt: "霓虹倒影".into(),
        seed: Some(1),
        originals: vec![],
        text_sources: Vec::new(),
        prior: None,
        previous_prompt: String::new(),
        status: "needs_reconciliation".into(),
        result_node_id: None,
        result_take_id: None,
        message: "上次中断，请只读核对".into(),
        created_epoch_s: 10,
        updated_epoch_s: 10,
    });
    journal.upsert(JournalEntry {
        workflow: None,
        continuity: None,
        task_id: 7002,
        project_key: Some(pkey),
        scope: TaskScope::CanvasNode,
        node_id: Some(deleted_node),
        kind: Some("video".into()),
        capability: Some(Capability::Video),
        service_id: "mock-vid".into(),
        model_id: Some("motion-a".into()),
        external_id: Some("ext-rec-2".into()),
        account_hash: Some(acct),
        idempotency_key: Some("idem-2".into()),
        prompt: "已删节点片段".into(),
        seed: Some(2),
        originals: vec![],
        text_sources: Vec::new(),
        prior: None,
        previous_prompt: String::new(),
        status: "interrupted".into(),
        result_node_id: None,
        result_take_id: None,
        message: "原节点已移除".into(),
        created_epoch_s: 11,
        updated_epoch_s: 11,
    });
    journal.save(&jpath).unwrap();

    // Reopen project: strictly ZERO POST and ZERO GET on startup.
    let mut studio = Studio::open_project(proj).unwrap();
    studio.session.services = video_catalogue(url);
    studio.session.selected = vec![keep_node];
    let size = (1370., 932.);
    let mut rt = Runtime::new(studio, view, size, Env::new(true, 1.));
    for _ in 0..4 {
        rt.frame(0.03);
    }
    assert_eq!(posts.load(Ordering::SeqCst), 0);
    assert_eq!(gets.load(Ordering::SeqCst), 0);
    assert_inside(&rt, "tasks-menu", size);
    assert_inside(&rt, &format!("reconcile-badge-{keep_node}"), size);

    // Open tasks center via tasks-menu and reconcile task 7001 into original node.
    click(&mut rt, "tasks-menu");
    for k in [
        "tasks-panel",
        "tasks-close",
        "task-reconcile-7001",
        "task-reconcile-new-7002",
        "task-dismiss-7001",
    ] {
        assert_inside(&rt, k, size);
    }
    click(&mut rt, "task-reconcile-7001");
    step_until(&mut rt, Duration::from_secs(15), |rt| {
        !rt.state.busy() && rt.state.board.get(keep_node).unwrap().roll.len() == 1
    });
    assert_eq!(posts.load(Ordering::SeqCst), 0);
    assert!(gets.load(Ordering::SeqCst) >= 2);

    // Reconcile deleted-node task 7002 as a brand new node.
    let before_nodes = rt.state.board.nodes.len();
    click(&mut rt, "task-reconcile-new-7002");
    step_until(&mut rt, Duration::from_secs(15), |rt| {
        !rt.state.busy() && rt.state.board.nodes.len() == before_nodes + 1
    });
    assert_eq!(posts.load(Ordering::SeqCst), 0);
    click(&mut rt, "tasks-close");
    assert!(rt.find("tasks-panel").is_none());

    drop(rt);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn compare_and_tasks_render_cleanly_in_day_and_night_across_viewports() {
    let mut studio = Studio::demo();
    studio.session.services = video_catalogue("http://127.0.0.1:9".into());
    for size in [(840., 560.), (1280., 800.), (1360., 850.), (1370., 932.)] {
        for dark in [false, true] {
            let mut rt = Runtime::new(Studio::demo(), view, size, Env::new(dark, 1.));
            rt.state.session.services = studio.session.services.clone();
            rt.frame(0.02);
            // Tasks panel bounds
            assert_inside(&rt, "tasks-menu", size);
            assert_inside(&rt, "service-settings", size);
            assert_inside(&rt, "mcp-menu", size);
            click(&mut rt, "tasks-menu");
            assert_inside(&rt, "tasks-panel", size);
            assert_inside(&rt, "tasks-close", size);
            click(&mut rt, "tasks-close");

            // Compare A/B & Grid bounds
            click(&mut rt, "video-takes-3");
            for k in [
                "close-history",
                "compare-mode-ab",
                "compare-mode-grid",
                "compare-retake",
                "prev-take",
                "next-take",
                "choose-3-2",
                "compare-strip-1",
                "compare-strip-2",
            ] {
                assert_inside(&rt, k, size);
            }
            click(&mut rt, "compare-mode-grid");
            for k in ["close-history", "choose-3-2", "prev-take", "next-take"] {
                assert_inside(&rt, k, size);
            }
            click(&mut rt, "close-history");

            // Also verify ChromeInsets avoidance when production shell is enabled.
            let tmp_lib = tmp_dir(&format!("insets-{}-{}", size.0 as u32, u8::from(dark)));
            let mut shell_studio = Studio::home(tmp_lib.clone());
            let vid =
                shell_studio
                    .board
                    .add(paida::canvas::Kind::Video, [120., 120.], "窗口避让测试");
            shell_studio.board.receive(
                vid,
                paida::video::Clip::new(1, "samples/window.mp4".into(), [512, 288], 2.),
            );
            shell_studio.board.receive(
                vid,
                paida::video::Clip::new(2, "samples/turn.mp4".into(), [512, 288], 2.),
            );
            shell_studio.compare = Some((vid, 0));
            let mut shell_rt = Runtime::new(shell_studio, view, size, Env::new(dark, 1.));
            shell_rt.frame(0.02);
            let [bx, _, _, _] = shell_rt.presented("close-history").unwrap().0;
            let [rx, _, rw, _] = shell_rt.presented("compare-retake").unwrap().0;
            if cfg!(target_os = "macos") {
                assert!(
                    bx >= 90.,
                    "macOS close-history overlapped traffic lights: {bx}"
                );
            }
            if cfg!(target_os = "windows") {
                assert!(
                    rx + rw <= size.0 - 184. + 0.5,
                    "Windows compare-retake overlapped caption buttons: {}",
                    rx + rw
                );
            } else {
                assert!(rx + rw <= size.0 - 20. + 0.5);
            }
            drop(shell_rt);
            let _ = fs::remove_dir_all(tmp_lib);

            // Video preflight review bounds
            click(&mut rt, "node-params-trigger");
            click(&mut rt, "node-generation-options");
            for k in [
                "generation-options",
                "review-model-prev",
                "review-model-next",
                "review-count-1",
                "review-count-4",
                "review-sec-4",
                "back-canvas",
                "generation-options-submit",
            ] {
                assert_inside(&rt, k, size);
            }
            click(&mut rt, "back-canvas");
        }
    }
}
