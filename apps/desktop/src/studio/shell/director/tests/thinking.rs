//! Exercise the actual two menu entry points, cross-menu pointer travel and handoff.
use super::super::chat::DIRECTOR_COMPOSER;
use super::*;
use paida_core::generation::TextAdvanced;

fn catalogue(levels: &[&str]) -> Catalogue {
    let original = chat_catalogue("http://127.0.0.1:9/v1");
    let mut services = original.profiles().to_vec();
    services[1].models[0].text_model.as_mut().unwrap().advanced = Some(TextAdvanced {
        reasoning_levels: levels.iter().copied().map(str::to_owned).collect(),
        reasoning_mapping: r#"{"reasoning_effort": reasoningLevel}"#.into(),
        ..Default::default()
    });
    Catalogue::new(Settings {
        services,
        defaults: original.default_ids().clone(),
        ..Default::default()
    })
    .unwrap()
}

fn levels() -> Catalogue {
    catalogue(&["low", "high", "max"])
}

fn active_level(ui: &Runtime<Studio>) -> Option<&str> {
    ui.state
        .shell
        .work
        .slots
        .get(&DIRECTOR_COMPOSER)
        .unwrap()
        .reasoning_level()
}

fn hover(ui: &mut Runtime<Studio>, key: &str) {
    let (x, y) = ui.find(key).unwrap_or_else(|| panic!("missing {key}"));
    ui.pointer_move(x, y);
    step(ui);
}

fn cross(ui: &mut Runtime<Studio>, start: &str, end: &str) {
    let (x, y) = ui.find(start).unwrap();
    let (x1, y1) = ui.find(end).unwrap();
    for i in 1..=20 {
        let ratio = i as f32 / 20.;
        ui.pointer_move(x + ratio * (x1 - x), y + ratio * (y1 - y));
        ui.frame(0.012);
        assert!(
            ui.find(end).is_some(),
            "submenu closed on step {i} of diagonal"
        );
    }
    step(ui);
    assert!(ui.find(end).is_some());
}

#[test]
fn flyout_crosses_the_assistant_edge_and_diagonal_moves_keep_it_open() {
    let env = TrialEnv::new("flyout");
    for (size, pin) in [((1370., 932.), false), ((932., 620.), true)] {
        let mut ui = open_studio(
            env.project(&format!("floating-{pin}")),
            size,
            !pin,
            levels(),
        );
        click(&mut ui, "agent-on");
        if pin {
            click(&mut ui, "agent-dock");
        }
        click(&mut ui, "director-model-picker");
        assert_eq!(active_level(&ui), None);
        hover(&mut ui, "director-strength");
        within(
            &ui,
            &[
                "director-models",
                "director-strength-menu",
                "director-strength-opt-0",
                "director-strength-opt-1",
                "director-strength-opt-2",
            ],
            size,
        );
        let [x, y, _, h] = rect(&ui, "director-models");
        let [sx, sy, sw, sh] = rect(&ui, "director-strength-menu");
        assert!(sx + sw < x && (sy + sh - y - h).abs() <= 1.);
        cross(&mut ui, "director-strength", "director-strength-opt-0");
        click(&mut ui, "director-strength-opt-0");
        assert_eq!(active_level(&ui), Some("low"));
        assert!(ui.find("director-models").is_none());
        click(&mut ui, "director-model-picker");
        hover(&mut ui, "director-strength");
        hover(&mut ui, "director-open-settings");
        assert!(ui.find("director-strength-menu").is_none());
        hover(&mut ui, "director-strength");
        hover(&mut ui, "director-model-opt-0");
        assert!(ui.find("director-strength-menu").is_none());
        click(&mut ui, "director-model-opt-0");
        click(&mut ui, "director-model-picker");
        assert!(ui.find("director-strength").is_none());
        assert_eq!(active_level(&ui), None);
        assert!(!ui.state.session.director_busy());
    }
}

