//! A creator chooses a model. Its private implementation can change with
//! input roles, counts and model settings without changing the public request.
use super::*;
use paida_generation::{Placement, SlotKind};
use serde_json::json;

fn configured() -> Profile {
    let mut p = profile();
    for wf in p.workflows.iter_mut().filter(|f| f.model_id == "h3") {
        for field in &mut wf.parameters {
            match field.key.as_str() {
                "seconds" => field.default = json!(8),
                "steps" => field.default = json!(11),
                "seed" => {
                    field.placement = Placement::Fixed;
                    field.default = json!(347);
                }
                _ => {}
            }
        }
        wf.validate().unwrap();
    }
    p
}

#[test]
fn the_same_model_and_empty_shot_resolve_identically_in_standalone_and_canvas() {
    let p = configured();
    let (_tmp, mut standalone) = boot((1370., 932.), true, Some(CreateMode::Video));
    standalone.state.session.services = fixtures::catalogue(p.clone());
    standalone.state.gen_ui.creation.refs.push(image(27));
    update(&mut standalone);
    input(&mut standalone, "看到窗外后回头");
    click(&mut standalone, "create-send-btn");
    let cs = &standalone.state.gen_ui.creation;
    assert_eq!(cs.values(), ShotParameters::default());
    let approved = cs
        .frozen_review
        .as_ref()
        .unwrap_or_else(|| panic!("{:?}", cs.error));
    let plan = approved.workflow.as_ref().unwrap();
    assert_eq!(plan.seconds, Some(8));
    assert_eq!(plan.seed, Some(347));
    assert!(!plan.values.contains_key("steps") && !plan.defaults.contains_key("steps"));
    assert_eq!(approved.request(&p).unwrap().request.seed, Some(347));
    let (_project, mut canvas, _, _, target) = canvas::scene((1370., 932.), false);
    canvas.state.session.services = fixtures::catalogue(p);
    canvas.state.open_generation(target);
    let r = canvas.state.gen_ui.review.as_ref().unwrap();
    assert_eq!(r.shot_values(), ShotParameters::default());
    assert_eq!(r.request_seed(&canvas.state.session.services), None);
    let other = r.plan_cache.as_ref().unwrap().workflow.as_ref().unwrap();
    assert_eq!(plan, other);
    let prefs = canvas.state.draft.prefs_for(target).unwrap();
    assert!(prefs.seconds.is_none() && prefs.generate_audio.is_none() && prefs.seed.is_none());
    assert!(canvas.state.session.jobs.generating_all(target).is_empty());
}

#[test]
fn adding_media_selects_the_matching_input_contract_without_a_manual_route() {
    let mut p = configured();
    let one = p
        .workflows
        .iter_mut()
        .find(|f| f.capability == Capability::ReferenceToVideo)
        .unwrap();
    one.default = false;
    let mut pair = one.clone();
    pair.variant_id = "double".into();
    pair.default = true;
    for slot in pair.slots.iter_mut().filter(|s| s.kind == SlotKind::Image) {
        slot.required = true;
        slot.optional_inputs.clear();
    }
    pair.parameters
        .iter_mut()
        .find(|p| p.key == "seconds")
        .unwrap()
        .default = json!(10);
    pair.validate().unwrap();
    p.workflows.push(pair);
    let (_tmp, mut rt) = boot((1370., 932.), false, Some(CreateMode::Video));
    rt.state.session.services = fixtures::catalogue(p.clone());
    rt.state.gen_ui.creation.refs.push(image(51));
    update(&mut rt);
    input(&mut rt, "晴天窗外");
    for (images, seconds, variant) in [(1, 8, "reference"), (2, 10, "double"), (1, 8, "reference")]
    {
        let cs = &mut rt.state.gen_ui.creation;
        if images == 2 {
            cs.refs.push(image(42));
        } else {
            cs.refs.truncate(1);
        }
        update(&mut rt);
        let cs = &rt.state.gen_ui.creation;
        assert_eq!(cs.values(), ShotParameters::default());
        let spec = cs.spec(&p, "h3").unwrap();
        assert_eq!(
            shot_ui::effective(&cs.values(), &spec).seconds,
            Some(seconds)
        );
        click(&mut rt, "create-send-btn");
        let cs = &rt.state.gen_ui.creation;
        let approval = cs
            .frozen_review
            .as_ref()
            .unwrap_or_else(|| panic!("{:?}", cs.error));
        let plan = approval.workflow.as_ref().unwrap();
        assert_eq!(plan.selection.variant_id, variant);
        assert_eq!(plan.seconds, Some(seconds));
        assert_eq!(approval.params.seconds, None);
        assert_eq!(approval.model_id, "h3");
        assert!(plan.selection.overrides.is_empty());
        click(&mut rt, "create-confirm-cancel");
    }
}

