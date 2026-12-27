//! Every shipped example is parsed by the real configuration and planning code.
use paida_generation::{
    Capability::{self, *},
    Catalogue, Credential, Driver, HttpMapping, Profile, Settings, Workflow, validate_inputs,
    validate_profile,
};
use serde_json::json;
use std::{path::Path, sync::atomic::AtomicBool};

struct TestFile(std::path::PathBuf);

impl TestFile {
    fn new() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "paida-profile-{}-{nanos}-{serial}",
            std::process::id()
        ));
        std::fs::create_dir(&dir).unwrap();
        Self(dir.join("generation.json"))
    }
}

impl Drop for TestFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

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

#[test]
fn disabled_model_is_hidden_from_effective_models_and_rejected_by_select() {
    let mut profile = Profile::new(Driver::Openai, "svc-toggle".into());
    profile.name = "模型启停测试".into();
    profile.base_url = "https://api.openai.com/v1".into();
    profile.capabilities = vec![Chat];

    let mut m_on =
        paida_generation::ModelEntry::new("m-on".into(), paida_generation::ModelModality::Text);
    m_on.enabled = true;
    let mut m_off =
        paida_generation::ModelEntry::new("m-off".into(), paida_generation::ModelModality::Text);
    m_off.enabled = false;
    profile.models = vec![m_on.clone(), m_off];
    validate_profile(&profile).unwrap();

    // Only enabled models appear in effective_models() and models_for().
    let eff = profile.effective_models();
    assert_eq!(eff.len(), 1);
    assert_eq!(eff[0].id, "m-on");
    assert_eq!(profile.models_for(Chat).len(), 1);
    assert_eq!(profile.models_for(Chat)[0].id, "m-on");
    assert_eq!(profile.summary()["models"].as_array().unwrap().len(), 1);
    assert_eq!(profile.summary()["models"][0]["id"], "m-on");

    // Explicit selection of a disabled model is rejected clearly.
    let err = profile.select_model(Chat, Some("m-off")).unwrap_err();
    assert!(err.contains("已停用"), "unexpected error: {err}");

    // Default pointing to a disabled model is also rejected instead of silently switching,
    // and summary() clears it.
    profile.model = "m-off".into();
    let err = profile.select_model(Chat, None).unwrap_err();
    assert!(err.contains("已停用"), "unexpected error: {err}");
    assert_eq!(profile.summary()["model"], json!(""));

    // Empty default falls back cleanly among enabled models only.
    profile.model.clear();
    assert_eq!(profile.select_model(Chat, None).unwrap().id, "m-on");

    // Disabling all models marks supports(Chat) false, hides Chat from summary(),
    // and keeps sync_capabilities_from_models valid.
    profile.models[0].enabled = false;
    profile.sync_capabilities_from_models();
    assert_eq!(profile.capabilities, vec![Chat]);
    assert!(!profile.supports(Chat));
    assert_eq!(profile.summary()["capabilities"], json!([]));
    validate_profile(&profile).unwrap();
    assert!(profile.effective_models().is_empty());

    // Legacy JSON omitting `enabled` defaults to true, default true omits key, false persists.
    let legacy: paida_generation::ModelEntry = serde_json::from_value(json!({
        "id": "legacy-m",
        "modality": "text",
        "capabilities": ["chat"]
    }))
    .unwrap();
    assert!(legacy.enabled);
    assert!(
        serde_json::to_value(&legacy)
            .unwrap()
            .get("enabled")
            .is_none()
    );
    let mut off = legacy;
    off.enabled = false;
    assert_eq!(serde_json::to_value(&off).unwrap()["enabled"], json!(false));
    let roundtrip: paida_generation::ModelEntry =
        serde_json::from_value(serde_json::to_value(&off).unwrap()).unwrap();
    assert!(!roundtrip.enabled);
}

