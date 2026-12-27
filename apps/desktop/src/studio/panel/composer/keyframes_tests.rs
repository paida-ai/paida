//! UI interaction, layout, and optional parameter editor tests for VideoMode (`首尾帧` / `全能参考`)
//! and in-card failed/retry lifecycle controls.
use super::keyframes;
use crate::{
    canvas::{Id, Kind},
    project::uid,
    studio::{Studio, view},
};
use paida_core::render::VideoMode;
use paida_generation::{
    Capability, Catalogue, Driver, ModelEntry, ModelModality, Profile, Settings,
};
use rune::{Cx, El, Env, Runtime};
use std::{
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

// Minimal valid 1x1 red PNG and 1x1 blue PNG.
const RED_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x08, 0xd7, 0x63, 0xf8, 0xcf, 0xc0, 0x00,
    0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xdd, 0x8d, 0xb0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];
const BLUE_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x18, 0xd3, 0x63, 0x60, 0x60, 0xf8, 0x0f,
    0x00, 0x01, 0x03, 0x01, 0x00, 0x65, 0x6b, 0x43, 0xcd, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

fn test_view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    view(s, cx).key_layer(crate::studio::on_key)
}

fn overlaps(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

fn setup_video_scene(
    size: (f32, f32),
    dark: bool,
    base_url: &str,
) -> (PathBuf, Runtime<Studio>, Id, Id, Id, Id) {
    let dir = std::env::temp_dir().join(format!("paida-keyframes-ui-{}", uid()));
    let mut s = Studio::open_project(dir.clone()).unwrap();
    let mut profile = Profile::new(Driver::Tela, "tela-ui".into());
    profile.name = "Tela Local".into();
    profile.base_url = base_url.to_owned();
    profile.capabilities = vec![
        Capability::Image,
        Capability::Edit,
        Capability::Video,
        Capability::ImageToVideo,
        Capability::FirstLastFrame,
        Capability::ReferenceToVideo,
    ];
    let mut model = ModelEntry::new("singularity-v3".into(), ModelModality::Video);
    model.label = "Singularity V3".into();
    model.capabilities = profile.capabilities.clone();
    model.durations = vec![2, 5];
    model.resolutions = vec!["720p".into()];
    model.aspect_ratios = vec!["16:9".into()];
    profile.models = vec![model];
    let defaults = profile
        .capabilities
        .iter()
        .map(|&c| (c, "tela-ui".into()))
        .collect();
    s.session.services = Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults,
    })
    .unwrap();

    let assets = dir.join("episodes/ep01/assets");
    std::fs::create_dir_all(&assets).unwrap();
    let write_png = |bytes: &[u8], name: &str| -> PathBuf {
        let rel = PathBuf::from("episodes/ep01/assets").join(name);
        std::fs::write(dir.join(&rel), bytes).unwrap();
        rel
    };
    let txt = s
        .create(Kind::Text, [60., 80.], "运镜", "Slow push-in")
        .unwrap();
    let img_a = s.create(Kind::Image, [60., 220.], "首帧图", "").unwrap();
    let img_b = s.create(Kind::Image, [60., 360.], "尾帧图", "").unwrap();
    let vid = s.create(Kind::Video, [420., 180.], "镜头", "").unwrap();
    for (nid, file) in [
        (img_a, write_png(RED_PNG, "a.png")),
        (img_b, write_png(BLUE_PNG, "b.png")),
    ] {
        let mut n = s.session.board.get(nid).unwrap().clone();
        n.image = Some(file);
        s.session.board.put(n);
    }
    s.link(txt, vid, true).unwrap();
    s.link(img_a, vid, true).unwrap();
    s.link(img_b, vid, true).unwrap();
    s.session.selected = vec![vid];
    s.after_edit();

    let mut rt = Runtime::new(s, test_view, size, Env::new(dark, 1.));
    rt.poll = Some(crate::studio::poll);
    rt.frame(0.);
    (dir, rt, txt, img_a, img_b, vid)
}

