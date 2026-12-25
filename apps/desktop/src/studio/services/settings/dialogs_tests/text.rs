//! Isolated native input tests for text models. No credentials or real network.
use super::*;
use paida_generation::{
    TextField,
    chat::{DiscoveredModel, TextHints},
};

const ID: &str = "deepseek-v4.1-flash";
fn modal(ui: &Runtime<Studio>) -> &super::super::state::ModelModalState {
    ui.state
        .gen_ui
        .editor
        .as_ref()
        .unwrap()
        .model_modal
        .as_ref()
        .unwrap()
}

fn open_advanced(ui: &mut Runtime<Studio>) {
    click(ui, "cfg-model-adv-toggle");
    let (sx, sy) = ui.find("cfg-model-dialog-scroll").unwrap();
    ui.wheel(sx, sy, -1300.);
    ui.frame(0.05);
}

#[test]
fn text_model_empty_manual_smart_and_reset_both_themes() {
    let guard = TestDevice::new("text-smart");
    for dark in [false, true] {
        for size in [(840., 560.), (1672., 838.)] {
            let mut ui = boot(guard.dir.clone(), base_cat(false), size, dark);
            ui.poll = Some(crate::studio::poll);
            click(&mut ui, "cfg-add-model-open");
            assert!(modal(&ui).language.settings.smart);
            assert!(ui.find("cfg-model-adv-body").is_none());
            assert_inside(&ui, "cfg-model-adv-toggle", "cfg-model-dialog-scroll");
            click(&mut ui, "cfg-model-id");
            ui.ime(Ime::Commit(ID.into()));
            ui.frame(0.04);
            ui.frame(0.04);
            let m = modal(&ui);
            assert_eq!(m.suggested_limits(), (Some(1_000_000), Some(384_000)));
            assert!(m.supports_vision && m.supports_tools);
            assert!(m.context_window_edit.text.is_empty());
            click(&mut ui, "cfg-model-smart");
            assert_eq!(modal(&ui).context_window_edit.text, "1000000");
            assert_eq!(modal(&ui).max_output_edit.text, "384000");
            click(&mut ui, "cfg-model-smart");
            open_advanced(&mut ui);
            for name in [
                "cfg-model-text",
                "cfg-model-vision",
                "cfg-model-video",
                "cfg-model-pdf",
                "cfg-model-structured",
                "cfg-model-web-search",
                "cfg-model-mid-system",
                "cfg-model-tools",
                "cfg-level-0",
                "cfg-level-1",
                "cfg-level-2",
                "cfg-level-add",
                "cfg-reasoning-map",
            ] {
                assert_inside(&ui, name, "cfg-model-dialog-scroll");
            }
            assert_no_overlap(
                rect_of(&ui, "cfg-model-tools"),
                rect_of(&ui, "cfg-model-mid-system"),
                "model abilities",
            );
            assert_no_overlap(
                rect_of(&ui, "cfg-model-save"),
                rect_of(&ui, "cfg-model-dialog-scroll"),
                "footer",
            );
            click(&mut ui, "cfg-model-vision");
            click(&mut ui, "cfg-model-web-search");
            assert!(!modal(&ui).supports_vision && modal(&ui).language.settings.native_search);
            click(&mut ui, "cfg-model-reset");
            let m = modal(&ui);
            assert_eq!(m.id_edit.text, ID);
            assert!(
                m.language.settings.smart
                    && m.supports_vision
                    && !m.language.settings.native_search
            );
            assert_eq!(m.language.settings.reasoning_levels, ["low", "high", "max"]);
            assert!(m.language.settings.manual.is_empty());
            click(&mut ui, "cfg-model-cancel");
            assert!(!guard.path.exists());
        }
    }
}