#[test]
fn openai_profile_without_models_passes_validation() {
    let mut profile = Profile::new(Driver::Openai, "svc-empty".into());
    profile.name = "空模型服务".into();
    profile.base_url = "https://api.openai.com/v1".into();
    profile.capabilities = vec![Chat];
    profile.model.clear();
    profile.models.clear();

    assert!(validate_profile(&profile).is_ok());
    assert!(!profile.supports(Chat));
    assert_eq!(profile.summary()["capabilities"], json!([]));
    assert!(
        profile.effective_models().is_empty(),
        "0-model OpenAI profile must not synthesize a placeholder model"
    );
    assert!(profile.select_model(Chat, None).is_err());

    // Empty OpenAI preset cannot be registered as default or chosen over a configured provider.
    let mut bad_defaults = Settings::default();
    bad_defaults.services.push(profile.clone());
    bad_defaults.defaults.insert(Chat, profile.id.clone());
    assert!(bad_defaults.validate().is_err());

    let mut real = Profile::new(Driver::Openai, "svc-real".into());
    real.name = "已配置服务".into();
    real.base_url = "https://api.openai.com/v1".into();
    real.capabilities = vec![Chat];
    real.model = "gpt-real".into();
    let cat = Catalogue::new(Settings {
        version: 1,
        services: vec![profile, real],
        defaults: Default::default(),
    })
    .unwrap();
    assert_eq!(cat.resolve(Chat, None).unwrap().id, "svc-real");
}

#[test]
fn catalogue_save_make_default_only_inserts_supported_capabilities() {
    let fixture = TestFile::new();
    let mut mixed = Profile::new(Driver::Openai, "svc-mixed".into());
    mixed.name = "混合服务".into();
    mixed.base_url = "https://api.openai.com/v1".into();
    let chat_on =
        paida_generation::ModelEntry::new("m-chat".into(), paida_generation::ModelModality::Text);
    let mut img_off =
        paida_generation::ModelEntry::new("m-img".into(), paida_generation::ModelModality::Image);
    img_off.enabled = false;
    mixed.models = vec![chat_on, img_off];
    mixed.sync_capabilities_from_models();
    assert_eq!(mixed.capabilities, vec![Chat, Image]);
    assert!(mixed.supports(Chat));
    assert!(!mixed.supports(Image));

    let mut cat = Catalogue::default().for_new_file(&fixture.0).unwrap();
    cat.save(mixed, None, Some(true)).unwrap();
    let defaults = cat.default_ids();
    assert_eq!(defaults.get(&Chat).map(String::as_str), Some("svc-mixed"));
    assert!(!defaults.contains_key(&Image));

    // Also verify a 0-model OpenAI profile saves cleanly with make_default = Some(true)
    // without inserting unsupported capabilities into defaults.
    let mut empty = Profile::new(Driver::Openai, "svc-empty-save".into());
    empty.name = "空服务".into();
    empty.base_url = "https://api.openai.com/v1".into();
    empty.capabilities = vec![Chat];
    cat.save(empty, None, Some(true)).unwrap();
    assert_eq!(
        cat.default_ids().get(&Chat).map(String::as_str),
        Some("svc-mixed")
    );
}

#[test]
fn profile_chat_protocol_syncs_models_effective_models_and_serde() {
    use paida_generation::{ModelEntry, ModelModality, chat::ChatProtocol};

    let mut profile = Profile::new(Driver::Openai, "svc-proto".into());
    profile.name = "协议服务".into();
    profile.base_url = "https://api.example.com/v1".into();
    let json_none = serde_json::to_value(&profile).unwrap();
    assert!(json_none.get("chat_protocol").is_none());
    assert_eq!(
        profile.effective_chat_protocol(),
        ChatProtocol::ChatCompletions
    );

    let m1 = ModelEntry::new("m-one".into(), ModelModality::Text);
    let mut m2 = ModelEntry::new("m-two".into(), ModelModality::Text);
    m2.enabled = false;
    let img = ModelEntry::new("m-img".into(), ModelModality::Image);
    profile.models = vec![m1, m2, img];
    profile.sync_capabilities_from_models();

    profile.set_chat_protocol(ChatProtocol::Responses);
    assert_eq!(profile.chat_protocol, Some(ChatProtocol::Responses));
    assert_eq!(profile.effective_chat_protocol(), ChatProtocol::Responses);
    assert_eq!(
        profile.models[0].text_model.as_ref().unwrap().protocol,
        ChatProtocol::Responses
    );
    assert_eq!(
        profile.models[1].text_model.as_ref().unwrap().protocol,
        ChatProtocol::Responses
    );
    assert!(profile.models[2].text_model.is_none());
    assert_eq!(
        profile.effective_models()[0]
            .text_model
            .as_ref()
            .unwrap()
            .protocol,
        ChatProtocol::Responses
    );

    profile.set_chat_protocol(ChatProtocol::AnthropicMessages);
    let encoded = serde_json::to_string(&profile).unwrap();
    assert!(encoded.contains("\"chat_protocol\":\"anthropic_messages\""));
    let decoded: Profile = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded.chat_protocol, Some(ChatProtocol::AnthropicMessages));
    assert_eq!(
        decoded.effective_chat_protocol(),
        ChatProtocol::AnthropicMessages
    );
    assert_eq!(
        decoded.effective_models()[0]
            .text_model
            .as_ref()
            .unwrap()
            .protocol,
        ChatProtocol::AnthropicMessages
    );
}

