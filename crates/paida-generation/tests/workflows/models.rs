//! Public creation sees a product model. Only device settings carry
//! execution graphs, version selection and internal parameter defaults.
use super::fixtures::*;
use paida_generation::*;
use serde_json::json;

fn editing(n: usize, preferred: bool) -> WorkflowPreset {
    let mut g = json!({
        "1":{"class_type":"TextEncodeQwenImageEditPlus","inputs":{"prompt":"example"}},
        "2":{"class_type":"KSampler","inputs":{"positive":["1",0],"seed":7,"steps":12}},
        "3":{"class_type":"SaveImage","inputs":{"images":["2",0]}},
        "4":{"class_type":"LoadImage","inputs":{"image":"{{image_0}}"}}
    });
    g["1"]["inputs"]["image1"] = json!(["4", 0]);
    if n == 2 {
        g["5"] = json!({"class_type":"LoadImage","inputs":{"image":"{{image_1}}"}});
        g["1"]["inputs"]["image2"] = json!(["5", 0]);
    }
    let mut wf = WorkflowPreset::import(g, "qwen", Capability::Edit).unwrap();
    wf.variant_id = format!("internal-{n}");
    wf.label = format!("内部处理 {n}");
    wf.dimensions = Some(Dimensions {
        width: 512 * n as u32,
        height: 512,
    });
    wf.enabled = true;
    wf.default = preferred;
    wf
}

fn choose(p: &Profile, n: usize) -> Result<WorkflowPlan> {
    let extras = RequestExtras {
        model_override: Some("qwen".into()),
        ..Default::default()
    };
    resolve_plan(p, Capability::Edit, n, None, None, &extras)?
        .ok_or_else(|| "unexpected legacy route".into())
}

#[test]
fn a_preferred_single_image_route_cannot_consume_or_drop_the_second_reference() {
    let mut p = profile(editing(1, true));
    p.workflows.push(editing(2, false));
    validate_profile(&p).unwrap();
    assert!(p.has_model_routes("qwen"));
    assert!(p.supports_model_route("qwen", Capability::Edit));
    assert!(!p.supports_model_route("qwen", Capability::Image));
    assert_eq!(
        p.model_slot_limit("qwen", Capability::Edit, SlotKind::Image),
        2
    );
    for images in [1, 2] {
        let spec = p
            .creation_spec("qwen", Capability::Edit, images)
            .unwrap()
            .unwrap();
        assert_eq!(spec.slot_limit(SlotKind::Image), images);
        assert_eq!(spec.slot_min(SlotKind::Image), images);
        assert_eq!(spec.dimensions.unwrap().width, 512 * images as u32);
        let plan = choose(&p, images).unwrap();
        assert_eq!(plan.selection.variant_id, format!("internal-{images}"));
        assert_eq!(spec.dimensions, plan.dimensions);
    }
    assert!(choose(&p, 0).is_err());
    assert!(choose(&p, 3).is_err());
    assert!(p.creation_spec("qwen", Capability::Edit, 3).is_err());
    assert!(p.model_route_issues("qwen").is_empty());
    p.workflows[0].default = false;
    assert_eq!(
        p.creation_spec("qwen", Capability::Edit, 0)
            .unwrap()
            .unwrap()
            .slot_limit(SlotKind::Image),
        1
    );
    assert!(p.model_route_issues("qwen").is_empty());
    assert!(choose(&p, 2).is_ok());
    assert!(choose(&p, 1).is_ok());
}

#[test]
fn overlapping_routes_require_a_matching_preference_in_settings_only() {
    let mut p = profile(editing(1, true));
    let mut second = editing(2, false);
    let mut other = second.clone();
    other.variant_id = "other".into();
    p.workflows.extend([second.clone(), other]);
    validate_profile(&p).unwrap();
    assert!(choose(&p, 1).is_ok());
    assert!(choose(&p, 2).unwrap_err().contains("模型设置"));
    let issues = p.model_route_issues("qwen");
    assert_eq!(issues.len(), 1);
    assert!(issues[0].contains("2 张图片"));
    p.workflows[0].default = false;
    p.workflows[1].default = true;
    assert!(p.model_route_issues("qwen").is_empty());
    assert_eq!(choose(&p, 2).unwrap().selection, second.selection());
    second.enabled = false;
    p.workflows[1] = second;
    assert_eq!(choose(&p, 2).unwrap().selection.variant_id, "other");
}

