//! The workflow modal has a private buffer. Exercise real Rune controls,
//! isolated autosave, and the native file reply boundary without a live server.
mod capabilities;
mod fixtures;
mod model_inputs;
mod packages;
use super::super::test_device::{TestDevice, bind_fixture};
use super::*;
use crate::studio::services::Field;
use fixtures::*;
use paida_generation::{
    Catalogue, Dimensions,
    flow::{Placement, WorkflowPreset, select_workflow},
};
use rune::{Ime, Key, KeyEvent, Mods, Runtime, TextEdit};
use serde_json::json;

fn editor(rt: &Runtime<Studio>) -> &Editor {
    rt.state
        .gen_ui
        .editor
        .as_ref()
        .unwrap()
        .model_modal
        .as_ref()
        .unwrap()
        .flow
        .as_ref()
        .unwrap()
}

fn replace(rt: &mut Runtime<Studio>, key: &str, value: &str) {
    click(rt, key);
    rt.key(KeyEvent {
        key: Key::Text("a".into()),
        mods: Mods {
            cmd: true,
            ..Default::default()
        },
    });
    rt.ime(Ime::Commit(value.into()));
    rt.frame(0.02);
}

#[test]
fn rune_settings_navigation_edit_blur_cancel_and_disk_roundtrip() {
    let device = TestDevice::new("workflow-roundtrip");
    let mut rt = boot(&device, profile(image()), (1110., 680.), false, false);
    assert_eq!(editor(&rt).tab, Tab::Workflow);
    assert!(rt.find("cfg-flow-variant-0").is_some());
    click(&mut rt, "cfg-flow-tab-parameters");
    assert!(rt.find("cfg-flow-param-0-more").is_none());
    assert!(rt.find("cfg-flow-param-0-editable").is_none());
    replace(&mut rt, "cfg-flow-param-0-value", "12");
    click(&mut rt, "cfg-flow-shot-controls");
    click(&mut rt, "cfg-flow-param-1-editable");
    assert_eq!(
        editor(&rt).active().unwrap().parameters[1].placement,
        Placement::Common
    );
    click(&mut rt, "cfg-model-cancel");
    let f = rt.state.gen_ui.editor.as_ref().unwrap();
    assert_eq!(
        f.profile.workflows[0].parameters[0].placement,
        Placement::Fixed
    );
    assert!(!f.is_dirty());
    assert!(!device.path.exists());
    reveal(&mut rt, "cfg-card-scroll", "model-edit-0");
    click(&mut rt, "model-edit-0");
    click(&mut rt, "cfg-flow-tab-parameters");
    replace(&mut rt, "cfg-flow-param-0-value", "10");
    click(&mut rt, "cfg-flow-shot-controls");
    click(&mut rt, "cfg-flow-param-1-editable");
    let p = &editor(&rt).active().unwrap().parameters[0];
    assert_eq!(p.fields.get("value"), "10");
    assert_eq!(p.placement, Placement::Fixed);
    let f = rt.state.gen_ui.editor.as_mut().unwrap();
    assert!(!f.poll_blur());
    assert!(!f.is_dirty());
    assert!(rt.state.gen_ui.saving.is_none());
    click(&mut rt, "cfg-flow-tab-dependencies");
    assert!(editor(&rt).active().unwrap().check.local_valid());
    assert!(rt.find("cfg-flow-check").is_some());
    click(&mut rt, "cfg-model-save");
    assert!(
        rt.state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .model_modal
            .is_none()
    );
    wait_for_save(&mut rt);
    let saved = Catalogue::from_path(&device.path, false).unwrap();
    let p = &saved.profiles()[0];
    assert_eq!(p.workflows.len(), 2);
    let current = select_workflow(p, "z-image", Capability::Image, None)
        .unwrap()
        .unwrap();
    assert_eq!(current.version, 2);
    assert!(current.default);
    assert_eq!(current.parameters[0].default, json!(10));
    assert_eq!(current.parameters[0].placement, Placement::Fixed);
    assert_eq!(current.parameters[1].placement, Placement::Common);
    let pin = image().selection();
    let old = select_workflow(p, "z-image", Capability::Image, Some(&pin))
        .unwrap()
        .unwrap();
    assert!(!old.default);
    assert_eq!(old.parameters[0].default, json!(8));
    assert_eq!(old.parameters[0].placement, Placement::Fixed);
}

