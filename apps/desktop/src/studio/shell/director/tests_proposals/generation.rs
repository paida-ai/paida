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
    let mut assistant = Message::new(Role::Assistant, "这是本次生成的建议。".into());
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
    scroll_into_view(ui, "proposal-parameters-cost", "timeline-messages");
    assert!(ui.find("proposal-generate-cost").is_some());
    assert!(ui.find("proposal-approve-cost").is_none());
    click(ui, "proposal-parameters-cost");
    assert!(ui.find("director-generation-settings").is_some());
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
fn optional_generation_settings_are_local_and_esc_disposes_the_ticket() {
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
            "director-generation-submit",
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
fn changes_clear_old_estimates_and_optional_refresh_never_submits() {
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
    let mut bot = Message::new(Role::Assistant, "可以开始试拍了。".into());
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
            "affected_nodes":[target],"note":"服务未提供报价 · 5 秒 · 已调整提示词","task_id":901,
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
    assert!(receipt.contains("服务未提供报价 · 5 秒 · 已调整提示词"));
    assert!(
        card.generation
            .as_ref()
            .unwrap()
            .task
            .as_deref()
            .unwrap()
            .contains("901")
    );
    assert!(ui.find("proposal-generate-queued").is_none());
    assert!(ui.find("proposal-parameters-queued").is_none());
    click(&mut ui, "proposal-locate-queued");
    assert_eq!(ui.state.selected, vec![target]);
    assert_eq!(ui.state.jobs.receipts().count(), 0);
}

#[test]
fn generation_settings_block_stale_submissions_and_preserve_the_proposal() {
    let env = TrialEnv::new("generation-stale");
    let mut ui = seeded(env.project("stale"), (1370., 932.), true, "变化前的提示词");
    open_review(&mut ui);
    let review = plan(&ui).unwrap().clone();
    ui.state.session.changed();
    step(&mut ui);
    assert!(plan(&ui).is_none());
    click(&mut ui, "director-generation-submit");
    assert!(ui.find("director-generation-settings").is_some());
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

/// Real color shots from one frozen timeline. The first also has a depth
/// companion, which is permitted as a normal reference but never as a pose.
fn frame_guides(dir: PathBuf, dark: bool, frames: &[u32]) -> (Runtime<Studio>, u64, Vec<u64>, u64) {
    use paida_core::{stage::StageCaptureOptions, stage3d::StageOp};
    let mut ui = open_studio(dir, (840., 560.), dark);
    let s = &mut ui.state.session;
    let owner = s.stage_create([0., 0.], None, Some("dialogue")).unwrap();
    s.stage_apply(
        owner,
        &[StageOp::SetTimelineRange {
            fps: Some(24),
            start_frame: Some(0),
            end_frame: Some(150),
        }],
        false,
    )
    .unwrap();
    let mut photos = Vec::new();
    let mut depth = None;
    for &frame in frames {
        let shot = s
            .stage_capture(
                owner,
                StageCaptureOptions {
                    frame,
                    camera_id: Some("cam-1".into()),
                    width: Some(192),
                    height: Some(128),
                    include_depth: depth.is_none(),
                    ..Default::default()
                },
            )
            .unwrap();
        photos.push(shot.created_nodes[0]);
        if depth.is_none() {
            depth = shot.depth_nodes.first().copied();
        }
    }
    ui.state.stage_open(owner);
    (ui, owner, photos, depth.unwrap())
}

fn select_frame(ui: &mut Runtime<Studio>, id: u64) {
    let key = format!("stage3d-generation-source-{id}");
    scroll_into_view(ui, &key, "stage3d-generation-guide-sources-0");
    click(ui, &key);
}

#[test]
fn stage_frame_guide_uses_exact_frame_order_and_preserves_text_without_sending() {
    let env = TrialEnv::new("guide-order");
    let (mut ui, owner, photos, depth) =
        frame_guides(env.project("shots"), false, &[0, 39, 61, 87, 123, 136, 146]);
    let expected = ui
        .state
        .session
        .stage_guide_plan(owner, &photos[..5])
        .unwrap();
    assert_eq!(expected.fps, 24);
    assert_eq!(
        expected.frames.iter().map(|f| f.frame).collect::<Vec<_>>(),
        [0, 39, 61, 87, 123]
    );
    let prior = "保留此前的文字。";
    ui.state.shell.work.message = rune::TextEdit::new(prior).with_return_inserts_newline(true);
    click(&mut ui, "stage3d-generation");
    click(&mut ui, "stage3d-generation-guide");
    for disallowed in [depth, owner] {
        assert!(
            ui.presented(&format!("stage3d-generation-source-{disallowed}"))
                .is_none()
        );
    }
    let pane = rect(&ui, "stage3d-generation-picker");
    let mut right = pane[0];
    for key in ["image", "video", "first-last", "guide", "prev", "next"] {
        let [x, _, w, _] = rect(&ui, &format!("stage3d-generation-{key}"));
        assert!(
            x >= right - 1. && x + w <= pane[0] + pane[2],
            "mode or pager overlapped {key}"
        );
        right = x + w;
    }
    click(&mut ui, "stage3d-generation-next");
    assert!(
        ui.presented(&format!("stage3d-generation-source-{}", photos[6]))
            .is_some()
    );
    click(&mut ui, "stage3d-generation-prev");
    for &id in &photos[..5] {
        select_frame(&mut ui, id);
    }
    click(&mut ui, "stage3d-generation-video");
    click(&mut ui, "stage3d-generation-guide");
    click(&mut ui, "stage3d-generation-draft");
    assert!(!ui.state.stage_is_open());
    assert_eq!(ui.state.director_refs(), &photos[..5]);
    assert_eq!(
        ui.state.director_draft_text(),
        format!("{prior}\n{}", expected.instruction)
    );
    assert!(ui.state.session.director_current().is_none());
    assert_eq!(ui.state.jobs.receipts().count(), 0);
    assert!(ui.find("director-confirm-send").is_none());
}

#[test]
fn stage_frame_guide_blocks_reversed_frames_and_unrelated_or_reordered_refs() {
    let env = TrialEnv::new("guide-errors");
    let (mut ui, _, photos, depth) = frame_guides(env.project("shots"), true, &[12, 32]);
    click(&mut ui, "stage3d-generation");
    click(&mut ui, &format!("stage3d-generation-source-{depth}"));
    click(&mut ui, "stage3d-generation-guide");
    select_frame(&mut ui, photos[1]);
    select_frame(&mut ui, photos[0]);
    click(&mut ui, "stage3d-generation-draft");
    assert!(ui.state.stage_is_open());
    assert!(ui.state.director_refs().is_empty());
    assert!(ui.state.director_draft_text().is_empty());
    select_frame(&mut ui, photos[1]);
    select_frame(&mut ui, photos[1]);
    for prior in [vec![depth], vec![photos[1], photos[0]]] {
        ui.state.shell.work.refs = prior.clone();
        step(&mut ui);
        let [x, y, w, h] = rect(&ui, "stage3d-generation-draft");
        ui.pointer_move(x + w / 2., y + h / 2.);
        ui.pointer_down(x + w / 2., y + h / 2.);
        ui.pointer_up(x + w / 2., y + h / 2.);
        step(&mut ui);
        assert!(ui.state.stage_is_open());
        assert_eq!(ui.state.director_refs(), prior);
        assert!(ui.state.director_draft_text().is_empty());
    }
    ui.state.shell.work.refs.clear();
    click(&mut ui, "stage3d-generation-draft");
    let expected = ui.state.director_draft_text();
    assert!(expected.contains(&format!("节点 {} 对应第 0 帧", photos[0])));
    assert!(expected.contains(&format!("节点 {} 对应第 20 帧", photos[1])));
    assert_eq!(ui.state.director_refs(), photos);
    assert!(ui.state.session.director_current().is_none());
    assert_eq!(ui.state.jobs.receipts().count(), 0);
}
