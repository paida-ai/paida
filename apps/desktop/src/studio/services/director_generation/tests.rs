use super::*;
use paida_core::director::GenerationSource;

fn preview() -> GenerationPreview {
    GenerationPreview {
        kind: "video".into(),
        title: "长桌反打".into(),
        prompt: "镜头缓慢推进".into(),
        reference_ids: vec![7, 4],
        text_reference_ids: vec![9],
        video_reference_ids: Vec::new(),
        audio_reference_ids: Vec::new(),
        seed: None,
        target_node_id: None,
        target_title: None,
        sources: vec![
            GenerationSource {
                node_id: 7,
                title: "主机位".into(),
                kind: "image".into(),
                label: "3D 机位照片".into(),
                take_id: None,
            },
            GenerationSource {
                node_id: 4,
                title: "预演".into(),
                kind: "video".into(),
                label: "3D 预演主候选封面".into(),
                take_id: Some(3),
            },
            GenerationSource {
                node_id: 9,
                title: "对白".into(),
                kind: "text".into(),
                label: "文本正文".into(),
                take_id: None,
            },
        ],
        video_mode: Some(VideoMode::FirstLastFrame),
        aspect_ratio: None,
        resolution: None,
        seconds: Some(5),
        generate_audio: None,
        first_frame_id: None,
        last_frame_id: None,
        continuity_pack_id: None,
        anchor_strength: None,
        motion_guidance: None,
        negative_prompt: None,
        no_onscreen_text: None,
        shot_scale: None,
        performance_mode: None,
        lip_sync_window: None,
    }
}

#[test]
fn ordered_refs_name_first_last_and_only_the_selected_video_cover() {
    let mut p = preview();
    assert_eq!(
        generation_sources(&p),
        [
            "首帧 · 3D 机位照片 · 主机位",
            "尾帧 · 3D 预演主候选封面 · 预演 · 候选 #3",
            "文字 1 · 文本正文 · 对白",
        ]
    );
    assert_eq!(generation_destination(&p), "新建视频节点「长桌反打」");
    p.target_node_id = Some(5);
    p.target_title = Some("会面".into());
    assert!(generation_destination(&p).contains("保留已选版本"));
}

fn configured(mut preview: GenerationPreview) -> (Dialog, paida_core::Session) {
    use paida_generation::{Capability, Settings, install_plugin};
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../plugins/creative-provider/provider.js"
    ));
    let mut profile = install_plugin(source.to_owned(), "creative".into()).unwrap();
    profile.base_url = "http://127.0.0.1:9".into();
    let mode = if preview.kind == "image" {
        preview.seconds = None;
        preview.video_mode = None;
        profile.model = "generic-image-v1".into();
        Capability::Edit
    } else {
        profile.model = "generic-video-v1".into();
        Capability::FirstLastFrame
    };
    let mut settings = Settings::default();
    settings.defaults.insert(mode, profile.id.clone());
    settings.services.push(profile);
    let mut session = paida_core::Session::default();
    session.services = Catalogue::new(settings).unwrap();
    let mut d = Dialog::new(ProposalKey::new(1, 2, "call"), preview, &session);
    d.sync_constraints(&session.services);
    (d, session)
}

#[test]
fn editing_a_2k_proposal_keeps_the_conflict_visible_until_the_operator_selects_1k() {
    let mut p = preview();
    p.kind = "image".into();
    p.resolution = Some("2K".into());
    p.aspect_ratio = Some("16:9".into());
    let (mut d, mut session) = configured(p);
    assert!(d.conflict().is_some());
    assert!(d.parameter_override().is_none());
    assert_eq!(d.parameters.resolution.as_deref(), Some("2K"));
    let available = Parameter::Resolution.choices(&d);
    assert_eq!(available.len(), 2);
    assert_eq!(available[1].0, "1K");
    d.choose(
        Menu::Parameter(Parameter::Resolution),
        "1K".into(),
        &mut session,
    );
    assert!(d.conflict().is_none());
    let changed = d.parameter_override().unwrap();
    assert_eq!(changed.aspect_ratio.as_deref(), Some("16:9"));
    assert_eq!(changed.resolution.as_deref(), Some("1K"));
    assert_eq!(d.preview.reference_ids, [7, 4]);
    assert_eq!(d.preview.text_reference_ids, [9]);
    assert!(d.review.is_none());
}