#[test]
fn day_and_night_modal_contains_role_parameter_and_diagnostic_controls() {
    let device = TestDevice::new("workflow-geometry");
    for (size, dark) in [((840., 560.), false), ((1370., 932.), true)] {
        let mut rt = boot(&device, profile(reference()), size, false, dark);
        let dialog = rt.presented("cfg-model-dialog").unwrap().0;
        for key in [
            "cfg-flow-tab-workflow",
            "cfg-flow-tab-basic",
            "cfg-flow-tab-parameters",
            "cfg-flow-tab-bindings",
            "cfg-flow-tab-dependencies",
            "cfg-model-save",
            "cfg-model-cancel",
        ] {
            let [x, y, w, h] = rt
                .presented(key)
                .unwrap_or_else(|| panic!("missing {key}"))
                .0;
            assert!(
                x >= dialog[0] - 0.5
                    && y >= dialog[1] - 0.5
                    && x + w <= dialog[0] + dialog[2] + 0.5
                    && y + h <= dialog[1] + dialog[3] + 0.5,
                "{key} escapes dialog at {size:?}"
            );
        }
        click(&mut rt, "cfg-flow-tab-bindings");
        assert!(rt.find("cfg-flow-bind-prompt").is_some());
        reveal(&mut rt, "cfg-flow-bindings-scroll", "cfg-flow-slot-2-omit");
        assert!(rt.find("cfg-flow-slot-2-omit").is_some());
        reveal(&mut rt, "cfg-flow-bindings-scroll", "cfg-flow-slot-1-up");
        click(&mut rt, "cfg-flow-slot-1-up");
        assert_eq!(
            editor(&rt).active().unwrap().slots[0].fields.get("target"),
            "178.video"
        );
        click(&mut rt, "cfg-flow-tab-parameters");
        click(&mut rt, "cfg-flow-shot-controls");
        reveal(
            &mut rt,
            "cfg-flow-parameters-scroll",
            "cfg-flow-audio-toggle",
        );
        click(&mut rt, "cfg-flow-audio-toggle");
        click(&mut rt, "cfg-flow-tab-dependencies");
        assert!(!editor(&rt).active().unwrap().check.local_valid());
        click(&mut rt, "cfg-model-save");
        assert!(rt.find("cfg-model-error").is_some());
        assert!(rt.state.gen_ui.saving.is_none());
        assert!(!device.path.exists());
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.frame(0.03);
        assert!(
            rt.state
                .gen_ui
                .editor
                .as_ref()
                .unwrap()
                .model_modal
                .is_none()
        );
    }
}

#[test]
fn managed_and_late_file_callbacks_cannot_mutate_a_model() {
    let device = TestDevice::new("workflow-guard");
    let mut rt = boot(&device, profile(image()), (1110., 680.), true, true);
    assert!(rt.find("cfg-model-save").is_none());
    assert!(rt.find("cfg-flow-import").is_none());
    assert!(operations::Pending::start(&mut rt.state, false).is_none());
    click(&mut rt, "cfg-flow-tab-parameters");
    assert!(rt.find("cfg-flow-param-0-more").is_none());
    assert_eq!(
        editor(&rt).active().unwrap().parameters[0].placement,
        Placement::Fixed
    );
    click(&mut rt, "cfg-flow-tab-dependencies");
    assert!(rt.find("cfg-flow-check").is_none());
    rt.state.session.services.managed = false;
    let pending = operations::Pending::start(&mut rt.state, true).unwrap();
    let f = rt.state.gen_ui.editor.as_mut().unwrap();
    f.cancel_model_modal();
    f.open_model_modal_edit(0);
    pending.finish(&mut rt.state, Err("旧弹窗的回调".into()));
    assert!(
        rt.state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .model_modal
            .as_ref()
            .unwrap()
            .error
            .is_none()
    );
    let pending = operations::Pending::start(&mut rt.state, true).unwrap();
    rt.state.session.services.issue = Some("服务已被部署锁定".into());
    pending.finish(&mut rt.state, Err("不应到达编辑器".into()));
    assert!(
        rt.state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .model_modal
            .as_ref()
            .unwrap()
            .error
            .is_none()
    );
    assert!(!device.path.exists());
}

