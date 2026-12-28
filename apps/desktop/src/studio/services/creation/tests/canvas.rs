use super::*;
use crate::{
    canvas::{Id, Kind},
    studio::panel::composer::keyframes,
};

pub(super) fn scene(size: (f32, f32), dark: bool) -> (Temp, Runtime<Studio>, Id, Id, Id) {
    let (tmp, mut rt) = boot(size, dark, None);
    let studio = &mut rt.state;
    let first = studio
        .create(Kind::Image, [46., 110.], "左机位", "")
        .unwrap();
    let last = studio
        .create(Kind::Image, [46., 290.], "右机位", "")
        .unwrap();
    let target = studio
        .create(Kind::Video, [420., 180.], "试拍", "看到窗外后回头")
        .unwrap();
    for from in [first, last] {
        let mut node = studio.board.get(from).unwrap().clone();
        let path = PathBuf::from(format!("episodes/ep01/assets/angle-{from}.png"));
        fs::create_dir_all(tmp.0.join(path.parent().unwrap())).unwrap();
        fs::write(tmp.0.join(&path), &*image(from).bytes).unwrap();
        node.image = Some(path);
        studio.session.board.put(node);
    }
    studio.link(first, target, true).unwrap();
    studio.session.selected = vec![target];
    studio.after_edit();
    rt.poll = Some(crate::studio::poll);
    rt.invalidate();
    rt.frame(0.02);
    (tmp, rt, first, last, target)
}