#[test]
fn only_the_chosen_format_field_is_overridden_when_model_defaults_change() {
    let (_tmp, mut rt) = boot((1370., 932.), false, Some(CreateMode::Image));
    let mut p = profile();
    let still = p
        .workflows
        .iter_mut()
        .find(|f| f.capability == Capability::Image)
        .unwrap();
    for (ratio, width, height) in [("16:9", 1280, 720), ("9:16", 720, 1280)] {
        still.formats.push(paida_generation::WorkflowFormat {
            ratio: ratio.into(),
            resolution: "720P".into(),
            width,
            height,
            ..Default::default()
        });
    }
    still.validate().unwrap();
    rt.state.session.services = fixtures::catalogue(p.clone());
    update(&mut rt);
    input(&mut rt, "一棵松树");
    click(&mut rt, "create-ratio-btn");
    click(&mut rt, "shot-ratio-9:16");
    let cs = &rt.state.gen_ui.creation;
    assert_eq!(
        cs.values(),
        ShotParameters {
            aspect_ratio: Some("9:16".into()),
            ..Default::default()
        }
    );
    assert_eq!(
        shot_ui::compact(&cs.values(), &cs.spec(&p, "z").unwrap()),
        "9:16 · 480P"
    );
    let still = p
        .workflows
        .iter_mut()
        .find(|f| f.capability == Capability::Image)
        .unwrap();
    still.formats.rotate_left(2);
    rt.state.session.services = fixtures::catalogue(p.clone());
    update(&mut rt);
    let cs = &rt.state.gen_ui.creation;
    assert_eq!(
        shot_ui::compact(&cs.values(), &cs.spec(&p, "z").unwrap()),
        "9:16 · 720P"
    );
    assert!(cs.params.resolution.is_none() && cs.params.dimensions.is_none());
    click(&mut rt, "create-ratio-btn");
    click(&mut rt, "create-send-btn");
    let frozen = rt.state.gen_ui.creation.frozen_review.as_ref().unwrap();
    let reviewed = frozen.request(&p).unwrap().request;
    assert_eq!(
        reviewed.size,
        Some(Dimensions {
            width: 720,
            height: 1280
        })
    );
    assert_eq!(reviewed.resolution.as_deref(), Some("720P"));
    click(&mut rt, "create-confirm-cancel");
    click(&mut rt, "create-ratio-btn");
    click(&mut rt, "shot-defaults");
    click(&mut rt, "shot-resolution-480P");
    assert_eq!(
        rt.state.gen_ui.creation.values(),
        ShotParameters {
            resolution: Some("480P".into()),
            ..Default::default()
        }
    );
}

#[test]
fn a_pair_only_model_exposes_controls_before_the_required_tail_but_still_blocks_approval() {
    let (_tmp, mut rt) = boot((1370., 932.), true, Some(CreateMode::Video));
    let mut p = profile();
    p.workflows
        .retain(|f| f.capability != Capability::ImageToVideo);
    for model in &mut p.models {
        model
            .capabilities
            .retain(|&cap| cap != Capability::ImageToVideo);
    }
    p.sync_capabilities_from_models();
    rt.state.session.services = fixtures::catalogue(p);
    update(&mut rt);
    click(&mut rt, "create-video-mode-btn");
    click(&mut rt, "create-mode-frames");
    rt.state.gen_ui.creation.refs.push(image(75));
    update(&mut rt);
    input(&mut rt, "抬手");
    click(&mut rt, "create-ratio-btn");
    click(&mut rt, "shot-seconds-8");
    click(&mut rt, "create-ratio-btn");
    click(&mut rt, "create-send-btn");
    let cs = &rt.state.gen_ui.creation;
    assert!(!cs.confirm_open && cs.frozen_review.is_none());
    assert!(cs.error.as_ref().unwrap().contains("尾帧"));
    rt.state.gen_ui.creation.last_frame = Some(image(76));
    update(&mut rt);
    click(&mut rt, "create-send-btn");
    let cs = &rt.state.gen_ui.creation;
    let approval = cs
        .frozen_review
        .as_ref()
        .unwrap_or_else(|| panic!("{:?}", cs.error));
    assert_eq!(approval.capability, Capability::FirstLastFrame);
    assert_eq!(approval.params.seconds, Some(8));
    assert_eq!(approval.workflow.as_ref().unwrap().frames, Some(192));
}

#[test]
fn a_disabled_model_does_not_silently_fall_back_and_its_settings_stay_reachable() {
    let (_tmp, mut rt) = boot((1370., 932.), false, Some(CreateMode::Video));
    let mut p = profile();
    assert_eq!(
        rt.state.gen_ui.creation.selected_model_id.as_deref(),
        Some("h3")
    );
    // Leave another live, compatible model in place. The default provider
    // remains usable, while the selected model itself must be repaired.
    let mut backup = p.models.iter().find(|m| m.id == "h3").unwrap().clone();
    backup.id = "backup".into();
    backup.label = "备用视频模型".into();
    p.models.push(backup);
    p.model = "backup".into();
    let routes = p
        .workflows
        .iter()
        .filter(|f| f.model_id == "h3")
        .cloned()
        .map(|mut f| {
            f.model_id = "backup".into();
            f.variant_id = format!("backup-{}", f.variant_id);
            f
        })
        .collect::<Vec<_>>();
    p.workflows.extend(routes);
    p.models.iter_mut().find(|m| m.id == "h3").unwrap().enabled = false;
    p.sync_capabilities_from_models();
    rt.state.session.services = fixtures::catalogue(p);
    update(&mut rt);
    assert!(resolve_selection(&rt.state).is_none());
    assert_eq!(
        rt.state.gen_ui.creation.selected_model_id.as_deref(),
        Some("h3")
    );
    input(&mut rt, "不应发送");
    rt.state.begin_creation_review();
    assert!(!rt.state.gen_ui.creation.confirm_open);
    assert!(rt.state.gen_ui.creation.active_job.is_none());
    click(&mut rt, "create-settings-btn");
    let editor = rt.state.gen_ui.editor.as_ref().unwrap();
    assert_eq!(editor.profile.id, "flow-local");
    assert_eq!(editor.model_modal.as_ref().unwrap().id_edit.text, "h3");
}
