use super::fixtures::*;
use paida_generation::*;
use serde_json::json;

#[test]
fn editor_document_never_becomes_executable_or_leaks_example_data() {
    let canvas = json!({
        "nodes":[
            {"id":1,"type":"LoadImage","widgets_values":["private.jpg"]},
            {"id":2,"type":"SetNode","inputs":[{"name":"IMAGE","link":10}],"widgets_values":["actor-private"]},
            {"id":3,"type":"GetNode","widgets_values":["actor-private"]},
            {"id":4,"type":"MiniMaxH3ReferenceToVideo","inputs":[
                {"name":"ref_images.ref_image_0","link":11},{"name":"prompt","link":14}
            ]},
            {"id":5,"type":"SelfLiftAvatarH3Sampler","inputs":[{"name":"positive","link":12}]},
            {"id":6,"type":"VHS_VideoCombine","inputs":[{"name":"images","link":13}]},
            {"id":7,"type":"PrimitiveStringMultiline","widgets_values":["Sample prompt with /Users/my-private-data"]},
            {"id":8,"type":"RandomNoise","widgets_values":[1234]},
            {"id":9,"type":"MarkdownNote","widgets_values":["https://example.invalid/ignore"]},
        ],
        "links":[[10,1,0,2,0,"IMAGE"],[11,3,0,4,0,"IMAGE"],[12,4,0,5,0,"CONDITIONING"],
            [13,5,0,6,0,"IMAGE"],[14,7,0,4,1,"STRING"]],
        "groups":[{"title":"private title"}]
    });
    let mut p = WorkflowPreset::import(canvas, "h3", Capability::ReferenceToVideo).unwrap();
    assert!(!p.ready());
    p.validate().unwrap();
    assert!(!p.issues().is_empty());
    let a = p.analysis.as_ref().unwrap();
    assert_eq!((a.nodes, a.links, a.groups), (9, 5, 1));
    assert_eq!(a.output_node.as_deref(), Some("6"));
    assert_eq!(a.sources[0].target, "1.image");
    assert_eq!(a.sources[0].optional_inputs, ["4.ref_images.ref_image_0"]);
    assert!(a.hints.iter().any(|s| s.contains("7.value")));
    assert!(a.warnings.iter().any(|s| s.contains("全能参考节点")));
    assert!(!a.required_classes.contains(&"RandomNoise".into()));
    assert!(!a.required_classes.contains(&"GetNode".into()));
    let saved = serde_json::to_string(&p).unwrap();
    for private in [
        "private",
        "https:",
        "/Users/",
        "widgets_values",
        "Sample prompt",
    ] {
        assert!(!saved.contains(private));
    }
    p.enabled = true;
    assert!(p.validate().is_err());
    assert!(!p.ready());
}

#[test]
fn legacy_h3_notice_uses_the_current_mode_name_without_rewriting_saved_analysis() {
    let legacy = "这是 H3 参考图，没有首尾帧锚点。需另行配对首尾帧工作流。";
    let other = "参考图 1 尚未绑定。";
    let report = WorkflowAnalysis {
        warnings: vec![legacy.into(), other.into()],
        ..Default::default()
    };
    let notices: Vec<_> = report.display_warnings().collect();
    assert!(notices[0].contains("全能参考"));
    assert!(notices[0].contains("首尾帧"));
    assert_eq!(notices[1], other);
    assert_eq!(report.warnings[0], legacy);
}

#[test]
fn preannotated_recipe_preserves_version_but_requires_an_explicit_activation() {
    let raw = json!(multi().next_version());
    let p = WorkflowPreset::import(raw.clone(), "h3", Capability::Image).unwrap();
    assert_eq!(p.capability, Capability::ReferenceToVideo);
    assert_eq!(p.version, 2);
    assert!(!p.enabled && !p.default);
    assert!(p.issues().is_empty(), "{:?}", p.issues());
    assert!(
        !serde_json::to_string(&p)
            .unwrap()
            .contains("ignored sample")
    );
    assert!(!serde_json::to_string(&p).unwrap().contains("sample1.png"));
    assert!(WorkflowPreset::import(raw, "other", Capability::ReferenceToVideo).is_err());
}