#[test]
fn canvas_mode_switch_reopens_pinned_drafts_and_never_promotes_a_lone_tail() {
    for (size, dark) in [((840., 560.), true), ((1370., 932.), false)] {
        let (_tmp, mut rt, first, last, target) = scene(size, dark);
        click(&mut rt, "node-params-trigger");
        inside(&rt, "node-params-popover", size);
        inside(&rt, "shot-model-settings", size);
        for key in [
            "shot-param-steps",
            "shot-param-seed",
            "shot-workflow-0",
            "shot-workflow-more",
        ] {
            assert!(rt.find(key).is_none());
        }
        rt.state.draft.close_popover();
        rt.invalidate();
        rt.frame(0.02);
        click(&mut rt, "node-video-mode-trigger");
        click(&mut rt, "video-mode-first_last_frame");
        assert_eq!(
            keyframes::resolve_keyframes(&rt.state, target),
            (None, None)
        );
        assert!(rt.state.draft.input.text.is_empty());
        click(&mut rt, "slot-last-frame");
        click(&mut rt, &format!("keyframe-opt-{last}"));
        assert!(keyframes::keyframe_uploads(&rt.state, target).is_empty());
        click(&mut rt, "slot-first-frame");
        click(&mut rt, &format!("keyframe-opt-{first}"));
        assert_eq!(
            keyframes::keyframe_uploads(&rt.state, target),
            [first, last]
        );
        click(&mut rt, "node-prompt");
        rt.ime(Ime::Commit("回到桌边".into()));
        rt.frame(0.02);
        click(&mut rt, "node-params-trigger");
        click(&mut rt, "node-generation-options");
        inside(&rt, "generation-options", size);
        let r = rt.state.gen_ui.review.as_ref().unwrap();
        assert_eq!(r.uploads, [first, last]);
        assert_eq!(r.model.as_deref(), Some("h3"));
        assert_eq!(r.shot_values(), ShotParameters::default());
        assert_eq!(
            r.plan_cache
                .as_ref()
                .unwrap()
                .workflow
                .as_ref()
                .unwrap()
                .selection
                .variant_id,
            "anchors"
        );
        assert!(
            r.plan_cache.as_ref().unwrap().plan_error.is_none(),
            "{:?}",
            r.plan_cache
        );
        inside(&rt, "generation-options-submit", size);
        click(&mut rt, "review-parameters-open");
        inside(&rt, "review-parameters-panel", size);
        for key in [
            "shot-param-steps",
            "shot-param-seed",
            "shot-workflow-0",
            "shot-workflow-more",
        ] {
            assert!(rt.find(key).is_none());
        }
        click(&mut rt, "shot-seconds-8");
        click(&mut rt, "review-parameters-back");
        let r = rt.state.gen_ui.review.as_ref().unwrap();
        let frozen = r.plan_cache.as_ref().unwrap().workflow.as_ref().unwrap();
        assert_eq!(frozen.seconds, Some(8));
        assert_eq!(frozen.frames, Some(192));
        click(&mut rt, &format!("ref-{first}"));
        let r = rt.state.gen_ui.review.as_ref().unwrap();
        assert!(r.uploads.is_empty());
        assert_eq!(r.binding.tail, Some(last));
        assert!(rt.find("generation-options-submit").is_none());
        click(&mut rt, &format!("ref-{first}"));
        assert_eq!(
            rt.state.gen_ui.review.as_ref().unwrap().uploads,
            [first, last]
        );
        click(&mut rt, "review-mode-reference");
        assert!(rt.elements().iter().any(|e| {
            !e.exiting && e.text.as_deref() == Some("全能参考  /  视频生成参数")
        }));
        let r = rt.state.gen_ui.review.as_ref().unwrap();
        assert_eq!(r.uploads, [first]);
        assert_eq!(r.prompt.text, "看到窗外后回头");
        click(&mut rt, "review-mode-first_last_frame");
        let r = rt.state.gen_ui.review.as_ref().unwrap();
        assert_eq!(r.uploads, [first, last]);
        assert_eq!(r.prompt.text, "回到桌边");
        click(&mut rt, "back-canvas");
        click(&mut rt, "node-video-mode-trigger");
        click(&mut rt, "video-mode-reference");
        assert_eq!(rt.state.draft.input.text, "看到窗外后回头");
        click(&mut rt, "node-params-trigger");
        click(&mut rt, "node-generation-options");
        let r = rt.state.gen_ui.review.as_ref().unwrap();
        assert_eq!(r.uploads, [first]);
        assert_eq!(
            r.capability(&rt.state.session.services),
            Capability::ReferenceToVideo
        );
        assert_eq!(r.model.as_deref(), Some("h3"));
        inside(&rt, "review-preview", size);
        inside(&rt, "generation-options-submit", size);
        click(&mut rt, "back-canvas");
        click(&mut rt, "node-video-mode-trigger");
        click(&mut rt, "video-mode-first_last_frame");
        assert_eq!(
            keyframes::keyframe_uploads(&rt.state, target),
            [first, last]
        );
        assert_eq!(rt.state.draft.input.text, "回到桌边");
    }
}

#[test]
fn stale_review_cannot_enqueue_after_seed_or_model_changes() {
    let (_tmp, mut rt, _first, _last, target) = scene((1370., 932.), false);
    click(&mut rt, "node-params-trigger");
    click(&mut rt, "node-generation-options");
    let r = rt.state.gen_ui.review.as_mut().unwrap();
    assert!(r.plan_cache.as_ref().unwrap().workflow.is_some());
    r.binding.seed = Some(r.frozen_seed.wrapping_add(1));
    let err = rt.state.submit_review().unwrap_err();
    assert!(err.contains("重新生成"), "{err}");
    assert!(rt.state.session.jobs.generating_all(target).is_empty());
    rt.state.refresh_review_plan();
    let mut changed = profile();
    changed.base_url = "http://127.0.0.1:2".into();
    rt.state.session.services = fixtures::catalogue(changed);
    let err = rt.state.submit_review().unwrap_err();
    assert!(err.contains("重新生成"), "{err}");
    assert!(rt.state.session.jobs.generating_all(target).is_empty());
}

