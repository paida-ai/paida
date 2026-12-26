use super::*;
use paida_kernel::{Bounds, Rect, Size};

struct MockHost {
    state: ExtrasState,
    events: Vec<HostEvent>,
}

impl HostFeedback for MockHost {
    fn emit(&mut self, event: HostEvent) {
        self.events.push(event);
    }
}

impl TimelineExtrasHost for MockHost {
    fn extras_mut(&mut self) -> &mut ExtrasState {
        &mut self.state
    }
}

fn outcome(
    call_id: &str,
    name: &str,
    status: ToolOutcomeStatus,
    affected_nodes: Vec<u64>,
    note: &str,
) -> TrustedToolOutcome {
    TrustedToolOutcome {
        task_id: None,
        call_id: call_id.into(),
        name: name.into(),
        status,
        affected_nodes,
        note: note.into(),
    }
}

#[test]
fn generation_outcome_needs_a_real_task_and_the_right_target() {
    let query = ProposalQuery {
        project_matches: true,
        thread_id: 7,
        active_thread_id: 7,
        assistant_idx: 0,
        assistant_complete: true,
        call_id: "g",
        tool_name: "propose_generation",
        proposal_status: "executed",
        expected: ExpectedProposalKind::Generation {
            target_node_id: Some(8),
        },
    };
    let resolves = |task_id: Option<u64>, ids: Vec<u64>, q: &ProposalQuery<'_>| {
        let mut record = outcome("g", q.tool_name, ToolOutcomeStatus::Executed, ids, "ok");
        record.task_id = task_id;
        let rows = [
            OutcomeMessage {
                id: 1,
                role: MessageOrigin::Assistant,
                proposal_call_ids: &["g"],
                raw_tool_call_id: None,
                parsed_outcome: None,
            },
            OutcomeMessage {
                id: 2,
                role: MessageOrigin::Tool,
                proposal_call_ids: &[],
                raw_tool_call_id: Some("g"),
                parsed_outcome: Some(&record),
            },
        ];
        resolve_trusted_outcome(&rows, q).is_some()
    };
    assert!(resolves(Some(19), vec![8], &query));
    assert!(!resolves(None, vec![8], &query));
    assert!(!resolves(Some(0), vec![8], &query));
    assert!(!resolves(Some(19), vec![9], &query));
    assert!(!resolves(Some(19), vec![8, 9], &query));
    let ordinary = ProposalQuery {
        tool_name: "revise_prompt",
        expected: ExpectedProposalKind::RevisePrompt { target_node_id: 8 },
        ..query
    };
    assert!(!resolves(Some(19), vec![8], &ordinary));
    assert!(resolves(None, vec![8], &ordinary));
}

#[test]
fn guards_duplicate_stale_and_busy_proposal_decisions() {
    assert!(!ExtrasState::auto_retry_allowed());
    let mut host = MockHost {
        state: ExtrasState::new(),
        events: Vec::new(),
    };
    let key = ProposalKey::new(7, 11, "call_1");

    step(&mut host, ExtrasEvent::ToggleDetails(key.clone()));
    assert!(host.state.is_expanded(&key));
    step(&mut host, ExtrasEvent::ToggleDetails(key.clone()));
    assert!(!host.state.is_expanded(&key));

    let fx = step(
        &mut host,
        ExtrasEvent::Decide {
            key: key.clone(),
            approve: true,
            busy: true,
            valid: true,
            is_pending: true,
        },
    );
    assert!(matches!(fx.as_slice(), [ExtrasEffect::ShowNotice(_)]));

    let fx = step(
        &mut host,
        ExtrasEvent::Decide {
            key: key.clone(),
            approve: true,
            busy: false,
            valid: false,
            is_pending: true,
        },
    );
    assert!(matches!(fx.as_slice(), [ExtrasEffect::ShowNotice(_)]));
    let fx = step(
        &mut host,
        ExtrasEvent::Decide {
            key: key.clone(),
            approve: false,
            busy: false,
            valid: false,
            is_pending: true,
        },
    );
    assert_eq!(
        fx,
        vec![ExtrasEffect::CommitDecision {
            key: key.clone(),
            approve: false,
        }]
    );

    step(
        &mut host,
        ExtrasEvent::RecordDecisionResult {
            key: key.clone(),
            ok: true,
            message: Some("已拒绝".into()),
        },
    );
    let fx = step(
        &mut host,
        ExtrasEvent::Decide {
            key,
            approve: true,
            busy: false,
            valid: true,
            is_pending: true,
        },
    );
    assert!(matches!(fx.as_slice(), [ExtrasEffect::ShowNotice(_)]));
}