#[test]
fn changing_video_duration_does_not_silently_replace_ratio_audio_resolution_or_frame_order() {
    let mut p = preview();
    p.resolution = Some("1080p".into());
    p.aspect_ratio = Some("9:16".into());
    p.generate_audio = Some(true);
    let (mut d, mut session) = configured(p);
    assert!(d.conflict().is_none());
    d.choose(
        Menu::Parameter(Parameter::Seconds),
        "10".into(),
        &mut session,
    );
    assert!(d.conflict().is_some());
    let changed = d.parameter_override().unwrap();
    assert_eq!(changed.seconds, Some(10));
    assert_eq!(changed.aspect_ratio.as_deref(), Some("9:16"));
    assert_eq!(changed.resolution.as_deref(), Some("1080p"));
    assert_eq!(changed.generate_audio, Some(true));
    for field in [
        Parameter::Ratio,
        Parameter::Seconds,
        Parameter::Resolution,
        Parameter::Audio,
    ] {
        d.choose(Menu::Parameter(field), String::new(), &mut session);
    }
    assert_eq!(d.parameter_override(), Some(Default::default()));
    assert_eq!(d.preview.video_mode, Some(VideoMode::FirstLastFrame));
    assert_eq!(d.preview.reference_ids, [7, 4]);
}

#[test]
fn generation_seeds_only_new_targets_and_never_drops_an_approved_poster() {
    use crate::studio::panel::composer::keyframes;
    let mut s = Studio::demo();
    let target = s.session.board.add(Kind::Video, [0., 0.], "新镜头");
    // In the demo, #3 is a video and #1 is a still. ID order must not
    // override the explicit first/last order in the approved review.
    assert!(s.session.board.connect(3, target));
    assert!(s.session.board.connect(1, target));
    let mut review = GenerationReview {
        plan_id: "local".into(),
        thread_id: 1,
        message_id: 2,
        call_id: "call".into(),
        preview: preview(),
        service_name: "样例".into(),
        estimate: render::Estimate {
            input_fingerprint: "test".into(),
            node_id: target,
            capability: paida_generation::Capability::FirstLastFrame,
            service_id: "creative".into(),
            model: Some("generic-video-v1".into()),
            reference_ids: vec![3, 1],
            first_frame_id: None,
            last_frame_id: None,
            text_reference_ids: vec![],
            video_reference_ids: Vec::new(),
            audio_reference_ids: Vec::new(),
            workflow: None,
            frames: None,
            fps: None,
            text_reference_chars: 0,
            size: None,
            seconds: Some(5),
            aspect_ratio: Some("16:9".into()),
            resolution: Some("720p".into()),
            generate_audio: Some(false),
            continuity_pack_id: None,
            pack_asset_ids: Vec::new(),
            anchor_strength: None,
            motion_guidance: None,
            negative_prompt_active: false,
            cfg_active: false,
            no_onscreen_text: false,
            shot_scale: None,
            performance_mode: None,
            lip_sync_window: None,
            warnings: Vec::new(),
            wire_prompt: String::new(),
            wire_negative_prompt: None,
            estimate: None,
            charge: "未报价",
        },
        canvas_id: s.board.active_canvas_id(),
        revision: s.revision,
        expires_in_secs: 300,
        wire_prompt: "缓慢推进".into(),
    };
    review.preview.target_node_id = Some(target);
    s.seed_director_draft(target, &review, None);
    assert!(s.draft.prefs_for(target).is_none());
    review.preview.target_node_id = None;
    s.seed_director_draft(target, &review, None);
    let prefs = s.draft.prefs_for(target).unwrap();
    assert_eq!(prefs.service_id.as_deref(), Some("creative"));
    assert_eq!(prefs.model_id.as_deref(), Some("generic-video-v1"));
    assert_eq!(prefs.aspect_ratio.as_deref(), Some("16:9"));
    assert_eq!(prefs.resolution.as_deref(), Some("720p"));
    assert_eq!(prefs.generate_audio, Some(false));
    assert_eq!(prefs.seconds, Some(5));
    assert_eq!(prefs.video_mode, VideoMode::FirstLastFrame);
    assert_eq!(keyframes::resolve_keyframes(&s, target), (Some(3), Some(1)));
    assert!(s.director_reuse_issue(target).unwrap().contains("封面"));
    s.open_generation(target);
    assert!(!s.gen_ui.visible());
    assert_eq!(s.jobs.receipts().count(), 0);
    let mut order = s.board.inputs(target);
    s.draft.order_director_sources(target, &mut order);
    assert_eq!(order, [3, 1]);
    s.draft.prefs_mut(target).seconds = Some(9);
    review.preview.target_node_id = Some(target);
    s.seed_director_draft(target, &review, None);
    assert_eq!(s.draft.prefs_for(target).unwrap().seconds, Some(9));
    s.draft.prefs_mut(target).video_mode = VideoMode::Reference;
    assert!(s.director_reuse_issue(target).is_some());
    s.draft.prefs_mut(target).video_mode = VideoMode::FirstLastFrame;
    assert!(s.session.board.connect(2, target));
    keyframes::set_keyframe(&mut s, target, true, Some(2));
    assert!(s.director_reuse_issue(target).is_none());
    assert_eq!(keyframes::keyframe_uploads(&s, target), [2, 1]);
}

