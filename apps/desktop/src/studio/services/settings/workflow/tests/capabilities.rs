//! These assertions exercise the real Rune dialog, including its uncommitted
//! buffers. They neither request catalogue access nor save to a user profile.
use super::*;
use paida_generation::{AudioControl, SlotKind, flow::WorkflowParameter};

fn text(rt: &Runtime<Studio>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.text.or(e.accessible_name))
        .unwrap_or_else(|| panic!("no text for {key}"))
}

fn anchors() -> WorkflowPreset {
    let p: WorkflowPreset = serde_json::from_value(json!({
        "model_id":"h3","variant_id":"anchors","label":"双锚点","version":1,
        "capability":"first_last_frame","enabled":true,"default":true,
        "timing":"fixed","durations":[5],"fps":24,"frames":120,
        "audio":"unsupported","dimensions":{"width":768,"height":448},
        "slots":[{"kind":"first","target":"10.image"},{"kind":"last","target":"20.image"}],
        "workflow":{
            "graph":{
                "1":{"class_type":"CLIPTextEncode","inputs":{"text":""}},
                "10":{"class_type":"LoadImage","inputs":{"image":""}},
                "20":{"class_type":"LoadImage","inputs":{"image":""}},
                "30":{"class_type":"VideoFromPair","inputs":{
                    "positive":["1",0],"start_image":["10",0],"end_image":["20",0]
                }},
                "31":{"class_type":"SaveVideo","inputs":{"video":["30",0]}}
            },
            "output_node":"31","bindings":{"prompt":["1.text"]}
        }
    }))
    .unwrap();
    p.validate().unwrap();
    p
}

fn pair() -> Profile {
    let mut p = profile(reference());
    p.workflows.push(anchors());
    p.models[0].capabilities.push(Capability::FirstLastFrame);
    p.sync_capabilities_from_models();
    p
}

#[test]
fn each_mode_exposes_its_own_inputs_controls_and_default_output() {
    for (size, dark) in [((840., 560.), false), ((1370., 932.), true)] {
        let device = TestDevice::new("mode-overview");
        let mut rt = boot(&device, pair(), size, false, dark);
        click(&mut rt, "cfg-flow-tab-basic");
        let materials = text(&rt, "cfg-flow-overview-materials");
        for value in [
            "提示词",
            "参考图必填 1 张",
            "参考视频 0–1 段",
            "参考音频 0–1 段",
        ] {
            assert!(materials.contains(value), "{materials}");
        }
        assert!(text(&rt, "cfg-flow-overview-materials-detail").contains("只取画面"));
        assert!(text(&rt, "cfg-flow-overview-formats-detail").contains("864 × 480"));
        let timing = text(&rt, "cfg-flow-overview-timing");
        assert!(timing.contains("5 / 8 / 10 秒") && timing.contains("始终有声"));
        assert!(
            text(&rt, "cfg-flow-overview-timing-detail").contains("124 帧 · 24 fps · 实际 5.17 秒")
        );
        click(&mut rt, "cfg-flow-summary-variant-1");
        let pair = text(&rt, "cfg-flow-overview-materials");
        assert!(pair.contains("首帧必填 1 张") && pair.contains("尾帧必填 1 张"));
        assert!(!pair.contains("参考视频"));
        assert!(text(&rt, "cfg-flow-overview-timing").contains("无音轨"));
        assert!(text(&rt, "cfg-flow-overview-timing-detail").contains("120 帧"));
        click(&mut rt, "cfg-flow-open-bindings");
        assert_eq!(editor(&rt).active().unwrap().preset.variant_id, "anchors");
        assert_eq!(editor(&rt).tab, Tab::Bindings);
        click(&mut rt, "cfg-model-cancel");
        reveal(&mut rt, "cfg-card-scroll", "model-capabilities-0");
        let modes = text(&rt, "model-capabilities-0");
        assert!(modes.contains("首尾帧") && modes.contains("全能参考"));
        assert!(!device.path.exists());
    }
}

