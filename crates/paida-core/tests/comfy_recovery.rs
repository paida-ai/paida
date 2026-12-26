//! A real process exit between ComfyUI acceptance and a GET-only recovery.
#[path = "../../paida-generation/tests/support/mod.rs"]
mod support;

use paida_core::{
    Session,
    canvas::{Id, Kind},
    generation::{Capability, Catalogue, Driver, Profile, Settings, Workflow},
    jobs::Receipt,
    project::uid,
    render::Options,
};
use serde_json::json;
use std::{
    fs,
    path::Path,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const FIRST: &[u8] = include_bytes!("../../../samples/turn.mp4");
const SECOND: &[u8] = include_bytes!("../../../samples/window.mp4");
const PHOTO: &[u8] = include_bytes!("../../../samples/turn.poster.png");
const PHASE: &str = "PAIDA_TEST_COMFY_RESTART";
const PORT: &str = "PAIDA_TEST_COMFY_PORT";

fn session(project: &Path) -> Session {
    let mut session = Session::open(project.to_owned()).unwrap();
    let mut profile = Profile::new(Driver::Comfyui, "mixed".into());
    profile.name = "Mixed workflow".into();
    let port: u16 = std::env::var(PORT).unwrap().parse().unwrap();
    profile.base_url = format!("http://127.0.0.1:{port}");
    profile.capabilities = vec![Capability::Image, Capability::ImageToVideo];
    profile.model = "fixture".into();
    profile.poll_ms = 100;
    profile.workflow = Some(
        Workflow::import(json!({
            "1": {"class_type":"CLIPTextEncode", "inputs":{"text":"{{prompt}}"}},
            "2": {"class_type":"LoadImage", "inputs":{"image":"{{image}}"}},
            "3": {"class_type":"SaveImage", "inputs":{}},
            "4": {"class_type":"SaveVideo", "inputs":{}},
            "5": {"class_type":"RandomNoise", "inputs":{"noise_seed":"{{seed}}"}}
        }))
        .unwrap(),
    );
    session.services = Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults: [(Capability::ImageToVideo, "mixed".into())].into(),
    })
    .unwrap();
    session
}

fn wait(s: &mut Session, task: Id, accepted_only: bool) -> Receipt {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        s.collect_media();
        let receipt = s.jobs.receipt(task).unwrap();
        if receipt.status != "running" {
            assert!(!accepted_only);
            assert_eq!(receipt.status, "completed", "{receipt:?}");
            return receipt.clone();
        }
        if accepted_only && receipt.external_id.as_deref() == Some("b") {
            return receipt.clone();
        }
        assert!(Instant::now() < deadline, "stalled task: {receipt:?}");
        thread::sleep(Duration::from_millis(10));
    }
}

fn shoot(s: &mut Session, node: Id, photo: Id, seed: u32) -> Id {
    s.generate(
        node,
        Kind::Video,
        "Hold this framing",
        Options {
            references: Some(vec![photo]),
            seed: Some(seed),
            ..Default::default()
        },
    )
    .unwrap()
}

fn submit(project: &Path) -> ! {
    let mut s = session(project);
    let import = s.upload(None, "png", PHOTO.to_vec()).unwrap();
    let photo = wait(&mut s, import, false).node_id.unwrap();
    let node = s
        .create(Kind::Video, [600., 100.], "Test take", "")
        .unwrap();
    s.link(photo, node, true).unwrap();
    s.flush().unwrap();
    let a = shoot(&mut s, node, photo, 101);
    let first = wait(&mut s, a, false);
    assert_eq!(first.external_id.as_deref(), Some("a"));
    assert_eq!(
        s.node(node).unwrap().roll.main().unwrap().id,
        first.take_id.unwrap()
    );
    s.flush().unwrap();
    let b = shoot(&mut s, node, photo, 202);
    assert_eq!(wait(&mut s, b, true).status, "running");
    // Exit only this disposable project host. The test server is in the parent.
    std::process::exit(0);
}

fn reconcile(project: &Path) {
    let mut s = session(project);
    let recoverable = s.list_tasks(false, true);
    assert_eq!(recoverable.len(), 1);
    let interrupted = &recoverable[0];
    assert_eq!(interrupted.status, "interrupted");
    assert_eq!(interrupted.external_id.as_deref(), Some("b"));
    let node = interrupted.node_id.unwrap();
    let first = s.node(node).unwrap().roll.main().unwrap().clone();
    assert_eq!(fs::read(project.join(&first.file)).unwrap(), FIRST);
    let query = s.reconcile_task(interrupted.task_id, false).unwrap();
    let second = wait(&mut s, query, false).take_id.unwrap();
    assert_ne!(first.id, second);
    let original = s.jobs.receipt(interrupted.task_id).unwrap();
    assert_eq!(original.status, "completed");
    assert_eq!(original.take_id, Some(second));
    assert!(!original.recoverable);
    assert!(s.reconcile_task(interrupted.task_id, false).is_err());
    s.flush().unwrap();
    drop(s);

    let s = session(project);
    let roll = &s.node(node).unwrap().roll;
    assert_eq!(roll.len(), 2);
    assert_eq!(roll.main(), Some(&first));
    assert_eq!(fs::read(project.join(&first.file)).unwrap(), FIRST);
    let recovered = roll.clip(second).unwrap();
    assert_eq!(fs::read(project.join(&recovered.file)).unwrap(), SECOND);
    let origin = recovered.generation.as_ref().unwrap();
    assert_eq!(origin.capability, Capability::ImageToVideo);
    assert_eq!(origin.seed, Some(202));
    assert_eq!(first.generation.as_ref().unwrap().seed, Some(101));
    assert_eq!(origin.references.len(), 1);
    assert_eq!(origin.references, first.generation.unwrap().references);
    assert!(s.list_tasks(false, true).is_empty());
}

