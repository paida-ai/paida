//! Exercise the same editor and command path as the desktop. No external
//! credentials, model downloads, user project, or provider is involved.
mod recovery;
use super::*;
use loopback::{request, respond};
use progress::{isolated, stage_text, wait_for};
use serde_json::{Value, json};
use shot_ui::fixtures::tela_profile;
use std::{
    io::Write,
    net::{TcpListener, TcpStream},
};

fn setup(rt: &mut Runtime<Studio>, p: Profile) {
    rt.state.session.services = fixtures::catalogue(p);
    rt.poll = Some(crate::studio::poll);
    rt.invalidate();
    rt.frame(0.02);
}

fn open_video(p: Profile) -> (Temp, Runtime<Studio>) {
    let (tmp, mut rt) = boot((1370., 932.), true, None);
    setup(&mut rt, p);
    rt.state.open_creation(CreateMode::Video);
    update(&mut rt);
    (tmp, rt)
}

fn endpoint() -> (TcpListener, Profile) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut p = tela_profile();
    p.base_url = format!("http://{}", listener.local_addr().unwrap());
    p.poll_ms = 180;
    (listener, p)
}

fn receive(rt: &mut Runtime<Studio>, listener: &TcpListener, expected: &str) -> (TcpStream, Value) {
    let start = Instant::now();
    let mut stream = loop {
        match listener.accept() {
            Ok((s, _)) => break s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(
                    start.elapsed() < Duration::from_secs(35),
                    "waiting for {expected}: {:?} {:?} {}",
                    rt.state.session.list_tasks(true, false),
                    rt.state.gen_ui.creation.error,
                    rt.state.session.jobs.message
                );
                std::thread::sleep(Duration::from_millis(10));
                rt.frame(1. + start.elapsed().as_secs_f64());
            }
            Err(e) => panic!("{e}"),
        }
    };
    let (path, body) = request(&mut stream);
    assert_eq!(path, expected);
    let data = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap()
    };
    (stream, data)
}

fn silent(listener: &TcpListener) {
    assert!(matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock));
}

fn check_output(rt: &Runtime<Studio>, key: &str, sections: &[&str]) {
    let line = stage_text(rt, key);
    for text in sections {
        assert!(line.contains(text), "{key} is missing {text}: {line}");
    }
}

#[test]
fn long_tagged_prompts_scroll_inside_generation_options_without_moving_the_canvas() {
    for (size, dark) in [((840., 560.), true), ((1370., 932.), false)] {
        let (listener, p) = endpoint();
        let (_tmp, mut rt, first, _, _) = canvas::scene(size, dark);
        setup(&mut rt, p);
        let text = format!(
            "沿用@图片[{first}]，{}镜头结束。",
            "电车驶过，车灯倒映在积水中。".repeat(28)
        );
        rt.state.draft.input = crate::studio::panel::media_editor(&text);
        rt.invalidate();
        rt.frame(0.02);
        click(&mut rt, "node-params-trigger");
        click(&mut rt, "node-generation-options");
        let [bx, by, bw, bh] = inside(&rt, "review-prompt-box", size);
        let [x, y, w, h] = inside(&rt, "review-prompt-scroll", size);
        let mode = inside(&rt, "review-mode-reference", size);
        assert!(x > bx && y > by && x + w < bx + bw && y + h < by + bh);
        assert!(mode[1] >= by + bh);
        let button = inside(&rt, "generation-options-submit", size);
        let view = rt.state.session.board.view;
        let scroll_y =
            |rt: &Runtime<Studio>| rt.scroll_offset_f64("review-prompt-scroll").unwrap().1;
        let start = scroll_y(&rt);
        rt.wheel(x + w * 0.5, y + h * 0.5, -80.);
        for _ in 0..6 {
            rt.frame(0.02);
        }
        assert!(scroll_y(&rt) > start);
        assert_eq!(rt.state.session.board.view, view);
        assert_eq!(rt.state.gen_ui.review.as_ref().unwrap().prompt.text, text);
        assert_eq!(inside(&rt, "generation-options-submit", size), button);
        click(&mut rt, "review-preview");
        check_output(&rt, "review-preview-body", &["<Picture 1>", "镜头结束。"]);
        click(&mut rt, "review-preview-back");
        click(&mut rt, "back-canvas");
        silent(&listener);
    }
}