#[test]
fn edits_are_previewed_without_publishing_or_leaking_private_controls() {
    let device = TestDevice::new("overview-edits");
    let mut rt = boot(&device, profile(image()), (1110., 680.), false, true);
    let original = text(&rt, "cfg-flow-overview-inputs");
    assert!(original.contains("基础步数 8"));
    assert!(text(&rt, "cfg-flow-overview-inputs-detail").contains("每次随机"));
    click(&mut rt, "cfg-flow-open-parameters");
    replace(&mut rt, "cfg-flow-param-0-value", "13");
    click(&mut rt, "cfg-flow-tab-basic");
    assert!(text(&rt, "cfg-flow-overview-inputs").contains("基础步数 13"));
    click(&mut rt, "cfg-flow-shot-parameters");
    assert!(editor(&rt).active().unwrap().shot_fields);
    replace(&mut rt, "cfg-flow-param-1-value", "272712");
    click(&mut rt, "cfg-flow-tab-workflow");
    assert!(text(&rt, "cfg-flow-overview-inputs-detail").contains("272712"));
    assert!(rt.find("cfg-flow-overview-timing").is_none());
    click(&mut rt, "cfg-flow-open-parameters");
    assert!(!editor(&rt).active().unwrap().shot_fields);
    click(&mut rt, "cfg-model-cancel");
    let f = rt.state.gen_ui.editor.as_ref().unwrap();
    assert_eq!(f.profile.workflows[0], image());
    assert!(!f.is_dirty());
    assert!(!device.path.exists());
}

#[test]
fn published_mode_list_skips_retired_versions_disabled_drafts_and_unavailable_inputs() {
    use super::super::super::editor_models::media_summary;
    let mut p = pair();
    let mut unpublished = anchors().next_version();
    unpublished.enabled = false;
    unpublished.default = false;
    p.workflows.push(unpublished);
    let mut form = Form::from(p, true, false);
    let labels = |f: &Form| media_summary(f, &f.profile.models[0]);
    assert!(labels(&form).contains("首尾帧"));
    assert!(labels(&form).contains("有草稿"));
    let mut newest = anchors();
    newest.version = 3;
    form.profile.workflows.push(newest);
    assert!(!labels(&form).contains("有草稿"));
    form.profile.max_references = Some(1);
    assert!(!labels(&form).contains("首尾帧"));
    assert!(labels(&form).contains("全能参考"));
    form.profile.workflows[0].enabled = false;
    assert!(!labels(&form).contains("全能参考"));
    form.profile.models[0].enabled = false;
    assert!(labels(&form).contains("模型已停用"));
}

#[test]
fn preview_respects_numeric_locks_optional_slots_and_alignment() {
    let mut p = reference();
    p.slots[0].required = false;
    p.parameters[0].placement = Placement::Fixed;
    p.parameters[0].default = json!(8);
    p.audio = AudioControl::Toggle;
    p.parameters.push(WorkflowParameter {
        key: "generate_audio".into(),
        label: "音频".into(),
        default: json!(false),
        placement: Placement::Fixed,
        ..Default::default()
    });
    let mut provider = profile(p.clone());
    provider.models[0].max_input_videos = Some(0);
    let spec = provider.preview_workflow(&p).unwrap();
    assert_eq!(spec.slot_limit(SlotKind::Video), 0);
    assert_eq!(spec.slot_min(SlotKind::Image), 0);
    assert_eq!(spec.durations, vec![8]);
    assert_eq!(spec.frames_default(), Some(192));
    p.fps = Some(u32::MAX);
    assert_eq!(
        provider.preview_workflow(&p).unwrap().frames_default(),
        None
    );
}