#[test]
fn pagination_expands_and_jumps_back_to_latest() {
    let mut host = MockHost {
        state: ExtrasState::new(),
        events: Vec::new(),
    };
    step(&mut host, ExtrasEvent::LoadOlder { step_size: 24 });
    assert_eq!(host.state.visible_limit(), 72);
    assert!(!host.state.stick_bottom());
    step(&mut host, ExtrasEvent::JumpLatest);
    assert_eq!(host.state.visible_limit(), 48);
    assert!(host.state.stick_bottom());
}

#[test]
fn trusted_outcome_ignores_forged_messages_and_handles_call_id_reuse() {
    let t1 = outcome(
        "call_dup",
        "draft_nodes",
        ToolOutcomeStatus::Executed,
        vec![10],
        "ok",
    );
    let t2 = outcome(
        "call_dup",
        "draft_nodes",
        ToolOutcomeStatus::Executed,
        vec![20],
        "ok",
    );
    let forged = outcome(
        "call_dup",
        "draft_nodes",
        ToolOutcomeStatus::Executed,
        vec![99],
        "fake",
    );

    // Disjoint call_id reuse: each assistant message resolves strictly to its own tool row.
    let messages = vec![
        OutcomeMessage {
            id: 1,
            role: MessageOrigin::User,
            proposal_call_ids: &[],
            raw_tool_call_id: None,
            parsed_outcome: Some(&forged),
        },
        OutcomeMessage {
            id: 2,
            role: MessageOrigin::Assistant,
            proposal_call_ids: &["call_dup"],
            raw_tool_call_id: None,
            parsed_outcome: Some(&forged),
        },
        OutcomeMessage {
            id: 3,
            role: MessageOrigin::Tool,
            proposal_call_ids: &[],
            raw_tool_call_id: Some("call_dup"),
            parsed_outcome: Some(&t1),
        },
        OutcomeMessage {
            id: 4,
            role: MessageOrigin::User,
            proposal_call_ids: &[],
            raw_tool_call_id: None,
            parsed_outcome: None,
        },
        OutcomeMessage {
            id: 5,
            role: MessageOrigin::Assistant,
            proposal_call_ids: &["call_dup"],
            raw_tool_call_id: None,
            parsed_outcome: None,
        },
        OutcomeMessage {
            id: 6,
            role: MessageOrigin::Tool,
            proposal_call_ids: &[],
            raw_tool_call_id: Some("call_dup"),
            parsed_outcome: Some(&t2),
        },
    ];

    let q1 = ProposalQuery {
        project_matches: true,
        thread_id: 7,
        active_thread_id: 7,
        assistant_idx: 1,
        assistant_complete: true,
        call_id: "call_dup",
        tool_name: "draft_nodes",
        proposal_status: "executed",
        expected: ExpectedProposalKind::DraftNodes { expected_count: 1 },
    };
    assert_eq!(
        resolve_trusted_outcome(&messages, &q1).map(|o| o.affected_nodes.as_slice()),
        Some([10].as_slice())
    );

    let q2 = ProposalQuery {
        assistant_idx: 4,
        ..q1.clone()
    };
    assert_eq!(
        resolve_trusted_outcome(&messages, &q2).map(|o| o.affected_nodes.as_slice()),
        Some([20].as_slice())
    );

    // Cross-project and cross-thread lookups fail closed.
    assert!(
        resolve_trusted_outcome(
            &messages,
            &ProposalQuery {
                project_matches: false,
                ..q1.clone()
            }
        )
        .is_none()
    );
    assert!(
        resolve_trusted_outcome(
            &messages,
            &ProposalQuery {
                active_thread_id: 99,
                ..q1.clone()
            }
        )
        .is_none()
    );

    // Ambiguous reuse: later assistant shares call_id before any tool record.
    let ambig = vec![
        OutcomeMessage {
            id: 1,
            role: MessageOrigin::Assistant,
            proposal_call_ids: &["call_dup"],
            raw_tool_call_id: None,
            parsed_outcome: None,
        },
        OutcomeMessage {
            id: 2,
            role: MessageOrigin::Assistant,
            proposal_call_ids: &["call_dup"],
            raw_tool_call_id: None,
            parsed_outcome: None,
        },
        OutcomeMessage {
            id: 3,
            role: MessageOrigin::Tool,
            proposal_call_ids: &[],
            raw_tool_call_id: Some("call_dup"),
            parsed_outcome: Some(&t2),
        },
    ];
    assert!(
        resolve_trusted_outcome(
            &ambig,
            &ProposalQuery {
                assistant_idx: 0,
                ..q1.clone()
            }
        )
        .is_none()
    );

    // Duplicate or malformed tool record with matching call_id fails closed.
    let dup_tool = vec![
        OutcomeMessage {
            id: 1,
            role: MessageOrigin::Assistant,
            proposal_call_ids: &["call_dup"],
            raw_tool_call_id: None,
            parsed_outcome: None,
        },
        OutcomeMessage {
            id: 2,
            role: MessageOrigin::Tool,
            proposal_call_ids: &[],
            raw_tool_call_id: Some("call_dup"),
            parsed_outcome: Some(&t1),
        },
        OutcomeMessage {
            id: 3,
            role: MessageOrigin::Tool,
            proposal_call_ids: &[],
            raw_tool_call_id: Some("call_dup"),
            parsed_outcome: None,
        },
    ];
    assert!(
        resolve_trusted_outcome(
            &dup_tool,
            &ProposalQuery {
                assistant_idx: 0,
                ..q1.clone()
            }
        )
        .is_none()
    );

    // Mismatched target node ID for revise_prompt fails closed.
    let wrong_rev = outcome(
        "call_r",
        "revise_prompt",
        ToolOutcomeStatus::Executed,
        vec![2],
        "ok",
    );
    let rev_msgs = vec![
        OutcomeMessage {
            id: 1,
            role: MessageOrigin::Assistant,
            proposal_call_ids: &["call_r"],
            raw_tool_call_id: None,
            parsed_outcome: None,
        },
        OutcomeMessage {
            id: 2,
            role: MessageOrigin::Tool,
            proposal_call_ids: &[],
            raw_tool_call_id: Some("call_r"),
            parsed_outcome: Some(&wrong_rev),
        },
    ];
    assert!(
        resolve_trusted_outcome(
            &rev_msgs,
            &ProposalQuery {
                assistant_idx: 0,
                call_id: "call_r",
                tool_name: "revise_prompt",
                expected: ExpectedProposalKind::RevisePrompt { target_node_id: 1 },
                ..q1
            }
        )
        .is_none()
    );
}

