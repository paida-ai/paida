use super::*;
use paida_ui::Window;
use rune::{Cx, El, Env, Runtime};

struct TestApp {
    vm: TimelineVm,
    actions: Vec<TimelineAction>,
    hints: paida_ui::Hints,
}

impl Window for TestApp {
    fn hints(&mut self) -> &mut paida_ui::Hints {
        &mut self.hints
    }
}

impl TimelineHost for TestApp {
    fn on_timeline(&mut self, action: TimelineAction) -> TimelineOutcome {
        self.actions.push(action);
        TimelineOutcome::REDRAW
    }
}

fn draw(s: &TestApp, cx: &mut Cx<TestApp>) -> El {
    let dark = !cx.system_dark();
    paida_ui::appearance::render(dark, || {
        let (w, h) = cx.window_size();
        view::<TestApp>(&s.vm, w, h)
    })
}

#[test]
fn unicode_chunking_and_windowing_never_split_scalars() {
    let long = "镜头一：雨夜霓虹\n".repeat(120) + &"🎭".repeat(500);
    let chunks = split_unicode_chunks(&long, 300);
    assert!(chunks.len() > 4);
    assert!(
        chunks
            .iter()
            .all(|c| !c.is_empty() && c.chars().count() <= 300)
    );
    assert_eq!(truncate_chars("导演助手😀测试", 5), "导演助手…");

    let items: Vec<usize> = (0..100).collect();
    let (hidden, shown) = visible_window(&items, 20);
    assert_eq!(hidden, 80);
    assert_eq!(shown.len(), 20);
    assert_eq!(shown[0], 80);
    assert_eq!(shown[19], 99);
}

#[test]
fn timeline_renders_long_history_and_dispatches_via_object_safe_host() {
    let messages: Vec<_> = (0..64)
        .map(|i| TimelineMessageVm {
            id: i + 1,
            role: if i % 2 == 0 {
                TimelineRole::User
            } else {
                TimelineRole::Assistant
            },
            text: format!("第 {} 条消息：长文本🎭{}", i + 1, "雨夜街道".repeat(25)),
            delivery: TimelineDelivery::Complete,
            refs: if i == 62 {
                vec![TimelineRefVm {
                    node_id: 9,
                    title: "角色林岚".into(),
                    kind_label: "图片".into(),
                    alive: true,
                }]
            } else {
                Vec::new()
            },
            proposals: if i == 63 {
                vec![ProposalCardVm {
                    call_id: "call_1".into(),
                    title: "修订提示词".into(),
                    status: ProposalStatus::Pending,
                    valid: true,
                    issue: None,
                    notice: None,
                    stale_refs: Vec::new(),
                    stale_labels: Vec::new(),
                    targets: vec![ProposalTargetVm {
                        node_id: 9,
                        old_title: "角色林岚".into(),
                        new_title: "角色林岚".into(),
                        old_prompt: "旧词".into(),
                        new_prompt: "新词".into(),
                    }],
                    drafts: Vec::new(),
                    expanded: true,
                    can_decide: true,
                    is_pending_decision: true,
                    show_diff: true,
                    locate: None,
                }]
            } else {
                Vec::new()
            },
        })
        .collect();
    let vm = TimelineVm {
        thread_id: Some(42),
        heading: "分镜润色".into(),
        stage_name: "画布创作".into(),
        empty_suggestions: Vec::new(),
        messages,
        visible_limit: 12,
        stick_bottom: true,
        busy: false,
        show_stop_control: true,
        error: Some("上次请求中断".into()),
        can_continue: true,
        show_settings_cta: false,
        input_focus_key: "director-input".into(),
        model_badge: Some("demo".into()),
    };

    for dark in [true, false] {
        for size in [(1370., 932.), (840., 560.)] {
            let app = TestApp {
                vm: vm.clone(),
                actions: Vec::new(),
                hints: paida_ui::Hints::default(),
            };
            let mut ui = Runtime::new(app, draw, size, Env::new(!dark, 1.));
            ui.frame(0.);
            assert!(ui.find("director-timeline").is_some());
            assert!(ui.find("timeline-load-older").is_some());
            assert!(ui.find("proposal-approve-call_1").is_some());
            assert!(ui.find("proposal-reject-call_1").is_some());
            assert!(ui.find("director-continue").is_some());

            let (x, y) = ui.find("timeline-load-older").unwrap();
            ui.pointer_down(x, y);
            ui.pointer_up(x, y);
            ui.frame(0.);
            assert_eq!(ui.state.actions.last(), Some(&TimelineAction::LoadOlder));

            let (x, y) = ui.find("proposal-approve-call_1").unwrap();
            ui.pointer_down(x, y);
            ui.pointer_up(x, y);
            ui.frame(0.);
            assert_eq!(
                ui.state.actions.last(),
                Some(&TimelineAction::DecideProposal {
                    thread_id: 42,
                    message_id: 64,
                    call_id: "call_1".into(),
                    approve: true,
                })
            );
        }
    }
}