#[test]
fn canvas_keeps_role_when_a_single_picture_moves_between_reference_and_anchor() {
    let (listener, p) = endpoint();
    let size = (1370., 932.);
    let (_tmp, mut rt, first, last, target) = canvas::scene(size, false);
    setup(&mut rt, p);
    click(&mut rt, "node-params-trigger");
    inside(&rt, "shot-output-size", size);
    inside(&rt, "shot-output-timing", size);
    click(&mut rt, "shot-ratio-9:16");
    click(&mut rt, "shot-resolution-720P");
    click(&mut rt, "node-generation-options");
    let plan = |rt: &Runtime<Studio>| {
        let review = rt.state.gen_ui.review.as_ref().unwrap();
        assert_eq!(review.id, target);
        let cached = review.plan_cache.as_ref().unwrap();
        assert!(cached.plan_error.is_none(), "{:?}", cached.plan_error);
        cached.workflow.clone().unwrap()
    };
    let reference = plan(&rt);
    assert_eq!(reference.capability, Capability::ReferenceToVideo);
    assert_eq!(
        reference.dimensions,
        Some(Dimensions {
            width: 736,
            height: 1280
        })
    );
    assert_eq!((reference.seconds, reference.frames), (Some(2), Some(56)));
    check_output(
        &rt,
        "review-summary",
        &["736 × 1280", "目标 2 秒", "56 帧", "2.33 秒"],
    );
    click(&mut rt, "back-canvas");
    click(&mut rt, "node-video-mode-trigger");
    click(&mut rt, "video-mode-first_last_frame");
    click(&mut rt, "slot-first-frame");
    click(&mut rt, &format!("keyframe-opt-{first}"));
    click(&mut rt, "node-prompt");
    rt.ime(Ime::Commit("移到窗边".into()));
    rt.frame(0.02);
    click(&mut rt, "node-params-trigger");
    click(&mut rt, "node-generation-options");
    assert_eq!(plan(&rt).capability, Capability::ImageToVideo);
    assert_eq!(rt.state.gen_ui.review.as_ref().unwrap().uploads, [first]);
    click(&mut rt, "back-canvas");
    click(&mut rt, "slot-last-frame");
    click(&mut rt, &format!("keyframe-opt-{last}"));
    click(&mut rt, "node-params-trigger");
    click(&mut rt, "node-generation-options");
    assert_eq!(plan(&rt).capability, Capability::FirstLastFrame);
    assert_eq!(
        rt.state.gen_ui.review.as_ref().unwrap().uploads,
        [first, last]
    );
    click(&mut rt, "back-canvas");
    click(&mut rt, "node-video-mode-trigger");
    click(&mut rt, "video-mode-reference");
    click(&mut rt, "node-params-trigger");
    click(&mut rt, "node-generation-options");
    assert_eq!(plan(&rt), reference);
    assert_eq!(rt.state.gen_ui.review.as_ref().unwrap().uploads, [first]);
    silent(&listener);
}

#[test]
fn unified_model_only_shows_sound_for_video_and_resolves_each_edited_dimension() {
    let (listener, p) = endpoint();
    let (_tmp, mut rt) = open_video(p);
    input(&mut rt, "海面微光");
    click(&mut rt, "create-ratio-btn");
    check_output(&rt, "shot-output-size", &["672 × 384"]);
    check_output(&rt, "shot-output-timing", &["56 帧", "24 fps", "2.33 秒"]);
    click(&mut rt, "shot-ratio-9:16");
    click(&mut rt, "shot-resolution-720P");
    check_output(&rt, "shot-output-size", &["736 × 1280"]);
    click(&mut rt, "shot-seconds-5");
    check_output(&rt, "shot-output-timing", &["124 帧", "5.17 秒"]);
    click(&mut rt, "create-ratio-btn");
    click(&mut rt, "create-audio-toggle");
    let video = rt.state.prepare_creation().unwrap();
    let plan = video.prepared.workflow.unwrap();
    assert_eq!(
        plan.dimensions,
        Some(Dimensions {
            width: 736,
            height: 1280
        })
    );
    assert_eq!(plan.generate_audio, Some(false));
    assert_eq!((plan.seconds, plan.frames), (Some(5), Some(124)));
    assert_ne!(plan.seed, Some(0));
    assert_eq!(video.params.dimensions, None);
    rt.state.open_creation(CreateMode::Image);
    update(&mut rt);
    input(&mut rt, "海面微光");
    assert!(rt.find("create-audio-toggle").is_none());
    click(&mut rt, "create-ratio-btn");
    check_output(&rt, "shot-output-size", &["672 × 384"]);
    assert!(rt.presented("shot-output-timing").is_none());
    let image = rt
        .state
        .prepare_creation()
        .unwrap()
        .prepared
        .workflow
        .unwrap();
    let line = shot_ui::planned_output(&image).unwrap();
    assert!(!line.contains("音轨") && !line.contains("秒") && !line.contains("帧"));
    assert!(image.generate_audio.is_none());
    silent(&listener);
}

