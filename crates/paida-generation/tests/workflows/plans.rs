use super::fixtures::*;
use paida_generation::*;
use serde_json::json;

fn pre(p: &Profile, n: usize, e: &RequestExtras) -> Result<Option<WorkflowPlan>> {
    resolve_plan(p, Capability::ReferenceToVideo, n, None, None, e)
}

#[test]
fn old_reference_workflow_titles_are_only_normalized_for_display() {
    let mut old = multi();
    old.label = "多图参考视频".into();
    let saved = serde_json::to_vec(&old).unwrap();
    let fingerprint = old.fingerprint();
    let preset: WorkflowPreset = serde_json::from_slice(&saved).unwrap();
    assert_eq!(preset.display_label(), "全能参考");
    assert_eq!(preset.summary(), "全能参考 · v1 · 已启用");
    assert_eq!(serde_json::to_vec(&preset).unwrap(), saved);
    let p = profile(preset);
    let plan = pre(&p, 1, &RequestExtras::default()).unwrap().unwrap();
    assert_eq!(plan.fingerprint, fingerprint);
    assert_eq!(
        plan.label, old.label,
        "serialized approval must remain stable"
    );
    assert_eq!(WorkflowPreset::new("h3", old.capability).label, "全能参考");

    old.label.push_str(" · 试验组");
    assert_eq!(old.display_label(), old.label);
    let mut custom = anchors();
    custom.label = "多图参考视频".into();
    assert_eq!(custom.display_label(), custom.label);
}

#[test]
fn one_connection_routes_models_modes_and_explicit_revisions() {
    let mut p = profile(multi());
    p.models[0].capabilities.push(Capability::FirstLastFrame);
    p.workflows.push(anchors());
    let mut image = profile(single());
    p.models.append(&mut image.models);
    p.workflows.append(&mut image.workflows);
    p.sync_capabilities_from_models();
    let mut next = p.workflows[0].next_version();
    p.workflows[0].default = false;
    next.parameters
        .iter_mut()
        .find(|v| v.key == "steps")
        .unwrap()
        .default = json!(12);
    p.workflows.push(next);
    validate_profile(&p).unwrap();
    let plan = pre(&p, 1, &RequestExtras::default()).unwrap().unwrap();
    assert_eq!(plan.selection.version, 2);
    assert!(!plan.values.contains_key("steps"));
    assert_eq!(plan.fingerprint, p.workflows.last().unwrap().fingerprint());
    let mut extras = RequestExtras {
        flow: Some(p.workflows[0].selection()),
        ..Default::default()
    };
    let older = pre(&p, 1, &extras).unwrap().unwrap();
    assert_eq!(older.selection.version, 1);
    assert!(!older.values.contains_key("steps"));
    assert_eq!(
        older.fingerprint,
        p.workflows.first().unwrap().fingerprint()
    );
    assert_ne!(plan.fingerprint, older.fingerprint);
    assert!(resolve_plan(&p, Capability::FirstLastFrame, 2, None, None, &extras).is_err());
    assert!(resolve_plan(&p, Capability::Image, 0, None, None, &extras).is_err());
    extras.flow = None;
    let image = resolve_plan(&p, Capability::Image, 0, None, None, &extras)
        .unwrap()
        .unwrap();
    assert_eq!(image.model_id, "z-image");
    let tail = resolve_plan(&p, Capability::FirstLastFrame, 2, None, None, &extras)
        .unwrap()
        .unwrap();
    assert_eq!(tail.selection.variant_id, "anchors");
    assert_ne!(tail.selection, plan.selection);
    p.workflows[0].enabled = false;
    extras.flow = Some(p.workflows[0].selection());
    assert!(pre(&p, 1, &extras).is_err());
    extras.flow = Some(WorkflowSelection {
        version: 1,
        ..Default::default()
    });
    assert!(pre(&p, 1, &extras).is_err());
}

