//! Phase-09 desktop integration tests: 3-column Settings dialog (Day/Night),
//! standalone Creation page with all 8 visual tweaks, direct generation,
//! controlled mock HTTP generation, strict `paida-service` handoff, no auto-retry,
//! and strict separation of credentials/URLs from project JSON & `desktop.json`.
#[path = "support/isolated_device.rs"]
mod isolated_device;
use paida::studio::{Studio, view};
use paida_generation::{
    AudioControl, Capability, Catalogue, Driver, ModelEntry, ModelModality, ModelSource,
    PROVIDER_PRESETS, Profile, Settings,
};
use rune::{Env, Ime, Runtime};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

// Minimal valid 1x1 RGB PNG (67 bytes).
const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x08, 0xd7, 0x63, 0xf8, 0xcf, 0xc0, 0x00,
    0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xdd, 0x8d, 0xb0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

fn tmp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("paida-g09-{tag}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&d).unwrap();
    d
}

fn mock_server<F>(handler: F) -> String
where
    F: Fn(&str) -> (u16, &'static str, Vec<u8>) + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut s = stream;
            let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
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
            let head = String::from_utf8_lossy(&buf).to_string();
            let (status, ctype, body) = handler(&head);
            let reason = if status == 200 { "OK" } else { "Server Error" };
            let resp = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes());
            let _ = s.write_all(&body);
            let _ = s.flush();
        }
    });
    format!("http://{addr}")
}

