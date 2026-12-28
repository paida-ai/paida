//! Exercise the desktop submission, provider and receipt paths. The local
//! listener only returns our repository sample and cannot submit work elsewhere.
use super::*;
use crate::studio::tasks::LiveProgress;
use loopback::{request, respond};
use serde_json::json;
use std::{
    io::Write,
    net::TcpListener,
    sync::atomic::{AtomicU8, Ordering},
    thread,
};
use tungstenite::Message;

struct Fixture {
    address: String,
    phase: Arc<AtomicU8>,
    server: thread::JoinHandle<()>,
}

impl Fixture {
    fn start(websocket: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let phase = Arc::new(AtomicU8::new(0));
        let control = phase.clone();
        let server = thread::spawn(move || {
            let mut socket = None;
            let mut checked = false;
            let mut submitted = false;
            let mut sent = 0;
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(55) {
                let stage = control.load(Ordering::Acquire);
                if stage != sent
                    && let Some(ws) = &mut socket
                {
                    let msg = match stage {
                        1 | 2 => json!({
                            "type":"progress",
                            "data":{"prompt_id":"preview128","node":"3","value":stage * 3,"max":8}
                        }),
                        3 => json!({
                            "type":"executing",
                            "data":{"prompt_id":"preview128","node":"4"}
                        }),
                        _ => json!({
                            "type":"execution_success",
                            "data":{"prompt_id":"preview128"}
                        }),
                    };
                    tungstenite::WebSocket::send(ws, Message::text(msg.to_string())).unwrap();
                    sent = stage;
                }
                let (mut stream, _) = match listener.accept() {
                    Ok(pair) => pair,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    Err(e) => panic!("{e}"),
                };
                if !checked && websocket {
                    stream.set_nonblocking(false).unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(5)))
                        .unwrap();
                    socket = Some(tungstenite::accept(stream).unwrap());
                    checked = true;
                    continue;
                }
                let (path, body) = request(&mut stream);
                match path.as_str() {
                    "/ws" if !websocket && !checked => {
                        checked = true;
                        respond(stream, "404 Not Found", json!({}));
                    }
                    "/prompt" => {
                        assert!(checked && !submitted);
                        let data: serde_json::Value = serde_json::from_slice(&body).unwrap();
                        assert_eq!(data["prompt"]["3"]["class_type"], "KSampler");
                        submitted = true;
                        respond(stream, "200 OK", json!({"prompt_id":"preview128"}));
                    }
                    "/api/jobs/preview128" if submitted => {
                        respond(
                            stream,
                            "200 OK",
                            json!({"id":"preview128","status":"pending"}),
                        );
                    }
                    "/history/preview128" if submitted => {
                        let value = if stage == 4 {
                            json!({"preview128":{
                                "status":{"status_str":"success","completed":true},
                                "outputs":{"4":{"images":[{"type":"output","filename":"result.png"}]}}
                            }})
                        } else {
                            json!({})
                        };
                        respond(stream, "200 OK", value);
                    }
                    p if submitted && stage == 4 && p.starts_with("/view?") => {
                        assert!(p.contains("filename=result.png"));
                        // Final images have the canvas's normal minimum size.
                        let png = include_bytes!(concat!(
                            env!("CARGO_MANIFEST_DIR"),
                            "/../../samples/window.poster.png"
                        ));
                        write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: image/png\r\nConnection: close\r\n\r\n",
                            png.len(),
                        ).unwrap();
                        stream.write_all(png).unwrap();
                        return;
                    }
                    p => panic!("unexpected request {p}"),
                }
            }
            panic!("the fixture never returned a result");
        });
        Self {
            address,
            phase,
            server,
        }
    }

    fn attach(&self, rt: &mut Runtime<Studio>) {
        let mut service = profile();
        service.base_url.clone_from(&self.address);
        service.poll_ms = 175;
        rt.state.session.services = fixtures::catalogue(service);
        rt.poll = Some(crate::studio::poll);
    }

    fn advance(&self, phase: u8) {
        self.phase.store(phase, Ordering::Release);
    }
}

