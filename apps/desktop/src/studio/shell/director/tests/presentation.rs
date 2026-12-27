//! Typography, history and handoff through the production Rune event loop.
use super::super::{chat, composer, history};
use super::*;

#[test]
fn title_button_reserves_right_space_and_history_switches_cleanly() {
    let env = TrialEnv::new("history-compact");
    let dir = env.project("proj");
    let cat = chat_catalogue("http://127.0.0.1:9/v1");
    let first = seed_thread(
        &dir,
        "非常非常长的一段中文和English混合会话标题用于截断验证",
        vec![Message::new(Role::User, "你好".into())],
    );
    let mut ui = open_studio(dir.clone(), (1370., 932.), true, cat);
    click(&mut ui, "agent-on");
    assert_eq!(
        ui.state.session.director_current().map(|t| t.id),
        Some(first)
    );

    // Reserve >= 150px on the right across float (400), pinned (411), and min (324) widths.
    for panel_w in [324., 400., 411.] {
        let bw = history::title_button_width(&ui.state, panel_w);
        assert!(
            8. + bw <= panel_w - 150. + 0.01 && 12. + bw <= panel_w - 150. + 0.01,
            "title_button_width {bw} left < 150px on panel_w={panel_w}"
        );
    }

    // Header title button vertically aligns with topbar action buttons.
    let [_, ty, _, th] = rect(&ui, "list-conversations");
    let [_, cy, _, ch] = rect(&ui, "agent-close");
    assert!(((ty + th * 0.5) - (cy + ch * 0.5)).abs() <= 0.5);

    // Single thread opens compact popover with no search bar and single-line row.
    click(&mut ui, "list-conversations");
    assert!(ui.find("director-history").is_some());
    assert!(ui.find("director-history-search").is_none());
    let [_, hy, _, hh] = rect(&ui, "director-history");
    let [_, _, _, rh] = rect(&ui, &format!("director-thread-{first}"));
    assert!(rh <= 36.5, "expected single-line row, got {rh}");
    assert!(hh <= 50.5, "expected compact single-thread menu, got {hh}");
    assert!(hy >= ty + th - 0.5 && hy <= ty + th + 10.5);
    click(&mut ui, "list-conversations");
    assert!(ui.find("director-history").is_none());

    // Two threads enable search; scrim dismissal clears stale filter on reopen.
    let second = seed_thread(
        &dir,
        "角色定妆方案",
        vec![
            Message::new(Role::User, "整理定妆".into()),
            Message::new(Role::Assistant, "建议深色长风衣。".into()),
        ],
    );
    ui.state
        .create(Kind::Text, [120., 120.], "剧本", "车站雨夜")
        .unwrap();
    ui.state.after_edit();
    ui.state.add_reference(1);
    ui.state.shell.work.message = rune::TextEdit::new("保留草稿").with_return_inserts_newline(true);
    let extras = ui
        .state
        .shell
        .work
        .slots
        .get_or_default(&chat::DIRECTOR_EXTRAS);
    let _ = paida_feature_timeline_extras::step(
        &mut {
            struct H<'a>(&'a mut paida_feature_timeline_extras::ExtrasState);
            impl paida_kernel::HostFeedback for H<'_> {
                fn emit(&mut self, _: paida_kernel::HostEvent) {}
            }
            impl paida_feature_timeline_extras::TimelineExtrasHost for H<'_> {
                fn extras_mut(&mut self) -> &mut paida_feature_timeline_extras::ExtrasState {
                    self.0
                }
            }
            H(extras)
        },
        paida_feature_timeline_extras::ExtrasEvent::LoadOlder { step_size: 24 },
    );

    click(&mut ui, "list-conversations");
    assert!(ui.find("director-history-search").is_some());
    click(&mut ui, "director-history-search");
    ui.ime(Ime::Commit("定妆".into()));
    step(&mut ui);
    assert!(ui.find(&format!("director-thread-{second}")).is_some());
    assert!(ui.find(&format!("director-thread-{first}")).is_none());

    // Simulate dismissal via floating scrim (outside history.rs); reopen must clear filter.
    ui.state.shell.work.floating.history = false;
    step(&mut ui);
    click(&mut ui, "list-conversations");
    assert!(ui.find(&format!("director-thread-{first}")).is_some());
    assert!(ui.find(&format!("director-thread-{second}")).is_some());

    // Switch threads: draft/refs stay intact, scroll extras reset, history preserved.
    click(&mut ui, &format!("director-thread-{second}"));
    assert_eq!(
        ui.state.session.director_current().map(|t| t.id),
        Some(second)
    );
    assert_eq!(history::header_label(&ui.state), "角色定妆方案");
    assert_eq!(ui.state.director_draft_text(), "保留草稿");
    assert_eq!(ui.state.director_refs(), &[1]);
    assert!(
        ui.state
            .shell
            .work
            .slots
            .get(&chat::DIRECTOR_EXTRAS)
            .is_none_or(
                |e| e.stick_bottom() && e.visible_limit() == session_view::DEFAULT_WINDOW_LIMIT
            )
    );
    assert_eq!(ui.state.session.director_history().unwrap().len(), 2);
}