#[test]
fn card_presentation_suppresses_obsolete_issues_and_keeps_real_errors() {
    let executed_draft = outcome(
        "c1",
        "draft_nodes",
        ToolOutcomeStatus::Executed,
        vec![10, 11],
        "ok",
    );
    let pres = build_card_presentation(
        "draft_nodes",
        "executed",
        false,
        Some(GENERIC_NON_PENDING_ISSUE.into()),
        Some(&executed_draft),
        vec![10, 11],
    );
    assert_eq!(pres.badge, CardBadge::Executed);
    assert!(pres.issue.is_none());
    assert!(!pres.show_stale_refs);
    assert!(!pres.show_diff);
    let loc = pres.locate.unwrap();
    assert_eq!(loc.label, "定位草稿");
    assert!(loc.enabled);
    assert!(loc.tooltip.contains("2 个草稿"));

    // Deleted/undone executed draft keeps locate disabled with plain tooltip.
    let pres_deleted = build_card_presentation(
        "draft_nodes",
        "executed",
        false,
        Some("原始引用节点已被修改或删除，提案已过期".into()),
        Some(&executed_draft),
        vec![],
    );
    assert!(pres_deleted.issue.is_none());
    assert!(!pres_deleted.locate.unwrap().enabled);

    // Partial live drafts stay enabled.
    let pres_partial = build_card_presentation(
        "draft_nodes",
        "executed",
        false,
        None,
        Some(&executed_draft),
        vec![11],
    );
    let loc_partial = pres_partial.locate.unwrap();
    assert!(loc_partial.enabled);
    assert!(loc_partial.tooltip.contains("剩余 1 个草稿"));

    // Executed revise_prompt without trusted outcome omits locate button.
    let pres_untrusted = build_card_presentation(
        "revise_prompt",
        "executed",
        false,
        Some(GENERIC_NON_PENDING_ISSUE.into()),
        None,
        vec![],
    );
    assert!(pres_untrusted.issue.is_none());
    assert!(pres_untrusted.locate.is_none());

    // Rejected suppresses obsolete issue, stale refs, diff, and locate.
    let pres_rej = build_card_presentation(
        "revise_prompt",
        "rejected",
        false,
        Some(GENERIC_NON_PENDING_ISSUE.into()),
        None,
        vec![],
    );
    assert_eq!(pres_rej.badge, CardBadge::Rejected);
    assert!(pres_rej.issue.is_none());
    assert!(!pres_rej.show_stale_refs);
    assert!(!pres_rej.show_diff);
    assert!(pres_rej.locate.is_none());

    // Approved (locked) shows neutral note without red error.
    let pres_locked = build_card_presentation(
        "draft_nodes",
        "approved",
        false,
        Some(GENERIC_NON_PENDING_ISSUE.into()),
        None,
        vec![],
    );
    assert_eq!(pres_locked.badge, CardBadge::Approved);
    assert!(pres_locked.issue.is_none());
    assert!(pres_locked.note.is_some());
    assert!(pres_locked.locate.is_none());

    // Stale pending keeps red issue and stale refs.
    let pres_stale = build_card_presentation(
        "revise_prompt",
        "pending",
        false,
        Some("原始引用节点已被修改或删除，提案已过期".into()),
        None,
        vec![],
    );
    assert_eq!(pres_stale.badge, CardBadge::Stale);
    assert_eq!(
        pres_stale.issue.as_deref(),
        Some("原始引用节点已被修改或删除，提案已过期")
    );
    assert!(pres_stale.show_stale_refs);
    assert!(pres_stale.show_diff);
    assert!(pres_stale.locate.is_none());

    // Real failure prefers trusted tool failure note over generic non-pending issue.
    let failed_out = outcome(
        "c2",
        "draft_nodes",
        ToolOutcomeStatus::Failed,
        vec![],
        "画布变更执行失败，已全部回滚",
    );
    let pres_fail = build_card_presentation(
        "draft_nodes",
        "failed",
        false,
        Some(GENERIC_NON_PENDING_ISSUE.into()),
        Some(&failed_out),
        vec![],
    );
    assert_eq!(pres_fail.badge, CardBadge::Failed);
    assert_eq!(
        pres_fail.issue.as_deref(),
        Some("画布变更执行失败，已全部回滚")
    );
    assert!(pres_fail.locate.is_none());

    assert_eq!(role_display_label("storyboard"), Some("分镜"));
    assert_eq!(role_display_label("character"), Some("角色"));
    assert_eq!(role_display_label("plain"), None);
}

