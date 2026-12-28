//! No network job or local asset path is recovered by these tests. The
//! listener observes only a deliberate new click after all roles are restored.
use super::*;

fn history(capability: Capability, prompt: &str, shot: Shot) -> HistoryEntry {
    let mut params = GenParams::video_default();
    params.capability = capability;
    params.dimensions = None;
    params.aspect_ratio = None;
    params.seconds = None;
    params.resolution = None;
    params.generate_audio = None;
    HistoryEntry {
        id: 401,
        mode: CreateMode::Video,
        prompt: prompt.to_owned(),
        service_id: "local-video".into(),
        model_id: "shot".into(),
        params,
        planned_output: None,
        shot: Some(shot),
        temp_path: None,
        poster_path: None,
        playback: None,
        extension: "mp4",
        byte_len: 0,
        status: HistoryStatus::Succeeded,
        error: None,
        error_kind: None,
        handed_off_node: None,
    }
}

#[test]
fn old_reference_without_chips_cannot_send_text_after_restart_or_tab_switch() {
    isolated(|| {
        let (listener, p) = endpoint();
        let (_tmp, mut rt) = open_video(p);
        let cap = Capability::ReferenceToVideo;
        let prompt = "站台上的雨";
        let item = history(cap, prompt, Shot::from_journal(cap, prompt, None));
        let cs = &mut rt.state.gen_ui.creation;
        cs.selected_history = Some(item.id);
        cs.history.push(item);
        rt.invalidate();
        rt.frame(0.02);
        rt.click("reuse-generation");
        assert_eq!(rt.state.gen_ui.creation.active_capability(), cap);
        assert!(rt.state.creation_wire_prompt().is_err());
        assert!(rt.state.prepare_creation().is_err());
        rt.click("create-prompt");
        progress::generation_shortcut(&mut rt, true);
        assert!(
            rt.state
                .gen_ui
                .creation
                .error
                .as_deref()
                .unwrap()
                .contains("补选")
        );
        assert!(rt.state.gen_ui.creation.active_job.is_none());
        rt.state.open_creation(CreateMode::Image);
        rt.state.open_creation(CreateMode::Video);
        update(&mut rt);
        assert!(rt.state.prepare_creation().is_err());
        silent(&listener);
        rt.state.gen_ui.creation.refs.push(image(73));
        update(&mut rt);
        let next = rt.state.prepare_creation().unwrap();
        assert_eq!(next.prepared.request.capability, cap);
        silent(&listener);
        rt.click("create-send-btn");
        let (stream, body) = receive(&mut rt, &listener, "/v1/videos");
        assert_eq!(body["refs"].as_array().unwrap().len(), 1);
        assert!(body.get("first_frame").is_none());
        assert_eq!(body["prompt"], prompt);
        let journal =
            paida_core::jobs::TaskJournal::load(&paida_core::jobs::task_journal_path().unwrap());
        let id = rt
            .state
            .gen_ui
            .creation
            .active_job
            .as_ref()
            .unwrap()
            .journal_id;
        let trace = journal.get(id).unwrap().workflow.as_ref().unwrap();
        let expected = paida_generation::sha256_hex(&image(73).bytes);
        assert_eq!(trace.source_fingerprints.get(&73), Some(&expected));
        respond(stream, "400 Bad Request", json!({"error":"synthetic"}));
        wait_for(&mut rt, |s| s.gen_ui.creation.active_job.is_none());
        silent(&listener);
    });
}

fn media(id: u64, kind: RefKind) -> RefItem {
    RefItem { kind, ..image(id) }
}

