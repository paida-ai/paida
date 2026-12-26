//! Real Rune actions with temporary conversation storage. These tests never
//! call a provider or enumerate the user's configured connections.
use super::*;
use rune::Ime;

fn catalogue() -> Catalogue {
    let mut settings = Settings::default();
    settings.services = chat_catalogue("http://127.0.0.1:9/v1").profiles().to_vec();
    settings
        .defaults
        .insert(Capability::Chat, "prov-pro".into());
    for name in ["first", "second"] {
        let mut media = Profile::new(Driver::Openai, name.into());
        media.name = format!("本地测试 {name}");
        media.base_url = "http://127.0.0.1:9/v1".into();
        media.capabilities = vec![Capability::Image];
        media.model = "image-one".into();
        media.models = ["image-one", "image-two"]
            .into_iter()
            .map(|id| {
                let mut m = ModelEntry::new(id.into(), ModelModality::Image);
                m.resolutions = vec!["1K".into(), "2K".into()];
                m.aspect_ratios = vec!["16:9".into(), "1:1".into()];
                m
            })
            .collect();
        settings.services.push(media);
    }
    settings.defaults.insert(Capability::Image, "first".into());
    Catalogue::new(settings).unwrap()
}

fn seeded(dir: PathBuf, size: (f32, f32), dark: bool, prompt: &str) -> Runtime<Studio> {
    let mut ui = open_studio(dir.clone(), size, dark);
    ui.state.session.services = catalogue();
    let user = Message::new(Role::User, "准备一份生成提案".into());
    let mut assistant = Message::new(Role::Assistant, "请核对后再提交。".into());
    assistant.proposals.push(Proposal {
        name: "propose_generation".into(),
        call_id: "cost".into(),
        arguments: json!({"kind":"image","title":"灯光试拍","prompt":prompt,"reference_ids":[]}),
        status: "pending".into(),
    });
    let id = seed_thread(&dir, "预检", vec![user, assistant]);
    ui.state.session.director_open(id).unwrap();
    click(&mut ui, "agent-on");
    ui
}

fn open_review(ui: &mut Runtime<Studio>) {
    scroll_into_view(ui, "proposal-approve-cost", "timeline-messages");
    click(ui, "proposal-approve-cost");
    assert!(ui.find("director-generation-review").is_some());
}

fn plan(ui: &Runtime<Studio>) -> Option<&paida_core::director::GenerationReview> {
    ui.state.gen_ui.generation.as_ref()?.plan()
}

#[test]
fn generation_history_rejects_untyped_or_borrowed_task_ids() {
    let mut row = json!({
        "call_id":"task", "name":"propose_generation", "status":"executed",
        "affected_nodes":[1], "note":"已确认",
    });
    assert!(parse_tool_outcome(&row.to_string()).is_none());
    for invalid in [json!(0), json!(null), json!("14"), json!(-1)] {
        row["task_id"] = invalid;
        assert!(parse_tool_outcome(&row.to_string()).is_none());
    }
    row["task_id"] = json!(14);
    assert_eq!(
        parse_tool_outcome(&row.to_string()).unwrap().task_id,
        Some(14)
    );
    row["name"] = json!("revise_prompt");
    assert!(parse_tool_outcome(&row.to_string()).is_none());
    row["task_id"] = json!(null);
    assert!(parse_tool_outcome(&row.to_string()).is_none());
}

#[test]
fn generation_history_preserves_keyframes_when_the_source_canvas_is_gone() {
    let proposal = Proposal {
        name: "propose_generation".into(),
        status: "executed".into(),
        call_id: "archived".into(),
        arguments: json!({
            "kind":"video", "video_mode":"first_last_frame", "title":"旧镜头",
            "prompt":"慢慢后退", "reference_ids":[4, 2], "text_reference_ids":[6],
        }),
    };
    let reference = Reference {
        node_id: 4,
        kind: "video".into(),
        title: "曾用侧面近景".into(),
        version: "local".into(),
    };
    let card = super::super::generation::generation_card(
        &Studio::demo(),
        &proposal,
        None,
        &[reference],
        None,
    );
    assert_eq!(
        card.sources,
        [
            "首帧 · 视频主候选封面 · 曾用侧面近景",
            "尾帧 · 节点 2",
            "文字 1 · 节点 6",
        ]
    );
    assert!(!card.can_track && !card.completed && card.task.is_none());
}

fn escape(ui: &mut Runtime<Studio>) {
    ui.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    step(ui);
}

