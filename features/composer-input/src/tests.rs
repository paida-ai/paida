use super::*;

struct MockHost {
    state: ComposerState,
    events: Vec<HostEvent>,
}

impl HostFeedback for MockHost {
    fn emit(&mut self, event: HostEvent) {
        self.events.push(event);
    }
}

impl ComposerHost for MockHost {
    fn composer_mut(&mut self) -> &mut ComposerState {
        &mut self.state
    }
}

fn models() -> Vec<ModelChoice> {
    vec![
        ModelChoice {
            service_id: "p1".into(),
            service_name: "服务一".into(),
            model_id: "m-text".into(),
            model_label: "基础文本".into(),
            provider_default: true,
            supports_vision: false,
            supports_tools: false,
            reasoning_levels: Vec::new(),
        },
        ModelChoice {
            service_id: "p2".into(),
            service_name: "服务二".into(),
            model_id: "m-full".into(),
            model_label: "多模态导演".into(),
            provider_default: true,
            supports_vision: true,
            supports_tools: true,
            reasoning_levels: vec!["low".into(), "high".into()],
        },
    ]
}

#[test]
fn defaults_to_notes_when_unconfigured_and_chat_when_configured() {
    let mut host = MockHost {
        state: ComposerState::default(),
        events: Vec::new(),
    };
    assert_eq!(host.state.mode(), ComposerMode::Notes);
    let fx = step(&mut host, ComposerEvent::SetMode(ComposerMode::Chat));
    assert!(matches!(fx.as_slice(), [ComposerEffect::ShowBlocked(_)]));
    assert_eq!(host.state.mode(), ComposerMode::Notes);

    host.state.sync_catalog(models(), Some("p2".into()));
    assert_eq!(host.state.mode(), ComposerMode::Chat);
    assert_eq!(
        host.state.active_model().map(|m| m.model_id.as_str()),
        Some("m-full")
    );

    step(&mut host, ComposerEvent::SetMode(ComposerMode::Notes));
    host.state.sync_catalog(models(), Some("p2".into()));
    assert_eq!(host.state.mode(), ComposerMode::Notes);
}

#[test]
fn one_submit_dispatches_once_with_the_active_model_and_only_selected_media() {
    let mut host = MockHost {
        state: ComposerState::default(),
        events: Vec::new(),
    };
    host.state.sync_catalog_rev(models(), Some("p2".into()), 1);
    let plain = DraftSnapshot {
        text: "完善这段对白".into(),
        ..Default::default()
    };
    let refs = DraftSnapshot {
        text: "结合画面改写台词".into(),
        image_ref_count: 1,
        audio_ref_count: 1,
        ref_count: 2,
        ..Default::default()
    };
    for draft in [plain, refs.clone()] {
        assert_eq!(host.state.availability(&draft).action, SendAction::SendChat);
        assert_eq!(
            step(&mut host, ComposerEvent::Submit(draft)),
            vec![ComposerEffect::DispatchChat {
                service_id: "p2".into(),
                model_id: "m-full".into(),
                include_images: false,
                tools_enabled: false,
                reasoning_level: None,
            }]
        );
    }
    for event in [
        ComposerEvent::ToggleImages,
        ComposerEvent::ToggleTools,
        ComposerEvent::ChooseReasoning(Some("high".into())),
    ] {
        assert!(step(&mut host, event).is_empty());
    }
    assert_eq!(
        step(&mut host, ComposerEvent::Submit(refs)),
        vec![ComposerEffect::DispatchChat {
            service_id: "p2".into(),
            model_id: "m-full".into(),
            include_images: true,
            tools_enabled: true,
            reasoning_level: Some("high".into()),
        }]
    );
}

#[test]
fn empty_drafts_stale_refs_and_repeated_submit_during_streaming_do_not_send() {
    let mut host = MockHost {
        state: ComposerState::default(),
        events: Vec::new(),
    };
    host.state.sync_catalog(models(), None);
    for draft in [
        DraftSnapshot::default(),
        DraftSnapshot {
            text: "续写".into(),
            deleted_ref_count: 1,
            ..Default::default()
        },
    ] {
        assert!(!host.state.availability(&draft).enabled);
        assert!(matches!(
            step(&mut host, ComposerEvent::Submit(draft)).as_slice(),
            [ComposerEffect::ShowBlocked(_)]
        ));
    }
    let busy = DraftSnapshot {
        text: "下一条".into(),
        busy: true,
        ..Default::default()
    };
    assert_eq!(host.state.availability(&busy).action, SendAction::Stop);
    assert!(step(&mut host, ComposerEvent::Submit(busy)).is_empty());
    assert_eq!(
        step(&mut host, ComposerEvent::Stop),
        vec![ComposerEffect::StopActive]
    );
}