#[test]
fn ambiguous_defaults_disabled_drafts_and_mismatched_models_fail_closed() {
    let mut p = profile(multi());
    let mut duplicate = p.workflows[0].clone();
    duplicate.enabled = false;
    p.workflows.push(duplicate);
    assert!(validate_profile(&p).is_err());
    p.workflows[1].variant_id = "other".into();
    p.workflows[1].enabled = true;
    assert!(validate_profile(&p).is_err());
    for wf in &mut p.workflows {
        wf.default = false;
    }
    validate_profile(&p).unwrap();
    assert!(pre(&p, 1, &RequestExtras::default()).is_err());
    p.workflows[0].default = true;
    assert_eq!(
        pre(&p, 1, &RequestExtras::default())
            .unwrap()
            .unwrap()
            .selection
            .variant_id,
        "dual"
    );
    let legacy = single().workflow;
    p.workflow = legacy;
    for wf in &mut p.workflows {
        wf.enabled = false;
        wf.default = false;
    }
    validate_profile(&p).unwrap();
    assert!(!p.supports(Capability::ReferenceToVideo));
    assert!(p.effective_models().is_empty());
    assert!(p.summary().get("workflows").is_none());
    assert!(p.summary()["models"].as_array().unwrap().is_empty());
    assert!(pre(&p, 1, &RequestExtras::default()).is_err());
    p.workflows[1].model_id = "missing".into();
    assert!(validate_profile(&p).is_err());
    p.driver = Driver::Tela;
    assert!(validate_profile(&p).is_err());
}

#[test]
fn old_untouched_workflows_only_apply_to_unmapped_models() {
    let mut p = profile(multi());
    p.workflow = single().workflow;
    p.workflow.as_mut().unwrap().bindings.remove("steps");
    p.models
        .push(ModelEntry::new("other".into(), ModelModality::Image));
    p.sync_capabilities_from_models();
    validate_profile(&p).unwrap();
    let args = RequestExtras {
        model_override: Some("other".into()),
        ..Default::default()
    };
    assert_eq!(
        resolve_plan(&p, Capability::Image, 0, None, None, &args).unwrap(),
        None
    );
    validate_inputs_with(&p, Capability::Image, "still", 0, None, None, Some(&args)).unwrap();
    let invalid = RequestExtras {
        flow: Some(p.workflows[0].selection()),
        ..args
    };
    assert!(resolve_plan(&p, Capability::Image, 0, None, None, &invalid).is_err());
    let legacy = Profile::new(Driver::Tela, "no-extras".into());
    let extra = RequestExtras {
        videos: vec![vec![]],
        ..Default::default()
    };
    assert!(
        validate_inputs_with(
            &legacy,
            Capability::Image,
            "still",
            0,
            None,
            None,
            Some(&extra)
        )
        .is_err()
    );
}

#[test]
fn no_caller_can_override_internal_controls_even_if_marked_common_in_an_old_profile() {
    let p = profile(multi());
    let mut selection = p.workflows[0].selection();
    for (key, value) in [
        ("strength", json!(0.45)),
        ("strength", json!(2.0)),
        ("strength", json!(-1)),
        ("strength", json!("0.2")),
        ("quality", json!("no")),
        ("quality", json!({"graph":[]})),
        ("quality", json!([1])),
        ("steps", json!(9)),
        ("seed", json!(1)),
        ("seconds", json!(10)),
        ("width", json!(512)),
        ("prompt", json!("overwrite")),
        ("api_key", json!("value")),
        ("8.seed", json!(1)),
    ] {
        selection.overrides.clear();
        selection.overrides.insert(key.into(), value);
        let e = RequestExtras {
            flow: Some(selection.clone()),
            ..Default::default()
        };
        assert!(pre(&p, 1, &e).is_err(), "accepted {key}");
    }
    selection.overrides.clear();
    selection.overrides.insert("strength".into(), json!(0.8));
    selection.overrides.insert("quality".into(), json!("full"));
    let e = RequestExtras {
        flow: Some(selection.clone()),
        ..Default::default()
    };
    assert!(pre(&p, 2, &e).is_err());
    let plan = pre(&p, 2, &RequestExtras::default()).unwrap().unwrap();
    assert!(plan.selection.overrides.is_empty());
    assert!(plan.values.is_empty());
    assert!(!plan.defaults.contains_key("quality"));
    assert!(!plan.labels.contains_key("strength"));
    assert_eq!(plan.seed, None);
    assert_eq!(plan.resolve_seed(Some(42)).unwrap(), Some(42));
}

