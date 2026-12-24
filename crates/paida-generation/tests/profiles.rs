//! Every shipped example is parsed by the real configuration and planning code.
use paida_generation::{
    Capability::{self, *},
    Catalogue, Credential, Driver, HttpMapping, Profile, Settings, Workflow, validate_inputs,
    validate_profile,
};
use serde_json::json;
use std::{path::Path, sync::atomic::AtomicBool};

fn examples() -> Catalogue {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/generation/generation.example.json");
    Catalogue::from_path(&file, true).unwrap()
}

#[test]
fn legacy_seconds_are_a_default_while_explicit_model_durations_are_limits() {
    let services = examples();
    let mut video = services
        .resolve(Video, Some("studio-video"))
        .unwrap()
        .clone();
    assert_eq!(video.seconds, Some(4));
    assert!(video.models.is_empty());
    for capability in [Video, ImageToVideo] {
        let count = usize::from(capability.reference());
        let selected = video.select_model(capability, None).unwrap();
        assert!(selected.legal_video_durations().is_empty());
        for value in [None, Some(4), Some(5)] {
            validate_inputs(&video, capability, "车站", count, None, value).unwrap();
        }
        for value in [0, 601] {
            assert!(validate_inputs(&video, capability, "车站", count, None, Some(value)).is_err());
        }
    }
    assert_eq!(video.seconds, Some(4));
    let mut model = video.select_model(Video, None).unwrap();
    model.durations = vec![4, 8];
    video.models = vec![model];
    validate_profile(&video).unwrap();
    validate_inputs(&video, Video, "车站", 0, None, None).unwrap();
    validate_inputs(&video, Video, "车站", 0, None, Some(8)).unwrap();
    assert!(validate_inputs(&video, Video, "车站", 0, None, Some(5)).is_err());
}

#[test]
fn shipped_examples_are_valid_and_selection_never_leaks_config() {
    let mut c = examples();
    assert_eq!(c.default_ids().len(), Capability::CORE.len());
    assert!(c.remove("tela").is_err());
    assert!(c.resolve(Image, Some("studio-video")).is_err());
    assert_eq!(c.resolve(Video, None).unwrap().id, "studio-video");
    assert!(c.resolve(Video, Some("unknown")).is_err());
    for p in c.profiles() {
        validate_profile(p).unwrap();
        for &cap in &p.capabilities {
            let refs = usize::from(cap.reference());
            validate_inputs(p, cap, "雨夜电车", refs, None, None).unwrap();
        }
    }
    let list = serde_json::to_string(&c.summaries()).unwrap();
    for private in [
        "example.com",
        "127.0.0.1",
        "credential",
        "KSampler",
        "STUDIO_IMAGE_KEY",
        "submit_path",
        "workflow",
    ] {
        assert!(!list.contains(private), "internal field {private}");
    }
}

#[test]
fn http_and_workflow_imports_agree_with_the_full_configuration() {
    let cfg = examples();
    for (cap, id, raw) in [
        (
            Image,
            "photo",
            include_str!("../../../examples/generation/custom-image.json"),
        ),
        (
            ImageToVideo,
            "motion",
            include_str!("../../../examples/generation/custom-video.json"),
        ),
    ] {
        let mapping: HttpMapping = serde_json::from_str(raw).unwrap();
        let p = cfg.resolve(cap, Some(id)).unwrap();
        mapping.validate(p).unwrap();
        assert_eq!(json!(mapping), json!(p.http.as_ref().unwrap()));
    }
    let json = serde_json::from_str(include_str!(
        "../../../examples/generation/comfy-workflow.json"
    ))
    .unwrap();
    let graph = Workflow::import(json).unwrap();
    let p = cfg.resolve(Image, Some("comfy")).unwrap();
    graph.validate(p).unwrap();
    assert_eq!(json!(graph), json!(p.workflow.as_ref().unwrap()));
}