pub(super) fn attach_av(tmp: &Temp, rt: &mut Runtime<Studio>, target: Id) -> (Id, Id) {
    use paida_core::{audio::AudioAsset, media::binary, video::Clip};
    let video = PathBuf::from("episodes/ep01/assets/reference.mp4");
    let sound = video.with_extension("wav");
    let command = std::process::Command::new(binary("ffmpeg"))
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=128x128:r=24:d=2.5",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=24000:cl=mono:d=2.5",
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ])
        .arg(tmp.0.join(&video))
        .args(["-map", "1:a", "-c:a", "pcm_s16le"])
        .arg(tmp.0.join(&sound))
        .output()
        .unwrap();
    assert!(
        command.status.success(),
        "{}",
        String::from_utf8_lossy(&command.stderr)
    );
    let s = &mut rt.state;
    let movie = s.create(Kind::Video, [72., 230.], "运镜", "").unwrap();
    let mut node = s.board.get(movie).unwrap().clone();
    node.roll.receive(Clip::new(108, video, [128, 128], 2.5));
    s.session.board.put(node);
    let audio = s.create(Kind::Audio, [72., 480.], "环境", "").unwrap();
    let mut node = s.board.get(audio).unwrap().clone();
    node.audio = Some(AudioAsset::new(109, sound, 2500, vec![0; 250]));
    s.session.board.put(node);
    for id in [movie, audio] {
        s.link(id, target, true).unwrap();
    }
    s.session.selected = vec![target];
    s.after_edit();
    rt.invalidate();
    rt.frame(0.04);
    (movie, audio)
}

#[test]
fn changing_the_board_while_a_direct_media_check_runs_never_sends_a_stale_shot() {
    let sink = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    sink.set_nonblocking(true).unwrap();
    let mut p = profile();
    p.base_url = format!("http://{}", sink.local_addr().unwrap());
    let (tmp, mut rt, first, _, target) = scene((1370., 932.), false);
    rt.state.session.services = fixtures::catalogue(p);
    let (movie, sound) = attach_av(&tmp, &mut rt, target);
    for id in [first, movie, sound] {
        click(&mut rt, &format!("ref-{id}"));
    }
    rt.state.open_generation(target);
    assert!(rt.state.checking_media(target));
    assert!(rt.state.gen_ui.review.is_none());
    rt.state.open_generation(target);
    // Change project data before the first poll can dispatch even a very fast probe.
    rt.state
        .create(Kind::Text, [240., 100.], "修改", "新描述")
        .unwrap();
    rt.invalidate();
    for _ in 0..4 {
        rt.frame(0.03);
    }
    assert!(!rt.state.checking_media(target));
    assert!(rt.state.jobs.generating_all(target).is_empty());
    assert_eq!(rt.state.jobs.receipts().count(), 0);
    assert!(sink.accept().is_err());
}