#[test]
fn mixed_reuse_rebinds_chips_to_new_selections_and_preserves_unmarked_roles() {
    let (listener, p) = endpoint();
    let (_tmp, mut rt) = open_video(p);
    rt.state.gen_ui.creation.refs.push(image(9));
    update(&mut rt);
    input(&mut rt, "看窗外");
    let plan = rt
        .state
        .prepare_creation()
        .unwrap()
        .prepared
        .workflow
        .unwrap();
    let original = Shot {
        local_prompt: "随@视频[77]移动，参考@图片[92]@图片[92]".into(),
        refs: vec![
            image(41),
            media(77, RefKind::Video),
            image(92),
            media(19, RefKind::Audio),
        ],
        model_managed: true,
        ..Default::default()
    };
    let prompt = original.outbound_prompt(true).unwrap();
    let trace = original.journal_trace(plan, &rt.state.gen_ui.creation.params);
    assert_eq!(trace.audio_reference_ids, [19]);
    assert_eq!(trace.video_reference_ids, [77]);
    assert_eq!(trace.source_fingerprints.len(), 2);
    let cap = Capability::ReferenceToVideo;
    let shot = Shot::from_journal(cap, &prompt, Some(&trace));
    let cs = &mut rt.state.gen_ui.creation;
    cs.restore_entry(&history(cap, &prompt, shot));
    assert!(cs.refs.is_empty());
    assert!(!cs.prompt.text.contains("<Picture"));
    cs.refs = vec![media(5, RefKind::Video), image(14)];
    cs.rebind_recovered_inputs();
    assert!(cs.replaces_placeholder(RefKind::Image));
    assert!(cs.snapshot().outbound_prompt(true).is_err());
    cs.refs.push(image(26));
    cs.rebind_recovered_inputs();
    assert!(cs.recovery_hint().unwrap().contains("音频"));
    assert!(rt.state.prepare_creation().is_err());
    let cs = &mut rt.state.gen_ui.creation;
    cs.refs.push(media(83, RefKind::Audio));
    cs.rebind_recovered_inputs();
    assert!(cs.recovery_hint().is_none());
    assert_eq!(cs.prompt.text, "随@视频[5]移动，参考@图片[26]@图片[26]");
    assert_eq!(cs.snapshot().outbound_prompt(true).unwrap(), prompt);
    cs.reorder(26, false);
    assert_eq!(
        cs.snapshot().outbound_prompt(true).unwrap(),
        "随<Video 1>移动，参考<Picture 1><Picture 1>"
    );
    silent(&listener);
}

#[test]
fn old_mixed_prompt_can_be_explicitly_cleared_without_sending_or_leaving_orphans() {
    let (listener, p) = endpoint();
    let (_tmp, mut rt) = open_video(p);
    let cap = Capability::ReferenceToVideo;
    let prompt = "电车驶来<Picture 2><Video 1><Audio 1>";
    let item = history(cap, prompt, Shot::from_journal(cap, prompt, None));
    rt.state.gen_ui.creation.restore_entry(&item);
    rt.state.gen_ui.creation.refs.push(image(2));
    update(&mut rt);
    assert!(rt.state.prepare_creation().is_err());
    rt.click("create-expand-toggle");
    rt.click("create-clear-refs");
    let cs = &rt.state.gen_ui.creation;
    assert!(cs.refs.is_empty() && cs.missing.is_none());
    assert_eq!(cs.prompt.text, "电车驶来");
    let next = rt.state.prepare_creation().unwrap();
    assert_eq!(next.prepared.request.capability, Capability::Video);
    assert_eq!(next.prepared.request.prompt, "电车驶来");
    silent(&listener);
}

#[test]
fn recovered_pair_needs_both_roles_and_a_fresh_draft_is_unrelated() {
    let (listener, p) = endpoint();
    let (_tmp, mut rt) = open_video(p);
    let cap = Capability::FirstLastFrame;
    let prompt = "推近";
    let item = history(cap, prompt, Shot::from_journal(cap, prompt, None));
    rt.state.gen_ui.creation.restore_entry(&item);
    rt.state.gen_ui.creation.last_frame = Some(image(17));
    update(&mut rt);
    assert!(
        rt.state
            .gen_ui
            .creation
            .recovery_hint()
            .unwrap()
            .contains("首帧")
    );
    rt.state.gen_ui.creation.last_frame = None;
    rt.state.gen_ui.creation.refs.push(image(9));
    update(&mut rt);
    assert!(rt.state.prepare_creation().is_err());
    rt.state.gen_ui.creation.last_frame = Some(image(17));
    update(&mut rt);
    let plan = rt.state.prepare_creation().unwrap();
    assert_eq!(plan.prepared.request.capability, cap);
    rt.state.gen_ui.creation.restore_entry(&item);
    rt.state.gen_ui.creation.fresh_draft();
    assert!(rt.state.gen_ui.creation.missing.is_none());
    silent(&listener);
}