#[test]
fn first_model_captures_defaults_atomically_and_keeps_a_draft_private() {
    let mut f = Form::from_preset("comfyui");
    f.fields[Field::Width as usize] = TextEdit::new("768");
    f.fields[Field::Seconds as usize] = TextEdit::new("5");
    f.fields[Field::Limit as usize] = TextEdit::new("9");
    f.open_model_modal_new();
    let m = f.model_modal.as_mut().unwrap();
    m.id_edit = TextEdit::new("h3");
    let mut preset = reference();
    preset.enabled = false;
    preset.default = false;
    m.flow
        .as_mut()
        .unwrap()
        .drafts
        .push(Draft::from(preset, false));
    assert!(f.commit_model_modal().is_err());
    assert!(f.profile.models.is_empty());
    assert!(f.profile.workflows.is_empty());
    assert!(f.profile.seconds.is_none());
    f.fields[Field::Height as usize] = TextEdit::new("448");
    f.commit_model_modal().unwrap();
    assert!(!f.shows_media_fallback());
    let profile = f.build().unwrap();
    assert_eq!(
        profile.size,
        Some(Dimensions {
            width: 768,
            height: 448
        })
    );
    assert_eq!(profile.max_references, Some(9));
    assert_eq!(profile.seconds, Some(5));
    assert!(!profile.workflows[0].ready());
    assert!(!profile.supports(Capability::ReferenceToVideo));
    assert!(select_workflow(&profile, "h3", Capability::ReferenceToVideo, None).is_err());
}

#[test]
fn draft_revision_does_not_displace_last_published_graph_and_default_changes_do_not_clone_it() {
    let mut f = Form::from(profile(image()), true, false);
    f.open_model_modal_edit(0);
    f.commit_model_modal().unwrap();
    assert_eq!(f.profile.workflows.len(), 1);
    let original = f.profile.workflows[0].clone();
    f.open_model_modal_edit(0);
    let flow = f.model_modal.as_mut().unwrap().flow.as_mut().unwrap();
    flow.review("z-image", false).unwrap();
    flow.active_mut().unwrap().parameters[0]
        .fields
        .put("value", "12");
    f.commit_model_modal().unwrap();
    assert_eq!(f.profile.workflows.len(), 2);
    assert_eq!(original, f.profile.workflows[0]);
    assert!(!f.profile.workflows[1].enabled);
    f.open_model_modal_edit(0);
    let flow = f.model_modal.as_mut().unwrap().flow.as_mut().unwrap();
    flow.review("z-image", true).unwrap();
    flow.set_default();
    f.commit_model_modal().unwrap();
    assert_eq!(f.profile.workflows.len(), 2);
    assert!(f.profile.workflows[1].default);
    assert!(!f.profile.workflows[0].default);
    f.open_model_modal_edit(0);
    let flow = f.model_modal.as_mut().unwrap().flow.as_mut().unwrap();
    flow.set_default();
    f.commit_model_modal().unwrap();
    assert_eq!(f.profile.workflows.len(), 2);
}

fn choose_json(rt: &mut Runtime<Studio>, action: &str, path: &std::path::Path) {
    reveal(rt, "cfg-flow-workflow-scroll", action);
    click(rt, action);
    let (_, dialog) = rt.file_dialog().expect("file picker not requested");
    assert_eq!(dialog.filters[0].1, vec!["json"]);
    assert!(!rt.file_dialog_multiple());
    rt.resolve_file_dialog(Some(path.to_owned())).unwrap();
    rt.frame(0.05);
    let error = &rt
        .state
        .gen_ui
        .editor
        .as_ref()
        .unwrap()
        .model_modal
        .as_ref()
        .unwrap()
        .error;
    assert!(error.is_none(), "{error:?}");
}