#[test]
fn text_model_levels_form_overrides_and_local_persistence() {
    let guard = TestDevice::new("text-full");
    let mut ui = boot(guard.dir.clone(), base_cat(false), (1370., 932.), true);
    ui.poll = Some(crate::studio::poll);
    click(&mut ui, "cfg-add-model-open");
    click(&mut ui, "cfg-model-id");
    ui.ime(Ime::Commit(ID.into()));
    ui.frame(0.04);
    click(&mut ui, "cfg-model-ctx");
    ui.ime(Ime::Commit("800000".into()));
    ui.frame(0.04);
    open_advanced(&mut ui);
    for name in [
        "cfg-model-video",
        "cfg-model-pdf",
        "cfg-model-structured",
        "cfg-model-web-search",
        "cfg-model-mid-system",
    ] {
        click(&mut ui, name);
    }
    click(&mut ui, "cfg-level-add");
    ui.ime(Ime::Commit("ultra".into()));
    ui.frame(0.03);
    ui.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    ui.frame(0.04);
    assert_eq!(
        modal(&ui).language.settings.reasoning_levels,
        ["low", "high", "max", "ultra"]
    );
    click(&mut ui, "cfg-level-delete-3");
    assert_eq!(
        modal(&ui).language.settings.reasoning_levels,
        ["low", "high", "max"]
    );
    assert!(!guard.path.exists());
    click(&mut ui, "cfg-model-save");
    wait_for_idle(&mut ui, Duration::from_secs(5));
    assert!(ui.find("cfg-model-dialog").is_none());
    let catalog = Catalogue::from_path(&guard.path, false).unwrap();
    let provider = &catalog.profiles()[0];
    let entry = provider.models.iter().find(|m| m.id == ID).unwrap();
    let meta = entry.text_model.as_ref().unwrap();
    assert!(meta.supports_tools && meta.supports_vision);
    assert_eq!(meta.context_window, Some(800_000));
    assert_eq!(meta.max_output_tokens, Some(384_000));
    let adv = meta.advanced.as_ref().unwrap();
    assert!(adv.manual.contains(&TextField::Context));
    assert!(!adv.manual.contains(&TextField::Output));
    assert!(adv.supports_video && adv.supports_pdf && adv.mid_system_message);
    assert!(adv.structured_output && adv.native_search);
    assert_eq!(adv.reasoning_levels, ["low", "high", "max"]);
    assert_eq!(
        adv.reasoning_mapping,
        r#"{"reasoning_effort": reasoningLevel}"#
    );
    assert!(!entry.supports_image() && !entry.supports_video());
    assert_eq!(entry.capabilities, [Capability::Chat]);
    let mut fresh = Form::from(provider.clone(), true, false);
    fresh.open_model_modal_edit(1);
    let current = fresh.model_modal.as_ref().unwrap();
    assert_eq!(current.context_window_edit.text, "800000");
    assert_eq!(current.language.mapping.text, adv.reasoning_mapping);
    assert_eq!(
        current.build_entry().unwrap().text_model.as_ref(),
        Some(meta)
    );
}

