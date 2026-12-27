use super::fixtures::*;
use paida_generation::*;
use serde_json::json;

fn dynamic() -> WorkflowPreset {
    let mut p = multi();
    p.formats.retain(|r| r.ratio == "16:9");
    for row in &mut p.formats {
        row.megapixels = Some(if row.resolution == "720P" { 0.9 } else { 0.4 });
        row.ratio_label = Some("16:9 (Widescreen)".into());
    }
    let wf = p.workflow.as_mut().unwrap();
    wf.graph["20"] = json!({"class_type":"ResolutionSelector","inputs":{"multiple":32,
        "aspect_ratio":"16:9 (Widescreen)","megapixels":2}});
    wf.graph["21"] = json!({"class_type":"PrimitiveFloat","inputs":{"value":14}});
    wf.graph["22"] = json!({"class_type":"ComfyMathExpression","inputs":{
        "expression":"max(5, round(a * 24)) + (5 - (max(5, round(a * 24)) % 17)) % 17",
        "values.a":["21",0]
    }});
    let args = &mut wf.graph["6"]["inputs"];
    args["width"] = json!(["20", 0]);
    args["height"] = json!(["20", 1]);
    args["length"] = json!(["22", 1]);
    for key in ["height", "width", "frames"] {
        wf.bindings.remove(key);
    }
    for (key, field) in [
        ("ratio_label", "20.aspect_ratio"),
        ("megapixels", "20.megapixels"),
        ("seconds", "21.value"),
    ] {
        wf.bindings.insert(key.into(), vec![field.into()]);
    }
    p
}

#[test]
fn shape_table_matches_selector_rounding_and_real_alignment() {
    for (ratio, mp, w, h) in [
        ("16:9", 0.4, 864, 480),
        ("16:9", 0.9, 1280, 736),
        ("16:9", 2., 1920, 1088),
        ("9:16", 0.9, 736, 1280),
        ("1:1", 1., 1024, 1024),
    ] {
        let size = flow::resolution_selector_dimensions(ratio, mp, 32).unwrap();
        assert_eq!(
            size,
            Dimensions {
                width: w,
                height: h
            }
        );
    }
    let tie_down = (32.5_f64 / 32.).powi(2);
    let tie_up = (33.5_f64 / 32.).powi(2);
    assert_eq!(
        flow::resolution_selector_dimensions("1:1", tie_down, 32)
            .unwrap()
            .width,
        1024
    );
    assert_eq!(
        flow::resolution_selector_dimensions("1:1", tie_up, 32)
            .unwrap()
            .width,
        1088
    );
    let wf = dynamic();
    wf.validate().unwrap();
    let mut bad = wf.clone();
    bad.formats[0].height = 720;
    assert!(bad.validate().is_err());
    let mut bad = wf.clone();
    bad.formats[0].height = 768;
    let message = bad.validate().unwrap_err();
    assert!(message.contains("1280 × 736"));
    let mut bad = wf.clone();
    bad.formats[1].ratio_label = Some("9:16 (Portrait Widescreen)".into());
    assert!(bad.validate().is_err());
    let mut bad = wf.clone();
    node(&mut bad, "20")["multiple"] = json!(64);
    assert!(bad.validate().is_err());
    let mut bad = wf;
    node(&mut bad, "6")["width"] = json!(["20", 1]);
    assert!(bad.validate().is_err());
}

#[test]
fn time_mapping_rejects_drift_wrong_output_and_overlong_sequences() {
    let mut bad = dynamic();
    node(&mut bad, "22")["expression"] = json!("ignored_code()");
    assert!(bad.validate().is_err());
    let mut bad = dynamic();
    node(&mut bad, "6")["length"] = json!(["22", 0]);
    assert!(bad.validate().is_err());
    let mut bad = dynamic();
    bad.durations.push(150);
    assert!(bad.validate().is_err());
    let mut bad = multi();
    let wf = bad.workflow.as_mut().unwrap();
    let length = wf.bindings.remove("frames").unwrap();
    wf.bindings.insert("seconds".into(), length);
    assert!(bad.validate().is_err());
    let mut bad = anchors();
    bad.durations = vec![6];
    assert!(bad.validate().is_err());
    let mut bad = anchors();
    bad.frames = Some(123);
    assert!(bad.validate().is_err());
}

#[test]
fn caller_cannot_change_anchor_position_or_cross_first_and_last() {
    let mut bad = anchors();
    bad.workflow
        .as_mut()
        .unwrap()
        .bindings
        .insert("slot".into(), vec!["3.frame_idx".into()]);
    bad.parameters.push(WorkflowParameter {
        key: "slot".into(),
        label: "Position".into(),
        default: json!(8),
        ..Default::default()
    });
    assert!(bad.validate().is_err());
    let mut bad = anchors();
    node(&mut bad, "3")["image"] = json!(["4", 1]);
    assert!(bad.validate().is_err());
    let mut bad = anchors();
    bad.slots[0].target = "2.image".into();
    bad.slots[1].target = "4.image".into();
    assert!(bad.validate().is_err());
}

#[test]
fn first_frame_requires_a_real_guide_or_a_named_first_frame_input() {
    let mut wf = anchors();
    wf.capability = Capability::ImageToVideo;
    wf.slots.truncate(1);
    node(&mut wf, "6")["positive"] = json!(["3", 0]);
    wf.workflow.as_mut().unwrap().bindings.remove("last_index");
    wf.validate().unwrap();
    node(&mut wf, "6")["positive"] = json!(["1", 0]);
    node(&mut wf, "1")["ref_images.ref_image_0"] = json!(["4", 0]);
    assert!(wf.validate().is_err());
    let graph = &mut wf.workflow.as_mut().unwrap().graph;
    graph["1"]["class_type"] = json!("MiniMaxH3ImageToVideo");
    graph["1"]["inputs"]
        .as_object_mut()
        .unwrap()
        .remove("ref_images.ref_image_0");
    graph["1"]["inputs"]["first_frame"] = json!(["4", 0]);
    wf.validate().unwrap();
}

#[test]
fn bare_selector_preserves_the_original_duration_and_megapixels_as_the_only_defaults() {
    let data = dynamic().workflow.unwrap().graph;
    let mut wf = WorkflowPreset::import(data, "h3", Capability::ReferenceToVideo).unwrap();
    assert!(!wf.enabled);
    assert_eq!(wf.timing, Timing::H3);
    assert_eq!(wf.durations, vec![14]);
    assert_eq!(wf.formats.len(), 1);
    assert_eq!(
        wf.formats[0].dimensions(),
        Dimensions {
            width: 1920,
            height: 1088
        }
    );
    wf.enabled = true;
    let p = profile(wf);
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
    assert_eq!(plan.frames, Some(345));
    assert_eq!(plan.seconds, Some(14));
}
