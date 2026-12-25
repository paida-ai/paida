//! UI and local SQLite persistence tests for the Director floating panel.
//! All projects and databases stay strictly inside temp dirs (`PAIDA_DIALOGUE_DB`).
//! Outbound TCP (including `127.0.0.1` loopback) is blocked in restricted sandboxes;
//! the single live loopback SSE test is marked `#[ignore]` accordingly.
use super::super::*;
use crate::canvas::Kind;
use crate::project::uid;
use paida_core::{
    conversations::{Delivery, Message, Proposal, Reference, Role, Store, Thread},
    generation::{
        Capability, Catalogue, Driver, ModelEntry, ModelModality, Profile, Settings, TextModel,
        chat::ChatProtocol, sha256_hex,
    },
};
use rune::{Env, Ime, Key, KeyEvent, MagnifyEvent, Mods, Runtime, WheelEvent};
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    sync::{Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

const ENV_DB: &str = "PAIDA_DIALOGUE_DB";

fn env_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

pub(super) struct TrialEnv {
    base: PathBuf,
    prev_db: Option<std::ffi::OsString>,
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl TrialEnv {
    pub(super) fn new(label: &str) -> Self {
        let guard = env_lock();
        let base = std::env::temp_dir().join(format!("paida-director-ui-{label}-{}", uid()));
        fs::create_dir_all(&base).unwrap();
        let db = base.join("device").join("conversations.sqlite");
        let prev_db = std::env::var_os(ENV_DB);
        // SAFETY: serialized by `env_lock()` for this test process.
        unsafe {
            std::env::set_var(ENV_DB, &db);
        }
        Self {
            base,
            prev_db,
            _guard: guard,
        }
    }

    pub(super) fn project(&self, name: &str) -> PathBuf {
        let dir = self.base.join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}

impl Drop for TrialEnv {
    fn drop(&mut self) {
        // SAFETY: serialized by `env_lock()` for this test process.
        unsafe {
            match &self.prev_db {
                Some(v) => std::env::set_var(ENV_DB, v),
                None => std::env::remove_var(ENV_DB),
            }
        }
        let _ = fs::remove_dir_all(&self.base);
    }
}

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

fn press_key(ui: &mut Runtime<Studio>, key: Key) {
    ui.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    step(ui);
}

fn rect(ui: &Runtime<Studio>, id: &str) -> [f32; 4] {
    ui.presented(id).unwrap_or_else(|| panic!("missing {id}")).0
}

fn within(ui: &Runtime<Studio>, ids: &[&str], size: (f32, f32)) {
    for &id in ids {
        let [x, y, w, h] = rect(ui, id);
        assert!(
            x >= -0.5 && y >= 43.5 && x + w <= size.0 + 0.5 && y + h <= size.1 + 0.5,
            "{id} out of {size:?}: [{x}, {y}, {w}, {h}]"
        );
    }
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
    basic.name = "纯文本服务".into();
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
    pro.name = "导演服务".into();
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

fn text_node_ref(node: &crate::canvas::Node) -> Reference {
    let payload = serde_json::to_vec(&json!({
        "domain": "paida-director-ref-v1",
        "id": node.id,
        "kind": "text",
        "role": "plain",
        "title": node.title,
        "prompt": node.prompt,
        "asset": Value::Null,
    }))
    .unwrap();
    Reference {
        node_id: node.id,
        title: node.title.clone(),
        kind: "text".into(),
        version: format!("sha256:{}", sha256_hex(&payload)),
    }
}

fn seed_thread(root: &std::path::Path, title: &str, messages: Vec<Message>) -> u64 {
    let store = Store::for_project(root).unwrap();
    let mut thread = Thread::new(title.into(), "prov-pro".into(), "director-pro".into());
    thread.messages = messages;
    store.save(&mut thread).unwrap();
    thread.id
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

#[test]
fn unconfigured_guides_to_text_model_settings() {
    let env = TrialEnv::new("unconfigured");
    for dark in [true, false] {
        for size in [(1370., 932.), (840., 560.)] {
            let dir = env.project(&format!("p-{dark}-{}", size.0));
            let mut ui = open_studio(dir, size, dark, Catalogue::default());
            click(&mut ui, "agent-on");
            within(
                &ui,
                &[
                    "assistant",
                    "director-empty",
                    "director-input",
                    "director-send",
                    "director-open-settings",
                    "agent-close",
                ],
                size,
            );
            assert!(ui.find("director-mode-chat").is_none());
            assert!(ui.find("director-mode-notes").is_none());
            click(&mut ui, "director-open-settings");
            assert!(ui.state.shell.preferences);
        }
    }
}

#[test]
fn configured_chat_mode_models_mentions_confirm_gate_and_layout() {
    let env = TrialEnv::new("configured-ui");
    for dark in [true, false] {
        for size in [(1370., 932.), (840., 560.)] {
            let project_dir = env.project(&format!("ui-{dark}-{}", size.0));
            let mut ui = open_studio(
                project_dir,
                size,
                dark,
                chat_catalogue("http://127.0.0.1:9/v1"),
            );
            ui.state
                .create(Kind::Text, [120., 120.], "第一场剧本", "林岚站在雨夜站台")
                .unwrap();
            ui.state
                .create(Kind::Audio, [360., 120.], "雨声音效", "")
                .unwrap();
            ui.state.session.selected = vec![1];
            ui.state.after_edit();
            step(&mut ui);

            click(&mut ui, "agent-on");
            assert!(ui.find("director-mode-chat").is_none());
            assert!(ui.find("director-mode-notes").is_none());
            assert!(ui.find("director-model-picker").is_some());
            assert!(ui.find("director-send").is_some());
            within(
                &ui,
                &[
                    "assistant",
                    "agent-prefs",
                    "director-model-picker",
                    "director-input",
                    "director-send",
                    "agent-close",
                ],
                size,
            );

            // Prefs popover exposes vision, tools, and selection-ref controls cleanly.
            click(&mut ui, "agent-prefs");
            within(
                &ui,
                &[
                    "director-prefs",
                    "director-scope-images",
                    "director-scope-tools",
                    "director-scope-summary",
                    "agent-options",
                ],
                size,
            );
            press_key(&mut ui, Key::Escape);
            assert!(ui.find("director-prefs").is_none());

            // Switch providers/models and verify capability clamping.
            click(&mut ui, "director-model-picker");
            within(&ui, &["director-models", "director-open-settings"], size);
            click(&mut ui, "director-model-opt-0");
            assert!(
                !ui.state
                    .shell
                    .work
                    .slots
                    .get(&super::chat::DIRECTOR_COMPOSER)
                    .unwrap()
                    .include_images()
            );
            click(&mut ui, "director-model-picker");
            click(&mut ui, "director-model-opt-1");

            // Inline @ mention includes audio nodes as text-only metadata and dedupes.
            click(&mut ui, "director-input");
            ui.ime(Ime::Commit("请优化 @剧本".into()));
            step(&mut ui);
            assert!(ui.find("director-mentions").is_some());
            assert!(ui.find("mention-1").is_some());
            assert!(ui.find("mention-2").is_none());
            click(&mut ui, "mention-1");
            assert_eq!(ui.state.shell.work.refs, vec![1]);
            assert!(!ui.state.shell.work.message.text.contains("@剧本"));

            // Inline @ mention with empty/audio query shows audio node in Chat mode.
            click(&mut ui, "director-input");
            ui.ime(Ime::Commit(" @雨声".into()));
            step(&mut ui);
            assert!(ui.find("director-mentions").is_some());
            assert!(ui.find("mention-2").is_some());
            click(&mut ui, "mention-2");
            assert_eq!(ui.state.shell.work.refs, vec![1, 2]);
            let scope = super::chat::ref_scope(&ui.state);
            assert_eq!(scope.audio_count, 1);
            assert_eq!(scope.visual_asset_count, 0);
            assert!(scope.describe(false).contains("仅文字信息"));

            // Chat @ picker button opens sleek in-panel mentions popover (no full-window modal) and includes audio node cleanly.
            click(&mut ui, "agent-mention");
            assert!(ui.find("director-mentions").is_some());
            assert!(ui.find("intake-dialog").is_none());
            assert!(ui.find("mention-2").is_some());
            press_key(&mut ui, Key::Escape);
            assert!(ui.find("director-mentions").is_none());

            // Skills button opens sleek in-panel skills popover and Escape closes it cleanly.
            click(&mut ui, "agent-skill");
            assert!(ui.find("director-skills").is_some());
            assert!(ui.find("intake-dialog").is_none());
            assert!(ui.find("skill-0").is_some());
            press_key(&mut ui, Key::Escape);
            assert!(ui.find("director-skills").is_none());

            // Ctrl/Cmd+Enter in Chat mode opens confirm dialog instead of saving a note.
            let nodes_before = ui.state.board.nodes.len();
            click(&mut ui, "director-input");
            ui.key(KeyEvent {
                key: Key::Enter,
                mods: Mods {
                    ctrl: true,
                    ..Mods::default()
                },
            });
            step(&mut ui);
            assert_eq!(ui.state.board.nodes.len(), nodes_before);
            assert!(ui.find("director-confirm-card").is_some());

            // Confirm card fits tightly inside assistant panel with no blank bottom gap.
            within(
                &ui,
                &[
                    "director-confirm-card",
                    "director-cancel-send",
                    "director-confirm-send",
                ],
                size,
            );
            let [px, py, pw, ph] = rect(&ui, "assistant");
            let [cx, cy, cw, ch] = rect(&ui, "director-confirm-card");
            let [bx, by, bw, bh] = rect(&ui, "director-confirm-send");
            assert!(
                cx >= px - 0.5
                    && cy >= py - 0.5
                    && cx + cw <= px + pw + 0.5
                    && cy + ch <= py + ph + 0.5,
                "confirm card escaped panel: card=[{cx},{cy},{cw},{ch}] panel=[{px},{py},{pw},{ph}]"
            );
            assert!(
                bx >= cx - 0.5
                    && by >= cy - 0.5
                    && bx + bw <= cx + cw + 0.5
                    && by + bh <= cy + ch + 0.5,
                "confirm button clipped: btn=[{bx},{by},{bw},{bh}] card=[{cx},{cy},{cw},{ch}]"
            );
            let bottom_slack = (cy + ch) - (by + bh);
            assert!(
                bottom_slack <= 24.5,
                "confirm card has excessive blank bottom space: {bottom_slack}"
            );

            // Confirm dialog gates external sends; Escape cancels and preserves draft and refs.
            assert!(ui.state.session.director_current().is_none());
            press_key(&mut ui, Key::Escape);
            assert!(ui.find("director-confirm-card").is_none());
            assert_eq!(ui.state.shell.work.refs, vec![1, 2]);

            // Removing audio ref via chip works cleanly.
            click(&mut ui, "drop-ref-2");
            assert_eq!(ui.state.shell.work.refs, vec![1]);

            // Re-open confirm via send button and cancel via button.
            click(&mut ui, "director-send");
            assert!(ui.find("director-confirm-card").is_some());
            let before_confirm_view = ui.state.board.view;
            ui.wheel_event(WheelEvent::new(0., -120.).at(cx + cw * 0.5, cy + ch * 0.5));
            ui.magnify_event(MagnifyEvent::new(0.25).at(cx + cw * 0.5, cy + ch * 0.5));
            step(&mut ui);
            assert_eq!(ui.state.board.view, before_confirm_view);
            click(&mut ui, "director-cancel-send");
            assert!(ui.find("director-confirm-card").is_none());
            assert_eq!(ui.state.shell.work.refs, vec![1]);

            // Wheel/magnify/secondary drag inside float never leak to canvas.
            let [x, y, w, h] = rect(&ui, "assistant");
            let before_view = ui.state.board.view;
            ui.wheel_event(WheelEvent::new(0., -120.).at(x + w * 0.5, y + h * 0.4));
            ui.magnify_event(MagnifyEvent::new(0.25).at(x + w * 0.5, y + h * 0.4));
            ui.secondary_down(x + w * 0.5, y + h * 0.4);
            ui.pointer_move(x + w * 0.5 - 40., y + h * 0.4 + 20.);
            ui.secondary_up(x + w * 0.5 - 40., y + h * 0.4 + 20.);
            step(&mut ui);
            assert_eq!(ui.state.board.view, before_view);
            assert!(ui.find("canvas-popover").is_none());
            assert!(!ui.state.shell.home_visible);
        }
    }
}

#[test]
fn relaunch_restores_long_unicode_thread_history_search_and_continue_prefill() {
    let env = TrialEnv::new("history-restore");
    let project_dir = env.project("proj");
    let cat = chat_catalogue("http://127.0.0.1:9/v1");

    // Seed two persisted threads; the latest has 64 Unicode messages and ends Interrupted.
    let _old_id = seed_thread(
        &project_dir,
        "角色定妆草稿",
        vec![
            Message::new(Role::User, "整理角色服装".into()),
            Message::new(Role::Assistant, "建议深色长风衣。".into()),
        ],
    );
    let mut long_msgs = Vec::new();
    for i in 0..64 {
        let role = if i % 2 == 0 {
            Role::User
        } else {
            Role::Assistant
        };
        let mut m = Message::new(role, format!("第 {} 条：雨夜电车🎭镜头记录", i + 1));
        if i == 63 {
            m.state = Delivery::Interrupted;
        }
        long_msgs.push(m);
    }
    let latest_id = seed_thread(&project_dir, "雨夜分镜长对话", long_msgs);

    // Relaunch opens latest thread without network calls.
    let mut ui = open_studio(project_dir, (1370., 932.), true, cat);
    click(&mut ui, "agent-on");
    assert_eq!(
        ui.state.session.director_current().map(|t| t.id),
        Some(latest_id)
    );
    assert_eq!(super::history::header_label(&ui.state), "雨夜分镜长对话");
    assert!(ui.find("director-timeline").is_some());
    assert!(ui.find("timeline-load-older").is_some());
    assert!(ui.find("director-continue").is_some());

    // Load older messages expands window and surfaces jump-latest.
    click(&mut ui, "timeline-load-older");
    assert!(ui.find("timeline-jump-latest").is_some());
    click(&mut ui, "timeline-jump-latest");

    // Continue prefills draft without auto-sending.
    click(&mut ui, "director-continue");
    assert!(!ui.state.shell.work.message.text.is_empty());
    assert!(!ui.state.session.director_busy());

    // History popover lists pure conversation threads (no Notes tab) and filters by Unicode query.
    click(&mut ui, "list-conversations");
    assert!(ui.find("director-history").is_some());
    assert!(ui.find("history-tab-threads").is_none());
    assert!(ui.find("history-tab-notes").is_none());
    click(&mut ui, "director-history-search");
    ui.ime(Ime::Commit("定妆".into()));
    step(&mut ui);
    assert!(ui.find(&format!("director-thread-{_old_id}")).is_some());
    assert!(ui.find(&format!("director-thread-{latest_id}")).is_none());
    press_key(&mut ui, Key::Escape);
    assert!(ui.find("director-history").is_none());
    assert!(!ui.state.shell.home_visible);
    assert!(ui.find("assistant").is_some());

    // Starting a new thread clears current selection without deleting persisted history.
    click(&mut ui, "agent-new");
    assert!(ui.state.session.director_current().is_none());
    assert_eq!(ui.state.session.director_history().unwrap().len(), 2);
}

#[test]
fn proposal_cards_apply_reject_stale_and_ignore_prose_tools() {
    let env = TrialEnv::new("proposals");
    let project_dir = env.project("prop");
    let cat = chat_catalogue("http://127.0.0.1:9/v1");

    let mut ui = open_studio(project_dir.clone(), (1370., 932.), true, cat.clone());
    ui.state
        .create(Kind::Text, [120., 120.], "剧本一", "原始剧本")
        .unwrap();
    ui.state
        .create(Kind::Text, [420., 120.], "镜头一", "初始描述")
        .unwrap();
    ui.state.after_edit();
    let ref_1 = text_node_ref(ui.state.node(1).unwrap());
    let ref_2 = text_node_ref(ui.state.node(2).unwrap());

    let mut u_prose = Message::new(Role::User, "给我建议".into());
    u_prose.refs = vec![ref_1.clone()];
    let a_prose = Message::new(
        Role::Assistant,
        "普通文本里提到 {\"name\":\"draft_nodes\",\"arguments\":{}} 不应执行。".into(),
    );

    let mut u_apply = Message::new(Role::User, "润色剧本一".into());
    u_apply.refs = vec![ref_1];
    let mut a_apply = Message::new(Role::Assistant, "已生成修订提案。".into());
    a_apply.proposals.push(Proposal {
        call_id: "call_rev_1".into(),
        name: "revise_prompt".into(),
        arguments: json!({ "node_id": 1, "prompt": "林岚站在雨夜站台，霓虹倒映湿漉地面" }),
        status: "pending".into(),
    });

    let tid_apply = seed_thread(
        &project_dir,
        "修订提案线程",
        vec![u_prose, a_prose, u_apply, a_apply],
    );

    let mut u_stale = Message::new(Role::User, "修订镜头一".into());
    u_stale.refs = vec![ref_2];
    let mut a_stale = Message::new(Role::Assistant, "另一个提案。".into());
    a_stale.proposals.push(Proposal {
        call_id: "call_stale_1".into(),
        name: "revise_prompt".into(),
        arguments: json!({ "node_id": 2, "prompt": "不应覆盖人工编辑" }),
        status: "pending".into(),
    });
    let tid_stale = seed_thread(&project_dir, "过期提案线程", vec![u_stale, a_stale]);

    ui.state.session.director_open(tid_apply).unwrap();
    click(&mut ui, "agent-on");
    assert!(ui.find("proposal-draft_nodes").is_none());
    assert!(ui.find("proposal-call_rev_1").is_some());
    click(&mut ui, "proposal-toggle-call_rev_1");
    assert_eq!(ui.state.node(1).unwrap().prompt, "原始剧本");

    // Explicit approve mutates canvas and supports undo.
    let [_, by, _, bh] = rect(&ui, "proposal-approve-call_rev_1");
    let [_, ly, _, lh] = rect(&ui, "timeline-messages");
    assert!(
        by + bh <= ly + lh + 0.5,
        "approve button clipped: {by}+{bh} > {ly}+{lh}"
    );
    click(&mut ui, "proposal-approve-call_rev_1");
    assert_eq!(
        ui.state.node(1).unwrap().prompt,
        "林岚站在雨夜站台，霓虹倒映湿漉地面"
    );
    assert!(ui.state.session.undo());
    assert_eq!(ui.state.node(1).unwrap().prompt, "原始剧本");

    // Switch to stale proposal thread, modify source node, confirm apply is blocked and reject works.
    ui.state.session.director_open(tid_stale).unwrap();
    ui.state
        .edit_text(2, None, Some("人工已更新".into()))
        .unwrap();
    ui.state.after_edit();
    step(&mut ui);
    assert!(ui.find("proposal-approve-call_stale_1").is_some());
    click(&mut ui, "proposal-approve-call_stale_1");
    assert_eq!(ui.state.node(2).unwrap().prompt, "人工已更新");

    click(&mut ui, "proposal-reject-call_stale_1");
    assert_eq!(ui.state.node(2).unwrap().prompt, "人工已更新");
    assert!(ui.find("proposal-approve-call_stale_1").is_none());
}

#[test]
fn hidden_panel_and_parked_tab_poll_director_without_auto_retry() {
    let env = TrialEnv::new("parked-error");
    let tab_a = env.project("tab-a");
    let tab_b = env.project("tab-b");
    Studio::open_project(tab_b.clone())
        .unwrap()
        .flush()
        .unwrap();
    let mut ui = open_studio(
        tab_a.clone(),
        (840., 560.),
        false,
        chat_catalogue("http://127.0.0.1:9/v1"),
    );
    click(&mut ui, "agent-on");
    click(&mut ui, "director-input");
    ui.ime(Ime::Commit("触发确认后关闭面板".into()));
    step(&mut ui);
    click(&mut ui, "director-send");
    click(&mut ui, "director-confirm-send");
    click(&mut ui, "agent-close");
    assert!(ui.find("assistant").is_none());
    wait_idle(&mut ui);

    // Unreachable service reports an error without crashing or retrying.
    assert!(ui.state.session.director_error().is_some());
    assert_eq!(
        ui.state
            .session
            .director_current()
            .unwrap()
            .messages
            .last()
            .unwrap()
            .state,
        Delivery::Failed
    );

    let tab_a_root = ui.state.session.root.clone();
    // Switching tabs preserves tab A's thread and parked tick runs cleanly.
    ui.state.begin_open(tab_b).unwrap();
    let start = Instant::now();
    while ui.state.project_transition_pending() {
        assert!(start.elapsed() < Duration::from_secs(5));
        ui.state.poll_project_transition();
        thread::yield_now();
    }
    step(&mut ui);
    assert!(ui.state.session.director_current().is_none());
    assert_eq!(
        ui.state.session.services.profiles().len(),
        2,
        "switching to tab B must preserve configured services"
    );
    assert!(
        ui.state
            .shell
            .desk
            .get(&tab_a_root)
            .and_then(|s| s.director_current())
            .is_some()
    );
    // Switching back to tab A keeps all configured services and Chat mode intact.
    ui.state.begin_open(tab_a_root.clone()).unwrap();
    let start = Instant::now();
    while ui.state.project_transition_pending() {
        assert!(start.elapsed() < Duration::from_secs(5));
        ui.state.poll_project_transition();
        thread::yield_now();
    }
    step(&mut ui);
    assert_eq!(
        ui.state.session.services.profiles().len(),
        2,
        "switching back to tab A must preserve configured services"
    );
    click(&mut ui, "agent-on");
    assert!(ui.find("director-model-picker").is_some());
}

mod presentation;
mod thinking;
mod writing;
#[test]
fn reasoning_pref_survives_selection_until_switch_and_confirmation_does_not_send() {
    use paida_core::generation::TextAdvanced;
    let env = TrialEnv::new("levels");
    for (width, height, dark) in [(840., 560., true), (1370., 932., false)] {
        let original = chat_catalogue("http://127.0.0.1:9/v1");
        let mut profiles = original.profiles().to_vec();
        let extra = TextAdvanced {
            reasoning_levels: vec!["low".into(), "high".into(), "max".into()],
            reasoning_mapping: r#"{"reasoning_effort": reasoningLevel}"#.into(),
            ..Default::default()
        };
        profiles[1].models[0].text_model.as_mut().unwrap().advanced = Some(extra);
        let settings = Settings {
            services: profiles,
            defaults: original.default_ids().clone(),
            ..Default::default()
        };
        let size = (width, height);
        let root = env.project(&format!("reasoning-{width}"));
        let mut ui = open_studio(root, size, dark, Catalogue::new(settings).unwrap());
        click(&mut ui, "agent-on");
        click(&mut ui, "agent-prefs");
        within(
            &ui,
            &[
                "director-reasoning-0",
                "director-reasoning-1",
                "director-reasoning-2",
                "director-reasoning-3",
                "director-scope-tools",
                "director-scope-summary",
            ],
            size,
        );
        let [_, level_y, _, level_h] = rect(&ui, "director-reasoning-1");
        let [_, image_y, _, _] = rect(&ui, "director-scope-images");
        assert!(level_y + level_h <= image_y);
        let mut previous = image_y;
        for control in [
            "director-scope-images",
            "director-scope-tools",
            "agent-options",
            "director-scope-summary",
        ] {
            let [_, y, _, height] = rect(&ui, control);
            assert!(y >= previous, "{control} overlaps the previous row");
            previous = y + height;
        }
        let [_, menu_y, _, menu_h] = rect(&ui, "director-prefs");
        assert!(previous <= menu_y + menu_h);
        click(&mut ui, "director-reasoning-1");
        press_key(&mut ui, Key::Escape);
        click(&mut ui, "director-input");
        ui.ime(Ime::Commit("一只纸船慢慢漂过。".into()));
        step(&mut ui);
        click(&mut ui, "director-send");
        within(
            &ui,
            &["director-confirm-reasoning", "director-confirm-send"],
            size,
        );
        assert!(!ui.state.session.director_busy() && ui.state.session.director_current().is_none());
        press_key(&mut ui, Key::Escape);
        click(&mut ui, "director-model-picker");
        click(&mut ui, "director-model-opt-0");
        click(&mut ui, "agent-prefs");
        assert!(ui.find("director-reasoning-levels").is_none());
    }
}