fn click(rt: &mut Runtime<Studio>, key: &str, t: &mut f64) {
    let (x, y) = rt
        .find(key)
        .unwrap_or_else(|| panic!("missing clickable {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    *t += 0.016;
    rt.frame(*t);
}

#[test]
fn video_mode_switch_keyframes_swap_and_review_preflight_in_dark_and_light() {
    for (size, dark) in [((1370., 932.), true), ((840., 560.), false)] {
        let (dir, mut rt, _txt, img_a, img_b, vid) =
            setup_video_scene(size, dark, "http://127.0.0.1:1");
        let mut t = 0.;

        assert!(rt.presented("node-video-mode-trigger").is_some());
        assert!(rt.presented("add-ref").is_some());
        let trigger = rt.presented("node-video-mode-trigger").unwrap().0;
        let params = rt.presented("node-params-trigger").unwrap().0;
        let gen_btn = rt.presented("generate").unwrap().0;
        assert!(!overlaps(trigger, params), "mode trigger overlaps params");
        assert!(!overlaps(trigger, gen_btn), "mode trigger overlaps send");

        click(&mut rt, "node-video-mode-trigger", &mut t);
        assert!(rt.presented("node-video-mode-popover").is_some());
        assert!(
            rt.find_by_role("button", "全能参考 · 引用素材与 @ 标记")
                .is_ok()
        );
        click(&mut rt, "video-mode-first_last_frame", &mut t);
        assert_eq!(
            rt.state.draft.prefs_for(vid).unwrap().video_mode,
            VideoMode::FirstLastFrame
        );
        assert!(rt.presented("slot-first-frame").is_some());
        assert!(rt.presented("swap-keyframes").is_some());
        assert!(rt.presented("slot-last-frame").is_some());
        assert!(
            rt.presented("node-ref-mention").is_none(),
            "@ button should hide in FirstLastFrame mode"
        );
        assert_eq!(
            keyframes::resolve_keyframes(&rt.state, vid),
            (Some(img_a), Some(img_b))
        );

        click(&mut rt, "swap-keyframes", &mut t);
        assert_eq!(
            keyframes::resolve_keyframes(&rt.state, vid),
            (Some(img_b), Some(img_a))
        );
        assert_eq!(rt.state.session.linked_images(vid), vec![img_a, img_b]);

        click(&mut rt, "node-params-trigger", &mut t);
        click(&mut rt, "node-generation-options", &mut t);
        assert!(rt.presented("generation-options").is_some());
        assert!(rt.presented("review-mode-first_last_frame").is_some());
        assert!(rt.presented("review-mode-reference").is_some());
        assert!(rt.presented("review-swap-frames").is_some());
        assert!(rt.presented("generation-options-submit").is_some());
        {
            let services = &rt.state.session.services;
            let rev = rt.state.gen_ui.review.as_ref().unwrap();
            assert_eq!(rev.video_mode, VideoMode::FirstLastFrame);
            assert_eq!(rev.capability(services), Capability::FirstLastFrame);
            assert_eq!(rev.uploads, vec![img_b, img_a]);
        }

        let first_x = rt.presented(&format!("ref-{img_b}")).unwrap().0[0];
        let last_x = rt.presented(&format!("ref-{img_a}")).unwrap().0[0];
        assert!(
            first_x < last_x,
            "the frame strip must follow the selected roles"
        );
        click(&mut rt, "review-swap-frames", &mut t);
        assert_eq!(rt.presented(&format!("ref-{img_a}")).unwrap().0[0], first_x);
        assert_eq!(rt.presented(&format!("ref-{img_b}")).unwrap().0[0], last_x);
        assert_eq!(
            rt.state.gen_ui.review.as_ref().unwrap().uploads,
            vec![img_a, img_b]
        );

        click(&mut rt, "review-mode-reference", &mut t);
        assert!(rt.elements().iter().any(|e| {
            !e.exiting && e.text.as_deref() == Some("全能参考  /  视频生成参数")
        }));
        {
            let services = &rt.state.session.services;
            let rev = rt.state.gen_ui.review.as_ref().unwrap();
            assert_eq!(rev.video_mode, VideoMode::Reference);
            assert_eq!(rev.capability(services), Capability::ReferenceToVideo);
        }

        // Cancelling review must not mutate the canvas node's saved video_mode.
        click(&mut rt, "back-canvas", &mut t);
        assert!(rt.presented("generation-options").is_none());
        assert_eq!(
            rt.state.draft.prefs_for(vid).unwrap().video_mode,
            VideoMode::FirstLastFrame
        );

        // Clearing first frame while keeping end frame must NOT promote end frame to start.
        keyframes::set_keyframe(&mut rt.state, vid, true, None);
        t += 0.016;
        rt.frame(t);
        assert_eq!(
            keyframes::resolve_keyframes(&rt.state, vid),
            (None, Some(img_a))
        );
        assert!(keyframes::keyframe_uploads(&rt.state, vid).is_empty());
        assert!(keyframes::has_missing_first_frame(&rt.state, vid));

        drop(rt);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn failed_generation_only_retries_on_an_explicit_click() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let (sends, calls) = std::sync::mpsc::channel();
    thread::spawn(move || {
        for _ in 0..2 {
            let (mut s, _) = listener.accept().unwrap();
            sends.send(()).unwrap();
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let body = br#"{"error":"mock failure"}"#;
            let resp = format!(
                "HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes());
            let _ = s.write_all(body);
        }
    });

    let (dir, mut rt, _txt, _img_a, _img_b, vid) =
        setup_video_scene((1370., 932.), true, &format!("http://{addr}"));
    let mut t = 0.;

    click(&mut rt, "generate", &mut t);
    assert!(rt.state.gen_ui.review.is_none());

    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        t += 0.05;
        rt.frame(t);
        if rt
            .state
            .session
            .jobs
            .latest_failed_generation(vid)
            .is_some()
        {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    assert!(
        rt.state
            .session
            .jobs
            .latest_failed_generation(vid)
            .is_some(),
        "expected failed generation receipt on node"
    );

    let failed_key = format!("failed-work-{vid}");
    let retry_key = format!("retry-work-{vid}");
    assert!(rt.presented(&failed_key).is_some());
    assert!(rt.presented(&retry_key).is_some());

    calls
        .recv_timeout(Duration::from_secs(2))
        .unwrap_or_else(|e| panic!("first POST missing ({e}): {}", rt.state.jobs.message));
    assert!(calls.try_recv().is_err());
    click(&mut rt, &retry_key, &mut t);
    assert!(rt.state.gen_ui.review.is_none());
    calls.recv_timeout(Duration::from_secs(5)).unwrap();
    let until = Instant::now() + Duration::from_secs(6);
    while rt.state.busy() && Instant::now() < until {
        t += 0.05;
        rt.frame(t);
        thread::sleep(Duration::from_millis(20));
    }
    assert!(!rt.state.busy());
    assert!(rt.state.jobs.latest_failed_generation(vid).is_some());
    assert_eq!(rt.state.jobs.receipts().count(), 2);

    drop(rt);
    let _ = std::fs::remove_dir_all(&dir);
}