#[test]
fn composer_fits_target_sizes_and_aligns_bottom_bar_across_themes() {
    fn composer_test_view(st: &Studio, cx: &mut Cx<Studio>) -> El {
        let (cw, ch) = cx.window_size();
        let dark = cx.system_dark();
        paida_ui::appearance::render(dark, || composer::composer(st, cw, ch))
    }

    let env = TrialEnv::new("composer-align");
    let cases = [(390., 164.), (401., 164.), (314., 164.), (314., 112.)];
    for dark in [true, false] {
        for with_refs in [false, true] {
            for (cw, ch) in cases {
                let dir = env.project(&format!("c-{dark}-{with_refs}-{cw}-{ch}"));
                let mut s = Studio::open_project(dir).unwrap();
                s.session.services = chat_catalogue("http://127.0.0.1:9/v1");
                if with_refs {
                    s.create(Kind::Text, [100., 100.], "剧本一", "内容")
                        .unwrap();
                    s.after_edit();
                    s.add_reference(1);
                }
                chat::sync_director_state(&mut s);
                let mut ui = Runtime::new(s, composer_test_view, (cw, ch), Env::new(dark, 1.));
                step(&mut ui);

                let input = rect(&ui, "director-input");
                if with_refs {
                    let strip = rect(&ui, "reference-strip");
                    assert!(
                        strip[1] + strip[3] <= input[1] + 0.5,
                        "strip overlapped input at ({cw},{ch}): strip={strip:?} input={input:?}"
                    );
                }
                let bar_ids = [
                    "agent-attach",
                    "agent-prefs",
                    "agent-skill",
                    "agent-mention",
                    "director-model-picker",
                    "director-send",
                ];
                let rects: Vec<_> = bar_ids.iter().map(|id| rect(&ui, id)).collect();
                let mid = rects[0][1] + rects[0][3] * 0.5;
                for (id, r) in bar_ids.iter().zip(rects.iter()) {
                    assert!(
                        r[0] >= -0.5
                            && r[1] >= input[1] + input[3] - 0.5
                            && r[0] + r[2] <= cw + 0.5
                            && r[1] + r[3] <= ch + 0.5,
                        "{id} bad bounds at ({cw},{ch}) refs={with_refs}: {r:?} input={input:?}"
                    );
                    assert!(
                        ((r[1] + r[3] * 0.5) - mid).abs() <= 0.5,
                        "{id} vertical center drifted at ({cw},{ch}): {r:?} mid={mid}"
                    );
                }
                for pair in rects.windows(2) {
                    assert!(
                        pair[0][0] + pair[0][2] <= pair[1][0] + 0.5,
                        "bottom bar overlap at ({cw},{ch}): {:?} vs {:?}",
                        pair[0],
                        pair[1]
                    );
                }
            }
        }
    }
}

