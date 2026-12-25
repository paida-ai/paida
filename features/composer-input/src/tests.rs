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
fn requires_explicit_confirm_by_default_and_reconfirms_on_refs_model_or_scope() {
    let mut host = MockHost {
        state: ComposerState::default(),
        events: Vec::new(),
    };
    host.state.sync_catalog_rev(models(), Some("p2".into()), 1);
    host.state.sync_context(ThreadContext {
        project_key: "proj-a".into(),
        thread_id: Some(10),
        thread_service: Some("p2".into()),
        thread_model: Some("m-full".into()),
    });
    let plain = DraftSnapshot {
        text: "润色镜头".into(),
        ..DraftSnapshot::default()
    };
    let with_image = DraftSnapshot {
        text: "润色镜头".into(),
        ref_count: 1,
        image_ref_count: 1,
        ..DraftSnapshot::default()
    };

    // Default send without opting in ALWAYS requires confirmation on the next turn.
    let fx = step(&mut host, ComposerEvent::Submit(plain.clone()));
    assert!(fx.is_empty());
    assert!(host.state.confirm_open());
    assert!(!host.state.suppress_draft());
    let fx = step(&mut host, ComposerEvent::ConfirmSend(plain.clone()));
    assert_eq!(
        fx,
        vec![ComposerEffect::DispatchChat {
            service_id: "p2".into(),
            model_id: "m-full".into(),
            include_images: false,
            tools_enabled: false,
            reasoning_level: None,
        }]
    );
    assert!(!host.state.confirm_open());
    let fx = step(&mut host, ComposerEvent::Submit(plain.clone()));
    assert!(fx.is_empty());
    assert!(host.state.confirm_open());

    // Explicit opt-in suppresses same-scope plain-text confirmations in this thread.
    step(
        &mut host,
        ComposerEvent::ToggleSuppressPlainText(plain.clone()),
    );
    assert!(host.state.suppress_draft());
    step(&mut host, ComposerEvent::ConfirmSend(plain.clone()));
    let fx = step(&mut host, ComposerEvent::Submit(plain.clone()));
    assert!(matches!(
        fx.as_slice(),
        [ComposerEffect::DispatchChat { .. }]
    ));

    // Any reference, including text/audio/image, forces re-confirmation and forbids opt-in.
    let with_text_ref = DraftSnapshot {
        text: "引用文本".into(),
        ref_count: 1,
        ..DraftSnapshot::default()
    };
    assert!(!host.state.can_suppress_plain_text(&with_text_ref));
    assert!(host.state.needs_confirm(&with_text_ref));
    let fx = step(&mut host, ComposerEvent::Submit(with_image.clone()));
    assert!(fx.is_empty());
    assert!(host.state.confirm_open());
    step(
        &mut host,
        ComposerEvent::ToggleSuppressPlainText(with_image.clone()),
    );
    assert!(!host.state.suppress_draft());
    step(&mut host, ComposerEvent::ConfirmSend(with_image.clone()));
    assert!(host.state.needs_confirm(&with_image));
    assert!(host.state.needs_confirm(&plain));

    // Switching to text-only model clamps capabilities and clears consent.
    step(
        &mut host,
        ComposerEvent::SelectModel {
            service_id: "p1".into(),
            model_id: "m-text".into(),
        },
    );
    assert!(!host.state.include_images());
    assert!(!host.state.tools_enabled());
    assert!(host.state.needs_confirm(&plain));

    // Audio refs send safe text metadata only and always require confirmation.
    let audio = DraftSnapshot {
        text: "参考音频".into(),
        ref_count: 1,
        audio_ref_count: 1,
        ..DraftSnapshot::default()
    };
    let audio_ready = host.state.availability(&audio);
    assert!(audio_ready.enabled);
    assert_eq!(audio_ready.action, SendAction::OpenConfirm);
    assert!(!host.state.can_suppress_plain_text(&audio));

    // Deleted/stale refs remain blocked in chat mode.
    let deleted = DraftSnapshot {
        deleted_ref_count: 1,
        ..with_image
    };
    let blocked = host.state.availability(&deleted);
    assert!(!blocked.enabled);
    assert!(blocked.reason.is_some());

    // Expanding to images or tools clears prior opt-in even if toggled back off.
    host.state.sync_context(ThreadContext {
        project_key: "proj-a".into(),
        thread_id: Some(11),
        thread_service: Some("p2".into()),
        thread_model: Some("m-full".into()),
    });
    step(
        &mut host,
        ComposerEvent::SelectModel {
            service_id: "p2".into(),
            model_id: "m-full".into(),
        },
    );
    step(&mut host, ComposerEvent::Submit(plain.clone()));
    step(
        &mut host,
        ComposerEvent::ToggleSuppressPlainText(plain.clone()),
    );
    step(&mut host, ComposerEvent::ConfirmSend(plain.clone()));
    assert!(!host.state.needs_confirm(&plain));

    step(&mut host, ComposerEvent::ToggleImages);
    assert!(host.state.needs_confirm(&plain));
    step(&mut host, ComposerEvent::ToggleImages);
    assert!(host.state.needs_confirm(&plain));

    step(&mut host, ComposerEvent::Submit(plain.clone()));
    step(
        &mut host,
        ComposerEvent::ToggleSuppressPlainText(plain.clone()),
    );
    step(&mut host, ComposerEvent::ConfirmSend(plain.clone()));
    assert!(!host.state.needs_confirm(&plain));

    step(&mut host, ComposerEvent::ToggleTools);
    assert!(host.state.needs_confirm(&plain));
    step(&mut host, ComposerEvent::ToggleTools);
    assert!(host.state.needs_confirm(&plain));
}