#[test]
fn counts_match_video_and_sound_independently_including_zero_images() {
    let mut pictures = multi();
    pictures.variant_id = "stills".into();
    pictures.slots.truncate(2);
    for field in ["ref_videos.ref_video_0", "ref_audios.ref_audio_0"] {
        node(&mut pictures, "6")
            .as_object_mut()
            .unwrap()
            .remove(field);
    }
    let mut refs = multi();
    refs.default = false;
    let mut p = profile(pictures);
    p.workflows.push(refs);
    validate_profile(&p).unwrap();
    let cap = Capability::ReferenceToVideo;
    assert_eq!(p.model_slot_limit("h3", cap, SlotKind::Video), 1);
    assert_eq!(p.model_slot_limit("h3", cap, SlotKind::Audio), 1);
    for (n, v, a, expected) in [
        (1, 0, 0, "stills"),
        (0, 1, 0, "dual"),
        (0, 0, 1, "dual"),
        (1, 1, 1, "dual"),
    ] {
        let spec = p
            .creation_spec_for_inputs("h3", cap, n, v, a)
            .unwrap()
            .unwrap();
        assert_eq!(
            spec.slot_limit(SlotKind::Video),
            usize::from(expected == "dual")
        );
        let e = RequestExtras {
            videos: vec![vec![]; v],
            audios: vec![vec![]; a],
            ..Default::default()
        };
        let plan = resolve_plan(&p, cap, n, None, None, &e).unwrap().unwrap();
        assert_eq!(plan.selection.variant_id, expected);
    }
    assert!(p.creation_spec_for_inputs("h3", cap, 0, 2, 0).is_err());
    assert!(p.model_route_issues("h3").is_empty());
}