#[test]
fn timeline_user_bubble_natural_width_right_aligned_and_assistant_borderless() {
    let env = TrialEnv::new("bubble-layout");
    let dir = env.project("proj");
    let short_msg = Message::new(Role::User, "你好".into());
    let asst_msg = Message::new(
        Role::Assistant,
        "这是一段清爽无框的导演助手回复，用于核验左侧对齐与多行排版。".into(),
    );
    let long_msg = Message::new(
        Role::User,
        "这是一段比较长的用户提问，用来确认气泡在窄侧栏和浮窗里会自动换行并保持合理最大宽度。"
            .into(),
    );
    let short_id = short_msg.id;
    let asst_id = asst_msg.id;
    let long_id = long_msg.id;
    seed_thread(&dir, "气泡对齐", vec![short_msg, asst_msg, long_msg]);

    let mut ui = open_studio(
        dir,
        (1370., 932.),
        true,
        chat_catalogue("http://127.0.0.1:9/v1"),
    );
    click(&mut ui, "agent-on");

    use session_view::TimelineHost;
    let tid = ui.state.session.director_current().unwrap().id;
    let reply = ui.state.completed_reply(tid, asst_id).unwrap().to_owned();
    assert!(reply.contains("用于核验左侧对齐"));
    assert!(ui.state.completed_reply(tid, short_id).is_none());
    assert!(
        ui.state
            .completed_reply(tid.wrapping_add(1), asst_id)
            .is_none()
    );
    assert!(ui.find(&format!("timeline-copy-{asst_id}")).is_some());
    assert!(ui.find(&format!("timeline-copy-{short_id}")).is_none());
    let [lx, _, lw, _] = rect(&ui, "timeline-messages");
    let [sx, _, sw, _] = rect(&ui, &format!("timeline-msg-{short_id}"));
    let [ax, _, aw, _] = rect(&ui, &format!("timeline-msg-{asst_id}"));
    let [gx, _, gw, _] = rect(&ui, &format!("timeline-msg-{long_id}"));

    assert!(
        ((sx + sw) - (lx + lw)).abs() <= 1.0,
        "short user bubble not right-aligned: bubble=[{sx},{sw}] list=[{lx},{lw}]"
    );
    assert!(
        sw < lw * 0.45,
        "short user bubble too wide ({sw} vs list {lw})"
    );
    assert!(
        ((gx + gw) - (lx + lw)).abs() <= 1.0,
        "long user bubble not right-aligned: bubble=[{gx},{gw}] list=[{lx},{lw}]"
    );
    assert!(
        gw <= lw * 0.82,
        "long user bubble exceeded max width ({gw} vs list {lw})"
    );
    assert!(
        (ax - lx).abs() <= 1.0 && aw >= lw - 1.0,
        "assistant prose should align flush-left and span list width: asst=[{ax},{aw}] list=[{lx},{lw}]"
    );
}