#[test]
fn director_shot_picker_keeps_the_proposed_media_scope_and_requires_another_review() {
    use rune::{Env, Runtime};
    let mut p = preview();
    p.video_mode = Some(VideoMode::Reference);
    p.reference_ids = vec![7];
    p.video_reference_ids = vec![4];
    p.audio_reference_ids = vec![10];
    p.sources[1].label = "3D 预演动作".into();
    p.sources.insert(
        2,
        GenerationSource {
            node_id: 10,
            title: "屋外雨声".into(),
            kind: "audio".into(),
            label: "参考音频".into(),
            take_id: None,
        },
    );
    assert_eq!(
        generation_sources(&p),
        [
            "参考 1 · 3D 机位照片 · 主机位",
            "视频 1 · 仅画面 · 3D 预演动作 · 预演 · 候选 #3",
            "音频 1 · 参考音频 · 屋外雨声",
            "文字 1 · 文本正文 · 对白",
        ]
    );
    let mut s = Studio::demo();
    s.session.services = super::super::creation::workflow_catalogue();
    let mut dialog = Dialog::new(ProposalKey::new(1, 2, "native"), p, &s.session);
    dialog.sync_constraints(&s.session.services);
    s.gen_ui.generation = Some(dialog);
    let mut rt = Runtime::new(s, crate::studio::view, (840., 560.), Env::new(true, 1.));
    rt.frame(0.);
    let click = |rt: &mut Runtime<Studio>, key: &str| {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.02);
    };
    click(&mut rt, "director-generation-parameters");
    assert!(rt.find("shot-param-steps").is_none());
    assert!(rt.find("shot-workflow-config").is_none());
    assert!(rt.find("shot-workflow-0").is_none());
    assert!(rt.find("shot-model-settings").is_none());
    click(&mut rt, "shot-seconds-10");
    click(&mut rt, "director-parameters-back");
    let d = rt.state.gen_ui.generation.as_ref().unwrap();
    let options = d.parameter_override().unwrap();
    assert_eq!(options.seconds, Some(10));
    assert!(
        options.generate_audio.is_none()
            && options.aspect_ratio.is_none()
            && options.resolution.is_none()
    );
    let fields = serde_json::to_value(&options).unwrap();
    for key in ["flow", "workflow", "variant_id", "steps", "overrides"] {
        assert!(fields.get(key).is_none());
    }
    assert!(d.review.is_none());
    assert_eq!(d.preview.video_reference_ids, [4]);
    assert_eq!(d.preview.audio_reference_ids, [10]);
    assert_eq!(d.preview.reference_ids, [7]);
    assert_eq!(d.preview.seconds, Some(5));
}

#[test]
fn tela_proposal_exposes_actual_output_but_edits_only_standard_shot_values() {
    use rune::{Env, Runtime};
    let mut s = Studio::demo();
    s.session.services = shot_ui::fixtures::tela_catalogue();
    let mut preview = preview();
    preview.reference_ids.truncate(1);
    preview.sources.remove(1);
    preview.video_mode = Some(VideoMode::Reference);
    let mut d = Dialog::new(ProposalKey::new(1, 2, "native"), preview, &s.session);
    d.sync_constraints(&s.session.services);
    s.gen_ui.generation = Some(d);
    let mut rt = Runtime::new(s, crate::studio::view, (840., 560.), Env::new(false, 1.));
    rt.frame(0.);
    let click = |rt: &mut Runtime<Studio>, key: &str| {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.02);
    };
    click(&mut rt, "director-generation-parameters");
    click(&mut rt, "shot-ratio-9:16");
    click(&mut rt, "shot-resolution-720P");
    for (key, value) in [
        ("shot-output-size", "736 × 1280"),
        ("shot-output-timing", "124 帧"),
    ] {
        assert!(
            rt.elements().iter().any(|e| !e.exiting
                && e.path.contains(key)
                && e.text.as_deref().is_some_and(|text| text.contains(value))),
            "{key} {value}"
        );
    }
    click(&mut rt, "director-parameters-back");
    let d = rt.state.gen_ui.generation.as_ref().unwrap();
    assert_eq!(d.preview.video_mode, Some(VideoMode::Reference));
    assert_eq!(d.preview.reference_ids, [7]);
    let changes = d.parameter_override().unwrap();
    assert_eq!(changes.aspect_ratio.as_deref(), Some("9:16"));
    assert_eq!(changes.resolution.as_deref(), Some("720P"));
    assert_eq!(changes.seconds, Some(5));
    let fields = serde_json::to_value(&changes).unwrap();
    for key in [
        "tela",
        "size",
        "frames",
        "first_frame",
        "refs",
        "audio",
        "workflow",
    ] {
        assert!(fields.get(key).is_none(), "{key}");
    }
    assert!(rt.state.jobs.receipts().next().is_none());
}