fn pair_via_rune(
    canvas: &std::path::Path,
    bundle: &std::path::Path,
    model_id: &str,
) -> WorkflowPreset {
    let device = TestDevice::new("workflow-pair");
    let mut rt = boot(&device, profile(image()), (1110., 680.), false, true);
    click(&mut rt, "cfg-model-cancel");
    reveal(&mut rt, "cfg-card-scroll", "cfg-add-model-open");
    click(&mut rt, "cfg-add-model-open");
    replace(&mut rt, "cfg-model-id", model_id);
    click(&mut rt, "cfg-flow-tab-workflow");
    click(&mut rt, "cfg-flow-purpose-reference");
    choose_json(&mut rt, "cfg-flow-import", canvas);
    let imported = &editor(&rt).active().unwrap().preset;
    assert!(!imported.ready());
    assert!(imported.workflow.is_none());
    let analysis = imported.analysis.clone().unwrap();
    assert!(!analysis.source_fingerprint.is_empty());
    click(&mut rt, "cfg-flow-tab-dependencies");
    assert!(!editor(&rt).active().unwrap().check.local_valid());
    click(&mut rt, "cfg-flow-tab-workflow");
    choose_json(&mut rt, "cfg-flow-pair", bundle);
    assert_eq!(editor(&rt).drafts.len(), 1);
    assert!(!editor(&rt).active().unwrap().preset.ready());
    click(&mut rt, "cfg-flow-tab-parameters");
    click(&mut rt, "cfg-flow-shot-controls");
    assert!(rt.find("cfg-flow-param-0-editable").is_some());
    click(&mut rt, "cfg-flow-tab-bindings");
    let last = editor(&rt).active().unwrap().slots.len() - 1;
    reveal(
        &mut rt,
        "cfg-flow-bindings-scroll",
        &format!("cfg-flow-slot-{last}-target"),
    );
    click(&mut rt, "cfg-flow-tab-dependencies");
    assert!(editor(&rt).active().unwrap().check.local_valid());
    click(&mut rt, "cfg-flow-tab-workflow");
    reveal(&mut rt, "cfg-flow-workflow-scroll", "cfg-flow-enable");
    click(&mut rt, "cfg-flow-enable");
    click(&mut rt, "cfg-flow-default");
    assert!(editor(&rt).active().unwrap().preset.default);
    assert!(!device.path.exists());
    click(&mut rt, "cfg-model-save");
    wait_for_save(&mut rt);
    let file = Catalogue::from_path(&device.path, false).unwrap();
    let provider = &file.profiles()[0];
    assert_eq!(provider.models.len(), 2);
    assert_eq!(provider.model, "z-image");
    assert!(
        select_workflow(provider, "z-image", Capability::Image, None)
            .unwrap()
            .is_some()
    );
    let preset = select_workflow(provider, model_id, Capability::ReferenceToVideo, None)
        .unwrap()
        .unwrap();
    assert_eq!(preset.analysis.as_ref(), Some(&analysis));
    assert!(preset.ready());
    assert!(preset.default);
    preset.clone()
}

#[test]
fn picker_pairs_an_editor_canvas_and_a_complete_model_recipe_in_the_same_connection() {
    let device = TestDevice::new("workflow-jsons");
    let canvas = device.dir.join("canvas.json");
    let bundle = device.dir.join("recipe.json");
    let data = json!({
        "nodes":[
            {"id":1,"type":"CLIPTextEncode","widgets_values":["private test prompt"]},
            {"id":2,"type":"SaveVideo","inputs":[{"name":"video","link":1}]}
        ],
        "links":[[1,1,0,2,0,"VIDEO"]],
        "groups":[]
    });
    std::fs::write(&canvas, serde_json::to_vec(&data).unwrap()).unwrap();
    let source = reference();
    std::fs::write(&bundle, serde_json::to_vec(&source).unwrap()).unwrap();
    let imported = pair_via_rune(&canvas, &bundle, &source.model_id);
    assert!(
        !serde_json::to_string(&imported)
            .unwrap()
            .contains("private test prompt")
    );
    assert_eq!(imported.variant_id, source.variant_id);
    assert_eq!(imported.slots, source.slots);
    assert_eq!(imported.parameters, source.parameters);
    assert_eq!(imported.formats, source.formats);
    assert_eq!(imported.fps, source.fps);
    assert_eq!(
        imported.workflow.unwrap().bindings,
        source.workflow.unwrap().bindings
    );
}

#[test]
fn legacy_graph_changes_routes_only_after_the_operator_explicitly_switches_the_model() {
    let mut p = profile(image());
    let mut shared = p.workflows.remove(0).workflow.unwrap();
    shared.bindings.remove("steps");
    p.workflow = Some(shared.clone());
    let device = TestDevice::new("workflow-legacy");
    let mut rt = boot(&device, p, (1110., 680.), false, false);
    assert!(!editor(&rt).has_variants());
    click(&mut rt, "cfg-flow-copy");
    assert!(!editor(&rt).replace_legacy);
    reveal(&mut rt, "cfg-flow-workflow-scroll", "cfg-flow-enable");
    click(&mut rt, "cfg-flow-enable");
    assert!(editor(&rt).active().unwrap().preset.ready());
    click(&mut rt, "cfg-model-save");
    let f = rt.state.gen_ui.editor.as_ref().unwrap();
    assert!(
        f.model_modal
            .as_ref()
            .unwrap()
            .error
            .as_ref()
            .unwrap()
            .contains("确认切换")
    );
    assert!(f.profile.workflows.is_empty());
    assert!(!device.path.exists());
    reveal(
        &mut rt,
        "cfg-flow-workflow-scroll",
        "cfg-flow-replace-shared",
    );
    click(&mut rt, "cfg-flow-replace-shared");
    click(&mut rt, "cfg-model-save");
    wait_for_save(&mut rt);
    let saved = Catalogue::from_path(&device.path, false).unwrap();
    let service = &saved.profiles()[0];
    assert_eq!(service.workflow.as_ref().unwrap().graph, shared.graph);
    assert_eq!(service.workflows.len(), 1);
    let f = rt.state.gen_ui.editor.as_mut().unwrap();
    f.switch_format(crate::studio::services::ApiFormat::Custom);
    assert_eq!(f.profile.driver, Driver::Comfyui);
    assert_eq!(f.profile.workflows, service.workflows);
}