#[test]
fn unsafe_endpoints_and_unscoped_cancellation_are_rejected() {
    let cfg = examples();
    for url in [
        "http://outside.example",
        "https://user:secret@example.com",
        "https://example.com?key=abc",
        "https://example.com/#auth",
        "file:///data/file",
    ] {
        let mut p = cfg.resolve(Video, None).unwrap().clone();
        p.base_url = url.into();
        assert!(validate_profile(&p).is_err());
    }
    let mut p = cfg.resolve(ImageToVideo, Some("motion")).unwrap().clone();
    let base = p.http.clone().unwrap();
    for path in [
        "https://elsewhere/",
        "//unapproved",
        "/../unsafe",
        "/cancel-all",
        "/jobs/{id}?token=123",
    ] {
        let mut m = base.clone();
        m.cancel_path = Some(path.into());
        assert!(m.validate(&p).is_err());
    }
    p.download_origins = vec!["http://another.example".into()];
    assert!(validate_profile(&p).is_err());
    p.download_origins.clear();
    p.credential = Some(Credential::File("../project/key".into()));
    assert!(validate_profile(&p).is_err());
}

#[test]
fn inline_credentials_and_invalid_defaults_never_silently_enable_a_service() {
    let p = examples().resolve(Image, None).unwrap().clone();
    let mut unsafe_config = json!(p);
    unsafe_config["api_key"] = json!("never-inline");
    assert!(serde_json::from_value::<Profile>(unsafe_config).is_err());
    let mut settings = Settings {
        services: vec![p.clone(), p.clone()],
        ..Default::default()
    };
    assert!(settings.validate().is_err());
    settings.services.pop();
    settings.defaults.insert(Video, p.id.clone());
    assert!(settings.validate().is_err());
    settings.defaults.clear();
    settings.services[0].enabled = false;
    let cfg = Catalogue::new(settings).unwrap();
    assert!(cfg.summaries().is_empty());
    assert!(cfg.resolve(Image, None).is_err());
}

#[test]
fn preflight_ensures_every_input_is_bound_before_any_upload() {
    let mut p = examples()
        .resolve(ImageToVideo, Some("motion"))
        .unwrap()
        .clone();
    p.max_references = Some(3);
    assert!(validate_inputs(&p, ImageToVideo, "x", 2, None, None).is_err());
    p.seconds = None;
    assert!(validate_inputs(&p, ImageToVideo, "x", 1, None, None).is_err());
    validate_inputs(&p, ImageToVideo, "x", 1, None, Some(5)).unwrap();
    let mut img = examples().resolve(Image, Some("photo")).unwrap().clone();
    img.size = None;
    assert!(validate_inputs(&img, Image, "x", 0, None, None).is_err());
    assert!(validate_inputs(&img, Image, "", 0, None, None).is_err());
    assert!(validate_inputs(&img, Edit, "x", 5, None, None).is_err());
}

#[test]
fn comfy_accepts_graph_exports_but_not_canvas_files_or_binding_over_links() {
    let mut p = Profile::new(Driver::Comfyui, "test".into());
    p.name = "ComfyUI".into();
    assert!(Workflow::import(json!({"nodes":[],"links":[]})).is_err());
    let f = Workflow::import(json!({"prompt":{
        "5":{"class_type":"CLIPTextEncode","inputs":{"text":"sample","clip":["4",1]}},
        "6":{"class_type":"CLIPTextEncode","inputs":{"text":"other","clip":["4",1]}}
    }}))
    .unwrap();
    assert!(f.validate(&p).is_err());
    let mut wf = f;
    wf.bindings.insert("prompt".into(), vec!["5.clip".into()]);
    assert!(wf.validate(&p).is_err());
    wf.bindings.insert("prompt".into(), vec!["5.text".into()]);
    wf.validate(&p).unwrap();
    p.capabilities = vec![Edit];
    assert!(wf.validate(&p).is_err());
}

#[test]
fn a_cancelled_request_never_needs_secrets_or_a_runtime() {
    let cfg = examples();
    let profile = cfg.resolve(Image, None).unwrap();
    let input = paida_generation::Input {
        capability: Image,
        prompt: "x".into(),
        images: vec![],
        mask: None,
        dimensions: None,
        seconds: None,
        seed: None,
    };
    let result = paida_generation::generate(profile, input, &AtomicBool::new(true), &|_| {
        panic!("unexpected service request")
    });
    assert!(result.unwrap_err().contains("停止"));
}