#[test]
fn canvas_links_require_explicit_av_selection_and_only_latest_probe_can_be_approved() {
    let size = (1370., 932.);
    let (tmp, mut rt, _, _, target) = scene(size, true);
    let mut p = profile();
    let video = p
        .workflows
        .iter_mut()
        .find(|v| v.capability == Capability::ReferenceToVideo)
        .unwrap();
    video.audio = paida_generation::AudioControl::Toggle;
    video.parameters.push(paida_generation::WorkflowParameter {
        key: "generate_audio".into(),
        label: "成片声音".into(),
        placement: paida_generation::Placement::Common,
        default: serde_json::json!(true),
        ..Default::default()
    });
    let graph = video.workflow.as_mut().unwrap();
    graph.graph["20"]["inputs"]["generate_audio"] = serde_json::json!(true);
    graph
        .bindings
        .insert("generate_audio".into(), vec!["20.generate_audio".into()]);
    video.validate().unwrap();
    rt.state.session.services = fixtures::catalogue(p.clone());
    let (movie, sound) = attach_av(&tmp, &mut rt, target);
    click(&mut rt, "node-params-trigger");
    click(&mut rt, "node-generation-options");
    let r = rt.state.gen_ui.review.as_ref().unwrap();
    assert!(r.binding.videos.is_empty() && r.binding.audios.is_empty());
    assert!(!r.waiting());
    click(&mut rt, &format!("review-material-{movie}"));
    assert!(rt.state.gen_ui.review.as_ref().unwrap().waiting());
    assert!(rt.find("generation-options-submit").is_none());
    click(&mut rt, &format!("review-material-{sound}"));
    let start = Instant::now();
    while rt.state.gen_ui.review.as_ref().unwrap().waiting()
        && start.elapsed() < Duration::from_secs(12)
    {
        rt.frame(0.10 + start.elapsed().as_secs_f64());
        std::thread::sleep(Duration::from_millis(15));
    }
    let r = rt.state.gen_ui.review.as_ref().unwrap();
    assert_eq!(r.binding.videos, [movie]);
    assert_eq!(r.binding.audios, [sound]);
    assert!(!r.waiting());
    assert!(rt.elements().iter().any(|e| {
        !e.exiting && e.text.as_deref() == Some("全能参考  /  视频生成参数")
    }));
    let cache = r.plan_cache.as_ref().unwrap();
    assert_eq!(cache.plan_error, None);
    assert_eq!(cache.workflow.as_ref().unwrap().generate_audio, Some(true));
    inside(&rt, "generation-options-submit", size);
    click(&mut rt, "back-canvas");
    assert!(rt.state.session.jobs.generating_all(target).is_empty());
    rt.state.open_creation(CreateMode::Video);
    rt.invalidate();
    rt.frame(1.);
    for id in [movie, sound] {
        click(&mut rt, "create-ref-slot");
        click(&mut rt, &format!("create-pick-ref-{id}"));
        let start = Instant::now();
        while rt.state.gen_ui.creation.loading_reference.is_some()
            && start.elapsed() < Duration::from_secs(12)
        {
            rt.state.poll_creation_events();
            std::thread::sleep(Duration::from_millis(10));
        }
        rt.invalidate();
        rt.frame(1.02);
        assert!(
            rt.state.gen_ui.creation.error.is_none(),
            "{:?}",
            rt.state.gen_ui.creation.error
        );
    }
    let cs = &rt.state.gen_ui.creation;
    assert_eq!(cs.reference_count(RefKind::Image), 0);
    assert_eq!(cs.reference_count(RefKind::Video), 1);
    assert_eq!(cs.reference_count(RefKind::Audio), 1);
    let movie = cs.refs[0].id;
    let sound = cs.refs[1].id;
    click(&mut rt, &format!("create-insert-{movie}"));
    click(&mut rt, &format!("create-insert-{sound}"));
    assert_eq!(rt.state.gen_ui.creation.params.generate_audio, None);
    click(&mut rt, "create-audio-toggle");
    assert_eq!(rt.state.gen_ui.creation.params.generate_audio, Some(false));
    let fr = rt.state.prepare_creation().unwrap();
    fr.validate_profile(&p).unwrap();
    let cs = &rt.state.gen_ui.creation;
    let prepared = fr.prepared;
    let prompt = &prepared.request.prompt;
    assert!(prompt.contains("<Video 1>") && prompt.contains("<Audio 1>"));
    assert_eq!(prepared.request.generate_audio, Some(false));
    let extras = prepared.extras;
    assert_eq!(
        extras.audios.len(),
        1,
        "the output switch must not drop reference audio"
    );
    paida_generation::flow::validate_reference_video(&extras.videos[0], true).unwrap();
    paida_generation::flow::validate_reference_audio(&extras.audios[0]).unwrap();
    assert!(!extras.videos[0].windows(4).any(|w| w == b"soun"));
    assert!(cs.active_job.is_none());
}