#[test]
fn fixed_controls_do_not_ignore_conflicting_requested_values() {
    let mut preset = multi();
    for field in &mut preset.parameters {
        if field.key == "seconds" || field.key == "resolution" {
            field.placement = Placement::Fixed;
        }
        if field.key == "seed" {
            field.placement = Placement::Fixed;
            field.default = json!(123);
        }
    }
    let p = profile(preset);
    let mut e = RequestExtras::default();
    let plan = pre(&p, 1, &e).unwrap().unwrap();
    assert_eq!(plan.resolve_seed(None).unwrap(), Some(123));
    assert!(plan.resolve_seed(Some(12)).is_err());
    assert!(resolve_plan(&p, Capability::ReferenceToVideo, 1, None, Some(10), &e).is_err());
    e.resolution = Some("480P".into());
    assert!(pre(&p, 1, &e).is_err());
    e.resolution = None;
    e.generate_audio = Some(false);
    assert!(pre(&p, 1, &e).is_err());
    e.generate_audio = Some(true);
    assert_eq!(pre(&p, 1, &e).unwrap().unwrap().generate_audio, Some(true));
}

#[test]
fn timing_alignment_and_dimensions_follow_current_workflow_only() {
    let mut p = profile(multi());
    p.seconds = Some(20);
    p.size = Some(Dimensions {
        width: 2048,
        height: 1024,
    });
    p.options.insert("frames".into(), json!(900));
    let e = RequestExtras {
        aspect_ratio: Some("9:16".into()),
        ..Default::default()
    };
    for (seconds, frames) in [(5, 124), (8, 192), (10, 243), (14, 345)] {
        let plan = resolve_plan(&p, Capability::ReferenceToVideo, 1, None, Some(seconds), &e)
            .unwrap()
            .unwrap();
        assert_eq!(plan.frames, Some(frames));
        assert_eq!(plan.fps, Some(24));
        assert_eq!(
            plan.dimensions,
            Some(Dimensions {
                width: 736,
                height: 1280
            })
        );
        assert_eq!(plan.seconds, Some(seconds));
        assert_eq!(plan.generate_audio, Some(true));
    }
    assert!(resolve_plan(&p, Capability::ReferenceToVideo, 1, p.size, None, &e).is_err());
    assert!(resolve_plan(&p, Capability::ReferenceToVideo, 1, None, Some(7), &e).is_err());
    let bad = RequestExtras {
        resolution: Some("480P".into()),
        ..e
    };
    assert!(pre(&p, 1, &bad).is_err());
    validate_inputs_with(
        &p,
        Capability::ReferenceToVideo,
        "test",
        1,
        None,
        Some(5),
        None,
    )
    .unwrap();
}

#[test]
fn reference_roles_cannot_be_dropped_or_implicitly_coerced() {
    let p = profile(multi());
    let mut extras = RequestExtras::default();
    assert!(pre(&p, 0, &extras).is_err());
    assert!(pre(&p, usize::MAX, &extras).is_err());
    assert!(pre(&p, 3, &extras).is_err());
    for n in 1..=2 {
        let plan = pre(&p, n, &extras).unwrap().unwrap();
        assert_eq!(plan.capability, Capability::ReferenceToVideo);
    }
    extras.videos = vec![vec![]];
    assert!(pre(&p, 0, &extras).is_ok());
    extras.videos.clear();
    extras.audios = vec![vec![]];
    assert!(pre(&p, 0, &extras).is_ok());
    extras.audios.push(vec![]);
    assert!(pre(&p, 1, &extras).is_err());
    extras.audios.clear();
    extras.last_frame = Some(vec![]);
    assert!(pre(&p, 1, &extras).is_err());
}

