//! Single-action sending, optional reference scope, model changes and thumbnail layout.
use super::super::{context::thread_send_summary, tests::TrialEnv};
use super::*;
use crate::canvas::Kind;
use paida_core::{
    conversations::{Delivery, Message, Role, Store, Thread},
    generation::{
        Capability, Catalogue, Driver, ModelEntry, ModelModality, Profile, Settings, TextModel,
        chat::ChatProtocol,
    },
};
use rune::{Env, Ime, Key, KeyEvent, MagnifyEvent, Mods, Runtime, WheelEvent};
use std::{
    fs,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

// Valid 1x1 opaque RGB PNG.
const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x08, 0xd7, 0x63, 0xf8, 0xcf, 0xc0, 0x00,
    0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xdd, 0x8d, 0xb0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

fn key_view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    crate::studio::view(s, cx).key_layer(crate::studio::on_key)
}

fn step(ui: &mut Runtime<Studio>) {
    ui.invalidate();
    ui.frame(0.15);
    ui.frame(0.3);
}

fn click(ui: &mut Runtime<Studio>, id: &str) {
    step(ui);
    let (x, y) = ui.find(id).unwrap_or_else(|| panic!("missing {id}"));
    ui.pointer_move(x, y);
    ui.pointer_down(x, y);
    ui.pointer_up(x, y);
    step(ui);
}

fn rect(ui: &Runtime<Studio>, id: &str) -> [f32; 4] {
    ui.presented(id).unwrap_or_else(|| panic!("missing {id}")).0
}

fn inside(inner: [f32; 4], outer: [f32; 4], name: &str) {
    let [ix, iy, iw, ih] = inner;
    let [ox, oy, ow, oh] = outer;
    assert!(
        ix >= ox - 0.5 && iy >= oy - 0.5 && ix + iw <= ox + ow + 0.5 && iy + ih <= oy + oh + 0.5,
        "{name} escaped bounds: inner={inner:?} outer={outer:?}"
    );
}

fn open_studio(
    path: PathBuf,
    size: (f32, f32),
    dark: bool,
    services: Catalogue,
) -> Runtime<Studio> {
    let mut s = Studio::open_project(path).unwrap();
    s.session.services = services;
    let mut ui = Runtime::new(s, key_view, size, Env::new(dark, 1.));
    ui.poll = Some(crate::studio::poll);
    step(&mut ui);
    ui
}

fn chat_catalogue(base_url: &str) -> Catalogue {
    let mut basic = Profile::new(Driver::Openai, "prov-basic".into());
    basic.name = "基础文本服务".into();
    basic.base_url = base_url.into();
    basic.capabilities = vec![Capability::Chat];
    basic.model = "basic-chat".into();
    basic.models = vec![ModelEntry {
        text_model: Some(TextModel {
            protocol: ChatProtocol::ChatCompletions,
            supports_vision: false,
            supports_tools: false,
            context_window: Some(32_000),
            max_output_tokens: Some(4096),
            advanced: None,
        }),
        ..ModelEntry::new("basic-chat".into(), ModelModality::Text)
    }];

    let mut pro = Profile::new(Driver::Openai, "prov-pro".into());
    pro.name = "多模态导演服务".into();
    pro.base_url = base_url.into();
    pro.capabilities = vec![Capability::Chat];
    pro.model = "director-pro".into();
    pro.models = vec![ModelEntry {
        text_model: Some(TextModel {
            protocol: ChatProtocol::ChatCompletions,
            supports_vision: true,
            supports_tools: true,
            context_window: Some(64_000),
            max_output_tokens: Some(4096),
            advanced: None,
        }),
        ..ModelEntry::new("director-pro".into(), ModelModality::Text)
    }];

    let mut settings = Settings::default();
    settings.services = vec![basic, pro];
    settings
        .defaults
        .insert(Capability::Chat, "prov-pro".into());
    Catalogue::new(settings).unwrap()
}

fn wait_idle(ui: &mut Runtime<Studio>) {
    let start = Instant::now();
    while ui.state.session.director_busy() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "director busy timeout"
        );
        ui.frame(0.05);
        thread::sleep(Duration::from_millis(15));
    }
    step(ui);
}

fn type_draft(ui: &mut Runtime<Studio>, text: &str) {
    click(ui, "director-input");
    ui.ime(Ime::Commit(text.into()));
    step(ui);
}

