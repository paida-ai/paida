use super::*;
use paida_generation::flow::SlotKind;

pub(super) fn new_model(device: &TestDevice, size: (f32, f32), id: &str) -> Runtime<Studio> {
    let mut rt = packages::start_empty(device, size);
    assert!(rt.find("cfg-prompt").is_none());
    assert!(rt.find("cfg-workflows-open").is_none());
    assert!(rt.find("cfg-fetch-models").is_none());
    let [x, y, w, h] = rt.presented("cfg-add-model-open").unwrap().0;
    assert!(x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1);
    click(&mut rt, "cfg-add-model-open");
    assert_eq!(editor(&rt).tab, Tab::Basic);
    replace(&mut rt, "cfg-model-id", id);
    click(&mut rt, "cfg-flow-start");
    assert_eq!(editor(&rt).tab, Tab::Workflow);
    rt
}

pub(super) fn enable_and_store(rt: &mut Runtime<Studio>, device: &TestDevice) -> Profile {
    click(rt, "cfg-flow-tab-workflow");
    reveal(rt, "cfg-flow-workflow-scroll", "cfg-flow-enable");
    click(rt, "cfg-flow-enable");
    let modal = rt
        .state
        .gen_ui
        .editor
        .as_ref()
        .unwrap()
        .model_modal
        .as_ref()
        .unwrap();
    assert!(
        editor(rt).active().unwrap().preset.ready(),
        "{:?}",
        modal.error
    );
    click(rt, "cfg-flow-default");
    click(rt, "cfg-model-save");
    wait_for_save(rt);
    let doc: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&device.path).unwrap()).unwrap();
    let connection = &doc["services"][0];
    assert!(connection.get("workflows").is_none());
    assert_eq!(
        connection["models"][0]["workflows"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let loaded = Catalogue::from_path(&device.path, false).unwrap();
    loaded.profiles()[0].clone()
}

#[test]
fn raw_api_graph_exposes_two_independent_sampler_values_without_node_ids_or_custom_keys() {
    let files = TestDevice::new("model-constants");
    let path = files.dir.join("graph.json");
    let graph = json!({
        "1":{"class_type":"CLIPTextEncode","inputs":{"text":"sample"}},
        "2":{"class_type":"KSampler","inputs":{"positive":["1",0],"seed":1234,"steps":8,
            "cfg":4.5,"sampler_name":"euler","scheduler":"normal","denoise":1.0}},
        "3":{"class_type":"KSampler","inputs":{"positive":["1",0],"latent_image":["2",0],
            "steps":12,"cfg":5.0,"denoise":0.7}},
        "4":{"class_type":"SaveImage","inputs":{"images":["3",0],"filename_prefix":"test"}},
        "9":{"class_type":"KSampler","inputs":{"steps":99}}
    });
    std::fs::write(&path, serde_json::to_vec(&graph).unwrap()).unwrap();
    for size in [(840., 560.), (1370., 932.)] {
        let device = TestDevice::new("model-values");
        let mut rt = new_model(&device, size, "z-image");
        click(&mut rt, "cfg-flow-purpose-image");
        choose_json(&mut rt, "cfg-flow-import", &path);
        assert!(rt.find("cfg-flow-recognized").is_some());
        assert!(!editor(&rt).active().unwrap().preset.ready());
        click(&mut rt, "cfg-flow-open-parameters");
        let d = editor(&rt).active().unwrap();
        assert!(!d.shot_fields);
        let has = |name: &str| d.literals.iter().any(|v| v.target == name);
        assert!(has("2.steps") && has("3.steps") && has("2.cfg") && has("3.cfg"));
        assert!(has("2.sampler_name"));
        assert!(!has("1.text") && !has("4.filename_prefix") && !has("9.steps"));
        assert!(!has("2.seed"));
        let i = d
            .literals
            .iter()
            .position(|v| v.target == "2.steps")
            .unwrap();
        let key = format!("cfg-flow-literal-{i}-value");
        reveal(&mut rt, "cfg-flow-parameters-scroll", &key);
        replace(&mut rt, &key, "9");
        assert!(rt.find("cfg-flow-add-custom").is_none());
        assert!(rt.find("cfg-flow-param-0-editable").is_none());
        let saved = enable_and_store(&mut rt, &device);
        let p = &saved.workflows[0];
        let wf = p.workflow.as_ref().unwrap();
        let custom = p
            .parameters
            .iter()
            .find(|p| !p.standard() && wf.bindings[&p.key].contains(&"2.steps".into()))
            .unwrap();
        assert_eq!(custom.default, json!(9));
        assert_eq!(custom.placement, Placement::Fixed);
        assert_eq!(wf.graph["2"]["inputs"]["steps"], json!(8));
        assert_eq!(wf.graph["3"]["inputs"]["steps"], json!(12));
        assert_eq!(wf.graph["3"]["inputs"]["latent_image"], json!(["2", 0]));
        let ui = saved
            .creation_spec("z-image", Capability::Image, 0)
            .unwrap()
            .unwrap();
        assert!(ui.parameters.iter().all(|p| p.standard()));
        assert!(ui.parameter("seed").is_some());
        assert!(ui.parameter(&custom.key).is_none());
        assert!(!serde_json::to_string(&ui).unwrap().contains("KSampler"));
    }
}

#[test]
fn historical_private_placement_keeps_its_receipt_but_new_revisions_are_fixed() {
    let mut previous = image();
    previous.parameters[0].placement = Placement::Common;
    let signature = previous.fingerprint();
    let mut f = Form::from(profile(previous.clone()), true, false);
    f.open_model_modal_edit(0);
    f.commit_model_modal().unwrap();
    assert_eq!(f.profile.workflows.len(), 1);
    assert_eq!(f.profile.workflows[0].fingerprint(), signature);
    f.open_model_modal_edit(0);
    let draft = f
        .model_modal
        .as_mut()
        .unwrap()
        .flow
        .as_mut()
        .unwrap()
        .active_mut()
        .unwrap();
    assert_eq!(draft.parameters[0].placement, Placement::Fixed);
    draft.parameters[0].fields.put("value", "9");
    f.commit_model_modal().unwrap();
    let service = f.build().unwrap();
    assert_eq!(service.workflows[0].fingerprint(), signature);
    assert_eq!(
        service.workflows[1].parameters[0].placement,
        Placement::Fixed
    );
    let request = service
        .creation_spec("z-image", Capability::Image, 0)
        .unwrap()
        .unwrap();
    assert!(request.parameter("steps").is_none());
}

fn edit(variant: &str, count: usize) -> WorkflowPreset {
    let mut graph = json!({
        "1":{"class_type":"CLIPTextEncode","inputs":{"text":""}},
        "10":{"class_type":"LoadImage","inputs":{"image":""}},
        "3":{"class_type":"ImageCompose","inputs":{"prompt":["1",0],"base":["10",0]}},
        "4":{"class_type":"SaveImage","inputs":{"images":["3",0]}}
    });
    let mut slots = vec![json!({"kind":"image","target":"10.image"})];
    if count == 2 {
        graph["11"] = json!({"class_type":"LoadImage","inputs":{"image":""}});
        graph["3"]["inputs"]["second"] = json!(["11", 0]);
        slots.push(json!({"kind":"image","target":"11.image"}));
    }
    serde_json::from_value(json!({
        "model_id":"q-edit","variant_id":variant,"label":format!("{count} 张编辑"),
        "capability":"edit","version":1,"enabled":true,"slots":slots,
        "workflow":{"graph":graph,"output_node":"4","bindings":{"prompt":["1.text"]}}
    }))
    .unwrap()
}

#[test]
fn image_count_routes_one_model_and_ambiguous_inputs_require_a_default() {
    let mut f = Form::from(profile(edit("single", 1)), true, false);
    f.open_model_modal_edit(0);
    let flow = f.model_modal.as_mut().unwrap().flow.as_mut().unwrap();
    flow.drafts.push(Draft::from(edit("pair", 2), false));
    f.commit_model_modal().unwrap();
    for count in 1..=2 {
        let spec = f
            .profile
            .creation_spec("q-edit", Capability::Edit, count)
            .unwrap()
            .unwrap();
        assert_eq!(spec.slot_limit(SlotKind::Image), count);
    }
    f.open_model_modal_edit(0);
    let flow = f.model_modal.as_mut().unwrap().flow.as_mut().unwrap();
    flow.drafts.push(Draft::from(edit("same-count", 1), false));
    assert!(f.commit_model_modal().unwrap_err().contains("默认"));
    assert_eq!(f.profile.workflows.len(), 2);
    let flow = f.model_modal.as_mut().unwrap().flow.as_mut().unwrap();
    flow.select(0);
    flow.set_default();
    f.commit_model_modal().unwrap();
    assert!(f.profile.model_route_issues("q-edit").is_empty());
}