pub(super) fn wait_for(rt: &mut Runtime<Studio>, condition: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    while !condition(&rt.state) {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "canvas {:?}, standalone {:?}, error {:?}",
            rt.state.session.list_tasks(true, false),
            rt.state
                .gen_ui
                .creation
                .active_job
                .as_ref()
                .map(|j| &j.stage),
            rt.state.gen_ui.creation.error,
        );
        thread::sleep(Duration::from_millis(12));
        rt.frame(1. + start.elapsed().as_secs_f64());
    }
    rt.frame(1. + start.elapsed().as_secs_f64());
}

pub(super) fn stage_text(rt: &Runtime<Studio>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|item| item.path.ends_with(key))
        .and_then(|item| item.text)
        .unwrap_or_else(|| panic!("missing text at {key}"))
}

// Each invocation owns a journal and a receipt file: parallel scenarios
// cannot claim the other fixture's external id or mutate a user's projects.
pub(super) fn isolated(case: fn()) {
    let name = thread::current().name().unwrap().to_owned();
    if std::env::var("PAIDA_PROGRESS_TEST").as_deref() == Ok(&name) {
        case();
        return;
    }
    let tmp = Temp(std::env::temp_dir().join(format!("paida-ws-{}", paida_core::project::uid())));
    fs::create_dir_all(&tmp.0).unwrap();
    let res = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &name, "--nocapture"])
        .env("PAIDA_PROGRESS_TEST", &name)
        .env("PAIDA_TASK_JOURNAL_PATH", tmp.0.join("tasks.json"))
        .env("PAIDA_RECEIPTS_PATH", tmp.0.join("receipts.json"))
        .env("PAIDA_GENERATION_CONFIG", tmp.0.join("devices.json"))
        .env("PAIDA_DIALOGUE_DB", tmp.0.join("threads.sqlite"))
        .env("PAIDA_DESKTOP_STATE", tmp.0.join("preferences.json"))
        .output()
        .unwrap();
    assert!(
        res.status.success() && String::from_utf8_lossy(&res.stdout).contains("1 passed"),
        "{}\n{}",
        String::from_utf8_lossy(&res.stdout),
        String::from_utf8_lossy(&res.stderr),
    );
}