fn seed_thread(
    root: &std::path::Path,
    title: &str,
    service: &str,
    model: &str,
    messages: Vec<Message>,
) -> u64 {
    let store = Store::for_project(root).unwrap();
    let mut thread = Thread::new(title.into(), service.into(), model.into());
    thread.messages = messages;
    store.save(&mut thread).unwrap();
    thread.id
}

#[test]
fn each_click_sends_one_turn_and_optional_media_does_not_follow_a_switched_provider() {
    let env = TrialEnv::new("boundaries");
    let proj_a = env.project("proj-a");
    let proj_b = env.project("proj-b");
    Studio::open_project(proj_b.clone())
        .unwrap()
        .flush()
        .unwrap();

    let mut ui = open_studio(
        proj_a.clone(),
        (840., 560.),
        true,
        chat_catalogue("http://127.0.0.1:9/v1"),
    );
    ui.state
        .create(Kind::Text, [120., 120.], "剧本节点", "林岚站在雨夜站台")
        .unwrap();
    ui.state
        .create(Kind::Audio, [320., 120.], "环境雨声", "")
        .unwrap();
    ui.state.after_edit();
    step(&mut ui);

    click(&mut ui, "agent-on");

    // Each explicit send produces exactly one user turn, even if the local
    // disconnected test endpoint fails immediately. No extra step is involved.
    for (i, refs) in [vec![], vec![1], vec![1, 2]].into_iter().enumerate() {
        for id in &refs {
            ui.state.add_reference(*id);
        }
        let prompt = format!("第{}轮", i + 1);
        type_draft(&mut ui, &prompt);
        assert!(send_availability(&ui.state).enabled);
        click(&mut ui, "director-send");
        wait_idle(&mut ui);
        assert!(ui.find("director-confirm-card").is_none());
        assert!(ui.state.shell.work.refs.is_empty());
        assert!(ui.state.director_draft_text().is_empty());
        let thread = ui.state.session.director_current().unwrap();
        let user: Vec<_> = thread
            .messages
            .iter()
            .filter(|m| m.role == Role::User)
            .collect();
        assert_eq!(user.len(), i + 1);
        assert_eq!(user[i].text, prompt);
        assert_eq!(
            user[i].refs.iter().map(|r| r.node_id).collect::<Vec<_>>(),
            refs
        );
    }
    let active = ui
        .state
        .shell
        .work
        .slots
        .get(&DIRECTOR_COMPOSER)
        .unwrap()
        .active_model()
        .unwrap()
        .clone();
    let hist = thread_send_summary(&ui.state, &active);
    assert_eq!(hist.prior_messages, 3);
    assert!(!hist.switched_model);
    assert!(hist.has_prior_ref_summaries);

    click(&mut ui, "agent-prefs");
    click(&mut ui, "director-scope-images");
    click(&mut ui, "director-scope-tools");
    click(&mut ui, "agent-prefs");
    let c = ui.state.shell.work.slots.get(&DIRECTOR_COMPOSER).unwrap();
    assert!(c.include_images() && c.tools_enabled());

    ui.state.session.services = chat_catalogue("http://127.0.0.1:10/v1");
    sync_director_state(&mut ui.state);
    let c = ui.state.shell.work.slots.get(&DIRECTOR_COMPOSER).unwrap();
    assert!(!c.include_images() && !c.tools_enabled());

    // The optional scope description preserves the previous thread owner.
    let mut m1 = Message::new(Role::User, "旧服务消息".into());
    m1.state = Delivery::Complete;
    let other_tid = seed_thread(&proj_a, "旧服务对话", "prov-basic", "basic-chat", vec![m1]);
    ui.state.session.director_open(other_tid).unwrap();
    sync_director_state(&mut ui.state);
    click(&mut ui, "director-model-picker");
    click(&mut ui, "director-model-opt-1");
    let switched_model = ui
        .state
        .shell
        .work
        .slots
        .get(&DIRECTOR_COMPOSER)
        .unwrap()
        .active_model()
        .unwrap()
        .clone();
    assert!(thread_send_summary(&ui.state, &switched_model).switched_model);
    let info = super::super::context::scope_hint(&ui.state, ref_scope(&ui.state));
    assert!(info.contains("基础文本服务") && info.contains("basic-chat"));
    assert!(info.contains("导演服务") && info.contains("director-pro"));
    assert_eq!(
        ui.state.session.director_current().unwrap().messages.len(),
        1
    );

    // Seeded thread with user refs, proposals, and tool results summarizes all accurately.
    let mut u_ref = Message::new(Role::User, "上一轮带引用".into());
    u_ref.state = Delivery::Complete;
    u_ref.refs.push(paida_core::conversations::Reference {
        node_id: 1,
        title: "剧本节点".into(),
        kind: "text".into(),
        version: format!("sha256:{}", "0".repeat(64)),
    });
    let mut a_prop = Message::new(Role::Assistant, "已提出修改提案".into());
    a_prop.state = Delivery::Complete;
    a_prop.proposals.push(paida_core::conversations::Proposal {
        call_id: "call_1".into(),
        name: "revise_prompt".into(),
        arguments: serde_json::json!({ "node_id": 1, "prompt": "新提示词" }),
        status: "rejected".into(),
    });
    let t_res = Message::new(
        Role::Tool,
        r#"{"call_id":"call_1","status":"rejected"}"#.into(),
    );
    let rich_tid = seed_thread(
        &proj_a,
        "含工具历史对话",
        "prov-pro",
        "director-pro",
        vec![u_ref, a_prop, t_res],
    );
    ui.state.session.director_open(rich_tid).unwrap();
    sync_director_state(&mut ui.state);
    let rich = thread_send_summary(&ui.state, &active);
    assert_eq!(rich.prior_messages, 2);
    assert!(rich.has_prior_ref_summaries);
    assert!(rich.has_prior_proposals);
    assert!(rich.has_prior_tool_results);

    // New projects must not inherit media or tools from other conversations.
    {
        let c = ui.state.shell.work.slots.get_or_default(&DIRECTOR_COMPOSER);
        assert!(c.toggle_images() && c.toggle_tools());
    }
    ui.state.begin_open(proj_b).unwrap();
    let start = Instant::now();
    while ui.state.project_transition_pending() {
        assert!(start.elapsed() < Duration::from_secs(5));
        ui.state.poll_project_transition();
        thread::yield_now();
    }
    step(&mut ui);
    ui.state.session.services = chat_catalogue("http://127.0.0.1:9/v1");
    sync_director_state(&mut ui.state);
    click(&mut ui, "agent-on");
    let c = ui.state.shell.work.slots.get(&DIRECTOR_COMPOSER).unwrap();
    assert!(!c.include_images() && !c.tools_enabled());
    assert!(ui.state.session.director_current().is_none());

    type_draft(&mut ui, "本地保留的草稿");
    // A catalog change just before submit must not send to a different endpoint.
    ui.state.session.services.issue = Some("测试配置错误".into());
    click(&mut ui, "director-send");
    assert!(ui.state.session.director_current().is_none());
    assert_eq!(ui.state.director_draft_text(), "本地保留的草稿");
    assert!(ui.find("director-confirm-card").is_none());
}