#[test]
fn model_limits_survive_preview_edits_and_do_not_change_the_signed_workflow() {
    let device = TestDevice::new("limited-controls");
    let mut p = profile(reference());
    p.models[0].durations = vec![5];
    let mut rt = boot(&device, p.clone(), (1370., 932.), false, true);
    click(&mut rt, "cfg-flow-tab-basic");
    let options = text(&rt, "cfg-flow-overview-timing");
    assert!(options.contains("固定 5 秒") && !options.contains("8 / 10"));
    click(&mut rt, "cfg-model-cancel");
    let mut form = Form::from(p, true, false);
    form.open_model_modal_edit(0);
    let d = form
        .model_modal
        .as_mut()
        .unwrap()
        .flow
        .as_mut()
        .unwrap()
        .active_mut()
        .unwrap();
    d.fields.put("label", "新名称");
    form.commit_model_modal().unwrap();
    assert_eq!(form.profile.models[0].durations, [5]);
    assert_eq!(
        form.profile.workflows[0].fingerprint(),
        reference().fingerprint()
    );
    let spec = form
        .profile
        .creation_spec("h3", Capability::ReferenceToVideo, 1)
        .unwrap()
        .unwrap();
    assert_eq!(spec.durations, [5]);
    form.open_model_modal_edit(0);
    let d = form
        .model_modal
        .as_mut()
        .unwrap()
        .flow
        .as_mut()
        .unwrap()
        .active_mut()
        .unwrap();
    d.parameters[0].fields.put("value", "8");
    assert!(form.commit_model_modal().unwrap_err().contains("默认值"));
    assert_eq!(form.profile.models[0].durations, [5]);
}

#[test]
fn explicit_edits_can_extend_inferred_options_and_add_the_second_mode() {
    let mut p = profile(reference());
    Editor::advertised(&mut p.models[0], &p.workflows).unwrap();
    assert_eq!(p.models[0].max_input_images, Some(1));
    let mut form = Form::from(p, true, false);
    form.open_model_modal_edit(0);
    let e = form.model_modal.as_mut().unwrap().flow.as_mut().unwrap();
    let d = e.active_mut().unwrap();
    d.fields.put("durations", "5,8,10,14");
    d.parameters[0].fields.put("value", "14");
    e.drafts.push(Draft::from(anchors(), false));
    form.commit_model_modal().unwrap();
    let p = form.build().unwrap();
    let spec = p
        .creation_spec("h3", Capability::ReferenceToVideo, 1)
        .unwrap()
        .unwrap();
    assert_eq!(spec.durations, [5, 8, 10, 14]);
    assert_eq!(spec.seconds_default(), Some(14));
    assert_eq!(p.models[0].max_input_images, Some(2));
    assert!(p.supports_model_route("h3", Capability::FirstLastFrame));
    let old = select_workflow(
        &p,
        "h3",
        Capability::ReferenceToVideo,
        Some(&reference().selection()),
    )
    .unwrap()
    .unwrap();
    assert_eq!(old.durations, [5, 8, 10]);
}

#[test]
fn existing_default_reference_name_does_not_dirty_the_signed_recipe() {
    let mut p = reference();
    p.label = "多图参考视频".into();
    let original = p.fingerprint();
    let mut form = Form::from(profile(p), true, false);
    form.open_model_modal_edit(0);
    let d = form
        .model_modal
        .as_ref()
        .unwrap()
        .flow
        .as_ref()
        .unwrap()
        .active()
        .unwrap();
    assert_eq!(d.fields.get("label"), "全能参考");
    assert_eq!(variant_title(d), "全能参考 · v1");
    form.commit_model_modal().unwrap();
    assert_eq!(form.profile.workflows.len(), 1);
    assert_eq!(form.profile.workflows[0].fingerprint(), original);
}

#[test]
fn preview_renders_role_limits_and_geometry_across_window_sizes() {
    let mut f = reference();
    f.slots[0].required = false;
    f.slots[0]
        .optional_inputs
        .push("56.ref_images.ref_image_0".into());
    f.validate().unwrap();
    let profile = profile(f);
    for size in [
        (840., 560.),
        (900., 600.),
        (932., 620.),
        (1110., 680.),
        (1370., 932.),
        (1440., 900.),
        (1920., 1080.),
    ] {
        for dark in [true, false] {
            let device = TestDevice::new("mode-layout");
            let mut rt = boot(&device, profile.clone(), size, false, dark);
            click(&mut rt, "cfg-flow-tab-basic");
            assert!(text(&rt, "cfg-flow-overview-materials-detail").contains("至少选一份素材"));
            let [left, _, width, _] = rt.presented("cfg-model-dialog-scroll").unwrap().0;
            for (key, action) in [
                ("materials", "cfg-flow-open-bindings"),
                ("formats", "cfg-flow-shot-parameters"),
                ("inputs", "cfg-flow-parameters"),
            ] {
                reveal(&mut rt, "cfg-model-dialog-scroll", action);
                let key = format!("cfg-flow-overview-{key}");
                let [x, _, w, h] = rt.presented(&key).unwrap().0;
                let [bx, _, bw, _] = rt.presented(action).unwrap().0;
                assert!(
                    x >= left
                        && w > 0.
                        && h > 0.
                        && x + w <= bx + 0.5
                        && bx + bw <= left + width + 0.5,
                    "overlap in {key} at {size:?}"
                );
            }
            click(&mut rt, "cfg-flow-parameters");
            assert_eq!(editor(&rt).tab, Tab::Parameters);
            assert!(!editor(&rt).active().unwrap().shot_fields);
            click(&mut rt, "cfg-model-cancel");
            assert!(!device.path.exists());
        }
    }
}

