//! Exercise the rendered controls, including the minimum window size and
//! temporary floating layout. No model request is needed for any of these.
use super::*;

fn clear_of_assistant(ui: &Ui, size: (f32, f32), keys: &[&str]) {
    within(ui, keys, size);
    for key in keys {
        separate(ui, key, "assistant");
    }
}

#[test]
fn prompt_and_selection_tools_yield_to_the_director_without_panning() {
    for &size in WINDOWS {
        run(size, size.0 <= 1110., |ui| {
            click(ui, "new-canvas");
            click(ui, "add-text");
            click(ui, "node-prompt");
            ui.ime(Ime::Commit("列出开场镜头".into()));
            step(ui);
            click(ui, "agent-on");
            let view = ui.state.board.view;
            let revision = ui.state.revision;
            for movement in [0., -96., -380., 205.] {
                if movement != 0. {
                    drag(ui, "agent-move", movement, 0.);
                }
                clear_of_assistant(
                    ui,
                    size,
                    &[
                        "edit-panel",
                        "node-expand",
                        "node-copy-prompt",
                        "pick-provider",
                        "node-to-director",
                        "text-generate",
                        "shot-tools",
                    ],
                );
                separate(ui, "view-controls", "edit-panel");
                separate(ui, "node-prompt-scroll-1", "node-to-director");
                separate(ui, "text-generate", "node-to-director");
                click(ui, "node-expand");
                assert!(ui.state.draft.expanded);
                clear_of_assistant(
                    ui,
                    size,
                    &[
                        "edit-panel",
                        "node-copy-prompt",
                        "node-expand",
                        "node-to-director",
                        "text-generate",
                    ],
                );
                key(ui, Key::Escape);
                assert!(!ui.state.draft.expanded);
                assert_eq!(ui.state.instruction(1).text, "列出开场镜头");
                assert!(ui.state.draft.input.text.is_empty());
                assert!(ui.state.session.node(1).unwrap().prompt.is_empty());
                assert_eq!(ui.state.board.view, view);
                assert_eq!(ui.state.revision, revision);
            }
            click(ui, "node-to-director");
            assert_eq!(ui.state.director_refs(), &[1]);
            assert!(!ui.state.session.director_busy());
            click(ui, "agent-dock");
            clear_of_assistant(
                ui,
                size,
                &[
                    "edit-panel",
                    "node-copy-prompt",
                    "node-expand",
                    "node-to-director",
                    "text-generate",
                ],
            );
            separate(ui, "surface", "assistant");
            click(ui, "agent-dock");
            click(ui, "agent-close");
            click(ui, "add-image");
            ui.state.selected = vec![1, 2];
            step(ui);
            click(ui, "agent-on");
            clear_of_assistant(
                ui,
                size,
                &[
                    "multi-tools",
                    "align-top",
                    "tidy-grid",
                    "multi-group",
                    "multi-clone",
                    "multi-delete",
                ],
            );
            click(ui, "multi-group");
            clear_of_assistant(ui, size, &["multi-tools", "multi-ungroup"]);
            click(ui, "multi-ungroup");
            assert!(ui.state.board.groups.is_empty());
        });
    }
}

#[test]
fn floating_media_actions_survive_resize_and_menu_opening() {
    for size in [(840., 560.), (1110., 680.), (1370., 932.)] {
        run(size, true, |ui| {
            click(ui, "new-canvas");
            click(ui, "add-video");
            click(ui, "agent-on");
            let view = ui.state.board.view;
            for key_id in ["agent-splitter", "agent-east", "agent-move"] {
                drag(
                    ui,
                    key_id,
                    if key_id == "agent-east" { 96. } else { -158. },
                    0.,
                );
                clear_of_assistant(
                    ui,
                    size,
                    &[
                        "edit-panel",
                        "node-expand",
                        "pick-provider",
                        "node-params-trigger",
                        "generate",
                        "shot-tools",
                    ],
                );
                separate(ui, "pick-provider", "node-params-trigger");
                separate(ui, "node-params-trigger", "generate");
                click(ui, "node-params-trigger");
                clear_of_assistant(ui, size, &["node-params-popover"]);
                key(ui, Key::Escape);
                assert!(ui.find("node-params-popover").is_none());
                assert_eq!(ui.state.board.view, view);
                assert!(ui.state.gen_ui.review.is_none());
            }
        });
    }
}