#[test]
fn provider_kind_classification_serde_and_strict_validation() {
    use paida_generation::{
        Dimensions, ModelEntry, ModelModality, ProviderKind, chat::ChatProtocol, validate_profile,
    };

    // Unset `kind` omits JSON key and derives domain deterministically.
    let mut legacy_text = Profile::new(Driver::Openai, "legacy-text".into());
    legacy_text.name = "旧对话服务".into();
    legacy_text.base_url = "https://api.example.com/v1".into();
    legacy_text.capabilities = vec![Chat];
    assert_eq!(legacy_text.effective_kind(), ProviderKind::Text);
    assert!(
        serde_json::to_value(&legacy_text)
            .unwrap()
            .get("kind")
            .is_none()
    );

    let mut legacy_media = Profile::new(Driver::Openai, "legacy-media".into());
    legacy_media.name = "旧媒体服务".into();
    legacy_media.base_url = "https://api.example.com/v1".into();
    legacy_media.capabilities = vec![Image];
    assert_eq!(legacy_media.effective_kind(), ProviderKind::Media);

    let comfy = Profile::new(Driver::Comfyui, "legacy-comfy".into());
    assert_eq!(comfy.effective_kind(), ProviderKind::Media);

    // Explicit Text kind round-trips and rejects media fields/models.
    let mut text = Profile::new(Driver::Openai, "strict-text".into());
    text.name = "纯文本服务".into();
    text.kind = Some(ProviderKind::Text);
    text.base_url = "https://api.example.com/v1".into();
    text.capabilities = vec![Chat];
    text.set_chat_protocol(ChatProtocol::Responses);
    text.models = vec![ModelEntry::new("gpt-5".into(), ModelModality::Text)];
    validate_profile(&text).unwrap();
    let encoded = serde_json::to_string(&text).unwrap();
    assert!(encoded.contains("\"kind\":\"text\""));
    let decoded: Profile = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded.kind, Some(ProviderKind::Text));
    assert_eq!(decoded.effective_kind(), ProviderKind::Text);

    let mut bad_text_size = text.clone();
    bad_text_size.size = Some(Dimensions {
        width: 1024,
        height: 1024,
    });
    assert!(validate_profile(&bad_text_size).is_err());

    let mut bad_text_model = text.clone();
    bad_text_model
        .models
        .push(ModelEntry::new("flux-1".into(), ModelModality::Image));
    assert!(validate_profile(&bad_text_model).is_err());

    // Explicit Media kind rejects chat protocol, Chat capability, and Text models.
    let mut media = Profile::new(Driver::Openai, "strict-media".into());
    media.name = "纯媒体服务".into();
    media.kind = Some(ProviderKind::Media);
    media.base_url = "https://api.example.com/v1".into();
    media.capabilities = vec![Image];
    media.models = vec![ModelEntry::new("img-1".into(), ModelModality::Image)];
    validate_profile(&media).unwrap();
    assert_eq!(Capability::MEDIA.len(), 11);
    assert!(!Capability::MEDIA.contains(&Chat));

    let mut bad_media_proto = media.clone();
    bad_media_proto.chat_protocol = Some(ChatProtocol::ChatCompletions);
    assert!(validate_profile(&bad_media_proto).is_err());

    let mut bad_media_chat = media.clone();
    bad_media_chat.capabilities.push(Chat);
    assert!(validate_profile(&bad_media_chat).is_err());

    let mut bad_media_model = media.clone();
    bad_media_model
        .models
        .push(ModelEntry::new("llm-1".into(), ModelModality::Text));
    assert!(validate_profile(&bad_media_model).is_err());
}