#[test]
fn same_model_can_add_another_purpose_without_relabeling_an_existing_workflow() {
    let device = TestDevice::new("workflow-purpose");
    let mut p = profile(reference());
    let mut v = reference();
    v.default = false;
    v.label = "第二方案".into();
    v.variant_id = "secondary".into();
    p.workflows.push(v);
    let mut rt = boot(&device, p, (1110., 680.), false, false);
    click(&mut rt, "cfg-model-cancel");
    rt.state
        .open_media_model_settings(Some("comfy-local".into()), Some("h3".into()));
    rt.invalidate();
    rt.frame(0.05);
    assert_eq!(editor(&rt).tab, Tab::Basic);
    click(&mut rt, "cfg-flow-start");
    click(&mut rt, "cfg-flow-variant-1");
    assert_eq!(editor(&rt).active().unwrap().preset.variant_id, "secondary");
    click(&mut rt, "cfg-flow-add-variant");
    click(&mut rt, "cfg-flow-purpose-first-last");
    assert_eq!(editor(&rt).purpose, Capability::FirstLastFrame);
    assert!(
        editor(&rt)
            .drafts
            .iter()
            .all(|d| d.preset.capability == Capability::ReferenceToVideo)
    );
    click(&mut rt, "cfg-flow-cancel-add");
    assert_eq!(editor(&rt).purpose, Capability::ReferenceToVideo);
    click(&mut rt, "cfg-model-cancel");
    rt.state
        .open_media_model_settings(Some("comfy-local".into()), Some("h3".into()));
    rt.invalidate();
    rt.frame(0.05);
    click(&mut rt, "cfg-flow-parameters");
    assert_eq!(editor(&rt).tab, Tab::Parameters);
    assert!(rt.find("cfg-flow-fixed-controls").is_some());
}

#[test]
fn invalid_import_and_wrong_model_do_not_replace_the_current_version() {
    let mut f = Form::from(profile(image()), true, false);
    f.open_model_modal_edit(0);
    let modal = f.model_modal.as_mut().unwrap();
    assert!(
        modal
            .import_value(json!({"unexpected":true}), true)
            .is_err()
    );
    assert!(
        modal
            .import_value(serde_json::to_value(reference()).unwrap(), true)
            .is_err()
    );
    assert!(
        modal
            .import_value(serde_json::to_value(image()).unwrap(), false)
            .is_err()
    );
    let current = modal
        .flow
        .as_ref()
        .unwrap()
        .active()
        .unwrap()
        .build("z-image")
        .unwrap();
    assert_eq!(current, image());
    assert!(!f.is_dirty());
}

#[test]
fn first_model_from_a_catalog_preserves_all_pending_provider_size_fields() {
    use super::super::state::CatalogModalState;
    use paida_generation::CatalogModel;
    let mut f = Form::from_preset("comfyui");
    let row = CatalogModel {
        id: "test-id".into(),
        display_name: None,
        owned_by: None,
        discovered: None,
    };
    let mut catalog = CatalogModalState::from_catalog(&[], vec![row]);
    catalog.toggle("test-id");
    f.catalog_modal = Some(catalog);
    f.fields[Field::Width as usize] = TextEdit::new("960");
    f.fields[Field::Height as usize] = TextEdit::new("540");
    f.fields[Field::Seconds as usize] = TextEdit::new("5");
    f.fields[Field::Limit as usize] = TextEdit::new("17");
    assert_eq!(f.commit_catalog_modal(), 0);
    assert!(f.catalog_modal.is_some());
    assert!(f.profile.size.is_none());
    f.fields[Field::Limit as usize] = TextEdit::new("2");
    assert_eq!(f.commit_catalog_modal(), 1);
    assert_eq!(
        f.profile.size,
        Some(Dimensions {
            width: 960,
            height: 540
        })
    );
    assert_eq!(f.profile.seconds, Some(5));
    assert_eq!(f.profile.max_references, Some(2));
}