#[test]
fn completed_timeline_omits_duplicate_heading_strip() {
    let vm = TimelineVm {
        thread_id: Some(7),
        heading: "把车站等车这场戏拆成两个镜头。".into(),
        stage_name: "画布创作".into(),
        empty_suggestions: Vec::new(),
        messages: vec![
            TimelineMessageVm {
                id: 1,
                role: TimelineRole::User,
                text: "把车站等车这场戏拆成两个镜头。".into(),
                delivery: TimelineDelivery::Complete,
                refs: vec![TimelineRefVm {
                    node_id: 3,
                    title: "远处铃声".into(),
                    kind_label: "音频".into(),
                    alive: true,
                }],
                proposals: Vec::new(),
            },
            TimelineMessageVm {
                id: 2,
                role: TimelineRole::Assistant,
                text: "先用声音引入，再切人物表情。".into(),
                delivery: TimelineDelivery::Complete,
                refs: Vec::new(),
                proposals: Vec::new(),
            },
        ],
        visible_limit: DEFAULT_WINDOW_LIMIT,
        stick_bottom: true,
        busy: false,
        show_stop_control: true,
        error: None,
        can_continue: false,
        show_settings_cta: false,
        input_focus_key: "director-input".into(),
        model_badge: Some("demo".into()),
    };
    let app = TestApp {
        vm,
        actions: Vec::new(),
        hints: paida_ui::Hints::default(),
    };
    let mut ui = Runtime::new(app, draw, (400., 360.), Env::new(false, 1.));
    ui.frame(0.);
    assert!(ui.find("director-timeline").is_some());
    assert!(ui.find("director-continue").is_none());
    assert!(ui.find("timeline-jump-latest").is_none());
    assert!(ui.find("msg-ref-1-3").is_some());
    let [_, list_y, _, _] = ui.presented("timeline-messages").unwrap().0;
    assert!(
        list_y <= 0.5,
        "expected message list to start at top without duplicate heading bar, got y={list_y}"
    );
}

