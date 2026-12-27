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
    fn completed_reply(&self, thread_id: u64, message_id: u64) -> Option<&str> {
        self.vm
            .messages
            .iter()
            .find(|m| {
                self.vm.thread_id == Some(thread_id)
                    && m.id == message_id
                    && crate::view::can_copy_message(m)
            })
            .map(|m| m.text.as_str())
    }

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
                    generation: None,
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
                    generation: None,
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

#[test]
fn transcript_measures_jimeng_bubble_spacing_refs_and_copy_control_across_widths_and_themes() {
    use paida_ui::tokens::{radius, space};

    let vm = TimelineVm {
        thread_id: Some(11),
        heading: "即梦对齐测试".into(),
        stage_name: "画布创作".into(),
        empty_suggestions: Vec::new(),
        messages: vec![
            TimelineMessageVm {
                id: 1,
                role: TimelineRole::User,
                text: "你好".into(),
                delivery: TimelineDelivery::Complete,
                refs: Vec::new(),
                proposals: Vec::new(),
            },
            TimelineMessageVm {
                id: 2,
                role: TimelineRole::Assistant,
                text: "第一段：先拍雨夜站台的水洼倒影。\n\n第二段：再切林岚侧脸近景，保留留白。"
                    .into(),
                delivery: TimelineDelivery::Complete,
                refs: vec![TimelineRefVm {
                    node_id: 7,
                    title: "雨夜站台".into(),
                    kind_label: "图片".into(),
                    alive: true,
                }],
                proposals: Vec::new(),
            },
            TimelineMessageVm {
                id: 3,
                role: TimelineRole::User,
                text: "请结合引用把这一场拆成两个镜头，并保持冷暖反差与清晰节奏。".into(),
                delivery: TimelineDelivery::Complete,
                refs: vec![TimelineRefVm {
                    node_id: 8,
                    title: "角色林岚".into(),
                    kind_label: "图片".into(),
                    alive: true,
                }],
                proposals: Vec::new(),
            },
        ],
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
        for size in [(360., 520.), (284., 420.)] {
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

            let [lx, _, lw, _] = ui.presented("timeline-messages").unwrap().0;
            let [ux, uy, uw, uh] = ui.presented("timeline-msg-1").unwrap().0;
            let [ax, ay, aw, _] = ui.presented("timeline-msg-2").unwrap().0;
            let [gx, _, gw, _] = ui.presented("timeline-msg-3").unwrap().0;

            // Short user bubble hugs content on the right with ~46pt height and 16pt radius.
            assert!(((ux + uw) - (lx + lw)).abs() <= 1.0);
            assert!(uw < lw * 0.45, "short bubble too wide: {uw} vs {lw}");
            assert!(
                (uh - 46.).abs() <= 5.0,
                "single-line user bubble height drifted from ~46pt: {uh}"
            );
            let elements = ui.elements();
            let user_el = elements
                .iter()
                .find(|e| e.key.as_deref() == Some("timeline-msg-1"))
                .expect("missing user bubble element");
            assert_eq!(user_el.radius, radius::TILE);

            // ~20pt turn spacing between user bubble and full-width borderless assistant reply.
            assert!(
                ((ay - (uy + uh)) - space::LG).abs() <= 1.0,
                "expected ~20pt gap between user and assistant, got {}",
                ay - (uy + uh)
            );
            assert!((ax - lx).abs() <= 1.0 && (aw - lw).abs() <= 1.0);

            // Long user bubble wraps within max width and aligns its ref chip with inner prose.
            assert!(((gx + gw) - (lx + lw)).abs() <= 1.0);
            assert!(gw <= lw * 0.82);
            let [urx, _, urw, _] = ui.presented("msg-ref-3-8").unwrap().0;
            assert!(
                (urx - (gx + space::MD)).abs() <= 1.0,
                "user ref chip not aligned with bubble inner left: {urx} vs {}",
                gx + space::MD
            );
            assert!(urx + urw <= gx + gw - space::MD + 1.0);

            // Assistant ref chip and copy icon align flush-left with assistant prose.
            let [arx, _, _, _] = ui.presented("msg-ref-2-7").unwrap().0;
            assert!((arx - ax).abs() <= 1.0);

            assert!(ui.find("timeline-copy-1").is_none());
            assert!(ui.find("timeline-copy-3").is_none());
            let copy_el = elements
                .iter()
                .find(|e| e.key.as_deref() == Some("timeline-copy-2"))
                .expect("missing assistant copy button");
            assert_eq!(copy_el.role, "button");
            assert!((copy_el.rect[0] - ax).abs() <= 1.0);
            assert!((copy_el.rect[2] - 26.).abs() <= 0.5 && (copy_el.rect[3] - 26.).abs() <= 0.5);
            assert!(copy_el.rect[0] + copy_el.rect[2] <= lx + lw + 0.5);

            // Clicking copy must only invoke tx.copy and never emit host timeline actions.
            let (cx, cy) = ui.find("timeline-copy-2").unwrap();
            ui.pointer_down(cx, cy);
            ui.pointer_up(cx, cy);
            ui.frame(0.);
            assert!(ui.state.actions.is_empty());

            // Ref selection remains wired to SelectRef.
            let (rx, ry) = ui.find("msg-ref-3-8").unwrap();
            ui.pointer_down(rx, ry);
            ui.pointer_up(rx, ry);
            ui.frame(0.);
            assert_eq!(ui.state.actions.last(), Some(&TimelineAction::SelectRef(8)));
        }
    }
}