#[test]
fn reopening_a_video_shot_restores_both_prompts_and_inactive_references() {
    let (_tmp, mut rt, first, last, target) = scene((1370., 932.), true);
    click(&mut rt, "node-video-mode-trigger");
    click(&mut rt, "video-mode-first_last_frame");
    keyframes::set_keyframe(&mut rt.state, target, true, Some(last));
    keyframes::set_keyframe(&mut rt.state, target, false, Some(first));
    rt.state.draft.input = TextEdit::new("切到近景");
    rt.state.sync_text();
    let packed = rt.state.board.to_json().unwrap();
    let json = std::str::from_utf8(&packed).unwrap();
    assert!(!json.contains("\"flow\"") && !json.contains("\"variant_id\""));
    let loaded = crate::canvas::Board::from_json(&packed).unwrap();
    let prefs = crate::studio::panel::Draft::new(&loaded, Some(target));
    let active = prefs.prefs_for(target).unwrap();
    let inactive = active.alternate.as_ref().unwrap();
    assert_eq!(active.video_mode, VideoMode::FirstLastFrame);
    assert_eq!(active.keyframes, Some((Some(last), Some(first))));
    assert_eq!(loaded.get(target).unwrap().prompt, "切到近景");
    assert_eq!(inactive.prompt, "看到窗外后回头");
    assert_eq!(inactive.settings.video_mode, VideoMode::Reference);
    assert_eq!(
        inactive.settings.image_reference_ids.as_deref(),
        Some([first].as_slice())
    );
    assert!(inactive.settings.alternate.is_none());
}

#[test]
fn shift_arrow_changes_the_transmitted_picture_order_without_rewriting_prompt_ids() {
    let (_tmp, mut rt, first, last, target) = scene((1370., 932.), true);
    rt.state.link(last, target, true).unwrap();
    rt.state.session.selected = vec![target];
    rt.state.after_edit();
    rt.invalidate();
    rt.frame(0.04);
    click(&mut rt, &format!("ref-{first}"));
    assert!(
        rt.state
            .draft
            .input
            .text
            .contains(&paida_core::render::image_mention(first))
    );
    rt.focus_by_role(
        "button",
        "插入图片引用 · 左机位 · 第 1 个 · Shift + 方向键排序",
    );
    rt.key(rune::KeyEvent {
        key: rune::Key::Right,
        mods: rune::Mods {
            shift: true,
            ..Default::default()
        },
    });
    rt.frame(0.06);
    click(&mut rt, "node-params-trigger");
    click(&mut rt, "node-generation-options");
    let r = rt.state.gen_ui.review.as_ref().unwrap();
    assert_eq!(r.uploads, [last, first]);
    let prompt = rt
        .state
        .session
        .preview_workflow_prompt(target, &r.prompt.text, &[], &r.uploads, &[], &[])
        .unwrap();
    assert!(prompt.contains("<Picture 2>"));
    assert!(
        r.prompt
            .text
            .contains(&paida_core::render::image_mention(first))
    );
}