#[test]
fn one_canvas_click_sends_the_selected_image_video_and_audio_as_distinct_lists() {
    isolated(|| send_canvas_references(false));
}

#[test]
fn reloaded_shot_keeps_explicit_media_when_switching_to_the_tela_model() {
    isolated(|| send_canvas_references(true));
}

fn send_canvas_references(change_model: bool) {
    let (listener, p) = endpoint();
    let size = (1370., 932.);
    let (tmp, mut rt, first, _, target) = canvas::scene(size, !change_model);
    if !change_model {
        setup(&mut rt, p.clone());
    }
    let (movie, sound) = canvas::attach_av(&tmp, &mut rt, target);
    for (id, kind) in [(first, "图片"), (movie, "视频"), (sound, "音频")] {
        // Each selection reorders the strip. Use Rune's visible hit target
        // after layout settles, as in a recorded desktop click.
        rt.click(&format!("ref-{id}"));
        assert!(
            rt.state
                .draft
                .input
                .text
                .contains(&format!("@{kind}[{id}]")),
            "missing {kind} {id} in {}",
            rt.state.draft.input.text
        );
    }
    if change_model {
        rt.state.sync_text();
        let serialized = rt.state.board.to_json().unwrap();
        let saved = crate::canvas::Board::from_json(&serialized).unwrap();
        let selected = saved.get(target).unwrap().shot.as_deref().unwrap();
        assert_eq!(selected.service_id.as_deref(), Some("flow-local"));
        assert_eq!(selected.video_reference_ids, [movie]);
        assert_eq!(selected.audio_reference_ids, [sound]);
        rt.state.draft = crate::studio::panel::Draft::new(&saved, Some(target));
        rt.state.session.board = saved;
        setup(&mut rt, p);
        click(&mut rt, "pick-provider");
        click(&mut rt, "node-model-opt-0");
        rt.state.sync_text();
    }
    let prefs = rt.state.draft.prefs_for(target).unwrap();
    assert_eq!(prefs.service_id.as_deref(), Some("local-video"));
    assert_eq!(prefs.model_id.as_deref(), Some("shot"));
    assert_eq!(prefs.video_reference_ids, [movie]);
    assert_eq!(prefs.audio_reference_ids, [sound]);
    silent(&listener);
    let prompt_key = format!("node-content-{target}");
    let idle = inside(&rt, &prompt_key, size);
    click(&mut rt, "generate");
    assert!(rt.state.gen_ui.review.is_none());
    wait_for(&mut rt, |s| !s.checking_media(target));
    assert_ne!(rt.state.jobs.message, "正在检查参考素材");
    assert!(
        !rt.state.jobs.generating_all(target).is_empty(),
        "{}",
        rt.state.session.jobs.message
    );
    let (stream, body) = receive(&mut rt, &listener, "/v1/videos");
    let [_, top, _, height] = inside(&rt, &format!("working-{target}"), size);
    let active = inside(&rt, &prompt_key, size);
    assert!(active[1] > top + height && active[1] > idle[1]);
    let prompt = body["prompt"].as_str().unwrap();
    for marker in ["<Picture 1>", "<Video 1>", "<Audio 1>"] {
        assert!(prompt.contains(marker), "{prompt}");
    }
    for (field, mime) in [
        ("refs", "image/"),
        ("videos", "video/"),
        ("audios", "audio/"),
    ] {
        let one = body[field].as_array().unwrap();
        assert_eq!(one.len(), 1);
        if field == "videos" {
            // Studio 12.11 Tela H3 defaults reference videos to Balanced (0.23mp).
            let data = one[0]
                .as_str()
                .or_else(|| one[0].get("data").and_then(|v| v.as_str()))
                .unwrap();
            assert!(data.starts_with(&format!("data:{mime}")), "{one:?}");
            assert_eq!(one[0]["size"], "0.23mp");
        } else {
            assert!(
                one[0]
                    .as_str()
                    .unwrap()
                    .starts_with(&format!("data:{mime}"))
            );
        }
    }
    assert_eq!(body["size"], "672x384");
    for key in [
        "first_frame",
        "last_frame",
        "aspect_ratio",
        "resolution",
        "generate_audio",
    ] {
        assert!(body.get(key).is_none(), "{key}");
    }
    respond(stream, "400 Bad Request", json!({"error":"local test"}));
    wait_for(&mut rt, |s| !s.busy());
    assert!(rt.state.gen_ui.review.is_none());
    silent(&listener);
}

