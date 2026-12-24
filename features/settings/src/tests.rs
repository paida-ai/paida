use super::*;

struct MockSettingsHost {
    state: SettingsFeatureState,
    managed: bool,
    busy: bool,
    host_events: Vec<HostEvent>,
    effects: Vec<SettingsEffect>,
}

impl HostFeedback for MockSettingsHost {
    fn emit(&mut self, event: HostEvent) {
        self.host_events.push(event);
    }
}

impl SettingsHost for MockSettingsHost {
    fn settings_state(&self) -> &SettingsFeatureState {
        &self.state
    }
    fn settings_state_mut(&mut self) -> &mut SettingsFeatureState {
        &mut self.state
    }
    fn is_managed(&self) -> bool {
        self.managed
    }
    fn has_active_job(&self) -> bool {
        self.busy
    }
    fn on_settings_effect(&mut self, effect: SettingsEffect) {
        self.effects.push(effect);
    }
}

#[test]
fn managed_mode_blocks_all_mutations_and_imports() {
    let mut host = MockSettingsHost {
        state: SettingsFeatureState::default(),
        managed: true,
        busy: false,
        host_events: Vec::new(),
        effects: Vec::new(),
    };
    for ev in [
        SettingsEvent::RequestSave,
        SettingsEvent::RequestRemove,
        SettingsEvent::RequestFetchCatalog,
        SettingsEvent::RequestDiscoverChat(ChatProtocol::ChatCompletions),
        SettingsEvent::RequestRefreshPluginModels,
        SettingsEvent::RequestImportPluginFile { reimport: false },
        SettingsEvent::ApplyStagedPluginPreview,
        SettingsEvent::SetAuthHeader("x-api-key".into()),
    ] {
        dispatch(&mut host, ev);
    }
    assert_eq!(host.effects.len(), 8);
    assert!(
        host.effects
            .iter()
            .all(|e| matches!(e, SettingsEffect::RejectReadOnly(_)))
    );

    // Read-only test probe remains permitted.
    host.effects.clear();
    dispatch(&mut host, SettingsEvent::RequestTestConnection);
    assert_eq!(host.effects, vec![SettingsEffect::TestConnection]);
}

#[test]
fn auth_header_and_custom_prefix_validation() {
    assert!(validate_auth_header("Authorization").is_ok());
    assert!(validate_auth_header("x-api-key").is_ok());
    assert!(validate_auth_header("api-key").is_ok());
    assert!(validate_auth_header("X-Team-Token").is_ok());
    assert!(validate_auth_header("Cookie").is_err());
    assert!(validate_auth_header("").is_err());

    assert_eq!(
        normalize_auth_header("", Some(ChatProtocol::AnthropicMessages)),
        "x-api-key"
    );
    assert_eq!(
        normalize_auth_header("", Some(ChatProtocol::Responses)),
        "Authorization"
    );
    assert_eq!(
        normalize_auth_header("X-Custom-Auth", Some(ChatProtocol::Responses)),
        "X-Custom-Auth"
    );

    assert!(validate_endpoint_prefix("https://proxy.example/team/openai/v1").is_ok());
    assert!(validate_endpoint_prefix("http://127.0.0.1:8080/v1").is_ok());
    assert!(validate_endpoint_prefix("http://remote.example/v1").is_err());
    assert!(validate_endpoint_prefix("https://example.com/v1?key=abc").is_err());
    assert!(validate_endpoint_prefix("https://user:pass@example.com/v1").is_err());

    let hint = endpoint_protocol_hint(
        DriverChoice::Openai,
        "https://api.anthropic.com",
        Some(ChatProtocol::AnthropicMessages),
    );
    assert!(hint.as_deref().is_some_and(|h| h.contains("/v1/messages")));
}

#[test]
fn plugin_preview_and_summary_never_leak_secrets() {
    let preview = PluginPreview {
        profile_id: "plug-1".into(),
        name: "Demo Plugin".into(),
        sha256: "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789".into(),
        model_count: 3,
        previous_sha256: Some(
            "0000000000000000000000000000000000000000000000000000000000000000".into(),
        ),
        is_reimport: true,
    };
    assert!(preview.fingerprint_changed());
    assert!(preview.short_fingerprint().contains('…'));
    let summary = safe_provider_summary(
        "plug-1",
        DriverChoice::Plugin,
        "Authorization",
        Some(&preview.sha256),
    );
    assert!(summary.contains("plug-1"));
    assert!(summary.contains("abcdef012345…23456789"));
    assert!(!summary.contains("sk-"));
}