#[test]
fn canvas_and_task_center_follow_measured_steps_and_clear_them_during_save() {
    isolated(|| {
        let size = (1370., 932.);
        let alternate =
            Temp(std::env::temp_dir().join(format!("paida-parked-{}", paida_core::project::uid())));
        let (_tmp, mut rt) = boot(size, true, None);
        let original = rt.state.session.root.clone();
        let (other_node, second_project) = {
            let mut other = Studio::open_project(alternate.0.clone()).unwrap();
            let id = other
                .create(crate::canvas::Kind::Image, [280., 160.], "另一个项目", "")
                .unwrap();
            other.flush().unwrap();
            (id, other.session.root.clone())
        };
        let service = Fixture::start(true);
        service.attach(&mut rt);
        let node = rt
            .state
            .create(crate::canvas::Kind::Image, [280., 160.], "站台", "雨夜站台")
            .unwrap();
        rt.state.session.selected = vec![node];
        assert_eq!(
            node, other_node,
            "task ownership must not depend on node ID alone"
        );
        rt.state.after_edit();
        rt.invalidate();
        rt.frame(0.02);
        click(&mut rt, "generate");
        assert!(rt.state.gen_ui.review.is_none());
        assert!(rt.find("generation-options").is_none());
        let task = rt.state.session.jobs.generating(node).unwrap();
        wait_for(&mut rt, |s| {
            s.jobs.receipt(task).unwrap().external_id.is_some()
        });
        let key = format!("working-stage-{node}");
        assert!(!stage_text(&rt, &key).contains("0%"));
        inside(&rt, &format!("working-phase-{node}"), size);
        service.advance(1);
        wait_for(&mut rt, |s| {
            s.jobs.receipt(task).unwrap().percent == Some(38)
        });
        assert_eq!(stage_text(&rt, &key), "采样 3/8 步 · 38%");
        assert!(rt.elements().iter().all(|el| {
            !el.path.contains("toast") || !el.text.as_deref().unwrap_or("").contains("采样")
        }));
        inside(&rt, &format!("working-percent-{node}"), size);
        let [_, top, _, height] = inside(&rt, &format!("working-{node}"), size);
        let [_, prompt, _, _] = inside(&rt, &format!("node-content-{node}"), size);
        assert!(prompt > top + height);
        let [x, _, width, _] = inside(&rt, &key, size);
        let [stop_x, _, _, _] = inside(&rt, &format!("stop-work-{node}"), size);
        assert!(x + width <= stop_x);
        rt.state.session.jobs.note("上一条任务完成");
        rt.state.session.jobs.changed = Instant::now() - Duration::from_secs(7);
        rt.invalidate();
        rt.frame(1.2);
        assert!(rt.state.session.jobs.message.is_empty());
        assert_eq!(stage_text(&rt, &key), "采样 3/8 步 · 38%");
        // The same numeric node exists in both tabs. Deliver the next
        // sampler step while the original session is off-screen.
        rt.state.begin_open(second_project.clone()).unwrap();
        wait_for(&mut rt, |s| !s.project_transition_pending());
        assert_eq!(rt.state.session.root, second_project);
        service.advance(2);
        wait_for(&mut rt, |s| {
            s.opened(&original)
                .unwrap()
                .jobs
                .receipt(task)
                .unwrap()
                .percent
                == Some(75)
        });
        assert!(rt.state.session.jobs.receipt(task).is_none());
        assert!(!rt.state.session.jobs.waiting(other_node));
        rt.state.begin_open(original.clone()).unwrap();
        wait_for(&mut rt, |s| !s.project_transition_pending());
        assert_eq!(rt.state.session.root, original);
        assert_eq!(stage_text(&rt, &key), "采样 6/8 步 · 75%");
        click(&mut rt, "tasks-menu");
        let key = format!("task-stage-{task}");
        let bar = format!("task-progress-{task}");
        let stop = format!("task-cancel-{task}");
        let stop_bounds = inside(&rt, &stop, size);
        assert!(stage_text(&rt, &key).starts_with("采样 6/8 步 · 75%"));
        inside(&rt, &bar, size);
        service.advance(3);
        wait_for(&mut rt, |s| {
            s.jobs.receipt(task).unwrap().message == "保存输出"
        });
        assert_eq!(rt.state.session.jobs.receipt(task).unwrap().percent, None);
        assert!(!stage_text(&rt, &key).contains('%'));
        assert!(rt.presented(&bar).is_none());
        assert_eq!(inside(&rt, &stop, size), stop_bounds);
        service.advance(4);
        wait_for(&mut rt, |s| !s.busy());
        service.server.join().unwrap();
        let result = rt.state.session.jobs.receipt(task).unwrap();
        assert_eq!(result.status, "completed", "{}", result.message);
        assert_eq!(result.percent, Some(100));
        assert!(rt.state.board.get(node).unwrap().image.is_some());
        assert_eq!(rt.state.session.list_tasks(true, false).len(), 1);
    });
}

