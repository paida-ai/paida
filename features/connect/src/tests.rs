use super::*;
use paida_kit::chat::DiscoveredModel;

struct MockConnectHost {
    state: ConnectState,
    providers: Vec<PickerProvider>,
    host_events: Vec<HostEvent>,
    effects: Vec<ConnectEffect>,
}

impl HostFeedback for MockConnectHost {
    fn emit(&mut self, event: HostEvent) {
        self.host_events.push(event);
    }
}

impl ConnectHost for MockConnectHost {
    fn connect_state(&self) -> &ConnectState {
        &self.state
    }
    fn connect_state_mut(&mut self) -> &mut ConnectState {
        &mut self.state
    }
    fn providers(&self) -> &[PickerProvider] {
        &self.providers
    }
    fn on_connect_effect(&mut self, effect: ConnectEffect) {
        self.effects.push(effect);
    }
}

fn sample_providers() -> Vec<PickerProvider> {
    vec![PickerProvider {
        id: "mixed".into(),
        name: "Mixed Provider".into(),
        driver_label: "OpenAI 兼容".into(),
        enabled: true,
        is_plugin: false,
        models: vec![
            PickerModel {
                id: "chat-1".into(),
                label: "Chat One".into(),
                modality: PickerModality::Text,
                capabilities: vec![PickerCapability::Chat],
                protocol: Some(ChatProtocol::Responses),
                tags: vec!["工具".into()],
                unlisted: false,
            },
            PickerModel {
                id: "tts-1".into(),
                label: "Speech One".into(),
                modality: PickerModality::Audio,
                capabilities: vec![PickerCapability::Speech],
                protocol: None,
                tags: vec![],
                unlisted: false,
            },
            PickerModel {
                id: "img-1".into(),
                label: "Image One".into(),
                modality: PickerModality::Image,
                capabilities: vec![PickerCapability::Image, PickerCapability::Edit],
                protocol: None,
                tags: vec![],
                unlisted: false,
            },
            PickerModel {
                id: "vid-1".into(),
                label: "Video One".into(),
                modality: PickerModality::Video,
                capabilities: vec![PickerCapability::Video, PickerCapability::ImageToVideo],
                protocol: None,
                tags: vec![],
                unlisted: false,
            },
        ],
    }]
}

#[test]
fn picker_never_leaks_text_or_audio_into_image_or_video() {
    let providers = sample_providers();
    let picker = PickerState::default();

    let img_groups = picker.groups_for_modality(&providers, PickerModality::Image);
    assert_eq!(img_groups.len(), 1);
    assert_eq!(
        img_groups[0]
            .models
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        vec!["img-1"]
    );

    let vid_groups = picker.groups_for_modality(&providers, PickerModality::Video);
    assert_eq!(
        vid_groups[0]
            .models
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        vec!["vid-1"]
    );

    let chat_groups = picker.groups_for_capability(&providers, PickerCapability::Chat);
    assert_eq!(
        chat_groups[0]
            .models
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        vec!["chat-1"]
    );

    let speech_groups = picker.groups_for_capability(&providers, PickerCapability::Speech);
    assert_eq!(
        speech_groups[0]
            .models
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        vec!["tts-1"]
    );

    // Unified image+video model appears in both Image and Video pickers, never Text/Audio.
    let mut unified_providers = providers;
    unified_providers[0].models.push(PickerModel {
        id: "h3-unified".into(),
        label: "H3 Unified".into(),
        modality: PickerModality::Video,
        capabilities: vec![
            PickerCapability::Image,
            PickerCapability::Video,
            PickerCapability::ImageToVideo,
        ],
        protocol: None,
        tags: vec!["含音频".into()],
        unlisted: false,
    });
    assert_eq!(
        picker.groups_for_modality(&unified_providers, PickerModality::Image)[0]
            .models
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        vec!["img-1", "h3-unified"]
    );
    assert_eq!(
        picker.groups_for_modality(&unified_providers, PickerModality::Video)[0]
            .models
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        vec!["vid-1", "h3-unified"]
    );
    assert!(
        !unified_providers[0]
            .models
            .last()
            .unwrap()
            .matches_modality(PickerModality::Audio)
    );
}