#[test]
fn generation_review_is_separate_from_chat_and_esc_disposes_the_ticket() {
    let env = TrialEnv::new("review-escape");
    for (dark, size) in [(true, (840., 560.)), (false, (1370., 932.))] {
        let prompt = "镜头缓慢推进，保持画面中的人物位置。".repeat(75);
        let mut ui = seeded(env.project(&format!("case-{dark}")), size, dark, &prompt);
        let revision = ui.state.session.revision;
        let vm = build_timeline_vm(&ui.state);
        assert!(first_card(&vm, "cost").generation.is_some());
        open_review(&mut ui);
        let review = plan(&ui)
            .expect("missing local generation estimate")
            .clone();
        assert!(review.estimate.estimate.is_none());
        assert_eq!(review.wire_prompt, prompt);
        assert_eq!(ui.state.session.revision, revision);
        assert!(ui.state.board.nodes.is_empty());
        click(&mut ui, "director-generation-scroll");
        let [_, top, _, height] = rect(&ui, "director-generation-body");
        let [_, body_start, _, _] = rect(&ui, "director-generation-wire");
        assert!(body_start >= top && body_start + 28. < top + height);
        assert!(ui.state.jobs.receipts().next().is_none());
        for key in [
            "director-generation-cancel",
            "director-generation-confirm",
            "director-generation-recheck",
        ] {
            let [x, y, w, h] = rect(&ui, key);
            assert!(
                x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1,
                "{key}"
            );
        }
        assert!(
            ui.state
                .session
                .director_generation_submit(
                    review.thread_id,
                    review.message_id,
                    "cost",
                    &review.plan_id,
                    true,
                    false
                )
                .is_err()
        );
        escape(&mut ui);
        assert!(ui.state.gen_ui.generation.is_none());
        assert!(
            ui.state
                .session
                .director_generation_submit(
                    review.thread_id,
                    review.message_id,
                    "cost",
                    &review.plan_id,
                    true,
                    true
                )
                .is_err()
        );
        assert!(first_card(&build_timeline_vm(&ui.state), "cost").can_decide);
        scroll_into_view(&mut ui, "proposal-reject-cost", "timeline-messages");
        click(&mut ui, "proposal-reject-cost");
        assert_eq!(
            first_card(&build_timeline_vm(&ui.state), "cost").status,
            ProposalStatus::Rejected
        );
        assert_eq!(ui.state.session.jobs.receipts().count(), 0);
        assert!(ui.state.board.nodes.is_empty());
    }
}

#[test]
fn generation_review_model_and_prompt_changes_require_fresh_explicit_checks() {
    let env = TrialEnv::new("review-choices");
    let mut ui = seeded(
        env.project("choices"),
        (840., 560.),
        false,
        "长桌对面的人物近景",
    );
    open_review(&mut ui);
    assert_eq!(plan(&ui).unwrap().estimate.service_id, "first");
    for (field, value) in [
        ("service", 1),
        ("model", 1),
        ("resolution", 1),
        ("ratio", 1),
    ] {
        let old = plan(&ui).unwrap().plan_id.clone();
        click(&mut ui, &format!("director-generation-{field}"));
        click(&mut ui, &format!("director-generation-{field}-{value}"));
        assert!(plan(&ui).is_none(), "old price survived changing {field}");
        assert_eq!(ui.state.jobs.receipts().count(), 0);
        click(&mut ui, "director-generation-recheck");
        assert_ne!(
            plan(&ui)
                .unwrap_or_else(|| panic!("no plan after {field}"))
                .plan_id,
            old
        );
    }
    let current = plan(&ui).unwrap();
    assert_eq!(current.estimate.service_id, "second");
    assert_eq!(current.estimate.model.as_deref(), Some("image-two"));
    assert_eq!(current.estimate.resolution.as_deref(), Some("1K"));
    assert_eq!(current.estimate.aspect_ratio.as_deref(), Some("16:9"));
    click(&mut ui, "director-generation-prompt");
    ui.ime(Ime::Commit("暖光".into()));
    step(&mut ui);
    assert!(plan(&ui).is_none());
    click(&mut ui, "director-generation-recheck");
    assert!(plan(&ui).unwrap().wire_prompt.contains("暖光"));
    click(&mut ui, "director-generation-cancel");
    assert_eq!(ui.state.jobs.receipts().count(), 0);
    assert!(first_card(&build_timeline_vm(&ui.state), "cost").can_decide);
}

