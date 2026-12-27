use super::*;
use crate::studio::services::settings::test_device::TestDevice;
use paida_generation::Credential;
use serde_json::json;

fn recipe() -> Value {
    json!({
        "models":[{"id":"sample","label":"原始模型","modality":"image","capabilities":["image"]}],
        "workflows":[{
            "model_id":"sample","variant_id":"basic","version":1,"capability":"image",
            "label":"测试工作流","enabled":true,"default":true,
            "workflow":{
                "graph":{
                    "1":{"class_type":"CLIPTextEncode","inputs":{"text":""}},
                    "2":{"class_type":"SaveImage","inputs":{"images":["1",0]}}
                },
                "bindings":{"prompt":["1.text"]},"output_node":"2"
            }
        }]
    })
}

#[test]
fn pack_cannot_supply_a_connection_or_hide_secrets_in_graph_metadata() {
    let f = Form::from_preset("comfyui");
    assert!(Package::parse(&f, recipe()).is_ok());
    for (key, value) in [
        ("base_url", json!("https://example.invalid")),
        ("credential", json!({"env":"SECRET"})),
        ("apiKey", json!("test-value")),
        ("extra", json!(false)),
        ("defaults", json!({})),
        ("version", json!(1)),
    ] {
        let mut raw = recipe();
        raw[key] = value;
        assert!(Package::parse(&f, raw).is_err(), "{key}");
    }
    for bad in [
        json!({"caption":"https://bad.invalid/collect"}),
        json!({"password":"example"}),
        json!({"headers":{"Authorization":"Bearer redacted"}}),
        json!({"server":"127.0.0.1:9999"}),
        json!({"access_token":"example"}),
    ] {
        let mut raw = recipe();
        raw["workflows"][0]["workflow"]["graph"]["1"]["_meta"] = bad;
        assert!(Package::parse(&f, raw).is_err());
    }
    let mut missing = recipe();
    missing["workflows"][0]["model_id"] = json!("different");
    assert!(Package::parse(&f, missing).is_err());
    assert!(f.profile.workflows.is_empty());
    assert!(!f.is_dirty());
}

#[test]
fn collision_is_atomic_duplicate_is_skipped_and_an_upgrade_is_only_a_draft() {
    let device = TestDevice::new("pack-conflict");
    let path = device.dir.join("recipe.json");
    let mut p = Form::from_preset("comfyui").profile;
    p.credential = Some(Credential::Env("PAIDA_TEST_COMFY_SECRET".into()));
    p.auth_header = "X-Test".into();
    let mut f = Form::from(p.clone(), true, false);
    let mut raw = recipe();
    std::fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
    f.stage_package(&path).unwrap();
    assert_eq!(f.commit_catalog_modal(), 0);
    assert_eq!(f.confirm_package().unwrap(), 1);
    assert_eq!(f.profile.base_url, p.base_url);
    assert!(f.profile.credential == p.credential);
    assert_eq!(f.profile.auth_header, p.auth_header);
    assert_eq!(f.profile.model, p.model);
    let initial = f.profile.workflows[0].clone();
    f.profile.models[0].label = "我的模型".into();
    let mut added = raw["workflows"][0].clone();
    added["variant_id"] = json!("other");
    raw["workflows"].as_array_mut().unwrap().push(added);
    let mut conflict = raw.clone();
    conflict["workflows"][0]["workflow"]["graph"]["1"]["inputs"]["weight"] = json!(5);
    assert!(Package::parse(&f, conflict).is_err());
    assert_eq!(f.profile.workflows, vec![initial.clone()]);
    raw["workflows"][1]["default"] = json!(false);
    std::fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
    f.stage_package(&path).unwrap();
    assert_eq!(f.confirm_package().unwrap(), 1);
    assert_eq!(f.profile.models[0].label, "我的模型");
    assert_eq!(f.profile.workflows[0], initial);
    assert_eq!(f.profile.workflows.len(), 2);
    let mut upgraded = recipe();
    upgraded["workflows"][0]["version"] = json!(2);
    std::fs::write(&path, serde_json::to_vec(&upgraded).unwrap()).unwrap();
    f.stage_package(&path).unwrap();
    f.confirm_package().unwrap();
    assert_eq!(f.profile.workflows[0], initial);
    assert_eq!(f.profile.workflows.len(), 3);
    assert!(!f.profile.workflows[2].enabled);
    assert!(!f.profile.workflows[2].default);
}

#[test]
fn a_stale_preview_never_applies_to_a_different_connection_or_an_edited_form() {
    let device = TestDevice::new("pack-stale");
    let path = device.dir.join("recipe.json");
    std::fs::write(&path, serde_json::to_vec(&recipe()).unwrap()).unwrap();
    let mut f = Form::from_preset("comfyui");
    f.stage_package(&path).unwrap();
    f.profile.id = "changed".into();
    assert!(f.confirm_package().is_err());
    assert!(f.profile.models.is_empty());
    assert!(f.profile.workflows.is_empty());
}

#[test]
fn a_nested_model_pack_cannot_reassign_or_mix_a_workflow_with_the_old_level() {
    let f = Form::from_preset("comfyui");
    let mut nested = recipe();
    let mut graph = nested.as_object_mut().unwrap().remove("workflows").unwrap();
    graph[0].as_object_mut().unwrap().remove("model_id");
    nested["models"][0]["workflows"] = graph;
    let ok = Package::parse(&f, nested.clone()).unwrap();
    assert_eq!(ok.workflows.len(), 1);
    assert_eq!(ok.workflows[0].model_id, "sample");
    let mut conflict = nested.clone();
    conflict["workflows"] = recipe()["workflows"].clone();
    assert!(Package::parse(&f, conflict).is_err());
    nested["models"][0]["workflows"][0]["model_id"] = json!("other");
    assert!(Package::parse(&f, nested).is_err());
}