#[test]
fn no_automatic_fallback_to_an_older_revision_with_other_slots() {
    let mut p = profile(editing(2, true));
    let mut reduced = editing(1, true);
    reduced.variant_id = p.workflows[0].variant_id.clone();
    reduced.version = 2;
    p.workflows[0].default = false;
    p.workflows.push(reduced);
    validate_profile(&p).unwrap();
    assert!(choose(&p, 2).is_err());
    assert_eq!(
        p.model_slot_limit("qwen", Capability::Edit, SlotKind::Image),
        1
    );
    assert_eq!(
        p.summary()["models"][0]["creation_specs"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let old = RequestExtras {
        flow: Some(p.workflows[0].selection()),
        ..Default::default()
    };
    assert_eq!(
        resolve_plan(&p, Capability::Edit, 2, None, None, &old)
            .unwrap()
            .unwrap()
            .selection
            .version,
        1
    );
    let incomplete = RequestExtras {
        flow: Some(WorkflowSelection {
            variant_id: p.workflows[0].variant_id.clone(),
            ..Default::default()
        }),
        ..Default::default()
    };
    assert!(resolve_plan(&p, Capability::Edit, 2, None, None, &incomplete).is_err());
}

#[test]
fn public_controls_share_defaults_without_revealing_private_recipe_fields() {
    let mut wf = multi();
    for f in &mut wf.formats {
        f.ratio_label = Some("hidden selector".into());
        f.megapixels = Some(1.);
    }
    let p = profile(wf);
    let s = p
        .creation_spec("h3", Capability::ReferenceToVideo, 1)
        .unwrap()
        .unwrap();
    let plan = resolve_plan(
        &p,
        Capability::ReferenceToVideo,
        1,
        None,
        None,
        &RequestExtras::default(),
    )
    .unwrap()
    .unwrap();
    assert_eq!(s.seconds_default(), plan.seconds);
    assert_eq!(
        s.choose_format(None, None).map(WorkflowFormat::dimensions),
        plan.dimensions
    );
    assert_eq!(s.choose_format(Some("9:16"), None).unwrap().height, 1280);
    assert!(s.choose_format(Some("9:16"), Some("480P")).is_none());
    assert!(s.seed_bound);
    assert!(s.parameters.iter().all(WorkflowParameter::standard));
    assert!(s.parameter("seed").is_some());
    assert!(s.parameter("steps").is_none());
    for serial in [json!(s), p.summary(), json!(&p.models[0])] {
        let text = serial.to_string();
        for private in [
            "hidden selector",
            "megapixels",
            "ratio_label",
            "dual",
            "workflow",
            "variant_id",
            "version",
            "strength",
            "steps",
            "quality",
            "filename",
            "LoadImage",
            "_meta",
            "graph",
            "8.seed",
        ] {
            assert!(!text.contains(private), "leaked {private} in {text}");
        }
    }
}

#[test]
fn device_serialization_keeps_model_ownership_and_never_adds_graphs_to_model_entry() {
    let mut p = profile(editing(1, true));
    let mut video = profile(multi());
    p.models.append(&mut video.models);
    p.workflows.append(&mut video.workflows);
    p.workflows.push(editing(2, false));
    p.sync_capabilities_from_models();
    validate_profile(&p).unwrap();
    let raw = json!(&p);
    assert!(raw.get("workflows").is_none());
    assert_eq!(raw["models"][0]["workflows"].as_array().unwrap().len(), 2);
    assert_eq!(raw["models"][1]["workflows"][0]["model_id"], "h3");
    assert_eq!(
        raw["models"][1]["workflows"][0]["workflow"]["output_node"],
        "99"
    );
    assert!(raw["models"][1]["workflows"][0]["parameters"].is_array());
    assert!(serde_json::from_value::<ModelEntry>(raw["models"][0].clone()).is_err());
    let loaded: Profile = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(loaded.workflows.len(), 3);
    assert_eq!(json!(&loaded), raw);
    assert_eq!(
        choose(&loaded, 2).unwrap().selection.variant_id,
        "internal-2"
    );
    assert_eq!(loaded.models, p.models);
    assert_eq!(loaded.summary(), p.summary());
    let mut inferred = raw;
    inferred["models"][1]["workflows"][0]
        .as_object_mut()
        .unwrap()
        .remove("model_id");
    let restored: Profile = serde_json::from_value(inferred).unwrap();
    assert_eq!(
        restored
            .workflows
            .iter()
            .find(|wf| wf.variant_id == "dual")
            .unwrap()
            .model_id,
        "h3"
    );
}

#[test]
fn migration_reads_earlier_tables_but_rejects_ambiguity_and_dangling_owners() {
    let p = profile(multi());
    let nested = json!(&p);
    let mut old = nested.clone();
    old["models"][0]
        .as_object_mut()
        .unwrap()
        .remove("workflows");
    old["workflows"] = json!(&p.workflows);
    let up: Profile = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(up.workflows, p.workflows);
    assert_eq!(json!(&up), nested);
    old["models"][0]["workflows"] = nested["models"][0]["workflows"].clone();
    assert!(serde_json::from_value::<Profile>(old).is_err());
    for owner in ["", "wrong"] {
        let mut bad = nested.clone();
        bad["models"][0]["workflows"][0]["model_id"] = json!(owner);
        assert!(serde_json::from_value::<Profile>(bad).is_err());
    }
    let mut duplicate = nested.clone();
    let row = duplicate["models"][0]["workflows"][0].clone();
    duplicate["models"][0]["workflows"]
        .as_array_mut()
        .unwrap()
        .push(row);
    assert!(serde_json::from_value::<Profile>(duplicate).is_err());
    let mut hidden = nested.clone();
    hidden["models"][0]["unknown_option"] = json!(true);
    assert!(serde_json::from_value::<Profile>(hidden).is_err());
    let mut wrong = p;
    wrong.workflows[0].model_id = "absent".into();
    assert!(serde_json::to_value(wrong).is_err());
}

#[test]
fn upgrade_single_model_without_explicit_models_and_preserve_plain_legacy_shapes() {
    let mut p = profile(multi());
    p.models.clear();
    p.model = "h3".into();
    validate_profile(&p).unwrap();
    let saved = json!(&p);
    assert_eq!(saved["models"][0]["id"], "h3");
    assert!(saved.get("workflows").is_none());
    let loaded: Profile = serde_json::from_value(saved).unwrap();
    validate_profile(&loaded).unwrap();
    assert_eq!(loaded.workflows, p.workflows);
    let mut old = Profile::new(Driver::Comfyui, "legacy".into());
    old.name = "shared".into();
    old.workflow = Some(
        Workflow::import(
            json!({"1":{"class_type":"CLIPTextEncode","inputs":{"text":"{{prompt}}"}}}),
        )
        .unwrap(),
    );
    let raw = json!(&old);
    assert!(raw.get("models").is_none() && raw.get("workflows").is_none());
    assert!(raw.get("workflow").is_some());
    let legacy: Profile = serde_json::from_value(raw).unwrap();
    validate_profile(&legacy).unwrap();
    assert!(legacy.supports(Capability::Image));
}

#[test]
fn unconfigured_connections_can_be_saved_without_becoming_a_model() {
    let mut p = Profile::new(Driver::Comfyui, "worker".into());
    p.name = "External service".into();
    for capabilities in [vec![], vec![Capability::Image]] {
        p.capabilities = capabilities;
        validate_profile(&p).unwrap();
        assert!(p.effective_models().is_empty());
        assert!(!p.supports(Capability::Image));
        assert!(p.select_model(Capability::Image, None).is_err());
        assert!(p.summary()["capabilities"].as_array().unwrap().is_empty());
        assert!(validate_inputs(&p, Capability::Image, "run", 0, None, None).is_err());
    }
    p.base_url = "http://bad:pass@host".into();
    assert!(validate_profile(&p).is_err());
}

#[test]
fn settings_can_edit_safe_scalar_inputs_but_not_model_files_graph_links_or_paths() {
    let wf = multi();
    let graph = &wf.workflow.as_ref().unwrap().graph;
    assert!(flow::editable_scalar_target(graph, "8.strength"));
    assert!(flow::editable_scalar_target(graph, "7.steps"));
    for path in [
        "90.image",
        "18.video",
        "6.prompt",
        "6.width",
        "1.unet_name",
        "8.seed",
        "99.frame_rate",
        "8.nonexistent",
    ] {
        assert!(!flow::editable_scalar_target(graph, path), "allowed {path}");
    }
    assert!(flow::protected_input("upscaler_model"));
    assert!(flow::protected_input("filename_prefix"));
    assert!(!flow::protected_input("strength_model"));
}

#[test]
fn saved_private_parameters_change_the_digest_without_appearing_in_the_model_catalogue() {
    let mut p = profile(multi());
    let cap = Capability::ReferenceToVideo;
    let before = resolve_plan(&p, cap, 1, None, None, &RequestExtras::default())
        .unwrap()
        .unwrap();
    let public = p.summary();
    p.workflows[0]
        .parameters
        .iter_mut()
        .find(|v| v.key == "strength")
        .unwrap()
        .default = json!(0.8);
    let mut edited: Profile = serde_json::from_value(json!(&p)).unwrap();
    let after = resolve_plan(&edited, cap, 1, None, None, &RequestExtras::default())
        .unwrap()
        .unwrap();
    assert_ne!(before.fingerprint, after.fingerprint);
    assert_eq!(public, edited.summary());
    assert!(after.values.is_empty());
    assert_eq!(before.defaults, after.defaults);
    assert_eq!(before.dimensions, after.dimensions);
    edited.model = "h3".into();
    edited.workflows[0].enabled = false;
    assert_eq!(edited.summary()["model"], "");
    assert!(edited.summary()["models"].as_array().unwrap().is_empty());
}

#[test]
fn fixed_standard_controls_remove_unavailable_rows_and_durations() {
    let mut wf = multi();
    for field in &mut wf.parameters {
        if matches!(field.key.as_str(), "resolution" | "seconds") {
            field.placement = Placement::Fixed;
        }
    }
    let p = profile(wf);
    let s = p
        .creation_spec("h3", Capability::ReferenceToVideo, 1)
        .unwrap()
        .unwrap();
    assert_eq!(s.durations, vec![5]);
    assert_eq!(s.formats.len(), 2);
    assert!(s.formats.iter().all(|f| f.resolution == "720P"));
    assert!(s.choose_format(None, Some("480P")).is_none());
    assert_eq!(s.seconds_default(), Some(5));
}

#[test]
fn only_reachable_routes_are_advertised_to_creators() {
    let mut p = profile(editing(1, true));
    let mut shadow = editing(1, false);
    shadow.variant_id = "other".into();
    shadow.dimensions = Some(Dimensions {
        width: 992,
        height: 544,
    });
    p.workflows.push(shadow);
    let public = p.summary();
    assert_eq!(
        public["models"][0]["creation_specs"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        public["models"][0]["creation_specs"][0]["dimensions"]["width"],
        512
    );
    let mut replacement = single();
    replacement.version = 2;
    replacement.model_id = "qwen".into();
    replacement.variant_id = "internal-1".into();
    p.workflows.truncate(1);
    p.workflows.push(replacement);
    p.models[0].capabilities.push(Capability::Image);
    p.sync_capabilities_from_models();
    validate_profile(&p).unwrap();
    assert!(!p.supports_model_route("qwen", Capability::Edit));
    assert!(p.supports_model_route("qwen", Capability::Image));
    assert!(choose(&p, 1).is_err());
}

#[test]
fn a_unique_latent_size_is_editable_at_the_model_instead_of_the_shot() {
    let mut wf=WorkflowPreset::import(json!({
        "1":{"class_type":"CLIPTextEncode","inputs":{"text":"scene"}},
        "2":{"class_type":"EmptyLatentImage","inputs":{"width":768,"height":512}},
        "3":{"class_type":"KSampler","inputs":{"positive":["1",0],"latent_image":["2",0],"seed":2}},
        "4":{"class_type":"SaveImage","inputs":{"images":["3",0]}}
    }),"still",Capability::Image).unwrap();
    let bindings = &wf.workflow.as_ref().unwrap().bindings;
    assert_eq!(bindings["width"], ["2.width"]);
    assert_eq!(bindings["height"], ["2.height"]);
    wf.dimensions = Some(Dimensions {
        width: 1024,
        height: 640,
    });
    wf.enabled = true;
    let p = profile(wf);
    validate_profile(&p).unwrap();
    assert!(
        resolve_plan(
            &p,
            Capability::Image,
            0,
            Some(Dimensions {
                width: 768,
                height: 512
            }),
            None,
            &RequestExtras::default()
        )
        .is_err()
    );
    let actual = resolve_plan(
        &p,
        Capability::Image,
        0,
        None,
        None,
        &RequestExtras::default(),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        actual.dimensions,
        Some(Dimensions {
            width: 1024,
            height: 640
        })
    );
}

#[test]
fn an_input_ceiling_cannot_turn_a_required_pair_into_a_single_image_mode() {
    let mut p = profile(anchors());
    p.max_references = Some(1);
    let cap = Capability::FirstLastFrame;
    assert!(p.has_model_routes("h3"));
    assert!(!p.supports_model_route("h3", cap));
    assert!(!p.supports(cap));
    assert_eq!(p.model_slot_limit("h3", cap, SlotKind::Last), 0);
    assert!(p.creation_spec("h3", cap, 2).is_err());
    assert!(p.summary()["models"].as_array().unwrap().is_empty());
}

#[test]
fn model_settings_cannot_alias_standard_controls_with_private_parameter_names() {
    for field in [
        "width",
        "height",
        "frame_rate",
        "frame_idx",
        "seconds",
        "seed",
        "length",
        "multiple",
    ] {
        let mut wf = single();
        let input = wf.workflow.as_mut().unwrap();
        input.bindings.remove("seed");
        wf.parameters.retain(|p| p.key != "seed");
        input.graph["2"]["inputs"][field] = json!(7);
        input
            .bindings
            .insert("extra".into(), vec![format!("2.{field}")]);
        wf.parameters.push(WorkflowParameter {
            key: "extra".into(),
            label: "内部数值".into(),
            default: json!(9),
            ..Default::default()
        });
        assert!(wf.validate().is_err(), "accepted {field}");
    }
    let mut wf = multi();
    let raw = wf.workflow.as_mut().unwrap();
    raw.graph["22"] = json!({"class_type":"PrimitiveInt","inputs":{"value":24}});
    raw.graph["99"]["inputs"]["frame_rate"] = json!(["22", 0]);
    assert!(!flow::editable_scalar_target(&raw.graph, "22.value"));
    raw.bindings.insert("extra".into(), vec!["22.value".into()]);
    wf.parameters.push(WorkflowParameter {
        key: "extra".into(),
        label: "额外数值".into(),
        default: json!(30),
        ..Default::default()
    });
    assert!(wf.validate().is_err());
}