fn click(rt: &mut Runtime<Studio>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing key {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
}

fn step_until(
    rt: &mut Runtime<Studio>,
    limit: Duration,
    mut done: impl FnMut(&mut Runtime<Studio>) -> bool,
) {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        rt.state.poll_project_transition();
        rt.state.poll_creation_events();
        rt.state.collect_media();
        rt.invalidate();
        rt.frame(0.04);
        if done(rt) {
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out waiting for async UI state");
}

fn test_catalogue(img_url: String, vid_url: String) -> Catalogue {
    let mut img = Profile::new(Driver::Openai, "mock-img".into());
    img.name = "模拟生图".into();
    img.base_url = img_url;
    img.model = "painter-v1".into();
    img.capabilities = vec![Capability::Image, Capability::Edit];
    img.models = vec![ModelEntry {
        id: "painter-v1".into(),
        label: "画师 V1".into(),
        enabled: true,
        modality: ModelModality::Image,
        source: ModelSource::Manual,
        capabilities: vec![Capability::Image, Capability::Edit],
        audio_control: AudioControl::Unsupported,
        aspect_ratios: vec!["1:1".into(), "16:9".into()],
        resolutions: vec!["1.5K".into(), "2K".into()],
        image_profiles: vec![],
        edit_profiles: vec![],
        durations: vec![],
        max_input_images: Some(4),
        max_input_videos: Some(0),
        text_model: None,
        voices: vec![],
        tela: None,
        video_profiles: vec![],
        unlisted: false,
    }];

    let mut vid = Profile::new(Driver::Openai, "mock-vid".into());
    vid.name = "模拟视频".into();
    vid.base_url = vid_url;
    vid.model = "motion-v1".into();
    vid.capabilities = vec![
        Capability::Video,
        Capability::ImageToVideo,
        Capability::FirstLastFrame,
    ];
    vid.models = vec![ModelEntry {
        id: "motion-v1".into(),
        label: "动态 V1".into(),
        enabled: true,
        modality: ModelModality::Video,
        source: ModelSource::Catalog,
        capabilities: vec![
            Capability::Video,
            Capability::ImageToVideo,
            Capability::FirstLastFrame,
        ],
        audio_control: AudioControl::Toggle,
        aspect_ratios: vec!["16:9".into(), "9:16".into()],
        resolutions: vec!["720p".into(), "1080p".into()],
        image_profiles: vec![],
        edit_profiles: vec![],
        durations: vec![5, 10],
        max_input_images: Some(2),
        max_input_videos: Some(0),
        text_model: None,
        voices: vec![],
        tela: None,
        video_profiles: vec![],
        unlisted: true,
    }];
    Catalogue::new(Settings {
        version: 1,
        services: vec![img, vid],
        defaults: [
            (Capability::Image, "mock-img".into()),
            (Capability::Video, "mock-vid".into()),
        ]
        .into_iter()
        .collect(),
    })
    .unwrap()
}

#[test]
fn three_column_settings_dual_theme_search_and_presets() {
    if !isolated_device::in_private_device("three_column_settings_dual_theme_search_and_presets") {
        return;
    }
    let lib = tmp_dir("settings");
    let mut studio = Studio::home(lib.clone());
    studio.session.services =
        test_catalogue("http://127.0.0.1:9".into(), "http://127.0.0.1:9".into());
    let mut rt = Runtime::new(studio, view, (1360., 850.), Env::new(true, 1.));
    for _ in 0..4 {
        rt.frame(0.05);
    }

    // Open full-window Settings view and switch Day/Night appearances.
    click(&mut rt, "preferences");
    for _ in 0..8 {
        rt.frame(0.05);
    }
    assert!(rt.find("settings-view").is_some());
    assert!(rt.find("appearance-system").is_some());
    click(&mut rt, "appearance-day");
    click(&mut rt, "appearance-night");

    // Search settings rail and visit every section (zero network calls).
    click(&mut rt, "settings-sec-preferences");
    assert!(rt.find("restore-tabs").is_some());
    assert!(rt.find("reduce-motion").is_some());
    click(&mut rt, "settings-sec-mcp");
    assert!(rt.find("settings-mcp-toggle").is_some());
    click(&mut rt, "settings-sec-about");

    click(&mut rt, "settings-media-models");
    assert!(rt.find("providers-settings-pane").is_some());
    assert!(rt.find("provider-search").is_none());
    assert!(rt.find("providers-split-card").is_some());
    assert!(rt.find("cfg-fetch-models").is_some()); // single card shows model section directly
    click(&mut rt, "cfg-advanced-toggle");
    assert!(rt.find("cfg-origins").is_some());

    // Open inline template picker and confirm all 11 presets exist.
    click(&mut rt, "cfg-preset-open");
    assert!(rt.find("provider-template-picker").is_some());
    for preset in PROVIDER_PRESETS {
        assert!(
            rt.find(&format!("cfg-add-preset-{}", preset.id)).is_some(),
            "missing preset {}",
            preset.id
        );
    }
    click(&mut rt, "template-back");
    click(&mut rt, "settings-back");
    assert_eq!(rt.state.jobs.receipts().count(), 0);
    let _ = fs::remove_dir_all(lib);
}

#[test]
fn standalone_creation_preflight_mock_http_handoff_and_no_auto_retry() {
    if !isolated_device::in_private_device(
        "standalone_creation_preflight_mock_http_handoff_and_no_auto_retry",
    ) {
        return;
    }
    let lib = tmp_dir("creation");
    let img_posts = Arc::new(AtomicUsize::new(0));
    let img_c = img_posts.clone();
    let img_url = mock_server(move |head| {
        if head.starts_with("POST /v1/images/generations") {
            img_c.fetch_add(1, Ordering::SeqCst);
            (200, "image/png", TINY_PNG.to_vec())
        } else {
            (404, "application/json", br#"{}"#.to_vec())
        }
    });
    let vid_posts = Arc::new(AtomicUsize::new(0));
    let vid_c = vid_posts.clone();
    let video_request = Arc::new(std::sync::Mutex::new(String::new()));
    let seen = video_request.clone();
    let vid_url = mock_server(move |head| {
        if head.starts_with("POST /v1/videos") {
            *seen.lock().unwrap() = head.to_owned();
            vid_c.fetch_add(1, Ordering::SeqCst);
            (500, "application/json", br#"{"error":"boom"}"#.to_vec())
        } else {
            (404, "application/json", br#"{}"#.to_vec())
        }
    });

    let studio = Studio::home(lib.clone());
    let mut rt = Runtime::new(studio, view, (1360., 850.), Env::new(true, 1.));
    for _ in 0..4 {
        rt.frame(0.05);
    }

    // Create a real project tab so "添加到画布" can hand off via `paida-service`.
    click(&mut rt, "new-canvas");
    step_until(&mut rt, Duration::from_secs(10), |rt| {
        rt.state.session.storage.project.is_some() && !rt.state.project_transition_pending()
    });
    rt.state.session.services = test_catalogue(img_url.clone(), vid_url.clone());
    let project_root = rt.state.session.root.clone();
    let initial_nodes = rt.state.session.board.nodes.len();

    // Return to Home and enter standalone Image Creation page (project tab stays visible).
    click(&mut rt, "fixed-home");
    click(&mut rt, "nav-create-image");
    for k in [
        "creation-page",
        "creation-tab-image",
        "create-mode-btn",
        "create-model-btn",
        "create-ratio-btn",
        "create-count-btn",
        "create-send-btn",
        "create-expand-toggle",
        "guide-prev",
        "guide-next",
        "current-project",
    ] {
        assert!(rt.find(k).is_some(), "missing {k}");
    }

    // Model picker with search & capability chips.
    click(&mut rt, "create-model-btn");
    assert!(rt.find("model-search").is_some());
    assert!(rt.find("create-model-opt-0").is_some());
    click(&mut rt, "create-model-opt-0");

    // 3-section ratio/res/custom WxH popover.
    click(&mut rt, "create-ratio-btn");
    for k in [
        "create-ratio-0",
        "create-res-0",
        "create-dim-w",
        "create-dim-h",
        "create-dim-lock",
    ] {
        assert!(rt.find(k).is_some(), "missing {k}");
    }
    click(&mut rt, "create-dim-apply");

    // Horizontal count segmented bar 1..8.
    click(&mut rt, "create-count-btn");
    for n in 1..=8 {
        assert!(rt.find(&format!("create-count-{n}")).is_some());
    }
    click(&mut rt, "create-count-1");

    // Expanded input mode shows top strip & clear button.
    click(&mut rt, "create-expand-toggle");
    assert!(rt.find("create-clear-refs").is_some());
    click(&mut rt, "create-expand-toggle");

    // Editing and inspecting the resolved prompt must never submit generation.
    click(&mut rt, "create-prompt");
    rt.ime(Ime::Commit("雨夜霓虹街景".into()));
    rt.frame(0.02);
    click(&mut rt, "create-expand-toggle");
    click(&mut rt, "create-prompt-preview");
    assert!(rt.find("create-wire-card").is_some());
    click(&mut rt, "create-wire-back");
    click(&mut rt, "create-expand-toggle");
    assert_eq!(img_posts.load(Ordering::SeqCst), 0);

    // A single Generate click sends the request and stores the result outside the project.
    click(&mut rt, "create-send-btn");
    assert!(rt.find("create-confirm-dialog").is_none());
    assert!(rt.find("create-confirm-send").is_none());
    step_until(&mut rt, Duration::from_secs(10), |rt| {
        rt.find("create-to-canvas-1").is_some()
    });
    assert_eq!(img_posts.load(Ordering::SeqCst), 1);
    assert_eq!(rt.state.session.board.nodes.len(), initial_nodes);

    // Handoff through `Studio::commit_command` -> `Create` + `Import`.
    click(&mut rt, "create-to-canvas-1");
    step_until(&mut rt, Duration::from_secs(10), |rt| {
        !rt.state.session.busy() && rt.state.session.board.nodes.len() == initial_nodes + 1
    });
    rt.state.flush().unwrap();

    // Ensure project JSON never contains provider URLs or service identifiers.
    let canvas_json =
        fs::read_to_string(project_root.join("episodes/ep01/canvases/main.canvas.json")).unwrap();
    assert!(!canvas_json.contains(&img_url));
    assert!(!canvas_json.contains(&vid_url));
    assert!(!canvas_json.contains("mock-img"));

    // Switch to Video mode via dock mode selector -> video tab appears & dynamic audio toggle appears.
    click(&mut rt, "create-mode-btn");
    click(&mut rt, "create-pick-mode-1");
    assert!(rt.find("creation-tab-video").is_some());
    assert!(rt.find("create-audio-toggle").is_some());
    click(&mut rt, "create-audio-toggle");
    // Image and video drafts are independent. Supply the motion prompt in
    // the video editor and check that the image wording never leaks across.
    click(&mut rt, "create-prompt");
    rt.ime(Ime::Commit("Slow push-in over the road".into()));
    rt.frame(0.02);
    assert_eq!(vid_posts.load(Ordering::SeqCst), 0);
    click(&mut rt, "create-send-btn");
    assert!(rt.find("create-confirm-dialog").is_none());
    assert!(rt.find("create-confirm-send").is_none());
    step_until(&mut rt, Duration::from_secs(10), |rt| {
        rt.find("create-result-2").is_some()
    });
    // HTTP 500 -> Unknown error, strictly 1 POST (no auto-resend!).
    assert_eq!(vid_posts.load(Ordering::SeqCst), 1);
    let body = video_request.lock().unwrap();
    assert!(body.contains("Slow push-in over the road"));
    assert!(!body.contains("雨夜霓虹街景"));

    drop(rt);
    let _ = fs::remove_dir_all(lib);
}

#[test]
fn standalone_comfyui_binds_the_seed_that_preflight_promises() {
    if !isolated_device::in_private_device(
        "standalone_comfyui_binds_the_seed_that_preflight_promises",
    ) {
        return;
    }
    let lib = tmp_dir("comfy-seed");
    let seeds = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = seeds.clone();
    let url = mock_server(move |req| {
        if req.starts_with("POST /prompt ") {
            let body = req.split_once("\r\n\r\n").unwrap().1;
            let parsed: serde_json::Value = serde_json::from_str(body).unwrap();
            let seed = parsed["prompt"]["7"]["inputs"]["noise_seed"].as_u64();
            seen.lock().unwrap().push(seed);
            return (
                200,
                "application/json",
                br#"{"prompt_id":"paida11"}"#.to_vec(),
            );
        }
        if req.starts_with("GET /history/paida11 ") {
            return (200,"application/json",br#"{"paida11":{"status":{"completed":true},"outputs":{"8":{"images":[{"filename":"clip.png","type":"output","subfolder":""}]}}}}"#.to_vec());
        }
        if req.starts_with("GET /view?") {
            return (200, "image/png", TINY_PNG.to_vec());
        }
        (404, "application/json", b"{}".to_vec())
    });
    let mut profile = Profile::new(Driver::Comfyui, "comfy-11".into());
    profile.name = "本机工作流".into();
    profile.base_url = url;
    profile.capabilities = vec![Capability::Image];
    profile.poll_ms = 125;
    profile.workflow = Some(
        paida_generation::Workflow::import(serde_json::json!({
            "graph":{
                "1":{"class_type":"CLIPTextEncode","inputs":{"text":"{{prompt}}"}},
                "7":{"class_type":"RandomNoise","inputs":{"noise_seed":"{{seed}}"}},
                "8":{"class_type":"SaveImage","inputs":{"images":["7",0]}}
            },
            "output_node":"8"
        }))
        .unwrap(),
    );
    let mut state = Studio::home(lib.clone());
    state.session.services = Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults: [(Capability::Image, "comfy-11".to_owned())]
            .into_iter()
            .collect(),
    })
    .unwrap();
    let mut rt = Runtime::new(state, view, (1370., 932.), Env::new(true, 1.));
    rt.frame(0.02);
    click(&mut rt, "nav-create-image");
    click(&mut rt, "create-prompt");
    rt.ime(Ime::Commit("海边车站".into()));
    rt.frame(0.02);
    assert!(seeds.lock().unwrap().is_empty(), "no POST while editing");
    click(&mut rt, "create-send-btn");
    assert!(rt.find("create-confirm-dialog").is_none());
    assert!(rt.find("create-confirm-send").is_none());
    step_until(&mut rt, Duration::from_secs(8), |rt| {
        rt.find("create-result-1").is_some()
    });
    let received = seeds.lock().unwrap();
    assert_eq!(received.len(), 1, "exactly one workflow per click");
    assert!(received[0].is_some_and(|v| v < 2147483647));
    assert!(rt.find("create-to-canvas-1").is_some());
    drop(rt);
    fs::remove_dir_all(lib).unwrap();
}
