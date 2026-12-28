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

#[test]
fn add_to_canvas_copies_the_take_and_plain_description_but_never_standalone_bindings() {
    let (listener, profile) = endpoint();
    let (tmp, mut rt, first, _, target) = canvas::scene((1370., 932.), true);
    let (motion, sound) = canvas::attach_av(&tmp, &mut rt, target);
    setup(&mut rt, profile);
    rt.state.open_creation(CreateMode::Video);
    // Deliberate ID collisions. Matching numbers do not authorize linking
    // project nodes to a result that came from the standalone editor.
    let shot = Shot {
        refs: vec![
            image(first),
            media(motion, RefKind::Video),
            media(sound, RefKind::Audio),
        ],
        local_prompt: format!("@图片[{first}]@视频[{motion}]@音频[{sound}]电车靠站，雨声渐弱。"),
        video_mode: VideoMode::Reference,
        model_managed: true,
        ..Shot::default()
    };
    let raw = shot.outbound_prompt(true).unwrap();
    assert_eq!(raw, "<Picture 1><Video 1><Audio 1>电车靠站，雨声渐弱。");
    let mut entry = history(Capability::ReferenceToVideo, &raw, shot.clone());
    let path = tmp.0.join("standalone.mp4");
    fs::copy(tmp.0.join("episodes/ep01/assets/reference.mp4"), &path).unwrap();
    entry.byte_len = fs::metadata(&path).unwrap().len() as usize;
    entry.temp_path = Some(path.clone());
    let cs = &mut rt.state.gen_ui.creation;
    cs.selected_history = Some(entry.id);
    cs.history.push(entry);
    rt.invalidate();
    rt.frame(0.02);
    assert!(
        rt.find_by_role(
            "button",
            "〔图片 1〕〔视频 1〕〔音频 1〕电车靠站，雨声渐弱。 · 全能参考 · 1 条"
        )
        .is_ok()
    );
    click(&mut rt, "create-to-canvas-401");
    let id = rt.state.gen_ui.creation.history[0]
        .handed_off_node
        .expect("newly created node");
    // Node creation is immediate, while importing the take is a local job.
    wait_for(&mut rt, |s| {
        s.board
            .get(id)
            .is_some_and(|node| node.roll.main().is_some())
    });
    let cs = &rt.state.gen_ui.creation;
    let saved = &cs.history[0];
    let node = rt.state.board.get(id).unwrap();
    assert_eq!(node.title, "电车靠站，雨声渐弱。");
    assert_eq!(node.prompt, node.title);
    assert!(rt.state.board.inputs(id).is_empty());
    let imported = tmp.0.join(&node.roll.main().unwrap().file);
    assert_eq!(fs::read(imported).unwrap(), fs::read(path).unwrap());
    assert_eq!(cs.handoff_note.as_deref(), Some("已添加，参考素材需重选"));
    assert_eq!(saved.prompt, raw);
    assert!(saved.shot.as_ref() == Some(&shot));
    silent(&listener);
}

#[test]
fn recovered_and_legacy_results_drop_unbound_ordinals_only_when_leaving_creation() {
    let cap = Capability::ReferenceToVideo;
    let wire = "<Picture 2><Picture 2>车窗亮起。\n<Video 1>向前，<Audio 1>响铃。";
    let mut entry = history(cap, wire, Shot::from_journal(cap, wire, None));
    assert!(entry.prompt_label().contains("〔待选图片 2〕"));
    assert_eq!(entry.canvas_prompt(), "车窗亮起。\n向前，响铃。");
    assert!(entry.shot.as_ref().unwrap().missing.is_some());
    assert_eq!(entry.prompt, wire);
    entry.shot = None;
    assert_eq!(entry.canvas_prompt(), "车窗亮起。\n向前，响铃。");
    let image_only = history(
        cap,
        "<Picture 1>",
        Shot::from_journal(cap, "<Picture 1>", None),
    );
    assert!(image_only.canvas_prompt().is_empty());
}

#[test]
fn literal_words_and_the_users_role_order_survive_without_exporting_local_ids() {
    let plain = "贴纸写着 <Picture 1>，邮箱 a@b.test。";
    let ordinary = history(Capability::Video, plain, Shot::default());
    assert!(!ordinary.has_standalone_inputs());
    assert_eq!(ordinary.canvas_prompt(), plain);
    let shot = Shot {
        refs: vec![image(81), image(2)],
        local_prompt: format!("@图片[2]@图片[81]@图片[2] {plain}"),
        video_mode: VideoMode::Reference,
        model_managed: true,
        ..Shot::default()
    };
    let wire = shot.outbound_prompt(true).unwrap();
    let entry = history(Capability::ReferenceToVideo, &wire, shot);
    assert_eq!(
        entry.prompt_label(),
        format!("〔图片 2〕〔图片 1〕〔图片 2〕 {plain}")
    );
    assert_eq!(entry.canvas_prompt(), plain);
    for cap in [Capability::ImageToVideo, Capability::FirstLastFrame] {
        let shot = history(cap, "靠岸", Shot::from_journal(cap, "靠岸", None));
        assert!(shot.has_standalone_inputs());
        assert_eq!(shot.canvas_prompt(), "靠岸");
    }
}
