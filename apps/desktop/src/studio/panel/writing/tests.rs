//! Real Rune interactions in a private ordinary-canvas project. A text card
//! can be placed near either edge, including while a director occupies a side.
use super::*;
use rune::{Env, Ime, Mods, Runtime};
use std::path::PathBuf;

struct Root(PathBuf);
impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

type Ui = Runtime<Studio>;

fn step(ui: &mut Ui) {
    ui.invalidate();
    ui.frame(0.04);
}
fn click(ui: &mut Ui, key: &str) {
    let (x, y) = ui
        .find(key)
        .unwrap_or_else(|| panic!("missing target {key}"));
    ui.pointer_move(x, y);
    ui.pointer_down(x, y);
    ui.pointer_up(x, y);
    step(ui);
}
fn rect(ui: &Ui, key: &str) -> [f32; 4] {
    ui.presented(key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .0
}
fn apart(a: [f32; 4], b: [f32; 4]) {
    assert!(
        a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1],
        "overlap {a:?} and {b:?}"
    );
}

fn ordinary(size: (f32, f32), dark: bool, pos: [f32; 2]) -> (Root, Ui) {
    let dir = Root(
        std::env::temp_dir().join(format!("paida-text-toolbar-{}", paida_core::project::uid())),
    );
    let studio = Studio::open_project(dir.0.clone()).unwrap();
    let mut ui = Ui::new(
        studio,
        |s, cx| crate::studio::view(s, cx).key_layer(crate::studio::on_key),
        size,
        Env::new(dark, 1.),
    );
    step(&mut ui);
    let id = ui
        .state
        .session
        .create_writing_card(pos, "文本", "", None)
        .unwrap();
    assert_eq!(id, 1);
    ui.state.session.selected = vec![id];
    ui.state.after_edit();
    ui.state.session.board.view.zoom = 1.;
    ui.state.session.board.view.offset = [0., 0.];
    step(&mut ui);
    assert!(!ui.state.drama_canvas());
    let body = rect(&ui, "node-body-1");
    assert_eq!(body, [pos[0], pos[1], 336., 336.]);
    (dir, ui)
}

#[test]
fn editing_near_the_top_keeps_the_body_visible_and_leaves_the_writing_instruction_alone() {
    for (size, pos, dark) in [
        ((1370., 900.), [473., 121.], true),
        ((840., 560.), [473., 121.], false),
        ((840., 560.), [194., 136.], true),
        ((1370., 900.), [473., 207.], false),
    ] {
        let (_dir, mut ui) = ordinary(size, dark, pos);
        let view = ui.state.board.view;
        let bar = rect(&ui, "shot-tools");
        assert!(
            bar[0] >= 0. && bar[1] >= 96. && bar[0] + bar[2] <= size.0 && bar[1] + bar[3] <= size.1
        );
        for key in ["node-body-1", "node-title-1", "node-tag-1", "edit-panel"] {
            apart(bar, rect(&ui, key));
        }
        if pos[1] >= 168. {
            assert!(
                bar[1] + bar[3] < pos[1],
                "a card with space should keep its toolbar above it"
            );
        }
        click(&mut ui, "node-body-1");
        click(&mut ui, "node-body-1");
        let text = "末班车上，她终于认出了他。";
        ui.ime(Ime::Commit(text.into()));
        step(&mut ui);
        assert_eq!(ui.state.draft.input.text, text);
        assert_eq!(bar, rect(&ui, "shot-tools"));
        apart(bar, rect(&ui, "text-body-input"));
        ui.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        step(&mut ui);
        assert_eq!(ui.state.board.nodes[&1].prompt, text);
        assert!(ui.state.instruction(1).text.is_empty());
        apart(bar, rect(&ui, "node-content-1"));
        click(&mut ui, "node-paper");
        assert!(ui.find("node-paper-menu").is_some());
        click(&mut ui, "node-paper-2");
        assert_eq!(ui.state.board.nodes[&1].paper, TextPaper::Blue);
        assert_eq!(ui.state.board.view, view);
        assert_eq!(ui.state.session.jobs.receipts().count(), 0);
    }
}

#[test]
fn typing_on_a_short_screen_preserves_the_last_line_and_the_instruction_draft() {
    for dark in [true, false] {
        let (_dir, mut ui) = ordinary((840., 560.), dark, [473., 121.]);
        let view = ui.state.board.view;
        click(&mut ui, "node-prompt");
        let instruction = "给场景加一段收尾";
        ui.ime(Ime::Commit(instruction.into()));
        step(&mut ui);
        click(&mut ui, "node-body-1");
        click(&mut ui, "node-body-1");
        let text = "列车停在站台。\n".repeat(17) + "尾声";
        ui.ime(Ime::Commit(text.clone()));
        step(&mut ui);
        assert!(ui.find("edit-panel").is_none());
        apart(rect(&ui, "shot-tools"), rect(&ui, "text-body-input"));
        assert_eq!(ui.state.draft.input.text, text);
        ui.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        step(&mut ui);
        assert!(ui.find("edit-panel").is_some());
        assert_eq!(ui.state.board.nodes[&1].prompt, text);
        assert_eq!(ui.state.instruction(1).text, instruction);
        assert_eq!(ui.state.board.view, view);
    }
}

#[test]
fn director_on_a_short_screen_keeps_the_first_line_and_controls_reachable() {
    let (_dir, mut ui) = ordinary((840., 560.), true, [252., 121.]);
    let view = ui.state.board.view;
    click(&mut ui, "agent-on");
    let bar = rect(&ui, "shot-tools");
    for key in ["assistant", "edit-panel", "view-controls"] {
        apart(bar, rect(&ui, key));
    }
    let mut first = rect(&ui, "node-content-1");
    first[2] = 280.;
    first[3] = metrics::PROMPT_LINE;
    apart(bar, first);
    assert_eq!(ui.state.board.view, view);
    click(&mut ui, "node-paper");
    assert!(ui.find("node-paper-menu").is_some());
}