#[test]
fn text_handoff_keeps_the_draft_and_never_dispatches_on_its_own() {
    let env = TrialEnv::new("writing");
    let mut ui = open_studio(
        env.project("scene"),
        (1370., 932.),
        true,
        chat_catalogue("http://127.0.0.1:1"),
    );
    click(&mut ui, "add-text");
    let id = ui.state.selected[0];
    assert_eq!(ui.state.node(id).unwrap().size, Kind::Text.blank_size());
    let text = "在海边等最后一班电车";
    click(&mut ui, "text-expand");
    click(&mut ui, "text-body-input");
    ui.ime(Ime::Commit(text.into()));
    step(&mut ui);
    click(&mut ui, "text-body-done");
    assert_eq!(ui.state.node(id).unwrap().prompt, text);
    assert_eq!(ui.state.instruction(id).text, "");
    let before = ui.state.session.revision;
    click(&mut ui, "node-paper");
    click(&mut ui, "node-paper-1");
    assert_eq!(
        ui.state.node(id).unwrap().paper,
        crate::canvas::TextPaper::Yellow
    );
    let revision = ui.state.session.revision;
    assert!(revision > before);
    click(&mut ui, "node-expand");
    assert!(ui.state.draft.expanded);
    assert!(rect(&ui, "edit-panel")[3] > metrics::NODE_PROMPT[1]);
    press_key(&mut ui, Key::Escape);
    assert!(!ui.state.draft.expanded);
    click(&mut ui, "pick-provider");
    click(&mut ui, "node-model-opt-0");
    click(&mut ui, "node-to-director");
    assert_eq!(ui.state.director_refs(), &[id]);
    let composer = ui
        .state
        .shell
        .work
        .slots
        .get(&chat::DIRECTOR_COMPOSER)
        .unwrap();
    assert_eq!(composer.active_model().unwrap().model_id, "basic-chat");
    assert!(!ui.state.session.director_busy());
    assert!(ui.state.session.director_history().unwrap().is_empty());
    click(&mut ui, "director-input");
    ui.ime(Ime::Commit("写出一个镜头".into()));
    step(&mut ui);
    click(&mut ui, "agent-dock");
    assert_eq!(ui.state.director_draft_text(), "写出一个镜头");
    assert_eq!(ui.state.director_refs(), &[id]);
    assert_eq!(ui.state.node(id).unwrap().prompt, text);
    assert_eq!(ui.state.session.revision, revision);
    assert!(ui.find("director-send").is_some());
    assert!(ui.find("director-confirm-card").is_none());
    assert!(!ui.state.session.director_busy());
    assert!(ui.state.session.director_history().unwrap().is_empty());
}

#[test]
fn more_menu_supports_keyboard_and_dismisses_above_the_node_palette() {
    let env = TrialEnv::new("agent-menu");
    let mut ui = open_studio(
        env.project("scene"),
        (1370., 932.),
        true,
        chat_catalogue("http://127.0.0.1:1"),
    );
    click(&mut ui, "add-text");
    click(&mut ui, "node-paper");
    assert!(ui.find("node-paper-menu").is_some());
    click(&mut ui, "agent-on");
    assert!(ui.find("node-paper-menu").is_none());
    click(&mut ui, "node-paper");
    click(&mut ui, "agent-more");
    assert!(ui.find("agent-more-menu").is_some());
    press_key(&mut ui, Key::Escape);
    assert!(ui.find("agent-more-menu").is_none());
    assert!(ui.find("node-paper-menu").is_some());
    press_key(&mut ui, Key::Escape);
    assert!(ui.find("node-paper-menu").is_none());
    click(&mut ui, "agent-more");
    let [x, y, _, _] = rect(&ui, "assistant");
    ui.secondary_down(x + 44., y + 120.);
    ui.secondary_up(x + 44., y + 120.);
    step(&mut ui);
    assert!(ui.find("agent-more-menu").is_none());
    assert!(ui.find("canvas-popover").is_none());
    click(&mut ui, "agent-dock");
    let before = rect(&ui, "assistant");
    let (x, y) = ui.find("agent-splitter").unwrap();
    ui.pointer_down(x, y);
    ui.pointer_move(x - 48., y);
    ui.pointer_up(x - 48., y);
    step(&mut ui);
    assert_eq!(rect(&ui, "assistant")[2], before[2] + 48.);
    click(&mut ui, "agent-more");
    press_key(&mut ui, Key::Down);
    press_key(&mut ui, Key::Enter);
    assert!(ui.find("agent-more-menu").is_none());
    assert_eq!(rect(&ui, "assistant"), before);
    click(&mut ui, "agent-more");
    press_key(&mut ui, Key::Tab);
    press_key(&mut ui, Key::Down);
    press_key(&mut ui, Key::Enter);
    assert!(ui.state.shell.preferences);
    assert!(matches!(
        ui.state.shell.settings_section,
        crate::studio::services::SettingsSection::TextModels
    ));
}