#[test]
fn older_pinned_video_versions_keep_their_permitted_durations() {
    let mut f = Form::from(profile(reference()), true, false);
    f.open_model_modal_edit(0);
    let d = f
        .model_modal
        .as_mut()
        .unwrap()
        .flow
        .as_mut()
        .unwrap()
        .active_mut()
        .unwrap();
    d.fields.put("durations", "10");
    d.parameters[0].fields.put("value", "10");
    f.commit_model_modal().unwrap();
    let p = f.build().unwrap();
    assert_eq!(p.workflows.len(), 2);
    assert_eq!(p.models[0].durations, vec![5, 8, 10]);
    assert_eq!(p.workflows[1].durations, vec![10]);
    assert_eq!(p.models[0].max_input_images, Some(1));
    assert_eq!(p.models[0].max_input_videos, Some(1));
    let saved = select_workflow(
        &p,
        "h3",
        Capability::ReferenceToVideo,
        Some(&reference().selection()),
    )
    .unwrap()
    .unwrap();
    assert_eq!(saved.durations, vec![5, 8, 10]);
}

#[test]
fn the_operator_must_assign_two_image_loaders_to_the_start_and_end_roles() {
    use paida_generation::flow::SlotKind;
    let device = TestDevice::new("workflow-anchors");
    let pair = device.dir.join("anchors-api.json");
    let graph = json!({
        "1":{"class_type":"CLIPTextEncode","inputs":{"text":"example"}},
        "10":{"class_type":"LoadImage","inputs":{"image":"sample-a.png"}},
        "20":{"class_type":"LoadImage","inputs":{"image":"sample-b.png"}},
        "30":{"class_type":"VideoFromPair","inputs":{
            "positive":["1",0],"start_image":["10",0],"end_image":["20",0]
        }},
        "31":{"class_type":"SaveVideo","inputs":{"video":["30",0]}}
    });
    std::fs::write(&pair, serde_json::to_vec(&graph).unwrap()).unwrap();
    let mut rt = boot(&device, profile(reference()), (1110., 680.), false, false);
    click(&mut rt, "cfg-flow-add-variant");
    click(&mut rt, "cfg-flow-purpose-first-last");
    choose_json(&mut rt, "cfg-flow-import", &pair);
    let draft = editor(&rt).active().unwrap();
    assert!(draft.slots.iter().all(|s| s.kind == SlotKind::Image));
    click(&mut rt, "cfg-flow-tab-dependencies");
    assert!(!editor(&rt).active().unwrap().check.local_valid());
    click(&mut rt, "cfg-flow-tab-bindings");
    for (index, kind) in [SlotKind::First, SlotKind::Last].into_iter().enumerate() {
        let id = format!("cfg-flow-slot-{index}-role-{}", kind as usize);
        reveal(&mut rt, "cfg-flow-bindings-scroll", &id);
        click(&mut rt, &id);
        assert_eq!(editor(&rt).active().unwrap().slots[index].kind, kind);
    }
    let mut staged = editor(&rt).active().unwrap().build("h3").unwrap();
    assert!(staged.issues().is_empty(), "{:?}", staged.issues());
    staged.slots[0].kind = SlotKind::Last;
    staged.slots[1].kind = SlotKind::First;
    assert!(!staged.issues().is_empty());
    click(&mut rt, "cfg-flow-tab-workflow");
    reveal(&mut rt, "cfg-flow-workflow-scroll", "cfg-flow-enable");
    click(&mut rt, "cfg-flow-enable");
    assert!(editor(&rt).active().unwrap().preset.ready());
    click(&mut rt, "cfg-model-save");
    wait_for_save(&mut rt);
    let disk = Catalogue::from_path(&device.path, false).unwrap();
    let p = &disk.profiles()[0];
    assert_eq!(p.workflows.len(), 2);
    assert!(
        select_workflow(p, "h3", Capability::ReferenceToVideo, None)
            .unwrap()
            .is_some()
    );
    let anchored = select_workflow(p, "h3", Capability::FirstLastFrame, None)
        .unwrap()
        .unwrap();
    assert_eq!(anchored.slots[0].target, "10.image");
    assert_eq!(anchored.slots[1].target, "20.image");
}