#[test]
fn bare_graph_discovers_only_reachable_inputs_and_preserves_order_by_port() {
    let raw = multi().workflow.unwrap().graph;
    let p = WorkflowPreset::import(
        json!({"prompt":raw,"client_id":"never saved"}),
        "h3",
        Capability::ReferenceToVideo,
    )
    .unwrap();
    assert_eq!(p.slots, multi().slots);
    assert_eq!(p.fps, Some(24));
    assert_eq!(p.frames, Some(124));
    assert_eq!(p.durations, vec![5]);
    assert_eq!(p.audio, AudioControl::AlwaysOn);
    assert!(p.issues().is_empty(), "{:?}", p.issues());
    let wf = p.workflow.as_ref().unwrap();
    assert_eq!(wf.output_node.as_deref(), Some("99"));
    assert_eq!(wf.bindings["prompt"], ["4.value"]);
    assert_eq!(wf.bindings["seed"], ["8.seed"]);
    assert_eq!(wf.bindings["steps"], ["7.steps"]);
    validate_profile(&profile(single())).unwrap();
}

#[test]
fn imported_image_placeholders_are_ordered_and_paths_cannot_escape() {
    let mut graph = json!({
        "30":{"class_type":"LoadImage","inputs":{"image":"{{image_0}}"}},
        "4":{"class_type":"LoadImage","inputs":{"image":"{{image_1}}"}},
        "2":{"class_type":"TextEncodeQwenImageEditPlus","inputs":{"prompt":"{{prompt}}","image1":["30",0],"image2":["4",0]}},
        "6":{"class_type":"SaveImage","inputs":{"images":["2",0]}}
    });
    let p = WorkflowPreset::import(
        json!({"graph":graph,"output_node":"6"}),
        "edit",
        Capability::Edit,
    )
    .unwrap();
    assert_eq!(p.slots[0].target, "30.image");
    assert_eq!(p.slots[1].target, "4.image");
    assert!(p.issues().is_empty());
    graph["2"]["inputs"]["url"] = json!("https://example.invalid");
    assert!(WorkflowPreset::import(graph, "edit", Capability::Edit).is_err());
}

#[test]
fn multiple_saves_need_review_and_disconnected_required_classes_are_ignored() {
    let mut graph = multi().workflow.unwrap().graph;
    graph["100"] = json!({"class_type":"SaveVideo","inputs":{"video":["8",0]}});
    let mut p = WorkflowPreset::import(graph, "h3", Capability::ReferenceToVideo).unwrap();
    assert!(!p.issues().is_empty());
    assert!(p.workflow.as_ref().unwrap().output_node.is_none());
    p.enabled = true;
    assert!(p.validate().is_err());
    let p = multi();
    let mut catalogue = serde_json::Map::new();
    for n in p
        .workflow
        .as_ref()
        .unwrap()
        .graph
        .as_object()
        .unwrap()
        .values()
    {
        let class = n["class_type"].as_str().unwrap();
        if !matches!(class, "RandomNoise" | "PreviewImage") {
            catalogue.insert(class.into(), json!({"input":{"required":{}}}));
        }
    }
    let mut info = serde_json::Value::Object(catalogue);
    info["UNETLoader"]["input"]["required"]["unet_name"] = json!([["wrong.safetensors"]]);
    let issues = flow::check_dependency_catalogue(&p, &info).unwrap();
    assert_eq!(issues.len(), 1);
    assert!(issues[0].contains("unet_name"));
    assert!(!issues[0].contains("safetensors"));
    info["UNETLoader"]["input"]["required"]["unet_name"] =
        json!(["COMBO",{"options":["special-v3.safetensors"]}]);
    assert!(
        flow::check_dependency_catalogue(&p, &info)
            .unwrap()
            .is_empty()
    );
    info.as_object_mut().unwrap().remove("VHS_LoadVideo");
    let issues = flow::check_dependency_catalogue(&p, &info).unwrap();
    assert!(issues[0].contains("VHS_LoadVideo"));
}