#[test]
fn model_draft_parsers_validate_voices_durations_and_video_profiles() {
    assert_eq!(
        parse_csv_voices("bright, calm, bright").unwrap(),
        vec!["bright", "calm"]
    );
    assert!(parse_csv_voices("../escape").is_err());
    assert!(parse_csv_voices("https://evil.example/v").is_err());

    assert_eq!(parse_csv_durations("5, 10, 5").unwrap(), vec![5, 10]);
    assert!(parse_csv_durations("0").is_err());
    assert!(parse_csv_durations("601").is_err());

    let draft = VideoProfileDraft {
        seconds: "5".into(),
        resolution: "1080p".into(),
        aspect_ratios: "16:9, 9:16".into(),
    };
    assert_eq!(
        draft.parse().unwrap(),
        (5, "1080p".into(), vec!["16:9".into(), "9:16".into()])
    );
    assert_eq!(parse_opt_u64("128000", "上下文").unwrap(), Some(128000));
    assert!(parse_opt_u64("0", "上下文").is_err());
    assert!(parse_opt_usize("17", "上限", 16).is_err());
}

#[test]
fn close_transient_dismisses_overlay_before_staged_preview() {
    let mut state = SettingsFeatureState {
        overlay: TransientOverlay::EditModel(0),
        staged_plugin: Some(PluginPreview {
            profile_id: "p".into(),
            name: "n".into(),
            sha256: "a".repeat(64),
            model_count: 1,
            previous_sha256: None,
            is_reimport: false,
        }),
        ..Default::default()
    };
    assert!(state.close_transient());
    assert_eq!(state.overlay, TransientOverlay::None);
    assert!(state.staged_plugin.is_some());
    assert!(state.close_transient());
    assert!(state.staged_plugin.is_none());
    assert!(!state.close_transient());
}

#[test]
fn driver_and_protocol_labels_are_clean_and_v1_suffix_never_doubles() {
    for d in DriverChoice::ALL {
        assert!(!d.label().contains("/chat"));
        assert!(!d.label().contains("/images"));
        assert!(!d.label().contains("/videos"));
        assert!(!d.hint().is_empty());
    }
    assert_eq!(
        chat_protocol_short_label(ChatProtocol::ChatCompletions),
        "Chat"
    );
    assert_eq!(
        chat_protocol_short_label(ChatProtocol::Responses),
        "Responses"
    );
    assert_eq!(
        chat_protocol_short_label(ChatProtocol::AnthropicMessages),
        "Messages"
    );

    assert_eq!(
        resolved_discovery_path("http://127.0.0.1:8080/v1", ChatProtocol::ChatCompletions)
            .as_deref(),
        Some("http://127.0.0.1:8080/v1/models")
    );
    assert_eq!(
        resolved_discovery_path("http://127.0.0.1:8080/v1/", ChatProtocol::Responses).as_deref(),
        Some("http://127.0.0.1:8080/v1/models")
    );
    assert_eq!(
        resolved_discovery_path("http://127.0.0.1:8080/v1", ChatProtocol::AnthropicMessages)
            .as_deref(),
        Some("http://127.0.0.1:8080/v1/models")
    );
    assert_eq!(
        resolved_discovery_path(
            "https://proxy.example/team",
            ChatProtocol::AnthropicMessages
        )
        .as_deref(),
        Some("https://proxy.example/team/v1/models")
    );
    assert_eq!(
        resolved_discovery_path(
            "https://proxy.example/team/v1",
            ChatProtocol::ChatCompletions
        )
        .as_deref(),
        Some("https://proxy.example/team/v1/models")
    );
    assert_eq!(
        resolved_discovery_path("http://remote.example/v1", ChatProtocol::ChatCompletions),
        None
    );

    let anth_v1_hint = endpoint_protocol_hint(
        DriverChoice::Openai,
        "https://gateway.example/v1",
        Some(ChatProtocol::AnthropicMessages),
    )
    .unwrap();
    assert!(anth_v1_hint.contains("不会重复 /v1"));

    let preview = PluginPreview {
        profile_id: "p1".into(),
        name: "Sample".into(),
        sha256: "b".repeat(64),
        model_count: 1,
        previous_sha256: None,
        is_reimport: false,
    };
    assert!(preview.sandbox_permissions().len() >= 3);
    assert!(preview.network_policy().contains("不联网"));
}

#[test]
fn validate_new_model_input_rejects_empty_duplicate_and_overlong_labels() {
    assert!(validate_new_model_input("  ", "", &[]).is_err());
    assert!(validate_new_model_input("dup-id", "", &["dup-id"]).is_err());
    assert!(validate_new_model_input("bad\nid", "", &[]).is_err());
    assert!(validate_new_model_input("ok-id", &"字".repeat(81), &[]).is_err());
    let (id, lbl) = validate_new_model_input(" ok-id ", " 导演助手 ", &["other"]).unwrap();
    assert_eq!(id, "ok-id");
    assert_eq!(lbl, "导演助手");
}