#[test]
fn one_standalone_click_shows_resolved_output_during_queue_result_and_draft_restore() {
    isolated(|| {
        let (listener, p) = endpoint();
        let (_tmp, mut rt) = open_video(p.clone());
        rt.state.gen_ui.creation.refs.push(image(76));
        update(&mut rt);
        input(&mut rt, "看向窗外");
        silent(&listener);
        click(&mut rt, "create-send-btn");
        let (stream, body) = receive(&mut rt, &listener, "/v1/videos");
        assert_eq!(body["size"], "672x384");
        assert_eq!(body["refs"].as_array().unwrap().len(), 1);
        assert!(body.get("first_frame").is_none());
        assert!(body["seed"].as_u64().unwrap() > 0);
        let summary = ["672 × 384", "目标 2 秒", "56 帧", "2.33 秒", "成片音轨开启"];
        check_output(&rt, "create-stage-spec", &summary);
        respond(stream, "200 OK", json!({"id":"test129","status":"queued"}));
        let (stream, _) = receive(&mut rt, &listener, "/v1/videos/test129");
        wait_for(&mut rt, |s| {
            s.gen_ui
                .creation
                .active_job
                .as_ref()
                .is_some_and(|j| j.stage.contains("排队"))
        });
        assert!(stage_text(&rt, "create-stage").contains("排队"));
        respond(
            stream,
            "200 OK",
            json!({"id":"test129","status":"in_progress","progress":42}),
        );
        let (stream, _) = receive(&mut rt, &listener, "/v1/videos/test129");
        wait_for(&mut rt, |s| {
            s.gen_ui
                .creation
                .active_job
                .as_ref()
                .is_some_and(|j| j.percent == Some(42))
        });
        assert!(stage_text(&rt, "create-stage").contains("42%"));
        respond(
            stream,
            "200 OK",
            json!({"id":"test129","status":"completed"}),
        );
        let (mut stream, _) = receive(&mut rt, &listener, "/v1/videos/test129/content");
        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../samples/window.mp4"
        ));
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: video/mp4\r\nConnection: close\r\n\r\n",bytes.len()).unwrap();
        stream.write_all(bytes).unwrap();
        drop(stream);
        wait_for(&mut rt, |s| s.gen_ui.creation.active_job.is_none());
        let cs = &rt.state.gen_ui.creation;
        assert_eq!(cs.history.len(), 1);
        assert_eq!(
            cs.history[0].status,
            HistoryStatus::Succeeded,
            "{:?}",
            cs.history[0].error
        );
        check_output(&rt, "create-result-spec", &summary);
        let mut changed = p;
        changed.models[0].tela.as_mut().unwrap().default_seconds = 8;
        setup(&mut rt, changed);
        check_output(&rt, "create-result-spec", &summary);
        click(&mut rt, "reuse-generation");
        let plan = rt.state.prepare_creation().unwrap();
        assert!(plan.params.seconds.is_none());
        assert_eq!(plan.prepared.request.seconds, Some(8));
        assert_eq!(
            plan.prepared.request.capability,
            Capability::ReferenceToVideo
        );
        assert_eq!(plan.shot.refs.len(), 1);
        silent(&listener);
    });
}

#[test]
fn confirmed_remote_failure_never_becomes_an_ambiguous_charge_or_a_retry() {
    isolated(|| {
        let (listener, p) = endpoint();
        let (_tmp, mut rt) = open_video(p);
        input(&mut rt, "海边的空长椅");
        click(&mut rt, "create-send-btn");
        let (stream, _) = receive(&mut rt, &listener, "/v1/videos");
        respond(
            stream,
            "200 OK",
            json!({"id":"failure129","status":"queued"}),
        );
        let (stream, _) = receive(&mut rt, &listener, "/v1/videos/failure129");
        respond(
            stream,
            "200 OK",
            json!({
                "id":"failure129","status":"failed",
                "error":{"message":"out of memory /private/project/synthetic.never-show"}
            }),
        );
        wait_for(&mut rt, |s| s.gen_ui.creation.active_job.is_none());
        let cs = &rt.state.gen_ui.creation;
        assert_eq!(cs.history.len(), 1);
        assert_eq!(cs.history[0].status, HistoryStatus::RemoteFailed);
        assert!(cs.recoverable.is_empty());
        assert!(cs.status.contains("失败") && !cs.status.contains("不明"));
        let error = cs.history[0].error.as_deref().unwrap();
        assert!(
            error.contains("内存") && !error.contains("synthetic"),
            "{error}"
        );
        let text = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            text.contains("生成失败") && !text.contains("状态不明") && !text.contains("synthetic"),
            "{text}"
        );
        silent(&listener);
    });
}