#[test]
fn real_first_last_mode_requires_verified_anchors_and_exactly_two_images() {
    let mut p = profile(anchors());
    let cap = Capability::FirstLastFrame;
    for n in [0, 1, 3] {
        assert!(validate_inputs(&p, cap, "test", n, None, None).is_err());
    }
    validate_inputs(&p, cap, "test", 2, None, None).unwrap();
    let e = RequestExtras {
        last_frame: Some(vec![]),
        ..Default::default()
    };
    validate_inputs_with(&p, cap, "test", 1, None, None, Some(&e)).unwrap();
    assert!(validate_inputs_with(&p, cap, "test", 2, None, None, Some(&e)).is_err());
    p.workflows[0]
        .workflow
        .as_mut()
        .unwrap()
        .bindings
        .remove("last_index");
    assert!(validate_profile(&p).unwrap_err().contains("尾帧"));
    node(&mut p.workflows[0], "5")["frame_idx"] = json!(-1);
    validate_profile(&p).unwrap();
    node(&mut p.workflows[0], "3")["frame_idx"] = json!(1);
    assert!(validate_profile(&p).is_err());
    p.workflows[0].slots[0].kind = SlotKind::Image;
    assert!(validate_profile(&p).is_err());
}

#[test]
fn validation_rejects_suspicious_bindings_dangling_links_and_bad_optional_inputs() {
    let inbound = [
        ("prompt", "6.prompt"),
        ("prompt", "1.unet_name"),
        ("seed", "102.noise_seed"),
        ("quality", "18.video"),
        ("quality", "6.width"),
        ("strength", "7.steps"),
        ("seed", "1.unet_name"),
        ("quality", "8.seed"),
    ];
    for (key, path) in inbound {
        let mut wf = multi();
        wf.workflow
            .as_mut()
            .unwrap()
            .bindings
            .insert(key.into(), vec![path.into()]);
        assert!(wf.validate().is_err(), "{key} points at {path}");
    }
    let mut wf = multi();
    wf.slots[0].optional_inputs = vec!["6.ref_images.ref_image_1".into()];
    assert!(wf.validate().is_err());
    let mut wf = multi();
    wf.slots[0].optional_inputs.clear();
    assert!(wf.validate().is_err());
    let mut wf = multi();
    node(&mut wf, "8")["hidden"] = json!(["404", 0]);
    assert!(wf.validate().is_err());
    node(&mut wf, "8")["hidden"] = json!(["99", 0]);
    assert!(wf.validate().is_err());
    let mut wf = multi();
    wf.parameters[0].default = json!(100);
    assert!(wf.validate().is_err());
    let mut wf = multi();
    wf.parameters[4].key = "secret".into();
    assert!(wf.validate().is_err());
}

#[test]
fn summary_and_idempotency_are_safe_and_sensitive_to_revision_or_media() {
    let wf = multi();
    let p = profile(wf.clone());
    let summary = p.summary();
    let text = summary.to_string();
    for private in [
        "special-v3",
        "safetensors",
        "class_type",
        "99",
        "6.ref_",
        "output_node",
        "target",
        "PrimitiveStringMultiline",
        "sample1",
        "ignored sample",
        "unused",
        "variant_id",
        "version",
        "workflows",
        "dual",
        "quality",
        "strength",
        "steps",
    ] {
        assert!(!text.contains(private), "{private}");
    }
    let summary = &summary["models"][0]["creation_specs"][0];
    assert_eq!(summary["slots"].as_array().unwrap().len(), 4);
    assert_eq!(summary["parameters"][0]["default"], 5);
    assert!(format!("{wf:?}").find("sample1").is_none());
    let plan = pre(&p, 1, &RequestExtras::default()).unwrap().unwrap();
    let key = |v: &[Vec<u8>], a: &[Vec<u8>]| workflow_idempotency_key("legacy", Some(&plan), v, a);
    assert_eq!(workflow_idempotency_key("legacy", None, &[], &[]), "legacy");
    assert_eq!(key(&[], &[]).len(), 64);
    assert_ne!(key(&[], &[]), key(&[vec![1]], &[]));
    assert_ne!(key(&[vec![1]], &[]), key(&[], &[vec![1]]));
    assert_ne!(key(&[vec![1], vec![2]], &[]), key(&[vec![2], vec![1]], &[]));
    let mut v2 = plan;
    v2.selection.version += 1;
    assert_ne!(
        workflow_idempotency_key("legacy", Some(&v2), &[], &[]),
        workflow_idempotency_key(
            "legacy",
            Some(&pre(&p, 1, &RequestExtras::default()).unwrap().unwrap()),
            &[],
            &[]
        )
    );
}