#[test]
fn node_default_and_manual_level_reach_confirmation_without_sending() {
    let env = TrialEnv::new("strength-handoff");
    let size = (1370., 932.);
    let mut ui = open_studio(env.project("node"), size, false, levels());
    click(&mut ui, "add-text");
    let id = ui.state.selected[0];
    click(&mut ui, "node-prompt");
    ui.ime(Ime::Commit("暮色里，一只纸船漂过拱桥。".into()));
    step(&mut ui);
    let revision = ui.state.session.revision;
    click(&mut ui, "pick-provider");
    hover(&mut ui, "node-strength");
    let [x, _, w, _] = rect(&ui, "node-model-popover");
    let [sx, _, _, _] = rect(&ui, "node-strength-menu");
    assert!(sx > x + w);
    cross(&mut ui, "node-strength", "node-strength-opt-0");
    click(&mut ui, "node-strength-opt-1");
    let prefs = ui.state.draft.prefs_for(id).unwrap();
    assert_eq!(prefs.service_id.as_deref(), Some("prov-pro"));
    assert_eq!(prefs.model_id.as_deref(), Some("director-pro"));
    assert_eq!(prefs.reasoning_level.as_deref(), Some("high"));
    assert!(ui.find("node-model-popover").is_none());
    click(&mut ui, "node-to-director");
    assert_eq!(ui.state.director_refs(), &[id]);
    assert_eq!(active_level(&ui), Some("high"));
    click(&mut ui, "agent-dock");
    assert_eq!(active_level(&ui), Some("high"));
    click(&mut ui, "director-input");
    ui.ime(Ime::Commit("写一句镜头说明".into()));
    step(&mut ui);
    click(&mut ui, "director-send");
    within(
        &ui,
        &["director-confirm-reasoning", "director-confirm-send"],
        size,
    );
    assert_eq!(ui.state.session.revision, revision);
    assert!(!ui.state.session.director_busy());
    assert!(ui.state.session.director_history().unwrap().is_empty());
    press_key(&mut ui, Key::Escape);
    click(&mut ui, "agent-prefs");
    click(&mut ui, "director-reasoning-3");
    press_key(&mut ui, Key::Escape);
    assert_eq!(active_level(&ui), Some("max"));
    assert_eq!(
        ui.state
            .draft
            .prefs_for(id)
            .unwrap()
            .reasoning_level
            .as_deref(),
        Some("high")
    );
}

#[test]
fn keyboard_navigates_levels_and_escape_dismisses_one_layer() {
    let env = TrialEnv::new("strength-keyboard");
    let mut ui = open_studio(env.project("keys"), (900., 600.), true, levels());
    click(&mut ui, "agent-on");
    click(&mut ui, "director-model-picker");
    press_key(&mut ui, Key::Up);
    press_key(&mut ui, Key::Right);
    assert!(ui.find("director-strength-menu").is_some());
    press_key(&mut ui, Key::Down);
    press_key(&mut ui, Key::Enter);
    assert_eq!(active_level(&ui), Some("high"));
    click(&mut ui, "director-model-picker");
    hover(&mut ui, "director-strength");
    press_key(&mut ui, Key::Escape);
    assert!(ui.find("director-strength-menu").is_none());
    assert!(ui.find("director-models").is_some());
    press_key(&mut ui, Key::Escape);
    assert!(ui.find("director-models").is_none());
    assert_eq!(active_level(&ui), Some("high"));
    click(&mut ui, "director-model-picker");
    click(&mut ui, "director-strength");
    click(&mut ui, "director-strength-opt-1");
    assert_eq!(active_level(&ui), None);
}