#[test]
fn parallel_video_tasks_keep_canvas_order_and_locate_the_origin_across_pages() {
    use crate::{canvas::Kind, studio::shell::Stage};
    use paida_core::render::{Options, VideoMode};
    use paida_service::{Operation, operations::CanvasCreate};

    isolated(|| {
        let size = (840., 560.);
        let (_tmp, mut rt, first, _, node) = canvas::scene(size, true);
        rt.state.session.bind_legacy_kind(true);
        rt.state.enter_stage(Stage::Assets);
        let page = rt.state.board.active_canvas_id();
        let title = "黄雨衣的旅客在站台等车".repeat(8);
        rt.state
            .session
            .update_node(node, Some(title), None, None, None, None)
            .unwrap();
        // Keep both local uploads pending at the same stage. No worker can
        // reach a prompt submission or a real provider.
        let hold = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut provider = profile();
        provider.base_url = format!("http://{}", hold.local_addr().unwrap());
        rt.state.session.services = fixtures::catalogue(provider);
        for prompt in ["第一个私有指令", "第二个私有指令"] {
            let options = Options {
                model: Some("h3".into()),
                service_id: Some("flow-local".into()),
                references: Some(vec![first]),
                video_mode: Some(VideoMode::Reference),
                seconds: Some(5),
                ..Options::default()
            };
            let plan = rt
                .state
                .session
                .generation_plan(node, Kind::Video, prompt, options.clone())
                .unwrap();
            rt.state
                .session
                .generate_reviewed(
                    node,
                    Kind::Video,
                    prompt,
                    options,
                    Some(&plan.input_fingerprint),
                )
                .unwrap();
        }
        let ids = rt.state.jobs.generating_all(node);
        assert_eq!(ids.len(), 2);
        wait_for(&mut rt, |s| {
            ids.iter()
                .all(|&id| s.jobs.receipt(id).unwrap().message == "上传参考图")
        });
        let canvas_progress = LiveProgress::for_node(&rt.state.jobs, node);
        assert_eq!(canvas_progress.text(), "第 1/2 路 · 上传参考图");
        assert!(canvas_progress.fitted(78.).contains("1/2"));
        assert!(rt.state.edit(Operation::CanvasCreate(CanvasCreate {
            name: "另一画布".into(),
        })));
        let other = rt.state.board.active_canvas_id();
        assert_ne!(page, other);
        rt.invalidate();
        rt.frame(1.4);
        click(&mut rt, "tasks-menu");
        for (lane, id) in ids.iter().enumerate() {
            let title = stage_text(&rt, &format!("task-title-{id}"));
            assert!(title.starts_with("主画布 · 黄雨衣"), "{title}");
            let status = stage_text(&rt, &format!("task-stage-{id}"));
            assert!(
                status.starts_with(&format!("第 {}/2 路 · 上传参考图", lane + 1)),
                "{status}"
            );
            assert!(status.ends_with("ComfyUI · h3"));
            assert!(!status.contains("私有指令") && !title.contains("私有指令"));
            let [x, _, w, _] = inside(&rt, &format!("task-locate-{id}"), size);
            let [stop, _, _, _] = inside(&rt, &format!("task-cancel-{id}"), size);
            assert!(x + w <= stop);
        }
        assert_eq!(rt.state.board.active_canvas_id(), other);
        click(&mut rt, &format!("task-locate-{}", ids[0]));
        assert_eq!(rt.state.board.active_canvas_id(), page);
        assert_eq!(rt.state.session.selected, [node]);
        click(&mut rt, "tasks-menu");
        click(&mut rt, &format!("task-cancel-{}", ids[0]));
        wait_for(&mut rt, |s| s.jobs.generating_all(node) == [ids[1]]);
        assert_eq!(
            stage_text(&rt, &format!("task-stage-{}", ids[1])),
            "上传参考图 · ComfyUI · h3"
        );
        assert_eq!(
            LiveProgress::for_node(&rt.state.jobs, node).text(),
            "上传参考图"
        );
        click(&mut rt, &format!("task-cancel-{}", ids[1]));
        wait_for(&mut rt, |s| !s.busy());
        drop(hold);
    });
}

pub(super) fn generation_shortcut(rt: &mut Runtime<Studio>, command: bool) {
    rt.key(rune::KeyEvent {
        key: rune::Key::Enter,
        mods: rune::Mods {
            cmd: command,
            ctrl: !command,
            ..Default::default()
        },
    });
    rt.frame(0.02);
}