#[test]
fn selection_has_a_bounded_scalar_schema_and_does_not_expose_raw_values_in_debug() {
    for raw in [
        json!({"variant_id":"../local"}),
        json!({"variant_id":"sk-very-private"}),
        json!({"overrides":{"steps":{"graph":{}}}}),
        json!({"overrides":{"1.width":2048}}),
        json!({"overrides":{"weights":"sample.safetensors"}}),
        json!({"overrides":{"api_key":"unsafe"}}),
        json!({"overrides":{"quality":"https://example.invalid"}}),
        json!({"overrides":{"steps":[]}}),
        json!({"output_node":"99"}),
    ] {
        assert!(serde_json::from_value::<WorkflowSelection>(raw).is_err());
    }
    let selection: WorkflowSelection = serde_json::from_value(json!({
        "variant_id":"dual","version":1,"overrides":{"strength":0.4,"quality":"full"}
    }))
    .unwrap();
    assert!(!format!("{selection:?}").contains("full"));
    let schema = json!(schemars::schema_for!(WorkflowSelection));
    assert_eq!(schema["properties"]["overrides"]["maxProperties"], 64);
    let e = RequestExtras {
        flow: Some(selection),
        videos: vec![vec![174, 218]],
        ..Default::default()
    };
    assert!(!format!("{e:?}").contains("174"));
}

#[test]
fn review_reports_effective_changes_without_node_details() {
    let p = profile(multi());
    let e = RequestExtras {
        resolution: Some("480P".into()),
        ..Default::default()
    };
    let mut plan = resolve_plan(&p, Capability::ReferenceToVideo, 1, None, Some(8), &e)
        .unwrap()
        .unwrap();
    plan.seed = Some(123);
    let changes = plan.changes();
    assert_eq!(
        changes.iter().map(|c| c.key.as_str()).collect::<Vec<_>>(),
        ["resolution", "seconds", "seed"]
    );
    let duration = &changes[1];
    assert_eq!(duration.label, "时长");
    assert_eq!(duration.default, 5);
    assert_eq!(duration.actual, 8);
    let text = serde_json::to_string(&changes).unwrap();
    assert!(!text.contains("filename"));
    assert!(!text.contains("target"));
    assert!(!text.contains("safetensors"));
}

#[test]
fn controls_cannot_indirectly_write_paths_or_override_real_audio_wiring() {
    let mut p = multi();
    node(&mut p, "99")["filename_prefix"] = json!(["4", 0]);
    assert!(p.validate().is_err());
    let mut p = multi();
    node(&mut p, "99").as_object_mut().unwrap().remove("audio");
    assert!(p.validate().is_err());
    let mut p = multi();
    p.audio = AudioControl::Unsupported;
    assert!(p.validate().is_err());
    let mut p = multi();
    node(&mut p, "6")["ref_videos.ref_video_0"] = json!(["18", 2]);
    assert!(p.validate().is_err());
}

#[test]
fn generic_first_last_pair_requires_two_named_inputs_of_one_generator() {
    let mut wf = anchors();
    wf.workflow.as_mut().unwrap().bindings.remove("last_index");
    let graph = &mut wf.workflow.as_mut().unwrap().graph;
    graph["1"]["class_type"] = json!("TextInput");
    graph["5"] = json!({"class_type":"ImageConditioning","inputs":{
        "positive":["1",0],"image1":["4",0],"image2":["2",0]
    }});
    assert!(wf.validate().is_err());
    let args = node(&mut wf, "5").as_object_mut().unwrap();
    let first = args.remove("image1").unwrap();
    let last = args.remove("image2").unwrap();
    args.insert("first_frame".into(), first);
    args.insert("last_frame".into(), last);
    wf.validate().unwrap();
}