#[test]
fn copy_only_complete_assistant_replies_in_the_active_thread() {
    let msg = |id, role, delivery, text: &str| TimelineMessageVm {
        id,
        role,
        text: text.into(),
        delivery,
        refs: Vec::new(),
        proposals: Vec::new(),
    };
    let vm = TimelineVm {
        thread_id: Some(19),
        heading: "复制可见性".into(),
        stage_name: "画布创作".into(),
        empty_suggestions: Vec::new(),
        messages: vec![
            msg(1, TimelineRole::User, TimelineDelivery::Complete, "提问"),
            msg(
                2,
                TimelineRole::Assistant,
                TimelineDelivery::Complete,
                "完整回复正文",
            ),
            msg(
                3,
                TimelineRole::Assistant,
                TimelineDelivery::Streaming,
                "流式输出中",
            ),
            msg(
                4,
                TimelineRole::Assistant,
                TimelineDelivery::Stopped,
                "已停止回复",
            ),
            msg(
                5,
                TimelineRole::Assistant,
                TimelineDelivery::Failed,
                "失败回复",
            ),
            msg(
                6,
                TimelineRole::Assistant,
                TimelineDelivery::Interrupted,
                "中断回复",
            ),
            msg(
                7,
                TimelineRole::Assistant,
                TimelineDelivery::Complete,
                "   \n\t  ",
            ),
        ],
        visible_limit: DEFAULT_WINDOW_LIMIT,
        stick_bottom: false,
        busy: false,
        show_stop_control: false,
        error: None,
        can_continue: false,
        show_settings_cta: false,
        input_focus_key: "director-input".into(),
        model_badge: None,
    };

    let mut ui = Runtime::new(
        TestApp {
            vm,
            actions: Vec::new(),
            hints: paida_ui::Hints::default(),
        },
        draw,
        (360., 600.),
        Env::new(true, 1.),
    );
    ui.frame(0.);
    assert!(ui.find("timeline-copy-2").is_some());
    for absent in [
        "timeline-copy-1",
        "timeline-copy-3",
        "timeline-copy-4",
        "timeline-copy-5",
        "timeline-copy-6",
        "timeline-copy-7",
    ] {
        assert!(ui.find(absent).is_none(), "unexpected copy key {absent}");
    }

    assert_eq!(
        crate::view::split_paragraphs("第一段\r\n\r\n第二段\n  \n第三段"),
        vec!["第一段", "第二段", "第三段"]
    );
    assert!(crate::view::split_paragraphs(" \n\t ").is_empty());

    assert_eq!(ui.state.completed_reply(19, 2), Some("完整回复正文"));
    assert_eq!(ui.state.completed_reply(18, 2), None);
    assert_eq!(ui.state.completed_reply(19, 3), None);
    assert_eq!(ui.state.completed_reply(19, 1), None);
}

#[test]
fn generation_parameters_and_immediate_submit_are_distinct_timeline_actions() {
    for (dark, validity) in [(true, true), (false, true), (true, false)] {
        let mut vm = TimelineVm::empty("画布", vec![]);
        vm.thread_id = Some(2);
        vm.messages.push(TimelineMessageVm {
            id: 17,
            role: TimelineRole::Assistant,
            text: "建议用全景".into(),
            delivery: TimelineDelivery::Complete,
            refs: Vec::new(),
            proposals: vec![ProposalCardVm {
                generation: Some(GenerationCardVm {
                    destination: "新建视频节点".into(),
                    sources: vec!["首帧 · 机位图".into()],
                    prompt: "缓慢跟拍".into(),
                    task: None,
                    can_track: false,
                    completed: false,
                }),
                call_id: "take".into(),
                title: "视频生成提案".into(),
                status: ProposalStatus::Pending,
                valid: validity,
                issue: None,
                notice: None,
                stale_refs: Vec::new(),
                stale_labels: Vec::new(),
                targets: Vec::new(),
                drafts: Vec::new(),
                expanded: false,
                can_decide: true,
                is_pending_decision: true,
                show_diff: false,
                locate: None,
            }],
        });
        let app = TestApp {
            vm,
            actions: Vec::new(),
            hints: paida_ui::Hints::default(),
        };
        let mut ui = Runtime::new(app, draw, (320., 480.), Env::new(!dark, 1.));
        ui.frame(0.);
        assert!(ui.find("proposal-approve-take").is_none());
        assert!(ui.state.actions.is_empty());
        let mut previous = 0.;
        for key in ["reject", "parameters", "generate"] {
            let [left, _, width, _] = ui.presented(&format!("proposal-{key}-take")).unwrap().0;
            assert!(left >= previous - 0.5 && left + width <= 320.5);
            previous = left + width;
        }
        for key in ["parameters", "generate"] {
            let (x, y) = ui.find(&format!("proposal-{key}-take")).unwrap();
            ui.pointer_down(x, y);
            ui.pointer_up(x, y);
            ui.frame(0.);
        }
        if validity {
            assert_eq!(
                ui.state.actions,
                vec![
                    TimelineAction::GenerationSettings {
                        thread_id: 2,
                        message_id: 17,
                        call_id: "take".into()
                    },
                    TimelineAction::Generate {
                        thread_id: 2,
                        message_id: 17,
                        call_id: "take".into()
                    },
                ]
            );
        } else {
            assert!(ui.state.actions.is_empty());
        }
    }
}