#[test]
fn recovering_second_video_from_preview_and_movie_never_reposts_or_reselects() {
    if let Ok(mode) = std::env::var(PHASE) {
        let parent = std::env::current_dir().unwrap();
        assert_eq!(
            parent.parent().unwrap().canonicalize().unwrap(),
            std::env::temp_dir().canonicalize().unwrap()
        );
        assert!(
            parent
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("paida-comfy-")
        );
        let project = parent.join("project");
        if mode == "submit" {
            submit(&project);
        }
        assert_eq!(mode, "reconcile");
        reconcile(&project);
        return;
    }
    let base = std::env::temp_dir().join(format!("paida-comfy-{}", uid()));
    fs::create_dir(&base).unwrap();
    let resumed = Arc::new(AtomicBool::new(false));
    let ready = Arc::clone(&resumed);
    let routes = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&routes);
    let (url, stop) = support::mock_server(move |_, request| {
        let route = format!("{} {}", request.method, request.target);
        let mut requests = log.lock().unwrap();
        requests.push(route.clone());
        let data = match route.as_str() {
            "POST /upload/image" => json!({"name":"reference.png"}),
            "POST /prompt" => {
                let count = requests.iter().filter(|r| *r == "POST /prompt").count();
                let payload: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
                let graph = &payload["prompt"];
                assert_eq!(graph["1"]["inputs"]["text"], "Hold this framing");
                assert_eq!(graph["2"]["inputs"]["image"], "reference.png");
                assert_eq!(graph["5"]["inputs"]["noise_seed"], count * 101);
                json!({"prompt_id": if count == 1 { "a" } else { "b" }})
            }
            "GET /history/b" if !ready.load(Ordering::Acquire) => json!({}),
            "GET /history/a" | "GET /history/b" => {
                let id = route.rsplit('/').next().unwrap();
                json!({(id): {"status": {"completed": true}, "outputs": {
                    "3": {"images": [{"filename": "preview.png"}]},
                    "4": {"videos": [{"filename": format!("{id}.mp4")}]}
                }}})
            }
            raw if raw.starts_with("GET /view?filename=a.mp4&") => {
                return (200, "video/mp4", vec![], FIRST.to_vec());
            }
            raw if raw.starts_with("GET /view?filename=b.mp4&") => {
                return (200, "video/mp4", vec![], SECOND.to_vec());
            }
            _ => return (400, "application/json", vec![], b"{}".to_vec()),
        };
        (
            200,
            "application/json",
            vec![],
            serde_json::to_vec(&data).unwrap(),
        )
    });
    let mut split = 0;
    for mode in ["submit", "reconcile"] {
        if mode == "reconcile" {
            split = routes.lock().unwrap().len();
            resumed.store(true, Ordering::Release);
        }
        let child = Command::new(std::env::current_exe().unwrap())
            .current_dir(&base)
            .args(["--exact", thread::current().name().unwrap(), "--nocapture"])
            .env(PHASE, mode)
            .env(PORT, url.rsplit(':').next().unwrap())
            .env("PAIDA_NO_KEYCHAIN", "1")
            .env("PAIDA_GENERATION_CONFIG", base.join("catalogue.json"))
            .env("PAIDA_DIALOGUE_DB", base.join("dialogue.sqlite"))
            .env("PAIDA_TASK_JOURNAL_PATH", base.join("tasks.json"))
            .env("PAIDA_RECEIPTS_PATH", base.join("receipts.json"))
            .output()
            .unwrap();
        assert!(
            child.status.success()
                && (mode == "submit"
                    || String::from_utf8_lossy(&child.stdout).contains("1 passed")),
            "{mode}: {}",
            String::from_utf8_lossy(&child.stderr)
        );
    }
    stop.store(true, Ordering::Release);
    let requests = routes.lock().unwrap();
    assert_eq!(requests.iter().filter(|r| *r == "POST /prompt").count(), 2);
    assert_eq!(
        requests
            .iter()
            .filter(|r| *r == "POST /upload/image")
            .count(),
        2
    );
    assert_eq!(requests.len(), split + 2, "{requests:?}");
    assert_eq!(requests[split], "GET /history/b");
    assert!(requests[split + 1].starts_with("GET /view?filename=b.mp4&"));
    assert!(!requests.iter().any(|r| r.contains("preview.png")));
    fs::remove_dir_all(base).unwrap();
}