#[test]
fn history_preserves_prompts_and_temporary_playback_stops_on_tab_change() {
    let size = (1370., 932.);
    let (tmp, mut rt, _, _, target) = scene(size, true);
    let (movie, _) = attach_av(&tmp, &mut rt, target);
    let source = rt
        .state
        .board
        .get(movie)
        .unwrap()
        .roll
        .main()
        .unwrap()
        .file
        .clone();
    let file = tmp.0.join(source);
    let (poster, playback) = preview::inspect(&tmp.0, &file, 401);
    assert!(playback.is_some());
    rt.state.open_creation(CreateMode::Video);
    let cs = &mut rt.state.gen_ui.creation;
    cs.prompt = TextEdit::new("全能参考草稿");
    let mut recorded = cs.params.clone();
    recorded.capability = Capability::ReferenceToVideo;
    let entry = HistoryEntry {
        id: 401,
        mode: CreateMode::Video,
        prompt: "试拍".into(),
        service_id: "flow-local".into(),
        model_id: "h3".into(),
        params: recorded,
        planned_output: None,
        shot: Some(cs.snapshot()),
        temp_path: Some(file.clone()),
        poster_path: poster,
        playback,
        extension: "mp4",
        byte_len: fs::metadata(&file).unwrap().len() as usize,
        status: HistoryStatus::Succeeded,
        error: None,
        error_kind: None,
        handed_off_node: None,
    };
    let still = HistoryEntry {
        id: 402,
        mode: CreateMode::Image,
        prompt: "静帧".into(),
        model_id: "z".into(),
        params: GenParams::image_default(),
        shot: None,
        temp_path: None,
        poster_path: None,
        playback: None,
        extension: "png",
        ..entry.clone()
    };
    cs.history = vec![entry, still];
    cs.selected_history = Some(401);
    rt.invalidate();
    rt.frame(0.02);
    assert!(rt.state.gen_ui.creation.preview.is_none());
    assert!(rt.find_by_role("button", "试拍 · 全能参考 · 1 条").is_ok());
    click(&mut rt, "creation-video-mute");
    assert!(rt.state.gen_ui.creation.preview_muted);
    click(&mut rt, "creation-video-play");
    assert!(rt.state.gen_ui.creation.preview.is_some());
    inside(&rt, "creation-video-progress", size);
    click(&mut rt, "creation-entry-402");
    let cs = &rt.state.gen_ui.creation;
    assert!(cs.preview.is_none());
    assert_eq!(cs.mode, CreateMode::Image);
    assert!(cs.prompt.text.is_empty());
    input(&mut rt, "独立图片草稿");
    click(&mut rt, "creation-entry-401");
    assert_eq!(rt.state.gen_ui.creation.prompt.text, "全能参考草稿");
    assert!(rt.state.gen_ui.creation.preview.is_none());
    click(&mut rt, "creation-video-play");
    assert!(rt.state.gen_ui.creation.preview.is_some());
    rt.state.gen_ui.close_tab(CreateMode::Video);
    assert!(rt.state.gen_ui.creation.preview.is_none());
    assert_eq!(rt.state.gen_ui.creation.prompt.text, "独立图片草稿");
}

#[test]
fn journal_result_recovers_standard_values_without_reinventing_missing_local_assets() {
    let (_tmp, mut rt, _, _, target) = scene((1370., 932.), true);
    rt.state.open_generation_options(target);
    let review = rt.state.gen_ui.review.as_ref().unwrap();
    let plan = review
        .plan_cache
        .as_ref()
        .unwrap()
        .workflow
        .clone()
        .unwrap();
    let mut recovered = StandaloneRecoverable {
        task_id: 9,
        workflow: Some(plan.clone()),
        requested: None,
        shot: None,
        mode: CreateMode::Video,
        capability: plan.capability,
        prompt: "起身".into(),
        service_id: "flow-local".into(),
        model_id: "h3".into(),
        external_id: "readonly".into(),
        message: String::new(),
    };
    let (params, shot) = recovered.recovered_draft();
    assert!(params.dimensions.is_none());
    assert_eq!(params.seconds, plan.seconds);
    assert_eq!(params.generate_audio, plan.generate_audio);
    let shot = shot.unwrap();
    assert!(shot.refs.is_empty());
    assert_eq!(shot.video_mode, VideoMode::Reference);
    assert!(shot.model_managed && shot.seed.is_none());
    recovered.requested = Some(ShotParameters::default());
    let (params, shot) = recovered.recovered_draft();
    assert!(
        params.seconds.is_none() && params.generate_audio.is_none() && params.resolution.is_none()
    );
    assert_eq!(shot.unwrap().requested(&params), ShotParameters::default());
    let custom = ShotParameters {
        seconds: Some(10),
        seed: Some(12),
        ..Default::default()
    };
    recovered.requested = Some(custom.clone());
    let (params, shot) = recovered.recovered_draft();
    assert_eq!(shot.unwrap().requested(&params), custom);
}