#[test]
fn standalone_shortcut_sends_the_current_video_once_and_never_retries_a_refusal() {
    isolated(|| {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let (_tmp, mut rt) = boot((1370., 932.), true, Some(CreateMode::Video));
        let mut p = profile();
        p.base_url = format!("http://{}", listener.local_addr().unwrap());
        rt.state.session.services = fixtures::catalogue(p);
        rt.poll = Some(crate::studio::poll);
        input(&mut rt, "雨中回头");
        generation_shortcut(&mut rt, false);
        assert!(rt.state.gen_ui.creation.error.is_some());
        assert!(rt.state.gen_ui.creation.active_job.is_none());
        rt.state.gen_ui.creation.refs.push(image(81));
        update(&mut rt);
        click(&mut rt, "create-expand-toggle");
        click(&mut rt, "create-prompt-preview");
        generation_shortcut(&mut rt, true);
        assert!(rt.state.gen_ui.creation.active_job.is_none());
        assert!(matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock));
        click(&mut rt, "create-wire-back");
        click(&mut rt, "create-prompt");
        generation_shortcut(&mut rt, true);
        let job = rt.state.gen_ui.creation.active_job.as_ref().unwrap();
        let seed = job.workflow.as_ref().unwrap().seed.unwrap();
        assert!(rt.find("create-confirm-dialog").is_none());

        let start = Instant::now();
        for expected in ["/upload/image", "/ws", "/prompt"] {
            let mut stream = loop {
                assert!(
                    start.elapsed() < Duration::from_secs(12),
                    "waiting for {expected}"
                );
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(e) => panic!("{e}"),
                }
            };
            let (path, body) = request(&mut stream);
            assert_eq!(path, expected);
            match path.as_str() {
                "/upload/image" => respond(
                    stream,
                    "200 OK",
                    json!({"type":"input","name":"still.png","subfolder":"fixture"}),
                ),
                "/ws" => respond(stream, "404 Not Found", json!({})),
                "/prompt" => {
                    let payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
                    let graph = &payload["prompt"];
                    assert_eq!(graph["1"]["inputs"]["value"], "雨中回头");
                    assert_eq!(graph["10"]["inputs"]["image"], "fixture/still.png");
                    assert_eq!(graph["30"]["inputs"]["seed"], seed);
                    respond(
                        stream,
                        "400 Bad Request",
                        json!({"error":"fixture rejected"}),
                    );
                }
                _ => unreachable!(),
            }
        }
        wait_for(&mut rt, |s| s.gen_ui.creation.active_job.is_none());
        let cs = &rt.state.gen_ui.creation;
        assert!(cs.error.is_some());
        assert_eq!(cs.history.len(), 1);
        assert_eq!(cs.history[0].status, HistoryStatus::Failed);
        assert_eq!(cs.prompt.text, "雨中回头");
        assert!(matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock));
    });
}

#[test]
fn standalone_falls_back_to_scoped_status_and_receives_the_same_prompt_once() {
    isolated(|| {
        let size = (840., 560.);
        let (_tmp, mut rt) = boot(size, false, Some(CreateMode::Image));
        let service = Fixture::start(false);
        service.attach(&mut rt);
        input(&mut rt, "细雨的站台");
        click(&mut rt, "create-send-btn");
        let id = rt.state.gen_ui.creation.active_job.as_ref().unwrap().id;
        assert_eq!(rt.state.gen_ui.creation.selected_history, Some(id));
        assert!(rt.find("create-confirm-dialog").is_none());
        // A second shortcut must not schedule or stop an existing request.
        input(&mut rt, "继续编辑下一稿");
        generation_shortcut(&mut rt, false);
        let current = rt.state.gen_ui.creation.active_job.as_ref().unwrap();
        assert_eq!(current.id, id);
        assert!(!current.stop.load(Ordering::Acquire));
        wait_for(&mut rt, |s| {
            s.gen_ui
                .creation
                .active_job
                .as_ref()
                .is_some_and(|j| j.stage == "排队中")
        });
        inside(&rt, "create-stage", size);
        assert_eq!(stage_text(&rt, "create-stage"), "排队中");
        assert_eq!(stage_text(&rt, "creation-history-stage"), "排队中");
        assert!(rt.presented("create-stage-progress").is_none());
        service.advance(4);
        wait_for(&mut rt, |s| s.gen_ui.creation.active_job.is_none());
        service.server.join().unwrap();
        let cs = &rt.state.gen_ui.creation;
        assert_eq!(cs.history.len(), 1);
        assert!(cs.prompt.text.contains("继续编辑下一稿"));
        let entry = &cs.history[0];
        assert_eq!(entry.id, id);
        assert_eq!(entry.prompt, "细雨的站台");
        assert_eq!(entry.status, HistoryStatus::Succeeded, "{:?}", entry.error);
        assert!(entry.temp_path.as_ref().unwrap().is_file());
    });
}