#[test]
fn stage_generation_picker_preserves_selection_order_and_never_sends() {
    let env = TrialEnv::new("stage-refs");
    let mut ui = open_studio(env.project("shots"), (840., 560.), true);
    let id = ui
        .state
        .stage_create([0., 0.], None, Some("dialogue"))
        .unwrap();
    ui.state.stage_open(id);
    ui.state.stage3d.ui.include_depth = true;
    ui.state.stage_capture_now();
    let shot = ui.state.stage3d.ui.shot_tray[0].node_id;
    let depth = ui
        .state
        .board
        .nodes
        .values()
        .find(|n| n.kind == Kind::Image && n.id != shot)
        .unwrap()
        .id;
    ui.state.stage3d.ui.include_depth = false;
    ui.state.stage_capture_now();
    let other = ui.state.stage3d.ui.shot_tray[0].node_id;
    assert_ne!(other, shot);
    click(&mut ui, "stage3d-generation");
    assert!(ui.find("stage3d-generation-picker").is_some());
    let [_, top, _, height] = rect(&ui, "stage3d-generation-sources");
    for node in [id, shot, other, depth] {
        let [_, y, _, h] = rect(&ui, &format!("stage3d-generation-source-{node}"));
        assert!(y >= top && y + h <= top + height);
    }
    escape(&mut ui);
    assert!(ui.state.stage_is_open());
    assert!(ui.state.director_refs().is_empty());
    click(&mut ui, "stage3d-generation");
    click(&mut ui, "stage3d-generation-first-last");
    for node in [shot, depth] {
        let key = format!("stage3d-generation-source-{node}");
        scroll_into_view(&mut ui, &key, "stage3d-generation-sources");
        click(&mut ui, &key);
    }
    click(&mut ui, "stage3d-generation-draft");
    assert!(!ui.state.stage_is_open());
    assert_eq!(ui.state.director_refs(), &[shot, depth]);
    assert!(
        ui.state
            .director_draft_text()
            .contains(&format!("首帧用节点 {shot}"))
    );
    assert!(
        ui.state
            .director_draft_text()
            .contains(&format!("尾帧用节点 {depth}"))
    );
    assert!(ui.state.session.director_current().is_none());
    assert_eq!(ui.state.jobs.receipts().count(), 0);
    assert!(ui.find("director-confirm-send").is_none());
}

#[test]
fn submitted_generation_card_locates_only_the_trusted_output_after_reopen() {
    let env = TrialEnv::new("generation-history");
    let dir = env.project("history");
    let mut ui = open_studio(dir.clone(), (1370., 932.), false);
    let target = ui
        .state
        .create(Kind::Video, [122., 160.], "长桌反打", "低角度")
        .unwrap();
    ui.state.flush().unwrap();
    let user = Message::new(Role::User, "生成一个候选".into());
    let mut bot = Message::new(Role::Assistant, "请核对生成费用。".into());
    bot.proposals.push(Proposal {
        name: "propose_generation".into(),
        call_id: "queued".into(),
        arguments: json!({"kind":"video","title":"长桌反打","prompt":"低角度","reference_ids":[]}),
        status: "executed".into(),
    });
    let result = Message::new(
        Role::Tool,
        json!({
            "name":"propose_generation","call_id":"queued","status":"executed",
            "affected_nodes":[target],"note":"已接受未知费用 · 5 秒 · 已调整提示词","task_id":901,
        })
        .to_string(),
    );
    let id = seed_thread(&dir, "已发任务", vec![user, bot, result]);
    drop(ui);
    let mut ui = open_studio(dir, (1370., 932.), false);
    ui.state.session.director_open(id).unwrap();
    click(&mut ui, "agent-on");
    let vm = build_timeline_vm(&ui.state);
    let card = first_card(&vm, "queued");
    assert!(!card.can_decide);
    let receipt = card.generation.as_ref().unwrap().task.as_deref().unwrap();
    assert!(receipt.contains("已接受未知费用 · 5 秒 · 已调整提示词"));
    assert!(
        card.generation
            .as_ref()
            .unwrap()
            .task
            .as_deref()
            .unwrap()
            .contains("901")
    );
    assert!(ui.find("proposal-approve-queued").is_none());
    click(&mut ui, "proposal-locate-queued");
    assert_eq!(ui.state.selected, vec![target]);
    assert_eq!(ui.state.jobs.receipts().count(), 0);
}

#[test]
fn generation_review_blocks_stale_approval_and_preserves_the_proposal() {
    let env = TrialEnv::new("generation-stale");
    let mut ui = seeded(env.project("stale"), (1370., 932.), true, "变化前的提示词");
    open_review(&mut ui);
    let review = plan(&ui).unwrap().clone();
    ui.state.session.changed();
    step(&mut ui);
    assert!(plan(&ui).is_none());
    assert!(
        ui.state
            .session
            .director_generation_submit(
                review.thread_id,
                review.message_id,
                "cost",
                &review.plan_id,
                true,
                true
            )
            .is_err()
    );
    assert_eq!(ui.state.jobs.receipts().count(), 0);
    assert!(ui.state.board.nodes.is_empty());
    escape(&mut ui);
    assert!(first_card(&build_timeline_vm(&ui.state), "cost").can_decide);
}
