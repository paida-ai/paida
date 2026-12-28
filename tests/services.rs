//! Rune routes the same commands as the service. This suite uses no device
//! credentials. Model edits save only to this test’s disposable device file.
#[path = "support/isolated_device.rs"]
mod isolated_device;
use paida::studio::{Studio, view};
use paida_generation::{Catalogue, Settings};
use rune::{Env, Runtime};

fn window(size: (f32, f32), configured: bool) -> Runtime<Studio> {
    let mut studio = Studio::demo();
    studio.session.services = if configured {
        let config: Settings = serde_json::from_str(include_str!(
            "../examples/generation/generation.example.json"
        ))
        .unwrap();
        Catalogue::new(config).unwrap()
    } else {
        Catalogue::default()
    };
    let mut rt = Runtime::new(studio, view, size, Env::new(true, 1.));
    for _ in 0..3 {
        rt.frame(0.);
    }
    rt
}
fn click(rt: &mut Runtime<Studio>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
}
fn visible(rt: &Runtime<Studio>, key: &str, size: (f32, f32)) {
    let [x, y, w, h] = rt
        .presented(key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .0;
    assert!(
        x >= 0. && y >= 0. && x + w <= size.0 && y + h <= size.1,
        "{key} {x} {y} {w} {h}"
    );
}

fn reveal_provider_field(rt: &mut Runtime<Studio>, key: &str, size: (f32, f32)) {
    let [x, y, w, h] = rt.presented("cfg-card-scroll").unwrap().0;
    for _ in 0..12 {
        let delta = if let Some(([_, top, _, height], _)) = rt.presented(key) {
            if top >= y - 0.5 && top + height <= y + h + 0.5 {
                visible(rt, key, size);
                return;
            }
            if top < y { 100. } else { -100. }
        } else {
            -100.
        };
        rt.wheel(x + w / 2., y + h / 2., delta);
        rt.frame(0.04);
    }
    panic!("{key} was not reachable in the compact provider editor");
}

#[test]
fn compact_settings_exposes_all_four_protocols_without_adding_a_task() {
    if !isolated_device::in_private_device(
        "compact_settings_exposes_all_four_protocols_without_adding_a_task",
    ) {
        return;
    }
    let size = (840., 560.);
    let mut rt = window(size, false);
    click(&mut rt, "service-settings");
    for k in [
        "cfg-close",
        "cfg-address",
        "cfg-driver-select",
        "cfg-enabled",
        "cfg-test",
        "cfg-secret",
        "cfg-more",
    ] {
        visible(&rt, k, size);
    }
    assert!(rt.find("auth-0").is_none());
    assert!(rt.find("cfg-driver-section").is_none());
    assert!(rt.find("cfg-meta-section").is_none());
    click(&mut rt, "cfg-more");
    visible(&rt, "cfg-default", size);
    assert!(rt.find("cfg-advanced-open").is_none());
    click(&mut rt, "cfg-default");

    // Driver 1: Custom HTTP (MediaModels default in standalone demo)
    click(&mut rt, "cfg-driver-select");
    visible(&rt, "driver-1", size);
    click(&mut rt, "driver-1");
    assert!(rt.find("cfg-driver-section").is_some());
    visible(&rt, "cfg-post", size);
    visible(&rt, "load-mapping", size);
    // Scroll down to verify model catalog fetch button is reachable too.
    rt.wheel(560., 360., -360.);
    rt.frame(0.02);
    visible(&rt, "cfg-fetch-models", size);
    rt.wheel(560., 360., 360.);
    rt.frame(0.02);

    // Driver 2: ComfyUI offers model workflows first. The original shared
    // mapping remains reachable from its own disclosure on a blank service.
    click(&mut rt, "cfg-driver-select");
    click(&mut rt, "driver-2");
    assert!(rt.find("cfg-driver-section").is_some());
    for key in ["cfg-add-model-open", "cfg-pack-open", "cfg-shared-bindings"] {
        reveal_provider_field(&mut rt, key, size);
    }
    click(&mut rt, "cfg-add-model-open");
    visible(&rt, "cfg-model-id", size);
    visible(&rt, "cfg-flow-tab-parameters", size);
    click(&mut rt, "cfg-flow-start");
    for key in [
        "cfg-flow-purpose-first-last",
        "cfg-flow-purpose-reference",
        "cfg-flow-import",
    ] {
        visible(&rt, key, size);
    }
    click(&mut rt, "cfg-model-cancel");
    click(&mut rt, "cfg-shared-bindings");
    for key in ["load-mapping", "cfg-prompt", "cfg-seed", "cfg-output"] {
        reveal_provider_field(&mut rt, key, size);
    }
    rt.wheel(560., 360., 720.);
    rt.frame(0.02);

    // Driver 3: Tela (advanced origins & capabilities live in bottom collapsible)
    click(&mut rt, "cfg-driver-select");
    click(&mut rt, "driver-3");
    assert!(rt.find("cfg-driver-section").is_none());
    for _ in 0..4 {
        rt.wheel(560., 360., -180.);
        rt.frame(0.02);
    }
    click(&mut rt, "cfg-advanced-toggle");
    for _ in 0..6 {
        rt.wheel(560., 360., -180.);
        rt.frame(0.02);
    }
    visible(&rt, "cfg-origins", size);
    assert!(rt.find("cap-5").is_some());

    click(&mut rt, "cfg-close");
    assert!(rt.find("generate").is_some());
    assert_eq!(rt.state.jobs.receipts().count(), 0);
    assert!(rt.state.services.profiles().is_empty());
}

#[test]
fn first_run_opens_settings_and_returns_to_the_pending_review() {
    if !isolated_device::in_private_device(
        "first_run_opens_settings_and_returns_to_the_pending_review",
    ) {
        return;
    }
    let mut rt = window((840., 560.), false);
    click(&mut rt, "node-params-trigger");
    click(&mut rt, "node-generation-options");
    assert!(rt.find("generation-options-submit").is_none());
    click(&mut rt, "setup-provider");
    click(&mut rt, "cfg-close");
    assert!(rt.find("generation-options").is_some());
    click(&mut rt, "review-close");
    assert!(rt.find("generate").is_some());
    assert!(!rt.state.busy());
}

#[test]
fn switching_service_and_deselecting_references_never_generates_on_click() {
    if !isolated_device::in_private_device(
        "switching_service_and_deselecting_references_never_generates_on_click",
    ) {
        return;
    }
    let size = (1360., 850.);
    let mut rt = window(size, true);
    let starting = rt.state.revision;
    click(&mut rt, "node-params-trigger");
    click(&mut rt, "node-generation-options");
    for k in [
        "review-prompt",
        "ref-1",
        "ref-2",
        "next-provider",
        "generation-options-disabled",
    ] {
        visible(&rt, k, size);
    }
    click(&mut rt, "next-provider");
    click(&mut rt, "ref-2");
    visible(&rt, "generation-options-submit", size);
    click(&mut rt, "ref-1");
    click(&mut rt, "review-prompt");
    rt.ime(rune::Ime::Commit("再试一次".into()));
    rt.frame(0.);
    click(&mut rt, "back-canvas");
    assert_eq!(rt.state.revision, starting);
    assert_eq!(rt.state.jobs.receipts().count(), 0);
    assert!(!rt.state.board.get(3).unwrap().prompt.contains("再试一次"));
}

#[test]
fn existing_image_can_be_used_as_reference_or_left_out() {
    if !isolated_device::in_private_device("existing_image_can_be_used_as_reference_or_left_out") {
        return;
    }
    let mut rt = window((1360., 850.), true);
    click(&mut rt, "node-body-1");
    click(&mut rt, "node-params-trigger");
    click(&mut rt, "node-generation-options");
    assert!(rt.find("generation-options").is_some());
    click(&mut rt, "ref-1");
    assert!(rt.find("generation-options-disabled").is_some());
    assert!(rt.find("generation-options-submit").is_none());
    click(&mut rt, "review-prompt");
    rt.ime(rune::Ime::Commit("拍摄雨中的电车".into()));
    rt.frame(0.);
    assert!(rt.find("generation-options-submit").is_some());
    click(&mut rt, "review-close");
    click(&mut rt, "add-image");
    click(&mut rt, "generate");
    assert!(rt.find("generation-options").is_none());
    click(&mut rt, "node-prompt");
    rt.ime(rune::Ime::Commit("车窗上的倒影".into()));
    rt.frame(0.);
    click(&mut rt, "node-params-trigger");
    click(&mut rt, "node-generation-options");
    assert!(rt.find("generation-options-submit").is_some());
    assert_eq!(rt.state.jobs.receipts().count(), 0);
}

fn press_esc(rt: &mut Runtime<Studio>) {
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    rt.frame(0.02);
}

#[test]
fn full_window_settings_switch_day_night_models_and_escape_order() {
    if !isolated_device::in_private_device(
        "full_window_settings_switch_day_night_models_and_escape_order",
    ) {
        return;
    }
    let lib = std::env::temp_dir().join(format!(
        "paida-settings-ui-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&lib).unwrap();
    let mut studio = Studio::home(lib.clone());
    let config: Settings = serde_json::from_str(include_str!(
        "../examples/generation/generation.example.json"
    ))
    .unwrap();
    studio.session.services = Catalogue::new(config)
        .unwrap()
        .for_new_file(&lib.join("generation.json"))
        .unwrap();
    let size = (1280., 800.);
    let mut rt = Runtime::new(studio, view, size, Env::new(true, 1.));
    for _ in 0..4 {
        rt.frame(0.05);
    }

    click(&mut rt, "preferences");
    visible(&rt, "settings-view", size);
    assert!(rt.find("settings-dialog").is_none());
    visible(&rt, "settings-back", size);
    visible(&rt, "settings-search", size);

    // Day/Night switching on full-window Appearance page.
    visible(&rt, "appearance-system", size);
    click(&mut rt, "appearance-day");
    click(&mut rt, "appearance-night");

    // Visit single-user sections (no account/remote/plugin bloat).
    click(&mut rt, "settings-sec-preferences");
    visible(&rt, "restore-tabs", size);
    visible(&rt, "reduce-motion", size);
    click(&mut rt, "settings-sec-mcp");
    visible(&rt, "settings-mcp-toggle", size);
    click(&mut rt, "settings-sec-about");

    // Media Models full-window merged split-card layout.
    click(&mut rt, "settings-media-models");
    visible(&rt, "providers-settings-pane", size);
    assert!(rt.find("provider-search").is_none());
    visible(&rt, "providers-split-card", size);
    visible(&rt, "providers-split-divider", size);
    visible(&rt, "provider-editor-card", size);
    visible(&rt, "cfg-address", size);
    visible(&rt, "cfg-driver-select", size);
    visible(&rt, "cfg-fetch-models", size);
    visible(&rt, "cfg-add-model-open", size);

    // Password reveal toggle works directly in the single API Key input.
    assert!(rt.find("auth-0").is_none());
    visible(&rt, "cfg-secret-toggle", size);
    click(&mut rt, "cfg-secret-toggle");
    click(&mut rt, "cfg-secret-toggle");

    // Inline template picker lists all 11 presets AND blank custom provider.
    click(&mut rt, "cfg-preset-open");
    visible(&rt, "provider-template-picker", size);
    visible(&rt, "template-back", size);
    let (tx, ty) = rt.find("template-picker-scroll").unwrap();
    for preset in paida_generation::PROVIDER_PRESETS {
        assert!(
            rt.find(&format!("cfg-add-preset-{}", preset.id)).is_some(),
            "missing preset {}",
            preset.id
        );
    }
    rt.wheel(tx, ty, -800.);
    rt.frame(0.05);
    visible(&rt, "cfg-add-blank", size);
    // Escape closes inline template picker first, keeping settings-view open.
    press_esc(&mut rt);
    assert!(rt.find("provider-template-picker").is_none());
    assert!(rt.find("settings-view").is_some());

    // Add a media model via modal dialog, edit modality (Video = mod-1) & default, remove it.
    click(&mut rt, "cfg-add-model-open");
    visible(&rt, "cfg-model-dialog", size);
    click(&mut rt, "cfg-model-id");
    rt.ime(rune::Ime::Commit("demo-video-v1".into()));
    rt.frame(0.02);
    click(&mut rt, "cfg-model-save");
    assert!(rt.find("cfg-model-dialog").is_none());
    visible(&rt, "cfg-model-row-0", size);
    click(&mut rt, "model-edit-0");
    visible(&rt, "cfg-model-dialog", size);
    visible(&rt, "cfg-model-mod-1", size);
    click(&mut rt, "cfg-model-mod-1");
    click(&mut rt, "cfg-model-adv-toggle");
    assert!(rt.find("cfg-model-adv-body").is_some());
    let (sx, sy) = rt.find("cfg-model-dialog-scroll").unwrap();
    rt.wheel(sx, sy, -320.);
    rt.frame(0.05);
    visible(&rt, "cfg-model-ratios", size);
    visible(&rt, "cfg-model-audio-0", size);
    click(&mut rt, "cfg-model-make-default");
    // Escape closes model modal before closing Settings.
    press_esc(&mut rt);
    assert!(rt.find("cfg-model-dialog").is_none());
    assert!(rt.find("settings-view").is_some());
    click(&mut rt, "model-remove-0");
    assert!(rt.find("cfg-model-row-0").is_none());

    // Escape from clean state exits full-window Settings back to workspace.
    press_esc(&mut rt);
    assert!(rt.find("settings-view").is_none());
    assert_eq!(rt.state.jobs.receipts().count(), 0);
    let _ = std::fs::remove_dir_all(lib);
}

#[test]
fn chat_presets_mixed_catalog_plugin_preview_and_video_cascade() {
    if !isolated_device::in_private_device(
        "chat_presets_mixed_catalog_plugin_preview_and_video_cascade",
    ) {
        return;
    }
    use paida_generation::{
        AudioControl, Capability, Driver, ModelEntry, ModelModality, ModelSource, TextModel,
        VideoProfile, chat::ChatProtocol, install_plugin, provider_quote,
    };
    use std::sync::atomic::AtomicBool;

    let lib = std::env::temp_dir().join(format!(
        "paida-connect-ui-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&lib).unwrap();
    let mut studio = Studio::home(lib.clone());

    // Load real synthetic example plugin (pure in-memory validate, zero network).
    let plugin_src = include_str!("../plugins/creative-provider/provider.js").to_owned();
    let mut plugin_profile = install_plugin(plugin_src.clone(), "plugin-demo-1".into()).unwrap();
    plugin_profile.base_url = "https://plugin.example/v1".into();
    let plugin_sha = plugin_profile.plugin.as_ref().unwrap().sha256.clone();
    let summary_json = plugin_profile.summary().to_string();
    assert!(!summary_json.contains("globalThis.paida"));
    assert!(!summary_json.contains(&plugin_sha));

    // Verify metadata-only provider_quote distinguishes priced vs unknown.
    let stop = AtomicBool::new(false);
    let priced = provider_quote(
        &plugin_profile,
        &serde_json::json!({
            "model": "generic-video-v1",
            "capability": "video",
            "seconds": 5,
            "resolution": "1080p",
            "generate_audio": true
        }),
        &stop,
    )
    .unwrap();
    assert!(priced.is_some_and(|q| q.amount > 0.0));
    let unknown = provider_quote(
        &plugin_profile,
        &serde_json::json!({
            "model": "nonexistent-model",
            "capability": "video"
        }),
        &stop,
    )
    .unwrap();
    assert!(unknown.is_none());

    // Build mixed catalog provider with Text, Audio, Image, and Video (with video_profiles).
    let mut mixed = paida_generation::Profile::new(Driver::Openai, "mixed-1".into());
    mixed.name = "混合网关".into();
    mixed.base_url = "https://gateway.example/team/v1".into();
    mixed.auth_header = "X-Custom-Key".into();
    mixed.model = "img-only".into();
    mixed.capabilities = vec![
        Capability::Chat,
        Capability::Speech,
        Capability::Image,
        Capability::Video,
    ];
    mixed.models = vec![
        ModelEntry {
            id: "chat-resp".into(),
            label: "对话 Responses".into(),
            enabled: true,
            modality: ModelModality::Text,
            source: ModelSource::Manual,
            capabilities: vec![Capability::Chat],
            audio_control: AudioControl::Unknown,
            aspect_ratios: vec![],
            resolutions: vec![],
            image_profiles: vec![],
            edit_profiles: vec![],
            durations: vec![],
            max_input_images: None,
            max_input_videos: None,
            unlisted: false,
            text_model: Some(TextModel {
                protocol: ChatProtocol::Responses,
                supports_vision: true,
                supports_tools: true,
                context_window: Some(128_000),
                max_output_tokens: Some(8_192),
                advanced: None,
            }),
            voices: vec![],
            tela: None,
            video_profiles: vec![],
        },
        ModelEntry {
            id: "speech-tts".into(),
            label: "独立语音".into(),
            enabled: true,
            modality: ModelModality::Audio,
            source: ModelSource::Manual,
            capabilities: vec![Capability::Speech],
            audio_control: AudioControl::Unknown,
            aspect_ratios: vec![],
            resolutions: vec![],
            image_profiles: vec![],
            edit_profiles: vec![],
            durations: vec![],
            max_input_images: None,
            max_input_videos: None,
            unlisted: false,
            text_model: None,
            voices: vec!["bright".into(), "calm".into()],
            tela: None,
            video_profiles: vec![],
        },
        ModelEntry::new("img-only".into(), ModelModality::Image),
        ModelEntry {
            id: "vid-prof".into(),
            label: "约束视频".into(),
            enabled: true,
            modality: ModelModality::Video,
            source: ModelSource::Manual,
            capabilities: vec![Capability::Video],
            audio_control: AudioControl::Toggle,
            aspect_ratios: vec![],
            resolutions: vec![],
            image_profiles: vec![],
            edit_profiles: vec![],
            durations: vec![],
            max_input_images: Some(2),
            max_input_videos: None,
            unlisted: false,
            text_model: None,
            voices: vec![],
            tela: None,
            video_profiles: vec![
                VideoProfile {
                    seconds: 5,
                    resolution: "1080p".into(),
                    aspect_ratios: vec!["16:9".into(), "9:16".into()],
                },
                VideoProfile {
                    seconds: 10,
                    resolution: "720p".into(),
                    aspect_ratios: vec!["16:9".into(), "1:1".into()],
                },
            ],
        },
    ];
    studio.session.services = Catalogue::new(Settings {
        version: 1,
        services: vec![mixed, plugin_profile],
        defaults: [(Capability::Image, "mixed-1".into())]
            .into_iter()
            .collect(),
    })
    .unwrap();

    let size = (1370., 932.);
    let mut rt = Runtime::new(studio, view, size, Env::new(true, 1.));
    for _ in 0..4 {
        rt.frame(0.05);
    }

    // 1. Verify strict picker excludes Text and Audio models from Image & Video pickers.
    click(&mut rt, "nav-create-image");
    click(&mut rt, "create-model-btn");
    assert!(rt.find("create-model-opt-0").is_some());
    assert!(rt.find("create-model-opt-1").is_some()); // plugin image model
    // Searching for text or audio model IDs must yield zero matches in image picker.
    click(&mut rt, "model-search");
    rt.ime(rune::Ime::Commit("chat-resp".into()));
    rt.frame(0.02);
    assert!(rt.find("create-model-opt-0").is_none());
    click(&mut rt, "create-open-providers");
    visible(&rt, "providers-settings-pane", size);

    // 2. Verify Settings at 1370x932 in Day and Night, plus chat presets in TextModels & JS plugin in MediaModels.
    click(&mut rt, "settings-sec-appearance");
    click(&mut rt, "appearance-day");
    click(&mut rt, "settings-text-models");
    visible(&rt, "provider-editor-card", size);
    click(&mut rt, "cfg-preset-open");
    visible(&rt, "cfg-add-chat-preset-openai-chat", size);
    visible(&rt, "cfg-add-chat-preset-anthropic-chat", size);
    click(&mut rt, "cfg-add-chat-preset-anthropic-chat");
    visible(&rt, "cfg-address", size);
    assert_eq!(rt.state.jobs.receipts().count(), 0);

    // 3. Verify Night theme & wheel isolation inside settings card.
    click(&mut rt, "settings-sec-appearance");
    click(&mut rt, "appearance-night");
    click(&mut rt, "settings-media-models");
    let before_offset = rt.state.board.view.offset;
    let before_zoom = rt.state.board.view.zoom;
    rt.wheel(760., 480., -180.);
    rt.frame(0.02);
    assert_eq!(rt.state.board.view.offset, before_offset);
    assert_eq!(rt.state.board.view.zoom, before_zoom);

    // 4. Verify compact 840x560 layout in Night theme without overflow.
    let mut studio_compact = Studio::home(lib.clone());
    studio_compact.session.services = rt.state.session.services.clone();
    let mut rt_compact = Runtime::new(studio_compact, view, (840., 560.), Env::new(true, 1.));
    for _ in 0..4 {
        rt_compact.frame(0.05);
    }
    click(&mut rt_compact, "preferences");
    click(&mut rt_compact, "appearance-night");
    click(&mut rt_compact, "settings-media-models");
    visible(&rt_compact, "settings-view", (840., 560.));
    visible(&rt_compact, "provider-editor-card", (840., 560.));

    // 5. Verify video_profiles cascade in standalone Video creation page.
    click(&mut rt, "settings-back");
    click(&mut rt, "fixed-home");
    click(&mut rt, "nav-create-video");
    click(&mut rt, "create-model-btn");
    click(&mut rt, "model-search");
    for _ in 0..9 {
        rt.key(rune::KeyEvent {
            key: rune::Key::Backspace,
            mods: rune::Mods::default(),
        });
    }
    rt.frame(0.02);
    click(&mut rt, "create-model-opt-0"); // 约束视频 (5s->1080p:[16:9,9:16], 10s->720p:[16:9,1:1])
    click(&mut rt, "create-duration-btn");
    click(&mut rt, "create-dur-10");
    // Open Ratio popover and verify 720p is active and 10s combo reconciled away from 1080p.
    click(&mut rt, "create-ratio-btn");
    visible(&rt, "create-popover-ratio", size);
    let _ = rt.find("create-res-0").expect("legal 720p option visible");
    assert!(
        rt.find("create-res-2").is_none(),
        "only legal 720p + custom should show for 10s video profile"
    );

    // 6. Verify plugin entry summary exposes fingerprint only, never raw JS source.
    assert!(plugin_sha.len() == 64);
    assert!(!plugin_src.contains("API_KEY_SECRET_EXAMPLE"));
    assert_eq!(rt.state.jobs.receipts().count(), 0);
    let _ = std::fs::remove_dir_all(lib);
}

#[test]
fn managed_catalogue_disables_settings_mutations() {
    if !isolated_device::in_private_device("managed_catalogue_disables_settings_mutations") {
        return;
    }
    let lib = std::env::temp_dir().join(format!(
        "paida-managed-ui-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&lib).unwrap();
    let mut studio = Studio::home(lib.clone());
    let config: Settings = serde_json::from_str(include_str!(
        "../examples/generation/generation.example.json"
    ))
    .unwrap();
    let mut cat = Catalogue::new(config).unwrap();
    cat.managed = true;
    studio.session.services = cat;
    let size = (1370., 932.);
    let mut rt = Runtime::new(studio, view, size, Env::new(true, 1.));
    for _ in 0..4 {
        rt.frame(0.05);
    }
    click(&mut rt, "preferences");
    click(&mut rt, "settings-media-models");
    visible(&rt, "providers-settings-pane", size);
    assert!(rt.find("cfg-save").is_none());
    assert!(rt.find("cfg-preset-open").is_none());
    let _ = std::fs::remove_dir_all(lib);
}
