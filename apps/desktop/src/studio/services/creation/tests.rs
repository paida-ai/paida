//! Headless Rune interaction and immutable dry-run checks. The synthetic
//! providers are disconnected or isolated local listeners with synthetic replies.
mod canvas;
mod contract;
mod fixtures;
mod loopback;
mod progress;
use super::*;
use fixtures::{boot, profile};
use rune::{Ime, Runtime};
use std::time::{Duration, Instant};

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn click(rt: &mut Runtime<Studio>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.02);
}

fn input(rt: &mut Runtime<Studio>, text: &str) {
    click(rt, "create-prompt");
    rt.ime(Ime::Commit(text.to_owned()));
    rt.frame(0.02);
}

fn inside(rt: &Runtime<Studio>, key: &str, size: (f32, f32)) -> [f32; 4] {
    let rect = rt
        .presented(key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .0;
    let [x, y, w, h] = rect;
    assert!(
        x >= -0.5 && y >= -0.5 && x + w <= size.0 + 0.5 && y + h <= size.1 + 0.5,
        "{key} {rect:?} outside {size:?}"
    );
    rect
}

fn image(id: u64) -> RefItem {
    RefItem {
        id,
        label: format!("机位 {id}"),
        kind: RefKind::Image,
        hint: None,
        bytes: super::super::media_tests::TINY_PNG.into(),
        preview: None,
    }
}

fn update(rt: &mut Runtime<Studio>) {
    rt.state.on_creation_refs_changed();
    rt.invalidate();
    rt.frame(0.02);
}

#[test]
fn reference_to_anchors_preserves_inputs_and_real_effective_values() {
    for (size, dark) in [((840., 560.), false), ((1370., 932.), true)] {
        let (_tmp, mut rt) = boot(size, dark, Some(CreateMode::Video));
        let mut end = 0.;
        for key in [
            "create-mode-btn",
            "create-model-btn",
            "create-ratio-btn",
            "create-video-mode-btn",
            "create-audio-toggle",
            "create-send-btn",
        ] {
            let [x, _, w, _] = inside(&rt, key, size);
            assert!(
                x >= end - 0.5,
                "{key} overlaps previous control at {x} < {end}"
            );
            end = x + w;
        }
        click(&mut rt, "create-ref-slot");
        for key in [
            "create-pick-local",
            "create-pick-video",
            "create-pick-audio",
            "create-pick-config",
        ] {
            inside(&rt, key, size);
        }
        rt.state.gen_ui.creation.popover = None;
        rt.state.gen_ui.creation.refs.push(image(45));
        update(&mut rt);
        click(&mut rt, "create-insert-45");
        input(&mut rt, "缓慢推进");
        click(&mut rt, "create-send-btn");
        let cs = &rt.state.gen_ui.creation;
        let fr = cs
            .frozen_review
            .as_ref()
            .unwrap_or_else(|| panic!("no preflight: {:?}", cs.error));
        assert_eq!(fr.capability, Capability::ReferenceToVideo);
        assert!(rt.elements().iter().any(|e| {
            e.path.contains("create-confirm-summary") && e.text.as_deref() == Some("全能参考")
        }));
        assert!(fr.prompt.contains("<Picture 1>"));
        let plan = fr.workflow.as_ref().unwrap();
        assert_eq!(plan.frames, Some(124));
        assert_eq!(
            plan.dimensions,
            Some(Dimensions {
                width: 768,
                height: 448
            })
        );
        assert!(!plan.values.contains_key("steps") && !plan.defaults.contains_key("steps"));
        assert_eq!(plan.generate_audio, Some(true));
        assert!(fr.seed.is_some());
        assert!(cs.active_job.is_none());
        inside(&rt, "create-confirm-send", size);
        click(&mut rt, "create-confirm-cancel");
        click(&mut rt, "create-video-mode-btn");
        click(&mut rt, "create-mode-frames");
        let cs = &rt.state.gen_ui.creation;
        assert!(cs.keyframes() && cs.refs.is_empty() && cs.prompt.text.is_empty());
        for key in [
            "create-first-frame",
            "create-last-frame",
            "create-swap-frames",
        ] {
            inside(&rt, key, size);
        }
        rt.state.gen_ui.creation.last_frame = Some(image(26));
        update(&mut rt);
        input(&mut rt, "转头");
        click(&mut rt, "create-send-btn");
        let cs = &rt.state.gen_ui.creation;
        assert!(!cs.confirm_open);
        assert!(cs.error.as_deref().unwrap().contains("首帧"));
        rt.state.gen_ui.creation.refs.push(image(25));
        update(&mut rt);
        click(&mut rt, "create-swap-frames");
        click(&mut rt, "create-send-btn");
        let cs = &rt.state.gen_ui.creation;
        let fr = cs
            .frozen_review
            .as_ref()
            .unwrap_or_else(|| panic!("missing confirmation: {:?}", cs.error));
        assert_eq!(fr.capability, Capability::FirstLastFrame);
        assert_eq!(fr.shot.refs[0].id, 26);
        assert_eq!(fr.shot.last_frame.as_ref().unwrap().id, 25);
        assert!(fr.request(&profile()).unwrap().extras.last_frame.is_some());
        click(&mut rt, "create-confirm-cancel");
        click(&mut rt, "create-video-mode-btn");
        click(&mut rt, "create-mode-reference");
        let cs = &rt.state.gen_ui.creation;
        assert_eq!(cs.refs[0].id, 45);
        assert!(cs.last_frame.is_none());
        assert!(cs.prompt.text.contains("@图片[45]") && cs.prompt.text.contains("缓慢推进"));
        assert_eq!(cs.selected_model_id.as_deref(), Some("h3"));
        assert!(cs.active_job.is_none());
    }
}

#[test]
fn mixed_markers_keep_identity_across_edits_and_block_deleted_items() {
    let mut cs = CreationState::default();
    cs.set_mode(CreateMode::Video);
    cs.refs.push(image(10));
    cs.refs.push(RefItem {
        kind: RefKind::Video,
        ..image(11)
    });
    cs.refs.push(image(12));
    cs.refs.push(RefItem {
        kind: RefKind::Audio,
        ..image(13)
    });
    cs.prompt = TextEdit::new("@图片[10] 参考 @视频[11] 与 @音频[13] 看向 @图片[12]");
    let before = cs.snapshot().outbound_prompt(true).unwrap();
    assert_eq!(
        before,
        "<Picture 1> 参考 <Video 1> 与 <Audio 1> 看向 <Picture 2>"
    );
    cs.reorder(12, false);
    assert_eq!(
        cs.snapshot().outbound_prompt(true).unwrap(),
        "<Picture 2> 参考 <Video 1> 与 <Audio 1> 看向 <Picture 1>"
    );
    cs.refs.remove(1);
    assert!(cs.snapshot().outbound_prompt(true).is_err());
    cs.set_video_mode(VideoMode::FirstLastFrame);
    assert!(cs.refs.is_empty() && cs.last_frame.is_none());
    cs.set_video_mode(VideoMode::Reference);
    assert_eq!(cs.refs.len(), 3);
}

#[test]
fn image_result_to_first_frame_pins_video_draft_without_copying_the_still_prompt() {
    let (tmp, mut rt) = boot((1370., 932.), false, Some(CreateMode::Image));
    input(&mut rt, "静态人物肖像");
    click(&mut rt, "create-ratio-btn");
    click(&mut rt, "shot-ratio-9:16");
    click(&mut rt, "create-ratio-btn");
    click(&mut rt, "create-send-btn");
    let cs = &rt.state.gen_ui.creation;
    assert_eq!(cs.params.aspect_ratio.as_deref(), Some("9:16"));
    assert!(cs.params.resolution.is_none() && cs.params.dimensions.is_none());
    let frozen = cs.frozen_review.as_ref().unwrap();
    assert_eq!(
        frozen.request(&profile()).unwrap().request.size,
        Some(Dimensions {
            width: 480,
            height: 864
        })
    );
    click(&mut rt, "create-confirm-cancel");
    let cs = &mut rt.state.gen_ui.creation;
    let path = tmp.0.join("result.png");
    fs::write(&path, super::super::media_tests::TINY_PNG).unwrap();
    cs.history.push(HistoryEntry {
        id: 202,
        mode: CreateMode::Image,
        prompt: cs.prompt.text.clone(),
        service_id: "flow-local".into(),
        model_id: "z".into(),
        params: cs.params.clone(),
        shot: Some(cs.snapshot()),
        temp_path: Some(path),
        poster_path: None,
        playback: None,
        extension: "png",
        byte_len: 70,
        status: HistoryStatus::Succeeded,
        error: None,
        error_kind: None,
        handed_off_node: None,
    });
    cs.selected_history = Some(202);
    rt.invalidate();
    rt.frame(0.02);
    click(&mut rt, "create-use-first");
    let start = Instant::now();
    while rt.state.gen_ui.creation.loading_reference.is_some()
        && start.elapsed() < Duration::from_secs(3)
    {
        rt.state.poll_creation_events();
        std::thread::yield_now();
    }
    let cs = &rt.state.gen_ui.creation;
    assert_eq!(cs.mode, CreateMode::Video);
    assert!(cs.keyframes());
    assert!(cs.prompt.text.is_empty());
    assert!(cs.last_frame.is_none() && cs.active_job.is_none() && !cs.confirm_open);
    assert_eq!(cs.refs.len(), 1, "{:?}", cs.error);
    assert_eq!(&*cs.refs[0].bytes, super::super::media_tests::TINY_PNG);
    assert_eq!(cs.selected_model_id.as_deref(), Some("h3"));
    rt.state.open_creation(CreateMode::Image);
    assert_eq!(rt.state.gen_ui.creation.prompt.text, "静态人物肖像");
}

#[test]
fn a_model_change_expires_consent_and_requires_reconciling_conflicting_shot_fields() {
    let (_tmp, mut rt) = boot((1370., 932.), true, Some(CreateMode::Video));
    rt.state.gen_ui.creation.refs.push(image(40));
    update(&mut rt);
    input(&mut rt, "独坐窗前");
    click(&mut rt, "create-ratio-btn");
    click(&mut rt, "shot-seconds-8");
    for hidden in [
        "create-workflow-btn",
        "shot-workflow-more",
        "shot-workflow-0",
        "shot-param-steps",
        "shot-param-seed",
        "shot-param-strength",
    ] {
        assert!(rt.find(hidden).is_none(), "{hidden}");
    }
    let cs = &rt.state.gen_ui.creation;
    assert_eq!(cs.params.seconds, Some(8));
    assert!(cs.seed.is_none() && cs.params.generate_audio.is_none());
    click(&mut rt, "create-ratio-btn");
    click(&mut rt, "create-send-btn");
    let cs = &mut rt.state.gen_ui.creation;
    let frozen = cs.frozen_review.as_ref().unwrap().clone();
    assert!(frozen.unchanged(cs));
    assert!(frozen.seed.is_some());
    let plan = frozen.workflow.as_ref().unwrap();
    assert_eq!(plan.seconds, Some(8));
    assert_eq!(plan.frames, Some(192));
    assert_eq!(plan.selection.version, 1);
    let prepared = frozen.request(&profile()).unwrap();
    assert_eq!(prepared.request.seed, frozen.seed);
    assert!(plan.selection.overrides.is_empty());
    assert!(!plan.values.contains_key("steps") && !plan.defaults.contains_key("steps"));
    let request = serde_json::to_value(&prepared.request).unwrap();
    for key in [
        "flow",
        "workflow",
        "variant_id",
        "version",
        "steps",
        "overrides",
    ] {
        assert!(request.get(key).is_none());
    }
    let display = shot_ui::plan_lines(plan).join(" ");
    assert!(display.contains("192 帧") && display.contains("成片音轨开启"));
    for key in ["SelfLift", "v1", "强度", "步数", "种子"] {
        assert!(!display.contains(key), "{display}");
    }
    let mut changed = profile();
    changed.base_url = "http://127.0.0.1:2".into();
    assert!(frozen.request(&changed).is_err());
    cs.refs[0] = image(41);
    assert!(!frozen.unchanged(cs));
    cs.refs[0] = image(40);
    cs.seed = Some(140);
    assert!(!frozen.unchanged(cs));
    cs.seed = None;
    cs.params.seconds = Some(10);
    assert!(!frozen.unchanged(cs));
    cs.params.seconds = Some(8);
    click(&mut rt, "create-confirm-cancel");
    let mut updated = profile();
    let old = updated
        .workflows
        .iter_mut()
        .find(|p| p.capability == Capability::ReferenceToVideo)
        .unwrap();
    old.enabled = false;
    let new = old.next_version();
    let mut new = paida_generation::WorkflowPreset {
        enabled: true,
        default: true,
        ..new
    };
    new.parameters
        .iter_mut()
        .find(|p| p.key == "seconds")
        .unwrap()
        .placement = paida_generation::Placement::Fixed;
    updated.workflows.push(new);
    assert!(frozen.request(&updated).is_err());
    rt.state.session.services = fixtures::catalogue(updated);
    rt.state.reconcile_creation_selection();
    rt.state.begin_creation_review();
    assert!(!rt.state.gen_ui.creation.confirm_open);
    assert_eq!(rt.state.gen_ui.creation.params.seconds, Some(8));
    rt.invalidate();
    rt.frame(0.02);
    click(&mut rt, "create-ratio-btn");
    assert!(rt.find("shot-workflow-0").is_none());
    assert!(rt.find("shot-seconds-8").is_none());
    assert!(rt.find("shot-conflict").is_some());
    click(&mut rt, "shot-defaults");
    assert_eq!(rt.state.gen_ui.creation.params.seconds, None);
    click(&mut rt, "create-ratio-btn");
    click(&mut rt, "create-send-btn");
    let cs = &rt.state.gen_ui.creation;
    let approved = cs
        .frozen_review
        .as_ref()
        .unwrap_or_else(|| panic!("{:?}", cs.error));
    let plan = approved.workflow.as_ref().unwrap();
    assert_eq!(plan.selection.version, 2);
    assert_eq!(plan.seconds, Some(5));
    assert!(plan.selection.overrides.is_empty());
    assert!(rt.state.gen_ui.creation.active_job.is_none());
}

pub(in crate::studio::services) fn workflow_catalogue() -> paida_generation::Catalogue {
    fixtures::catalogue(profile())
}

#[test]
fn material_purpose_is_inserted_as_visible_prompt_text_and_removal_blocks_confirmation() {
    let (_tmp, mut rt) = boot((1370., 932.), false, Some(CreateMode::Video));
    rt.state.gen_ui.creation.refs.push(image(34));
    update(&mut rt);
    click(&mut rt, "create-ref-slot");
    click(&mut rt, "create-purpose-34");
    click(&mut rt, "create-mention-34");
    assert!(
        rt.state
            .gen_ui
            .creation
            .prompt
            .text
            .contains("角色参考 @图片[34]")
    );
    click(&mut rt, "create-send-btn");
    let frozen = rt.state.gen_ui.creation.frozen_review.as_ref().unwrap();
    assert_eq!(frozen.prompt, "角色参考 <Picture 1>");
    click(&mut rt, "create-confirm-cancel");
    click(&mut rt, "create-ref-remove-0");
    rt.state.gen_ui.creation.refs.push(image(35));
    update(&mut rt);
    click(&mut rt, "create-send-btn");
    assert!(!rt.state.gen_ui.creation.confirm_open);
    assert!(
        rt.state
            .gen_ui
            .creation
            .error
            .as_deref()
            .is_some_and(|e| e.contains("34"))
    );
}

#[test]
fn model_trigger_preserves_wide_version_names_and_settings_opens_the_selected_model() {
    for (mode, id, title) in [
        (CreateMode::Image, "z", "Z-Image Turbo"),
        (CreateMode::Video, "h3", "H3 Singularity V3"),
    ] {
        for (size, dark) in [((1360., 880.), false), ((840., 560.), true)] {
            let (_tmp, mut rt) = boot(size, dark, Some(mode));
            let [x, _, width, _] = inside(&rt, "create-model-btn", size);
            if size.0 > 1000. {
                assert!(
                    width >= paida_ui::tabs::measure(title) + 34.,
                    "{title} clipped at {width}"
                );
            }
            assert!(x + width <= inside(&rt, "create-ratio-btn", size)[0]);
            rt.focus_by_role("button", title);
            click(&mut rt, "create-settings-btn");
            let editor = rt.state.gen_ui.editor.as_ref().unwrap();
            assert_eq!(editor.profile.id, "flow-local");
            let modal = editor.model_modal.as_ref().unwrap();
            assert_eq!(modal.id_edit.text, id);
            assert!(rt.state.gen_ui.creation.popover.is_none());
            assert!(rt.state.gen_ui.creation.active_job.is_none());
        }
    }
}

#[test]
fn long_prompt_has_an_explicit_last_line_and_a_scrollable_exact_wire_copy() {
    for (size, dark) in [((840., 560.), true), ((1360., 882.), false)] {
        let (_tmp, mut rt) = boot(size, dark, Some(CreateMode::Video));
        rt.state.gen_ui.creation.refs.push(image(82));
        update(&mut rt);
        let prompt = format!(
            "{}Location {}\n原声要求 · 请保留街道环境声和窗边的雨声。",
            "A slow camera push through a crowded street. ".repeat(76),
            "天光昏暗。".repeat(180)
        );
        input(&mut rt, &prompt);
        click(&mut rt, "create-send-btn");
        let cs = &rt.state.gen_ui.creation;
        assert_eq!(cs.frozen_review.as_ref().unwrap().prompt, prompt);
        inside(&rt, "create-confirm-preview", size);
        click(&mut rt, "create-confirm-preview");
        inside(&rt, "create-wire-card", size);
        assert!(rt.find("create-confirm-send").is_none());
        let [_, top, _, height] = inside(&rt, "create-wire-scroll", size);
        let before = rt.reveal_caret("create-wire-body").unwrap();
        assert!(
            before[1] > top + height,
            "{size:?} caret {before:?}, viewport {top}..{}, body {:?}, end {:?}",
            top + height,
            rt.presented("create-wire-body"),
            rt.presented("create-wire-end")
        );
        click(&mut rt, "create-wire-finish");
        for i in 1..=24 {
            rt.frame(0.05 + i as f64 * 0.03);
        }
        let [_, y, _, height_end] = rt.presented("create-wire-end").unwrap().0;
        assert!(
            y >= top && y + height_end <= top + height + 1.,
            "end at {y}, view {top}..{}",
            top + height
        );
        let [x, line, _, dy] = rt.reveal_caret("create-wire-body").unwrap();
        assert!(
            line >= top && line + dy <= top + height + 1.,
            "last line at {line}, view {top}..{}",
            top + height
        );
        assert_eq!(
            rt.text_offset_at("create-wire-body", x + 1., line + dy * 0.5),
            Some(prompt.len())
        );
        click(&mut rt, "create-wire-start");
        for i in 1..=24 {
            rt.frame(1. + i as f64 * 0.03);
        }
        assert!((rt.presented("create-wire-top").unwrap().0[1] - top).abs() < 1.);
        click(&mut rt, "create-wire-back");
        inside(&rt, "create-confirm-send", size);
        let cs = &rt.state.gen_ui.creation;
        assert_eq!(cs.frozen_review.as_ref().unwrap().prompt, prompt);
        assert!(cs.active_job.is_none());
    }
}