#[test]
fn narrow_canvas_uses_inline_back_and_keeps_custom_levels_local() {
    let env = TrialEnv::new("strength-compact");
    let size = (840., 560.);
    let mut ui = open_studio(
        env.project("inline"),
        size,
        false,
        catalogue(&["简短", "细致"]),
    );
    click(&mut ui, "agent-on");
    click(&mut ui, "add-text");
    let id = ui.state.selected[0];
    click(&mut ui, "pick-provider");
    click(&mut ui, "node-strength");
    within(
        &ui,
        &[
            "node-strength-back",
            "node-strength-opt-0",
            "node-strength-opt-1",
        ],
        size,
    );
    assert!(ui.find("node-model-popover").is_none());
    assert!(ui.find("node-strength-opt-2").is_none());
    click(&mut ui, "node-strength-back");
    assert!(ui.find("node-model-popover").is_some());
    click(&mut ui, "node-strength");
    click(&mut ui, "node-strength-opt-1");
    assert_eq!(
        ui.state
            .draft
            .prefs_for(id)
            .unwrap()
            .reasoning_level
            .as_deref(),
        Some("细致")
    );
    assert_eq!(active_level(&ui), None);
    click(&mut ui, "pick-provider");
    click(&mut ui, "node-model-opt-0");
    click(&mut ui, "pick-provider");
    assert!(ui.find("node-strength").is_none());
    assert!(
        ui.state
            .draft
            .prefs_for(id)
            .unwrap()
            .reasoning_level
            .is_none()
    );
}

#[test]
fn a_fresh_text_card_inherits_only_the_matching_model_and_keeps_its_own_reset() {
    let env = TrialEnv::new("strength-same-model");
    let mut ui = open_studio(env.project("prefs"), (1370., 932.), true, levels());
    click(&mut ui, "agent-on");
    click(&mut ui, "director-model-picker");
    click(&mut ui, "director-strength");
    click(&mut ui, "director-strength-opt-2");
    click(&mut ui, "add-text");
    let id = ui.state.selected[0];
    let (models, selected) = ui.state.writing_models(id);
    assert_eq!(ui.state.writing_level(id, &models[selected]), Some("max"));
    assert_eq!(ui.state.writing_level(id, &models[0]), None);
    click(&mut ui, "pick-provider");
    click(&mut ui, "node-model-search");
    ui.ime(Ime::Commit("director-pro".into()));
    step(&mut ui);
    assert!(ui.find("node-model-opt-1").is_none());
    click(&mut ui, "node-model-opt-0");
    assert_eq!(ui.state.writing_level(id, &models[selected]), Some("max"));
    click(&mut ui, "pick-provider");
    click(&mut ui, "node-strength");
    click(&mut ui, "node-strength-opt-2");
    assert_eq!(ui.state.writing_level(id, &models[selected]), None);
    assert_eq!(active_level(&ui), Some("max"));
}

#[test]
fn twelve_custom_choices_remain_reachable_in_a_small_window() {
    let env = TrialEnv::new("strength-scroll");
    let size = (840., 560.);
    let mut ui = open_studio(
        env.project("scroll"),
        size,
        true,
        catalogue(&[
            "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "full",
        ]),
    );
    click(&mut ui, "agent-on");
    click(&mut ui, "add-text");
    let id = ui.state.selected[0];
    click(&mut ui, "pick-provider");
    press_key(&mut ui, Key::Up);
    press_key(&mut ui, Key::Right);
    press_key(&mut ui, Key::Up);
    within(&ui, &["node-strength-menu", "node-strength-opt-11"], size);
    press_key(&mut ui, Key::Enter);
    assert_eq!(
        ui.state
            .draft
            .prefs_for(id)
            .unwrap()
            .reasoning_level
            .as_deref(),
        Some("full")
    );
    click(&mut ui, "pick-provider");
    click(&mut ui, "node-strength");
    within(&ui, &["node-strength-back", "node-strength-opt-11"], size);
    press_key(&mut ui, Key::Left);
    assert!(ui.find("node-model-popover").is_some());
    press_key(&mut ui, Key::Escape);
    assert!(ui.find("node-model-popover").is_none());
}