#[test]
fn project_thread_endpoint_and_model_changes_reset_outbound_options() {
    let mut state = ComposerState::default();
    let default = Some("p2".to_string());
    let mut context = ThreadContext {
        project_key: "p".into(),
        ..Default::default()
    };
    state.sync_catalog_rev(models(), default.clone(), 1);
    state.sync_context(context.clone());
    let select = |s: &mut ComposerState| {
        assert!(s.toggle_images());
        assert!(s.toggle_tools());
    };
    let text_only = |s: &ComposerState| {
        assert!(!s.include_images());
        assert!(!s.tools_enabled());
    };
    select(&mut state);
    context.thread_id = Some(1);
    context.thread_service = Some("p2".into());
    context.thread_model = Some("m-full".into());
    state.bind_sent_thread(context.clone());
    state.sync_context(context.clone());
    assert!(state.include_images() && state.tools_enabled());
    state.sync_catalog_rev(models(), default.clone(), 2);
    text_only(&state);
    select(&mut state);
    context.thread_id = Some(2);
    state.sync_context(context.clone());
    text_only(&state);
    select(&mut state);
    context.project_key = "another".into();
    state.sync_context(context);
    text_only(&state);
    select(&mut state);
    let mut refreshed = models();
    refreshed[0].supports_vision = true;
    refreshed[0].supports_tools = true;
    state.sync_catalog(refreshed, default);
    assert!(state.select_model("p1", "m-text"));
    text_only(&state);
    assert!(state.select_model("p2", "m-full"));
    text_only(&state);
    select(&mut state);
    state.sync_catalog(Vec::new(), None);
    text_only(&state);
    state.sync_catalog(models(), Some("p2".to_owned()));
    text_only(&state);
}

#[test]
fn reasoning_level_is_scoped_to_the_selected_model_and_sent_turn() {
    let mut host = MockHost {
        state: ComposerState::default(),
        events: Vec::new(),
    };
    host.state.sync_catalog(models(), Some("p2".into()));
    let draft = DraftSnapshot {
        text: "镜头".into(),
        ..Default::default()
    };
    assert!(!host.state.choose_reasoning(Some("bad".into())));
    for level in ["low", "high"] {
        let effect = step(
            &mut host,
            ComposerEvent::ChooseReasoning(Some(level.into())),
        );
        assert!(effect.is_empty());
        let effect = step(&mut host, ComposerEvent::Submit(draft.clone()));
        assert!(
            matches!(&effect[..],[ComposerEffect::DispatchChat{reasoning_level:Some(v),..}] if v==level)
        );
    }
    assert!(host.state.select_model("p1", "m-text"));
    assert_eq!(host.state.reasoning_level(), None);
    assert!(host.state.select_model("p2", "m-full"));
    assert_eq!(host.state.reasoning_level(), None);
    assert!(host.state.choose_reasoning(Some("high".into())));
    let mut next = models();
    next[1].reasoning_levels.pop();
    host.state.sync_catalog(next, None);
    assert_eq!(host.state.reasoning_level(), None);
}

#[test]
fn default_text_model_updates_in_a_fresh_composer_but_respects_explicit_or_bound_choices() {
    let mut state = ComposerState::default();
    let preferred = Some("p2".to_owned());
    state.sync_catalog(models(), preferred.clone());
    assert!(state.choose_reasoning(Some("low".into())));
    assert!(state.toggle_images());
    let mut updated = models();
    updated[1].provider_default = false;
    let mut appended = updated[1].clone();
    appended.model_id = "new-default".into();
    appended.provider_default = true;
    updated.push(appended);
    state.sync_catalog(updated.clone(), preferred.clone());
    assert_eq!(state.active_model(), Some(&updated[2]));
    assert_eq!(state.reasoning_level(), None);
    assert!(!state.include_images());

    assert!(state.select_model("p2", "m-full"));
    state.sync_catalog(updated.clone(), preferred.clone());
    assert_eq!(state.active_model(), Some(&updated[1]));
    state.adopt_thread_model("p1", "m-text");
    state.sync_context(ThreadContext {
        thread_id: Some(18),
        thread_service: Some("p1".into()),
        thread_model: Some("m-text".into()),
        ..Default::default()
    });
    state.sync_catalog(updated.clone(), preferred.clone());
    assert_eq!(state.active_model(), Some(&updated[0]));
    state.sync_context(ThreadContext::default());
    assert_eq!(state.active_model(), Some(&updated[2]));
    updated.pop();
    state.sync_catalog(updated.clone(), preferred);
    assert_eq!(state.active_model(), Some(&updated[1]));
}