#[test]
fn toggle_uses_its_own_declared_boolean_instead_of_the_service_default() {
    let mut wf = multi();
    wf.audio = AudioControl::Toggle;
    wf.parameters.push(WorkflowParameter {
        key: "generate_audio".into(),
        label: "声音".into(),
        placement: Placement::Common,
        default: json!(false),
        ..Default::default()
    });
    node(&mut wf, "8")["with_audio"] = json!(false);
    wf.workflow
        .as_mut()
        .unwrap()
        .bindings
        .insert("generate_audio".into(), vec!["8.with_audio".into()]);
    let p = profile(wf);
    assert_eq!(p.models[0].audio_control, AudioControl::Unknown);
    assert_eq!(
        pre(&p, 1, &RequestExtras::default())
            .unwrap()
            .unwrap()
            .generate_audio,
        Some(false)
    );
    let e = RequestExtras {
        generate_audio: Some(true),
        ..Default::default()
    };
    assert_eq!(pre(&p, 1, &e).unwrap().unwrap().generate_audio, Some(true));
}

#[test]
fn old_reviews_load_without_display_metadata_and_reopened_values_are_bounded() {
    let p = profile(multi());
    let plan = pre(&p, 1, &RequestExtras::default()).unwrap().unwrap();
    let raw = json!(&plan);
    assert_eq!(
        serde_json::from_value::<WorkflowPlan>(raw.clone()).unwrap(),
        plan
    );
    let mut old = raw.clone();
    old.as_object_mut().unwrap().remove("labels");
    old.as_object_mut().unwrap().remove("defaults");
    let saved = serde_json::from_value::<WorkflowPlan>(old).unwrap();
    assert_eq!(saved.fingerprint, plan.fingerprint);
    assert_eq!(saved.selection, plan.selection);
    for (key, value) in [
        ("values", json!({"steps":{"graph":{"node":"x"}}})),
        ("defaults", json!({"style":"../secrets"})),
        ("labels", json!({"quality":"https://example.invalid"})),
    ] {
        let mut invalid = raw.clone();
        invalid[key] = value;
        assert!(serde_json::from_value::<WorkflowPlan>(invalid).is_err());
    }
}

#[test]
fn inactive_audio_and_writing_a_different_role_to_an_inline_placeholder_fail_closed() {
    let mut wf = multi();
    wf.audio = AudioControl::Unknown;
    let p = profile(wf);
    for on in [true, false] {
        let e = RequestExtras {
            generate_audio: Some(on),
            ..Default::default()
        };
        assert!(pre(&p, 1, &e).is_err());
    }
    let mut wf = multi();
    node(&mut wf, "8")["seed"] = json!("{{steps}}");
    assert!(wf.validate().is_err());
    let mut p = profile(multi());
    p.models[0].max_input_videos = Some(0);
    let e = RequestExtras {
        videos: vec![Vec::new()],
        ..Default::default()
    };
    assert!(pre(&p, 0, &e).is_err());
}

#[test]
fn direct_legacy_maps_and_inline_media_bindings_still_advertise_their_slots() {
    let wf = WorkflowPreset::import(
        json!({
            "1":{"class_type":"LoadImage","inputs":{"image":"{{image}}"}},
            "2":{"class_type":"Condition","inputs":{"image":["1",0],"prompt":"{{prompt}}"}},
            "3":{"class_type":"SaveImage","inputs":{"images":["2",0]}}
        }),
        "edit",
        Capability::Edit,
    )
    .unwrap();
    let mut wf = wf;
    wf.slots.clear();
    wf.enabled = true;
    assert_eq!(wf.slot_limit(SlotKind::Image), 1);
    let p = profile(wf);
    validate_profile(&p).unwrap();
    let summary = p.summary();
    assert_eq!(
        summary["models"][0]["creation_specs"][0]["slots"][0]["kind"],
        "image"
    );
    assert_eq!(
        summary["models"][0]["creation_specs"][0]["slot_limits"]["images"],
        1
    );
    validate_inputs(&p, Capability::Edit, "change", 1, None, None).unwrap();
}