#[test]
fn opt_in_suppression_never_crosses_reload_project_thread_owner_or_restart() {
    let mut host = MockHost {
        state: ComposerState::default(),
        events: Vec::new(),
    };
    let plain = DraftSnapshot {
        text: "继续完善对白".into(),
        ..DraftSnapshot::default()
    };
    host.state
        .sync_catalog_rev(models(), Some("p2".into()), 100);
    host.state.sync_context(ThreadContext {
        project_key: "proj-a".into(),
        thread_id: None,
        thread_service: None,
        thread_model: None,
    });

    // Opt in on a brand new thread, then bind the created thread ID on success.
    step(&mut host, ComposerEvent::Submit(plain.clone()));
    step(
        &mut host,
        ComposerEvent::ToggleSuppressPlainText(plain.clone()),
    );
    step(&mut host, ComposerEvent::ConfirmSend(plain.clone()));
    host.state.bind_sent_thread(ThreadContext {
        project_key: "proj-a".into(),
        thread_id: Some(7),
        thread_service: Some("p2".into()),
        thread_model: Some("m-full".into()),
    });
    assert!(!host.state.needs_confirm(&plain));

    // Config/endpoint reload clears suppression even when visible models match.
    host.state
        .sync_catalog_rev(models(), Some("p2".into()), 200);
    assert!(host.state.needs_confirm(&plain));

    // Re-opt-in, then thread switch clears suppression permanently.
    step(&mut host, ComposerEvent::Submit(plain.clone()));
    step(
        &mut host,
        ComposerEvent::ToggleSuppressPlainText(plain.clone()),
    );
    step(&mut host, ComposerEvent::ConfirmSend(plain.clone()));
    assert!(!host.state.needs_confirm(&plain));
    host.state.sync_context(ThreadContext {
        project_key: "proj-a".into(),
        thread_id: Some(8),
        thread_service: Some("p2".into()),
        thread_model: Some("m-full".into()),
    });
    assert!(host.state.needs_confirm(&plain));

    // Switching back does not resurrect suppression.
    host.state.sync_context(ThreadContext {
        project_key: "proj-a".into(),
        thread_id: Some(7),
        thread_service: Some("p2".into()),
        thread_model: Some("m-full".into()),
    });
    assert!(host.state.needs_confirm(&plain));

    // Project switch clears suppression.
    step(&mut host, ComposerEvent::Submit(plain.clone()));
    step(
        &mut host,
        ComposerEvent::ToggleSuppressPlainText(plain.clone()),
    );
    step(&mut host, ComposerEvent::ConfirmSend(plain.clone()));
    assert!(!host.state.needs_confirm(&plain));
    host.state.sync_context(ThreadContext {
        project_key: "proj-b".into(),
        thread_id: Some(7),
        thread_service: Some("p2".into()),
        thread_model: Some("m-full".into()),
    });
    assert!(host.state.needs_confirm(&plain));

    // Thread belonging to another provider blocks suppression even if opted in.
    host.state.sync_context(ThreadContext {
        project_key: "proj-b".into(),
        thread_id: Some(9),
        thread_service: Some("p1".into()),
        thread_model: Some("m-text".into()),
    });
    assert!(host.state.thread_belongs_to_other_model());
    assert!(!host.state.can_suppress_plain_text(&plain));
    step(&mut host, ComposerEvent::Submit(plain.clone()));
    step(
        &mut host,
        ComposerEvent::ToggleSuppressPlainText(plain.clone()),
    );
    assert!(!host.state.suppress_draft());
    step(&mut host, ComposerEvent::ConfirmSend(plain.clone()));
    assert!(host.state.needs_confirm(&plain));

    // Restart (fresh default state) always confirms again.
    let mut fresh = ComposerState::default();
    fresh.sync_catalog_rev(models(), Some("p2".into()), 200);
    fresh.sync_context(ThreadContext {
        project_key: "proj-a".into(),
        thread_id: Some(7),
        thread_service: Some("p2".into()),
        thread_model: Some("m-full".into()),
    });
    assert!(fresh.needs_confirm(&plain));
}

#[test]
fn reasoning_level_is_scoped_to_the_selected_model_and_confirmation() {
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
    assert!(host.state.choose_reasoning(Some("low".into())));
    step(&mut host, ComposerEvent::Submit(draft.clone()));
    assert!(host.state.confirm_open());
    step(
        &mut host,
        ComposerEvent::ChooseReasoning(Some("high".into())),
    );
    assert!(!host.state.confirm_open());
    step(&mut host, ComposerEvent::Submit(draft.clone()));
    let effect = step(&mut host, ComposerEvent::ConfirmSend(draft));
    assert!(
        matches!(&effect[..],[ComposerEffect::DispatchChat{reasoning_level:Some(v),..}] if v=="high")
    );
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