#[test]
fn video_cascade_blocks_illegal_cross_products_and_reconciles() {
    let cascade = VideoCascade {
        profiles: vec![
            VideoProfileView {
                seconds: 5,
                resolution: "1080p".into(),
                aspect_ratios: vec!["16:9".into(), "9:16".into()],
            },
            VideoProfileView {
                seconds: 10,
                resolution: "720p".into(),
                aspect_ratios: vec!["16:9".into(), "1:1".into()],
            },
        ],
        fallback_durations: vec![],
        fallback_resolutions: vec![],
        fallback_ratios: vec![],
        supports_audio_toggle: true,
    };

    assert_eq!(cascade.legal_durations(), vec![5, 10]);
    assert_eq!(cascade.legal_resolutions(Some(5)), vec!["1080p"]);
    assert_eq!(cascade.legal_resolutions(Some(10)), vec!["720p"]);
    assert!(!cascade.is_valid_combo(Some(10), Some("1080p"), Some("16:9")));
    assert!(cascade.is_valid_combo(Some(10), Some("720p"), Some("1:1")));

    let mut sel = VideoSelection {
        seconds: Some(5),
        resolution: Some("1080p".into()),
        aspect_ratio: Some("9:16".into()),
        generate_audio: Some(true),
    };
    sel.apply_duration(Some(10), &cascade);
    assert_eq!(sel.resolution.as_deref(), Some("720p"));
    assert_eq!(sel.aspect_ratio.as_deref(), Some("16:9"));
    // Attempting an illegal ratio must be ignored.
    sel.apply_ratio(Some("9:16".into()), &cascade);
    assert_eq!(sel.aspect_ratio.as_deref(), Some("16:9"));
}

#[test]
fn quote_distinguishes_unknown_from_free_and_priced() {
    assert!(!QuoteState::NotApplicable.is_free());
    assert!(QuoteState::NotApplicable.is_unknown());
    assert!(!QuoteState::Unknown.is_free());
    assert!(QuoteState::Unknown.is_unknown());

    let free = QuoteState::from_estimate(Some((0.0, "USD".into(), None)));
    assert!(free.is_free());
    assert!(!free.is_unknown());
    assert!(free.display_label().contains("免费"));

    let unknown = QuoteState::from_estimate(None);
    assert_eq!(unknown, QuoteState::Unknown);
    assert!(unknown.display_label().contains("未知"));

    let neg = QuoteState::from_estimate(Some((-1.0, "USD".into(), None)));
    assert_eq!(neg, QuoteState::Unknown);

    let priced = QuoteState::from_estimate(Some((0.125, "USD".into(), Some("5s 1080p".into()))));
    assert!(!priced.is_free());
    assert!(priced.display_label().contains("0.1250 USD"));
}

#[test]
fn directory_preview_skips_manual_overrides_and_missing_caps() {
    let mut dir = DirectoryState::default();
    let chat = DiscoveredModel {
        id: "model-a".into(),
        label: "Model A".into(),
        context_window: Some(128_000),
        max_output_tokens: Some(8192),
        supports_tools: Some(true),
        supports_vision: Some(false),
        hints: Default::default(),
        owned_by: Some("acme".into()),
    };
    dir.replace(
        DiscoverySource::ChatModels(ChatProtocol::ChatCompletions),
        vec![
            DirectoryEntry::from_chat_model(chat, ChatProtocol::ChatCompletions, false, false),
            DirectoryEntry {
                id: "manual-locked".into(),
                label: "Manual".into(),
                modality: Some(PickerModality::Image),
                has_explicit_capabilities: true,
                supports_vision: None,
                supports_tools: None,
                context_window: None,
                max_output_tokens: None,
                protocol: None,
                tags: vec![],
                already_configured: true,
                manual_override: true,
                unlisted: false,
                owned_by: None,
            },
            DirectoryEntry {
                id: "mystery-id".into(),
                label: "Mystery".into(),
                modality: None,
                has_explicit_capabilities: false,
                supports_vision: None,
                supports_tools: None,
                context_window: None,
                max_output_tokens: None,
                protocol: None,
                tags: vec![],
                already_configured: false,
                manual_override: false,
                unlisted: false,
                owned_by: None,
            },
        ],
        "ok".into(),
        None,
    );
    dir.select_all_eligible();
    assert_eq!(dir.selected_ids(), vec!["model-a"]);
    dir.toggle_selected("manual-locked");
    assert!(!dir.is_selected("manual-locked"));
}

#[test]
fn dispatch_via_object_safe_host_selects_and_refreshes_quote() {
    let mut host = MockConnectHost {
        state: ConnectState::default(),
        providers: sample_providers(),
        host_events: Vec::new(),
        effects: Vec::new(),
    };
    dispatch(
        &mut host,
        ConnectEvent::SelectModel {
            service_id: "mixed".into(),
            model_id: "nonexistent".into(),
        },
    );
    assert!(host.effects.is_empty());

    dispatch(
        &mut host,
        ConnectEvent::SelectModel {
            service_id: "mixed".into(),
            model_id: "vid-1".into(),
        },
    );
    assert_eq!(
        host.effects,
        vec![
            ConnectEffect::ModelSelected {
                service_id: "mixed".into(),
                model_id: "vid-1".into(),
            },
            ConnectEffect::RefreshQuote,
        ]
    );
}

#[test]
fn discovery_source_labels_use_concise_protocol_names() {
    assert_eq!(
        DiscoverySource::ChatModels(ChatProtocol::ChatCompletions).label(),
        "Chat 目录"
    );
    assert_eq!(
        DiscoverySource::ChatModels(ChatProtocol::Responses).label(),
        "Responses 目录"
    );
    assert_eq!(
        DiscoverySource::ChatModels(ChatProtocol::AnthropicMessages).label(),
        "Messages 目录"
    );
}