#[test]
fn real_image_reference_chips_and_many_refs_stay_visible_at_840x560_and_1370x932() {
    let env = TrialEnv::new("thumbs");
    for dark in [true, false] {
        for size in [(1370., 932.), (840., 560.)] {
            let dir = env.project(&format!("t-{dark}-{}", size.0));
            let media_dir = dir.join("media");
            fs::create_dir_all(&media_dir).unwrap();
            let valid_img = media_dir.join("shot.png");
            fs::write(&valid_img, TINY_PNG).unwrap();

            let mut ui = open_studio(dir, size, dark, chat_catalogue("http://127.0.0.1:9/v1"));
            ui.state
                .create(Kind::Image, [100., 100.], "实拍参考图", "")
                .unwrap();
            ui.state.board.nodes.get_mut(&1).unwrap().image = Some(PathBuf::from("media/shot.png"));

            ui.state
                .create(Kind::Image, [220., 100.], "缺失文件图", "")
                .unwrap();
            ui.state.board.nodes.get_mut(&2).unwrap().image =
                Some(PathBuf::from("media/deleted.png"));

            ui.state
                .create(Kind::Image, [340., 100.], "越界路径图", "")
                .unwrap();
            ui.state.board.nodes.get_mut(&3).unwrap().image = Some(PathBuf::from("../outside.png"));

            ui.state
                .create(Kind::Audio, [460., 100.], "雨夜环境音", "")
                .unwrap();

            ui.state
                .create(Kind::Video, [580., 100.], "空视频节点", "")
                .unwrap();

            for i in 0..12 {
                ui.state
                    .create(
                        Kind::Text,
                        [100. + i as f32 * 20., 260.],
                        &format!("分镜草稿节点很长标题-{i}"),
                        "内容",
                    )
                    .unwrap();
            }
            ui.state.after_edit();
            step(&mut ui);

            // Simulate right-click mention opening director with the real image node.
            ui.state.show_director(Some(1));
            for id in 2..=17 {
                ui.state.add_reference(id);
            }
            step(&mut ui);

            let panel = rect(&ui, "assistant");
            let strip = rect(&ui, "reference-strip");
            let input = rect(&ui, "director-input");
            let send = rect(&ui, "director-send");
            let prefs_btn = rect(&ui, "agent-prefs");

            inside(strip, panel, "reference-strip");
            inside(input, panel, "director-input");
            inside(send, panel, "director-send");
            inside(prefs_btn, panel, "agent-prefs");
            assert!(
                strip[1] + strip[3] <= input[1] + 0.5,
                "reference strip overlapped input: strip={strip:?} input={input:?}"
            );

            // Prefs popover exposes vision/tools/scope inside panel bounds cleanly.
            click(&mut ui, "agent-prefs");
            let images_pill = rect(&ui, "director-scope-images");
            let tools_pill = rect(&ui, "director-scope-tools");
            let scope_lbl = rect(&ui, "director-scope-summary");
            inside(images_pill, panel, "director-scope-images");
            inside(tools_pill, panel, "director-scope-tools");
            inside(scope_lbl, panel, "director-scope-summary");
            click(&mut ui, "agent-prefs");

            // Wheel on reference strip must never leak to canvas.
            let view_before = ui.state.board.view;
            ui.wheel_event(
                WheelEvent::new(0., -120.).at(strip[0] + strip[2] * 0.5, strip[1] + strip[3] * 0.5),
            );
            step(&mut ui);
            assert_eq!(ui.state.board.view, view_before);

            // Inspection is optional and never dispatches a turn.
            type_draft(&mut ui, "请检查所有引用");
            click(&mut ui, "agent-prefs");
            let card = rect(&ui, "director-prefs");
            inside(card, panel, "director-prefs");
            ui.wheel_event(
                WheelEvent::new(0., -120.).at(card[0] + card[2] * 0.5, card[1] + card[3] * 0.5),
            );
            ui.magnify_event(
                MagnifyEvent::new(0.25).at(card[0] + card[2] * 0.5, card[1] + card[3] * 0.5),
            );
            step(&mut ui);
            assert_eq!(ui.state.board.view, view_before);
            ui.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            });
            step(&mut ui);
            assert!(ui.state.session.director_current().is_none());
            assert_eq!(ui.state.shell.work.refs.len(), 17);

            // Removing the real image ref chip via UI works cleanly (scroll back to top first).
            let mut found_first = false;
            for _ in 0..8 {
                if let Some((chip_rect, _)) = ui.presented("drop-ref-1")
                    && chip_rect[1] >= strip[1] - 0.5
                    && chip_rect[1] + chip_rect[3] <= strip[1] + strip[3] + 0.5
                {
                    found_first = true;
                    break;
                }
                ui.wheel_event(
                    WheelEvent::new(0., 240.)
                        .at(strip[0] + strip[2] * 0.5, strip[1] + strip[3] * 0.5),
                );
                step(&mut ui);
            }
            assert!(found_first, "drop-ref-1 not visible inside reference-strip");
            click(&mut ui, "drop-ref-1");
            assert!(!ui.state.shell.work.refs.contains(&1));

            // Attaching a deleted board node disables sending and warns clearly.
            ui.state.shell.work.refs.push(9999);
            step(&mut ui);
            assert!(!send_availability(&ui.state).enabled);
            let mut found_deleted = false;
            for _ in 0..12 {
                if let Some((chip_rect, _)) = ui.presented("drop-ref-9999")
                    && chip_rect[1] >= strip[1] - 0.5
                    && chip_rect[1] + chip_rect[3] <= strip[1] + strip[3] + 0.5
                {
                    found_deleted = true;
                    break;
                }
                ui.wheel_event(
                    WheelEvent::new(0., -240.)
                        .at(strip[0] + strip[2] * 0.5, strip[1] + strip[3] * 0.5),
                );
                step(&mut ui);
            }
            assert!(
                found_deleted,
                "drop-ref-9999 not reachable by scrolling reference-strip"
            );
            click(&mut ui, "drop-ref-9999");
            assert!(send_availability(&ui.state).enabled);

            assert!(ui.state.session.director_current().is_none());
            assert!(ui.find("director-confirm-card").is_none());
        }
    }
}
