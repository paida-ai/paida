use super::*;
use std::path::Path;

fn start_without_connections(device: &TestDevice) -> Runtime<Studio> {
    start_empty(device, (1110., 680.))
}

pub(super) fn start_empty(device: &TestDevice, size: (f32, f32)) -> Runtime<Studio> {
    let mut studio = Studio::home(device.dir.clone());
    studio.session.services = bind_fixture(Catalogue::default(), &device.dir);
    studio.configure_kind(ProviderKind::Media);
    let mut rt = Runtime::new(studio, fixtures::test_view, size, rune::Env::new(true, 1.));
    for _ in 0..4 {
        rt.frame(0.05);
    }
    assert!(rt.state.session.services.profiles().is_empty());
    click(&mut rt, "cfg-preset-open");
    reveal(&mut rt, "template-picker-scroll", "cfg-add-preset-comfyui");
    click(&mut rt, "cfg-add-preset-comfyui");
    wait_for_save(&mut rt);
    assert_eq!(rt.state.session.services.profiles().len(), 1);
    assert!(!rt.state.session.services.profiles()[0].supports(Capability::Image));
    assert_eq!(
        rt.state.gen_ui.editor.as_ref().unwrap().profile.driver,
        Driver::Comfyui
    );
    rt
}

fn choose_pack(rt: &mut Runtime<Studio>, path: &Path) {
    reveal(rt, "cfg-card-scroll", "cfg-pack-open");
    click(rt, "cfg-pack-open");
    assert!(rt.file_dialog().is_some());
    rt.resolve_file_dialog(Some(path.to_owned())).unwrap();
    rt.frame(0.05);
}

pub(super) fn install_via_rune(path: &Path, models: usize, workflows: usize) -> Profile {
    let device = TestDevice::new("workflow-pack");
    let mut rt = start_without_connections(&device);
    let address = rt
        .state
        .gen_ui
        .editor
        .as_ref()
        .unwrap()
        .value(Field::Address)
        .to_owned();
    choose_pack(&mut rt, path);
    let form = rt.state.gen_ui.editor.as_ref().unwrap();
    assert!(
        form.catalog_modal.is_some(),
        "preview unavailable: {}",
        form.status
    );
    assert!(form.profile.models.is_empty() && form.profile.workflows.is_empty());
    assert!(rt.state.gen_ui.saving.is_none());
    assert!(rt.find("cfg-pack-confirm").is_some());
    assert!(rt.find("cfg-catalog-confirm").is_none());
    reveal(
        &mut rt,
        "cfg-pack-scroll",
        &format!("cfg-pack-workflow-{}", workflows - 1),
    );
    click(&mut rt, "cfg-catalog-cancel");
    assert!(
        Catalogue::from_path(&device.path, false)
            .unwrap()
            .profiles()[0]
            .models
            .is_empty()
    );
    assert!(
        rt.state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .profile
            .models
            .is_empty()
    );
    choose_pack(&mut rt, path);
    click(&mut rt, "cfg-pack-confirm");
    wait_for_save(&mut rt);
    let saved = Catalogue::from_path(&device.path, false).unwrap();
    assert_eq!(saved.profiles().len(), 1);
    let current = &saved.profiles()[0];
    assert_eq!(current.models.len(), models);
    assert_eq!(current.workflows.len(), workflows);
    assert_eq!(current.base_url, address);
    assert!(current.credential.is_none());
    assert!(current.model.is_empty());
    for wf in &current.workflows {
        assert!(wf.ready());
        wf.validate().unwrap();
    }
    current.clone()
}

fn sample_pack() -> serde_json::Value {
    let first = profile(image());
    let second = profile(reference());
    json!({
        "models":[first.models[0],second.models[0]],
        "workflows":[first.workflows[0],second.workflows[0]]
    })
}

#[test]
fn imported_model_caps_are_respected_and_conflicting_defaults_stop_before_save() {
    let device = TestDevice::new("bundle-restrictions");
    let path = device.dir.join("h3.json");
    let mut raw = sample_pack();
    raw["models"][1]["durations"] = json!([5]);
    std::fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
    let p = install_via_rune(&path, 2, 2);
    let spec = p
        .creation_spec("h3", Capability::ReferenceToVideo, 1)
        .unwrap()
        .unwrap();
    assert_eq!(spec.durations, [5]);
    raw["models"][1]["durations"] = json!([8]);
    std::fs::write(&path, serde_json::to_vec(&raw).unwrap()).unwrap();
    let mut rt = start_without_connections(&device);
    choose_pack(&mut rt, &path);
    let form = rt.state.gen_ui.editor.as_ref().unwrap();
    assert!(form.status.contains("默认值"), "{}", form.status);
    assert!(form.profile.models.is_empty() && form.catalog_modal.is_none());
}

#[test]
fn bundle_import_stages_then_commits_on_an_empty_comfyui_connection() {
    let device = TestDevice::new("pack-files");
    let path = device.dir.join("models.json");
    std::fs::write(&path, serde_json::to_vec(&sample_pack()).unwrap()).unwrap();
    let p = install_via_rune(&path, 2, 2);
    assert!(p.supports(Capability::ReferenceToVideo));
    assert!(p.supports(Capability::Image));
}

#[test]
fn a_readonly_transition_drops_the_pending_reply_and_blocks_an_old_confirm_button() {
    let device = TestDevice::new("pack-lock");
    let path = device.dir.join("models.json");
    std::fs::write(&path, serde_json::to_vec(&sample_pack()).unwrap()).unwrap();
    let mut rt = start_without_connections(&device);
    reveal(&mut rt, "cfg-card-scroll", "cfg-pack-open");
    click(&mut rt, "cfg-pack-open");
    rt.state.session.services.managed = true;
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    rt.frame(0.05);
    assert!(
        rt.state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .catalog_modal
            .is_none()
    );
    rt.state.session.services.managed = false;
    rt.invalidate();
    rt.frame(0.05);
    choose_pack(&mut rt, &path);
    assert!(rt.find("cfg-pack-confirm").is_some());
    rt.state.session.services.managed = true;
    click(&mut rt, "cfg-pack-confirm");
    assert!(
        rt.state
            .gen_ui
            .editor
            .as_ref()
            .unwrap()
            .profile
            .models
            .is_empty()
    );
    assert!(
        Catalogue::from_path(&device.path, false)
            .unwrap()
            .profiles()[0]
            .models
            .is_empty()
    );
    rt.invalidate();
    rt.frame(0.05);
    assert!(rt.find("cfg-pack-confirm").is_none());
}

#[test]
fn example_package_installs_as_a_draft_without_granting_generation() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/generation/comfy-models.example.json");
    let device = TestDevice::new("example-pack");
    let mut rt = start_without_connections(&device);
    choose_pack(&mut rt, &path);
    assert!(rt.find("cfg-pack-confirm").is_some());
    click(&mut rt, "cfg-pack-confirm");
    wait_for_save(&mut rt);
    let settings = Catalogue::from_path(&device.path, false).unwrap();
    let model = &settings.profiles()[0];
    assert_eq!(model.workflows.len(), 1);
    assert!(!model.workflows[0].enabled);
    assert!(!model.workflows[0].default);
    assert!(!model.supports(Capability::Image));
}