#[test]
fn progress_preserves_step_counts_and_adapts_to_tight_node_widths() {
    let live = LiveProgress::new("采样 1000/1000 步", Some(100));
    assert_eq!(live.text(), "采样 1000/1000 步 · 100%");
    assert_eq!(live.fitted(78.), "采样 100%");
    assert_eq!(
        LiveProgress::new("服务已接收", Some(0)).text(),
        "服务已接收"
    );
    assert_eq!(LiveProgress::new("重连进度中", None).text(), "重连进度中");
}

#[test]
fn standalone_rail_and_compact_view_drop_stale_numbers_on_disconnect_and_stop() {
    for (size, dark) in [((840., 560.), true), ((1440., 900.), false)] {
        let (_tmp, mut rt) = boot(size, dark, Some(CreateMode::Video));
        let (tx, rx) = std::sync::mpsc::channel();
        let cs = &mut rt.state.gen_ui.creation;
        cs.expanded_input = true;
        cs.active_job = Some(ActiveJob {
            id: 1,
            journal_id: 55,
            mode: CreateMode::Video,
            prompt: "雨中回头".into(),
            service_id: "flow-local".into(),
            model_id: "h3".into(),
            params: cs.params.clone(),
            shot: cs.snapshot(),
            workflow: None,
            stop: Arc::new(AtomicBool::new(false)),
            rx,
            stage: "排队中".into(),
            percent: None,
            external_id: Some("observed".into()),
        });
        cs.selected_history = Some(1);
        let send = |id: &str, stage: &str, percent: Option<u8>| {
            tx.send(runner::JobEvent::Progress(paida_generation::Progress {
                stage: stage.into(),
                percent,
                external_id: Some(id.into()),
            }))
            .unwrap();
        };
        send("observed", "采样 5/20 步", Some(25));
        assert!(rt.state.poll_creation_events());
        send("observed", "采样 5/20 步", Some(25));
        send("foreign", "采样 10/20 步", Some(50));
        assert!(!rt.state.poll_creation_events());
        rt.invalidate();
        rt.frame(0.1);
        for key in ["create-stage", "creation-history-stage"] {
            assert_eq!(stage_text(&rt, key), "采样 5/20 步 · 25%");
            inside(&rt, key, size);
        }
        inside(&rt, "create-stage-progress", size);
        let stop_bounds = inside(&rt, "create-stop-job", size);
        send("observed", "重连进度中", None);
        assert!(rt.state.poll_creation_events());
        rt.invalidate();
        rt.frame(0.2);
        assert_eq!(stage_text(&rt, "create-stage"), "重连进度中");
        // Rune keeps the last drawn rectangle for an exiting child until
        // its fade finishes. No active meter may report a stale percentage.
        assert!(
            rt.elements()
                .iter()
                .all(|el| { !el.path.ends_with("create-stage-progress") || el.exiting })
        );
        for time in [0.3, 0.4, 0.5, 0.6] {
            rt.frame(time);
        }
        assert!(rt.presented("create-stage-progress").is_none());
        assert_eq!(inside(&rt, "create-stop-job", size), stop_bounds);
        click(&mut rt, "create-stop-job");
        send("observed", "采样 6/20 步", Some(30));
        assert!(!rt.state.poll_creation_events());
        let job = rt.state.gen_ui.creation.active_job.as_ref().unwrap();
        assert_eq!(job.percent, None);
        assert_eq!(job.external_id.as_deref(), Some("observed"));
        assert_eq!(job.stage, "正在停止接收");
    }
}