#[test]
fn busy_timeline_renders_at_most_one_stop_control() {
    let base = TimelineVm {
        thread_id: Some(9),
        heading: "流式回复".into(),
        stage_name: "画布创作".into(),
        empty_suggestions: Vec::new(),
        messages: vec![TimelineMessageVm {
            id: 1,
            role: TimelineRole::Assistant,
            text: "正在思考".into(),
            delivery: TimelineDelivery::Streaming,
            refs: Vec::new(),
            proposals: Vec::new(),
        }],
        visible_limit: DEFAULT_WINDOW_LIMIT,
        stick_bottom: true,
        busy: true,
        show_stop_control: true,
        error: None,
        can_continue: false,
        show_settings_cta: false,
        input_focus_key: "director-input".into(),
        model_badge: None,
    };
    let mut ui = Runtime::new(
        TestApp {
            vm: base.clone(),
            actions: Vec::new(),
            hints: paida_ui::Hints::default(),
        },
        draw,
        (360., 360.),
        Env::new(false, 1.),
    );
    ui.frame(0.);
    assert!(ui.find("director-stop-header").is_none());
    assert!(ui.find("director-stop-inline").is_some());
    let (x, y) = ui.find("director-stop-inline").unwrap();
    ui.pointer_down(x, y);
    ui.pointer_up(x, y);
    ui.frame(0.);
    assert_eq!(ui.state.actions.last(), Some(&TimelineAction::Stop(9)));

    // When host composer owns the single stop button, timeline renders zero stop controls.
    let mut owned = base;
    owned.show_stop_control = false;
    let mut ui2 = Runtime::new(
        TestApp {
            vm: owned,
            actions: Vec::new(),
            hints: paida_ui::Hints::default(),
        },
        draw,
        (360., 360.),
        Env::new(true, 1.),
    );
    ui2.frame(0.);
    assert!(ui2.find("director-stop-header").is_none());
    assert!(ui2.find("director-stop-inline").is_none());
}

#[test]
fn executed_locate_button_respects_enabled_state_across_themes_and_sizes() {
    for (enabled, expected_click) in [(true, true), (false, false)] {
        let vm = TimelineVm {
            thread_id: Some(5),
            heading: "提案结果".into(),
            stage_name: "画布创作".into(),
            empty_suggestions: Vec::new(),
            messages: vec![TimelineMessageVm {
                id: 2,
                role: TimelineRole::Assistant,
                text: "已生成草稿".into(),
                delivery: TimelineDelivery::Complete,
                refs: Vec::new(),
                proposals: vec![ProposalCardVm {
                    call_id: "call_done".into(),
                    title: "新建草稿节点".into(),
                    status: ProposalStatus::Executed,
                    valid: false,
                    issue: None,
                    notice: None,
                    stale_refs: Vec::new(),
                    stale_labels: Vec::new(),
                    targets: Vec::new(),
                    drafts: vec![ProposalDraftVm {
                        kind_label: "文本".into(),
                        role_label: Some("分镜".into()),
                        title: "镜头 1".into(),
                        prompt: "雨夜车灯".into(),
                        inputs: vec![1],
                        input_labels: vec!["剧本·车站".into()],
                    }],
                    expanded: true,
                    can_decide: false,
                    is_pending_decision: false,
                    show_diff: false,
                    locate: Some(ProposalLocateVm {
                        label: "定位草稿".into(),
                        enabled,
                        tooltip: if enabled {
                            "在画布中居中查看已创建的草稿".into()
                        } else {
                            "对应草稿已删除或已撤销".into()
                        },
                    }),
                }],
            }],
            visible_limit: DEFAULT_WINDOW_LIMIT,
            stick_bottom: true,
            busy: false,
            show_stop_control: false,
            error: None,
            can_continue: false,
            show_settings_cta: false,
            input_focus_key: "director-input".into(),
            model_badge: None,
        };
        for dark in [true, false] {
            for size in [(1370., 932.), (840., 560.)] {
                let mut ui = Runtime::new(
                    TestApp {
                        vm: vm.clone(),
                        actions: Vec::new(),
                        hints: paida_ui::Hints::default(),
                    },
                    draw,
                    size,
                    Env::new(!dark, 1.),
                );
                ui.frame(0.);
                let (x, y) = ui.find("proposal-locate-call_done").unwrap();
                ui.pointer_down(x, y);
                ui.pointer_up(x, y);
                ui.frame(0.);
                if expected_click {
                    assert_eq!(
                        ui.state.actions.last(),
                        Some(&TimelineAction::LocateProposalNodes {
                            thread_id: 5,
                            message_id: 2,
                            call_id: "call_done".into(),
                        })
                    );
                } else {
                    assert!(ui.state.actions.is_empty());
                }
            }
        }
    }
}