#[test]
fn text_model_guards_mappings_duplicate_levels_and_readonly_mode() {
    let guard = TestDevice::new("text-guard");
    let mut ui = boot(guard.dir.clone(), base_cat(true), (840., 560.), false);
    click(&mut ui, "model-edit-0");
    open_advanced(&mut ui);
    for key in ["cfg-model-save", "cfg-model-reset", "cfg-level-add"] {
        assert!(ui.find(key).is_none());
    }
    let initial = modal(&ui).language.settings.clone();
    click(&mut ui, "cfg-model-video");
    click(&mut ui, "cfg-model-smart");
    assert_eq!(modal(&ui).language.settings, initial);
    click(&mut ui, "cfg-model-cancel");
    let mut form = Form::from(base_cat(false).profiles()[0].clone(), true, false);
    form.open_model_modal_new();
    let m = form.model_modal.as_mut().unwrap();
    m.id_edit = TextEdit::new(ID);
    assert!(m.poll_language());
    m.begin_level(3);
    m.language.level_edit = TextEdit::new("High");
    assert!(!m.apply_level());
    assert!(m.build_entry().unwrap_err().contains("不能重复"));
    m.language.stop_level_edit();
    m.language.mapping = TextEdit::new(r#"{"stream": false}"#);
    assert!(form.commit_model_modal().is_err());
    assert!(form.model_modal.as_ref().unwrap().error.is_some());
    assert_eq!(form.profile.models.len(), 1);
    assert!(!guard.path.exists());
}

#[test]
fn text_model_catalog_refresh_respects_independent_overrides() {
    let mut form = Form::from(base_cat(false).profiles()[0].clone(), true, false);
    form.open_model_modal_new();
    let m = form.model_modal.as_mut().unwrap();
    m.id_edit = TextEdit::new(ID);
    m.poll_language();
    m.toggle_text_field(TextField::Image);
    m.toggle_text_field(TextField::Video);
    m.context_window_edit = TextEdit::new("650000");
    m.language.mapping =
        TextEdit::new(r#"{"reasoning_effort": reasoningLevel=="max" ? "high" : reasoningLevel}"#);
    form.commit_model_modal().unwrap();
    let incoming = DiscoveredModel {
        id: ID.into(),
        label: ID.into(),
        context_window: Some(1200000),
        max_output_tokens: Some(280000),
        supports_vision: Some(true),
        supports_tools: Some(true),
        owned_by: None,
        hints: TextHints {
            video: Some(false),
            pdf: Some(true),
            levels: Some(vec!["low".into(), "max".into()]),
            ..Default::default()
        },
    };
    assert!(form.refresh_text_directory(&[incoming]));
    let tm = form.profile.models[1].text_model.as_ref().unwrap();
    assert_eq!(tm.context_window, Some(650000));
    assert_eq!(tm.max_output_tokens, Some(280000));
    assert!(!tm.supports_vision);
    let opts = tm.advanced.as_ref().unwrap();
    assert!(opts.supports_video && opts.supports_pdf);
    assert_eq!(opts.reasoning_levels, ["low", "max"]);
    assert!(opts.reasoning_mapping.contains("=="));
    assert!(opts.manual.contains(&TextField::Mapping));
    form.open_model_modal_edit(1);
    assert_eq!(
        form.model_modal.as_ref().unwrap().suggested_limits().1,
        Some(280000)
    );
    let edit = form.model_modal.as_mut().unwrap();
    edit.toggle_text_field(TextField::Pdf);
    edit.toggle_smart();
    edit.toggle_smart();
    assert!(!edit.language.settings.supports_pdf);
    assert_eq!(edit.language.settings.reasoning_levels, ["low", "max"]);
    edit.reset_defaults();
    let reset = edit.build_entry().unwrap().text_model.unwrap();
    let fields = reset.advanced.unwrap();
    assert!(fields.supports_pdf && !fields.supports_video);
    assert_eq!(fields.reasoning_levels, ["low", "max"]);
    assert_eq!(
        fields.reasoning_mapping,
        r#"{"reasoning_effort": reasoningLevel}"#
    );
    assert!(fields.manual.is_empty());
    assert_eq!(reset.context_window, Some(1_000_000));
    assert_eq!(reset.max_output_tokens, Some(280000));
}

fn replace_model_id(ui: &mut Runtime<Studio>, id: &str) {
    click(ui, "cfg-model-id");
    assert!(modal(ui).id_edit.focused);
    ui.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    ui.ime(Ime::Commit(id.into()));
    ui.frame(0.04);
    ui.frame(0.04);
    assert_eq!(modal(ui).id_edit.text, id);
}

#[test]
fn edit_text_model_id_saves_in_place_reopens_and_preserves_manual_fields() {
    let device = TestDevice::new("rename-text");
    let mut ui = boot(device.dir.clone(), base_cat(false), (840., 560.), true);
    ui.poll = Some(crate::studio::poll);
    click(&mut ui, "model-edit-0");
    let original = modal(&ui).build_entry().unwrap();
    assert!(modal(&ui).make_default);
    replace_model_id(&mut ui, "another-alias");
    click(&mut ui, "cfg-model-label");
    assert!(!device.path.exists());
    assert_eq!(
        ui.state.session.services.profiles()[0].model,
        "existing-chat"
    );
    click(&mut ui, "cfg-model-cancel");
    assert!(!device.path.exists());
    click(&mut ui, "model-edit-0");
    assert_eq!(modal(&ui).id_edit.text, "existing-chat");
    replace_model_id(&mut ui, ID);
    click(&mut ui, "cfg-model-save");
    wait_for_idle(&mut ui, Duration::from_secs(4));
    assert!(ui.find("cfg-model-dialog").is_none());
    let cat = Catalogue::from_path(&device.path, false).unwrap();
    let p = &cat.profiles()[0];
    assert_eq!(p.models.len(), 1);
    assert_eq!(p.model, ID);
    assert_eq!(p.models[0].id, ID);
    assert_eq!(p.models[0].label, "现有对话");
    assert_eq!(p.models[0].text_model, original.text_model);
    assert_eq!(p.select_model(Capability::Chat, None).unwrap().id, ID);
    assert!(
        p.select_model(Capability::Chat, Some("existing-chat"))
            .is_err()
    );
    click(&mut ui, "model-edit-0");
    assert_eq!(modal(&ui).id_edit.text, ID);
    assert!(modal(&ui).make_default);
}

#[test]
fn editing_catalog_id_rechecks_suggestions_and_rejects_collisions_without_writing() {
    use paida_generation::ModelSource;
    let device = TestDevice::new("rename-catalog");
    let mut profiles = base_cat(false).profiles().to_vec();
    let p = &mut profiles[0];
    let old = &mut p.models[0];
    old.label.clone_from(&old.id);
    old.source = ModelSource::Catalog;
    old.unlisted = true;
    let mut other = ModelEntry::new("reserved".into(), ModelModality::Text);
    other.enabled = false;
    p.models.push(other);
    let cat = Catalogue::new(Settings {
        services: profiles,
        ..Settings::default()
    })
    .unwrap();
    let mut ui = boot(device.dir.clone(), cat, (1672., 838.), false);
    ui.poll = Some(crate::studio::poll);
    click(&mut ui, "model-edit-0");
    assert!(modal(&ui).language.settings.smart);
    assert!(modal(&ui).label_edit.text.is_empty());
    for (bad, error) in [("  ", "请输入模型 ID"), (" reserved ", "已存在")] {
        replace_model_id(&mut ui, bad);
        click(&mut ui, "cfg-model-save");
        assert!(modal(&ui).error.as_deref().unwrap().contains(error));
        assert!(!device.path.exists());
        assert_eq!(
            ui.state.session.services.profiles()[0].models[0].id,
            "existing-chat"
        );
    }
    replace_model_id(&mut ui, ID);
    assert!(modal(&ui).error.is_none());
    assert!(modal(&ui).label_edit.text.is_empty());
    assert_eq!(
        modal(&ui).suggested_limits(),
        (Some(1_000_000), Some(384_000))
    );
    assert_eq!(
        modal(&ui).language.settings.reasoning_levels,
        ["low", "high", "max"]
    );
    click(&mut ui, "cfg-model-save");
    wait_for_idle(&mut ui, Duration::from_secs(5));
    let cat = Catalogue::from_path(&device.path, false).unwrap();
    let p = &cat.profiles()[0];
    assert_eq!(p.models.len(), 2);
    assert_eq!(p.model, ID);
    assert_eq!(p.models[0].display_name(), ID);
    assert_eq!(p.models[0].source, ModelSource::Manual);
    assert!(!p.models[0].unlisted);
    assert_eq!(
        p.models[0].text_model.as_ref().unwrap().context_window,
        Some(1_000_000)
    );
    assert_eq!(p.models[1].id, "reserved");
    assert!(!p.models[1].enabled);
}

#[test]
fn managed_ids_stay_locked_and_renaming_disabled_models_does_not_activate_them() {
    let device = TestDevice::new("managed-rename");
    let mut ui = boot(device.dir.clone(), base_cat(true), (840., 560.), false);
    click(&mut ui, "model-edit-0");
    click(&mut ui, "cfg-model-id");
    assert!(!modal(&ui).id_edit.focused);
    ui.ime(Ime::Commit("blocked".into()));
    ui.frame(0.04);
    assert_eq!(modal(&ui).id_edit.text, "existing-chat");
    assert!(ui.find("cfg-model-save").is_none());
    assert!(!device.path.exists());

    let mut p = base_cat(false).profiles()[0].clone();
    let mut extra = ModelEntry::new("secondary".into(), ModelModality::Text);
    extra.enabled = false;
    p.models.push(extra);
    let mut form = Form::from(p, true, false);
    form.open_model_modal_edit(1);
    form.model_modal.as_mut().unwrap().id_edit = TextEdit::new("new-secondary");
    form.commit_model_modal().unwrap();
    assert_eq!(form.profile.model, "existing-chat");
    assert_eq!(form.profile.models[1].id, "new-secondary");
    assert!(!form.profile.models[1].enabled);
}