#[test]
fn fresh_catalog_never_overwrites_the_device_and_stale_windows_must_reload() {
    let file = TestFile::new();
    let mut initial = Catalogue::default().for_new_file(&file.0).unwrap();
    let mut another_blank = initial.clone();
    let profile = examples()
        .resolve(Video, Some("studio-video"))
        .unwrap()
        .clone();
    initial.save(profile.clone(), None, None).unwrap();
    assert!(
        another_blank
            .save(profile.clone(), None, None)
            .unwrap_err()
            .contains("未覆盖")
    );
    assert!(Catalogue::default().for_new_file(&file.0).is_err());
    let mut stale = Catalogue::from_path(&file.0, false).unwrap();
    let mut next = profile.clone();
    next.name = "新窗口保存的模型".into();
    initial.save(next, None, None).unwrap();
    let actual = std::fs::read(&file.0).unwrap();
    assert!(
        stale
            .save(profile.clone(), None, None)
            .unwrap_err()
            .contains("未覆盖")
    );
    assert!(stale.remove(&profile.id).unwrap_err().contains("未覆盖"));
    assert_eq!(std::fs::read(&file.0).unwrap(), actual);
    let mut memory = Catalogue::new(serde_json::from_slice(&actual).unwrap()).unwrap();
    assert!(
        memory
            .save(profile.clone(), None, None)
            .unwrap_err()
            .contains("未绑定")
    );
    assert!(memory.remove(&profile.id).is_err());
    let mut reloaded = Catalogue::from_path(&file.0, false).unwrap();
    assert_eq!(reloaded.profiles()[0].name, "新窗口保存的模型");
    reloaded.save(profile.clone(), None, None).unwrap();
    std::fs::remove_file(&file.0).unwrap();
    assert!(
        reloaded
            .save(profile, None, None)
            .unwrap_err()
            .contains("未覆盖")
    );
    assert!(!file.0.exists());
}

#[test]
fn concurrent_save_holds_one_lock_and_preserves_invalid_replacement() {
    use std::fs::{self, OpenOptions};
    let file = TestFile::new();
    let mut catalog = Catalogue::default().for_new_file(&file.0).unwrap();
    let profile = examples()
        .resolve(Video, Some("studio-video"))
        .unwrap()
        .clone();
    catalog.save(profile.clone(), None, None).unwrap();
    let lock = OpenOptions::new()
        .write(true)
        .read(true)
        .open(file.0.with_extension("json.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    assert!(
        catalog
            .remove(&profile.id)
            .unwrap_err()
            .contains("其他窗口")
    );
    drop(lock);
    let external = b"interrupted external write";
    fs::write(&file.0, external).unwrap();
    assert!(catalog.save(profile, None, None).is_err());
    assert_eq!(fs::read(&file.0).unwrap(), external);
}

#[test]
fn example_comfy_model_package_executes_by_model_only_and_protects_internal_settings() {
    use paida_generation::{RequestExtras, resolve_plan};
    let data: serde_json::Value = serde_json::from_str(include_str!(
        "../../../examples/generation/comfy-models.example.json"
    ))
    .unwrap();
    let mut p = Profile::new(Driver::Comfyui, "preview".into());
    p.name = "Preview".into();
    p.base_url = "http://127.0.0.1:8188/api".into();
    let mut doc = json!(&p);
    doc.as_object_mut()
        .unwrap()
        .extend(data.as_object().unwrap().clone());
    p = serde_json::from_value(doc).unwrap();
    p.sync_capabilities_from_models();
    validate_profile(&p).unwrap();
    assert!(!p.workflows[0].ready());
    p.workflows[0].enabled = true;
    validate_profile(&p).unwrap();
    let mut selection = p.workflows[0].selection();
    selection.overrides.insert("steps".into(), json!(23));
    let extras = RequestExtras {
        flow: Some(selection),
        model_override: Some("studio-image".into()),
        aspect_ratio: Some("2:3".into()),
        ..Default::default()
    };
    assert!(resolve_plan(&p, Image, 0, None, None, &extras).is_err());
    let extras = RequestExtras {
        flow: None,
        ..extras
    };
    let plan = resolve_plan(&p, Image, 0, None, None, &extras)
        .unwrap()
        .unwrap();
    assert!(!plan.values.contains_key("steps"));
    assert!(p.summary().to_string().find("workflows").is_none());
    assert!(json!(&p)["models"][0]["workflows"].is_array());
    assert_eq!(plan.dimensions.unwrap().height, 768);
    assert_eq!(p.workflows[0].parameter("steps").unwrap().default, 20);
    assert_eq!(plan.selection.version, 1);
}
