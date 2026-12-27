//! Exercise the two independent editors through the actual Rune focus and
//! pointer paths. The only provider used here is a disconnected local port.
use super::*;

const IDEA: &str = "请把石桥写在第一个镜头。";
const BODY: &str = "桥下漂过一只纸船。";

fn fixture(env: &TrialEnv, size: (f32, f32), dark: bool) -> Runtime<Studio> {
    let mut ui = open_studio(
        env.project("card"),
        size,
        dark,
        chat_catalogue("http://127.0.0.1:9/v1"),
    );
    click(&mut ui, "add-text");
    ui
}

fn enter(ui: &mut Runtime<Studio>, field: &str, text: &str) {
    click(ui, field);
    ui.ime(Ime::Commit(text.into()));
    step(ui);
}

fn set_body(ui: &mut Runtime<Studio>) {
    click(ui, "text-expand");
    assert!(ui.state.text_card_busy());
    enter(ui, "text-body-input", BODY);
    click(ui, "text-body-done");
    assert!(ui.find("text-document").is_none());
}

fn local_only(ui: &mut Runtime<Studio>, revision: u64) {
    assert_eq!(ui.state.session.revision, revision);
    assert_eq!(ui.state.session.jobs.receipts().count(), 0);
    assert!(!ui.state.session.director_busy());
    assert!(ui.state.session.director_history().unwrap().is_empty());
    assert!(ui.find("assistant").is_none());
}

#[test]
fn writing_options_and_escape_leave_instruction_separate_from_body() {
    let env = TrialEnv::new("writing-scope");
    let size = (840., 560.);
    let mut ui = fixture(&env, size, false);
    let id = ui.state.selected[0];
    set_body(&mut ui);
    let rev = ui.state.session.revision;
    enter(&mut ui, "node-prompt", IDEA);
    assert!(ui.state.text_card_busy());
    assert_eq!(ui.state.node(id).unwrap().prompt, BODY);
    assert_eq!(ui.state.instruction(id).text, IDEA);
    click(&mut ui, "text-options");
    within(
        &ui,
        &[
            "text-options-card",
            "text-options-model",
            "text-options-instruction",
            "text-include-body",
            "text-options-done",
        ],
        size,
    );
    assert!(ui.state.text_card_busy());
    click(&mut ui, "text-include-body");
    press_key(&mut ui, Key::Escape);
    assert!(ui.find("text-options-card").is_none());
    assert!(ui.find("text-confirm-send").is_none());
    click(&mut ui, "text-options");
    click(&mut ui, "text-include-body");
    click(&mut ui, "text-options-done");
    assert!(ui.find("text-options-card").is_none());
    assert_eq!(ui.state.node(id).unwrap().prompt, BODY);
    assert_eq!(ui.state.instruction(id).text, IDEA);
    local_only(&mut ui, rev);
}

#[test]
fn stale_text_options_do_not_apply_or_replace_an_externally_edited_body() {
    let env = TrialEnv::new("writing-changed");
    let mut ui = fixture(&env, (1370., 932.), true);
    let id = ui.state.selected[0];
    enter(&mut ui, "node-prompt", IDEA);
    click(&mut ui, "text-options");
    assert!(ui.find("text-options-card").is_some());
    assert!(ui.find("text-include-body").is_none());
    ui.state
        .session
        .edit_text(id, None, Some(BODY.into()))
        .unwrap();
    let rev = ui.state.session.revision;
    step(&mut ui);
    click(&mut ui, "text-options-done");
    assert!(ui.find("text-options-card").is_some());
    press_key(&mut ui, Key::Escape);
    assert_eq!(ui.state.draft.input.text, BODY);
    assert_eq!(ui.state.node(id).unwrap().prompt, BODY);
    assert_eq!(ui.state.instruction(id).text, IDEA);
    local_only(&mut ui, rev);
}

#[test]
fn text_button_and_keyboard_start_one_job_without_a_second_dialog() {
    for shortcut in [false, true] {
        let env = TrialEnv::new("writing-submit");
        let mut ui = fixture(&env, (1370., 932.), shortcut);
        let id = ui.state.selected[0];
        set_body(&mut ui);
        enter(&mut ui, "node-prompt", IDEA);
        let rev = ui.state.session.revision;
        if shortcut {
            ui.repeat_key(KeyEvent {
                key: Key::Enter,
                mods: Mods {
                    cmd: true,
                    ..Default::default()
                },
            });
            step(&mut ui);
            local_only(&mut ui, rev);
            ui.key(KeyEvent {
                key: Key::Enter,
                mods: Mods {
                    cmd: true,
                    ..Default::default()
                },
            });
            step(&mut ui);
        } else {
            click(&mut ui, "text-options");
            click(&mut ui, "text-include-body");
            click(&mut ui, "text-options-done");
            assert_eq!(ui.state.session.jobs.receipts().count(), 0);
            click(&mut ui, "text-generate");
        }
        assert!(ui.find("text-review-card").is_none());
        assert!(ui.find("text-options-card").is_none());
        assert_eq!(ui.state.session.jobs.receipts().count(), 1);
        let start = Instant::now();
        while ui.state.session.jobs.waiting(id) {
            assert!(start.elapsed() < Duration::from_secs(5));
            ui.frame(0.05);
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(ui.state.session.jobs.receipts().count(), 1);
        assert_eq!(ui.state.node(id).unwrap().prompt, BODY);
        assert_eq!(ui.state.instruction(id).text, IDEA);
    }
}

#[test]
fn oversize_body_does_not_drop_the_editor_or_other_nodes_model_prefs() {
    let env = TrialEnv::new("writing-oversize");
    let mut ui = fixture(&env, (1370., 932.), true);
    let id = ui.state.selected[0];
    ui.state.draft.prefs_mut(id).reasoning_level = Some("high".into());
    let rev = ui.state.session.revision;
    click(&mut ui, "text-expand");
    enter(&mut ui, "text-body-input", &"字".repeat(10_923));
    assert!(ui.find("text-body-input").is_some());
    assert!(ui.state.text_card_busy());
    assert!(ui.state.node(id).unwrap().prompt.is_empty());
    assert!(ui.state.draft.input.text.is_empty());
    assert_eq!(
        ui.state
            .draft
            .prefs_for(id)
            .unwrap()
            .reasoning_level
            .as_deref(),
        Some("high")
    );
    press_key(&mut ui, Key::Escape);
    local_only(&mut ui, rev);
}

#[test]
fn composing_drafts_are_local_to_each_card_and_survive_deselection() {
    let env = TrialEnv::new("writing-separate");
    let mut ui = fixture(&env, (1370., 932.), false);
    let first = ui.state.selected[0];
    enter(&mut ui, "node-prompt", IDEA);
    press_key(&mut ui, Key::Escape);
    assert!(!ui.state.text_card_busy());
    click(&mut ui, "add-text");
    let second = ui.state.selected[0];
    assert_ne!(first, second);
    assert!(ui.state.instruction(second).text.is_empty());
    enter(&mut ui, "node-prompt", "下一镜");
    assert_eq!(ui.state.instruction(first).text, IDEA);
    assert_eq!(ui.state.instruction(second).text, "下一镜");
    for card in [first, second] {
        assert!(ui.state.node(card).unwrap().prompt.is_empty());
    }
    assert_eq!(ui.state.session.jobs.receipts().count(), 0);
}
