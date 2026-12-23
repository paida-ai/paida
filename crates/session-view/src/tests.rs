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
                    stale_refs: Vec::new(),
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