#[test]
fn disconnected_tail_cannot_silently_submit_the_single_frame_branch() {
    let (_tmp, mut rt, first, last, target) = scene((1370., 932.), false);
    click(&mut rt, "node-video-mode-trigger");
    click(&mut rt, "video-mode-first_last_frame");
    keyframes::set_keyframe(&mut rt.state, target, true, Some(first));
    keyframes::set_keyframe(&mut rt.state, target, false, Some(last));
    rt.state.sync_text();
    let prefs = rt.state.draft.prefs_for(target).unwrap();
    assert_eq!(prefs.model_id.as_deref(), Some("h3"));
    assert_eq!(prefs.keyframes, Some((Some(first), Some(last))));
    rt.state.link(last, target, false).unwrap();
    rt.state.open_generation_options(target);
    assert!(rt.state.gen_ui.review.is_none());
    assert!(rt.state.session.jobs.message.contains("尾帧连接"));
    let prefs = rt.state.draft.prefs_for(target).unwrap();
    assert_eq!(prefs.keyframes, Some((Some(first), Some(last))));
    keyframes::set_keyframe(&mut rt.state, target, false, None);
    let prefs = rt.state.draft.prefs_for(target).unwrap();
    assert_eq!(prefs.model_id.as_deref(), Some("h3"));
    assert_eq!(prefs.keyframes, Some((Some(first), None)));
    rt.state.draft.input = TextEdit::new("朝窗户转身");
    rt.state.open_generation_options(target);
    let r = rt.state.gen_ui.review.as_ref().unwrap();
    assert_eq!(
        r.capability(&rt.state.session.services),
        Capability::ImageToVideo
    );
    assert_eq!(
        r.plan_cache
            .as_ref()
            .unwrap()
            .workflow
            .as_ref()
            .unwrap()
            .selection
            .variant_id,
        "anchor"
    );
}

#[test]
fn a_missing_source_requires_explicit_removal_and_changed_file_bytes_invalidate_approval() {
    let (tmp, mut rt, first, last, target) = scene((1370., 932.), false);
    rt.state.draft.prefs_mut(target).image_reference_ids = Some(vec![first, last]);
    rt.state.open_generation_options(target);
    rt.invalidate();
    rt.frame(0.02);
    assert!(rt.find("generation-options-submit").is_none());
    click(&mut rt, "review-remove-missing");
    assert_eq!(rt.state.gen_ui.review.as_ref().unwrap().uploads, [first]);
    assert!(rt.find("generation-options-submit").is_some());
    let path = tmp
        .0
        .join(rt.state.board.get(first).unwrap().image.as_ref().unwrap());
    // Replace it with another valid PNG. A malformed file would be rejected
    // earlier and would not exercise the consent fingerprint comparison.
    let other = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/studio11/tram-reference.png");
    fs::copy(other, path).unwrap();
    let result = rt.state.submit_review().unwrap_err();
    assert!(result.contains("重新生成"), "{result}");
    assert!(rt.state.session.jobs.generating_all(target).is_empty());
}

#[test]
fn task_navigation_selects_the_requested_history_after_restoring_the_target_tab() {
    let (_tmp, mut rt) = boot((840., 560.), false, Some(CreateMode::Image));
    let s = &mut rt.state;
    s.gen_ui.creation.prompt = TextEdit::new("静帧");
    s.gen_ui.creation.selected_history = Some(24);
    s.open_creation(CreateMode::Video);
    s.gen_ui.creation.prompt = TextEdit::new("轻轻转身");
    s.gen_ui.creation.selected_history = Some(42);
    s.show_creation_history(25, CreateMode::Image);
    assert_eq!(s.gen_ui.creation.prompt.text, "静帧");
    assert_eq!(s.gen_ui.creation.selected_history, Some(25));
    s.show_creation_history(41, CreateMode::Video);
    assert_eq!(s.gen_ui.creation.prompt.text, "轻轻转身");
    assert_eq!(s.gen_ui.creation.selected_history, Some(41));
}