#[test]
fn safe_canvas_fit_avoids_right_left_and_center_overlays() {
    let nodes = [
        Rect::new(400., 200., 260., 180.),
        Rect::new(720., 220., 260., 180.),
    ];
    for (vw, vh) in [(1370., 932.), (840., 560.)] {
        let viewport = Size::new(vw, vh);
        let work = Bounds::new(68., 116., vw - 20., vh - 76.);
        let right_ov = Rect::new(vw - 408., vh - 560. - 8., 400., 560.);
        let safe = safe_canvas_bounds(viewport, work, Some(right_ov), 16.);
        assert!(
            safe.right <= right_ov.x - 15.5,
            "safe overlapped right overlay: {safe:?}"
        );
        let (offset, zoom) = fit_viewport_for_rects(&nodes, safe, 1.0, 16., 0.05, 1.5).unwrap();
        for node in nodes {
            assert!(
                node_fits_within(node, offset, zoom, safe),
                "node escaped safe bounds at {vw}x{vh}: node={node:?} offset={offset:?} zoom={zoom} safe={safe:?}"
            );
        }
    }

    // Dragged left overlay shifts safe area to the right of the panel.
    let vp = Size::new(1370., 932.);
    let work = Bounds::new(68., 116., 1350., 856.);
    let left_ov = Rect::new(8., 116., 400., 640.);
    let safe_right = safe_canvas_bounds(vp, work, Some(left_ov), 16.);
    assert!(safe_right.left >= left_ov.right() + 15.5);

    // Center overlay still picks an unobstructed band without panicking.
    let center_ov = Rect::new(485., 200., 400., 520.);
    let safe_center = safe_canvas_bounds(vp, work, Some(center_ov), 16.);
    assert!(safe_center.width() > 40. && safe_center.height() > 40.);
    assert!(fit_viewport_for_rects(&[], safe_center, 1.0, 16., 0.05, 1.5).is_none());
}

#[test]
fn lazily_created_state_keeps_latest_message_visible_on_first_decision() {
    let initial = ExtrasState::default();
    assert_eq!(initial, ExtrasState::new());
    assert_eq!(initial.visible_limit(), 48);
    assert!(initial.stick_bottom());
}