#[test]
fn inspection_works_with_the_keyboard_on_a_read_only_connection() {
    let device = TestDevice::new("readonly-overview");
    let mut rt = boot(&device, pair(), (1370., 932.), true, false);
    click(&mut rt, "cfg-flow-tab-basic");
    rt.focus_by_role("button", "镜头参数");
    assert!(rt.find_by_role("button", "镜头参数").unwrap().focused);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.03);
    assert_eq!(editor(&rt).tab, Tab::Parameters);
    assert!(editor(&rt).active().unwrap().shot_fields);
    assert!(rt.find("cfg-model-save").is_none());
    assert!(rt.find("cfg-flow-param-0-remove").is_none());
    click(&mut rt, "cfg-flow-tab-basic");
    click(&mut rt, "cfg-flow-summary-variant-1");
    assert!(text(&rt, "cfg-flow-overview-materials").contains("尾帧必填"));
    assert!(!device.path.exists());
}

#[test]
fn sparse_ratio_resolution_pairs_and_long_titles_keep_their_identity() {
    let mut p = reference();
    let mut wide = p.formats[0].clone();
    wide.width = 768;
    wide.height = 448;
    wide.resolution = "448P".to_string();
    wide.megapixels = Some(0.32);
    let mut portrait = p.formats[0].clone();
    portrait.width = 480;
    portrait.height = 864;
    portrait.ratio = "9:16".into();
    portrait.ratio_label = Some("9:16 (Portrait)".into());
    p.formats.extend([wide, portrait]);
    p.label = "人物与画面素材参考工作流的长名称，用于确认窄窗和暗色模式下的版本选择".into();
    p.validate().unwrap();
    let long = p.label.clone();
    let mut catalog = pair();
    catalog.workflows[0] = p;
    let device = TestDevice::new("mode-combinations");
    let mut rt = boot(&device, catalog, (840., 560.), false, true);
    click(&mut rt, "cfg-flow-tab-basic");
    let name = format!("全能参考 · {long} · v1 · 默认");
    assert!(rt.find_by_role("button", &name).is_ok());
    let sizes = text(&rt, "cfg-flow-overview-formats");
    assert!(sizes.contains("16:9（480P / 448P）"), "{sizes}");
    assert!(sizes.contains("9:16（480P）"), "{sizes}");
    assert!(text(&rt, "cfg-flow-overview-formats-detail").contains("共 3 种组合"));
    click(&mut rt, "cfg-flow-summary-variant-1");
    assert!(text(&rt, "cfg-flow-overview-formats").contains("固定尺寸"));
    assert!(rt.find("cfg-flow-overview-formats-detail").is_none());
}

#[test]
fn unpaired_and_unavailable_drafts_do_not_advertise_creator_inputs() {
    let mut p = image();
    p.enabled = false;
    p.default = false;
    p.workflow = None;
    let device = TestDevice::new("unpaired-overview");
    let before = profile(p);
    let mut rt = boot(&device, before, (1110., 680.), false, false);
    click(&mut rt, "cfg-flow-tab-basic");
    assert!(rt.find("cfg-flow-overview-materials").is_none());
    assert!(rt.find("cfg-flow-parameters").is_none());
    click(&mut rt, "cfg-model-cancel");
    reveal(&mut rt, "cfg-card-scroll", "model-capabilities-0");
    assert_eq!(text(&rt, "model-capabilities-0"), "仅草稿，未启用");
    assert!(!device.path.exists());
}
