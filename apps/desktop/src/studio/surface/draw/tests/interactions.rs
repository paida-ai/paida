use super::*;

fn preview(ui: &mut Ui, handle: &str, dx: f32, dy: f32) -> Point {
    let (x, y) = ui
        .find(handle)
        .unwrap_or_else(|| panic!("missing {handle}"));
    ui.pointer_move(x, y);
    ui.pointer_down(x, y);
    ui.pointer_move(x + dx, y + dy);
    step(ui);
    [x + dx, y + dy]
}

#[test]
fn text_corners_resize_in_world_units_and_commit_only_on_release() {
    let fixture = Fixture::new();
    let mut ui = fixture.start(true, (1370., 932.));
    add(&mut ui, Kind::Text, Some(AssetRole::Plain), [480., 294.]);
    click(&mut ui, "handle-1");
    let original = ui.state.board.nodes[&1].clone();
    for (corner, left, top) in [
        ("nw", true, true),
        ("ne", false, true),
        ("sw", true, false),
        ("se", false, false),
    ] {
        let start = ui.state.session.revision;
        let handle = format!("text-resize-1-{corner}");
        let [x, y] = preview(
            &mut ui,
            &handle,
            if left { -50. } else { 50. },
            if top { -25. } else { 25. },
        );
        assert_eq!(ui.state.session.revision, start);
        assert_eq!(ui.state.board.nodes[&1], original);
        assert!(ui.find("edit-panel").is_none());
        let [_, _, w, h] = rect(&ui, "node-body-1");
        assert!(
            (w - 350.).abs() < 0.5 && (h - 250.).abs() < 0.5,
            "preview {corner}: {w} {h}"
        );
        ui.pointer_up(x, y);
        step(&mut ui);
        let node = &ui.state.board.nodes[&1];
        assert_eq!(node.size, [420., 300.]);
        assert_eq!(node.pos[0], original.pos[0] - if left { 60. } else { 0. });
        assert_eq!(node.pos[1], original.pos[1] - if top { 30. } else { 0. });
        ui.state.undo();
        step(&mut ui);
        assert_eq!(ui.state.board.nodes[&1], original);
    }
    let [x, y] = preview(&mut ui, "text-resize-1-se", -242., -205.);
    key(&mut ui, Key::Escape);
    ui.pointer_up(x, y);
    step(&mut ui);
    assert_eq!(ui.state.board.nodes[&1], original);
    assert!(ui.find("edit-panel").is_some());
}

#[test]
fn text_corner_keyboard_and_minimum_size_keep_a_valid_editor() {
    let fixture = Fixture::new();
    let mut ui = fixture.start(false, (1370., 932.));
    add(&mut ui, Kind::Text, None, [382., 265.]);
    click(&mut ui, "handle-1");
    ui.update(|_, tx| tx.focus("text-resize-1-se", true));
    step(&mut ui);
    key(&mut ui, Key::Right);
    assert_eq!(ui.state.board.nodes[&1].size, [361., 270.]);
    let [x, y] = preview(&mut ui, "text-resize-1-se", -270., -211.);
    ui.pointer_up(x, y);
    step(&mut ui);
    assert_eq!(ui.state.board.nodes[&1].size, [120., 80.]);
    union_contains(&ui, "node-body-1", "card-write-1");
    click(&mut ui, "card-write-1");
    assert!(ui.find("text-document").is_some());
}

#[test]
fn timeline_width_resize_keeps_the_opposite_edge_and_height_and_does_not_touch_the_cut() {
    let fixture = Fixture::new();
    let mut ui = fixture.start(true, (1370., 932.));
    add(&mut ui, Kind::Timeline, None, [184., 240.]);
    click(&mut ui, "handle-1");
    apart(&ui, "port-1-false", "timeline-resize-1-left");
    let original = ui.state.board.nodes[&1].clone();
    let [x, y] = preview(&mut ui, "timeline-resize-1-left", 350., 64.);
    assert_eq!(ui.state.board.nodes[&1], original);
    ui.pointer_up(x, y);
    step(&mut ui);
    let node = &ui.state.board.nodes[&1];
    assert_eq!(node.size, [840., original.size[1]]);
    assert_eq!(node.pos, [original.pos[0] + 360., original.pos[1]]);
    assert!(ui.state.board.cut_nodes().is_empty());
    ui.state.undo();
    step(&mut ui);
    assert_eq!(ui.state.board.nodes[&1], original);
}

#[test]
fn scene_card_keeps_caption_outside_the_picture_and_suggestions_are_editable() {
    let fixture = Fixture::new();
    let mut ui = fixture.start(true, (1370., 932.));
    ui.state.session.board.view.zoom = 1.;
    add(&mut ui, Kind::Image, Some(AssetRole::Scene), [501., 198.]);
    assert_eq!(ui.state.board.nodes[&1].size, [392., 456.]);
    apart(&ui, "scene-heading-1", "scene-picture-1");
    for (name, text) in [
        ("scene-board-1", "场景设定板"),
        ("scene-weather-1", "天气"),
        ("scene-empty-1", "无人空镜"),
    ] {
        union_contains(&ui, "scene-picture-1", name);
        click(&mut ui, name);
        assert!(ui.state.draft.input.text.contains(text));
        let before = ui.state.draft.input.text.clone();
        click(&mut ui, name);
        assert_eq!(ui.state.draft.input.text, before);
    }
    assert_eq!(ui.state.session.jobs.receipts().count(), 0);
}

#[test]
fn audio_shortcuts_open_the_right_draft_without_charging() {
    use paida_feature_audio::AudioCapabilityKind;
    let fixture = Fixture::new();
    let mut ui = fixture.start(false, (1370., 932.));
    add(&mut ui, Kind::Audio, None, [461., 214.]);
    for (key, expected) in [
        ("audio-effect-1", AudioCapabilityKind::SoundEffect),
        ("audio-gen-open-1", AudioCapabilityKind::Speech),
        ("audio-music-1", AudioCapabilityKind::Music),
    ] {
        click(&mut ui, key);
        let draft = ui.state.audio.draft.as_ref().unwrap();
        assert_eq!(draft.capability, expected);
        assert!(draft.preview.is_none());
        click(&mut ui, "audio-gen-close");
    }
    assert_eq!(ui.state.session.jobs.receipts().count(), 0);
}

#[test]
fn text_suggestions_only_fill_the_writing_instruction() {
    let fixture = Fixture::new();
    let mut ui = fixture.start(false, (1370., 932.));
    add(&mut ui, Kind::Text, None, [469., 258.]);
    click(&mut ui, "card-mention-1");
    assert!(ui.state.draft.popover_open());
    key(&mut ui, Key::Escape);
    for (name, text) in [
        ("text-storyboard-1", "分镜脚本"),
        ("text-roles-1", "人物"),
        ("text-expand-1", "润色"),
    ] {
        click(&mut ui, name);
        assert!(ui.state.instruction(1).text.contains(text));
        assert!(ui.state.board.nodes[&1].prompt.is_empty());
    }
    assert_eq!(ui.state.session.jobs.receipts().count(), 0);
}

#[test]
fn retouch_upload_opens_the_real_mask_editor_for_the_imported_asset() {
    let fixture = Fixture::new();
    let mut ui = fixture.start(true, (1370., 932.));
    add(&mut ui, Kind::Image, None, [426., 232.]);
    click(&mut ui, "card-retouch-1");
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../samples/portrait.jpg");
    ui.resolve_file_dialog(Some(path)).unwrap();
    let start = Instant::now();
    while ui.find("mask-surface").is_none() {
        ui.state.collect_media();
        ui.update(|s, tx| {
            s.poll_intake(tx);
        });
        ui.state.refresh_pictures();
        step(&mut ui);
        assert!(
            start.elapsed() < Duration::from_secs(7),
            "{}",
            ui.state.media_message()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(ui.state.board.nodes[&1].image.is_some());
    assert!(ui.find("mask-brush").is_some());
    assert!(ui.find("image-instruction").is_some());
    assert_eq!(ui.state.board.nodes.len(), 1);
}

#[test]
fn empty_stage_routes_to_real_asset_preview_and_actor_tools() {
    use paida_feature_stage3d::{LeftTab, StageMode};
    for (name, tab, sub) in [
        ("stage3d-upload-1", LeftTab::Props, 0),
        ("stage3d-assets-1", LeftTab::Props, 4),
        ("stage3d-set-1", LeftTab::Props, 0),
        ("stage3d-preview-1", LeftTab::Cameras, 1),
        ("stage3d-motion-1", LeftTab::Actors, 2),
    ] {
        let fixture = Fixture::new();
        let mut ui = fixture.start(true, (1370., 932.));
        add(&mut ui, Kind::Stage3D, None, [450., 233.]);
        assert_eq!(ui.state.board.nodes[&1].size, [420., 320.]);
        union_contains(&ui, "stage3d-card-1", name);
        apart(&ui, "stage3d-seed-1", "stage3d-open-1");
        click(&mut ui, name);
        assert!(ui.state.stage_is_open());
        assert_eq!(ui.state.stage3d.ui.left_tab, tab);
        assert_eq!(ui.state.stage3d.ui.asset_subfilter, sub);
        if name == "stage3d-upload-1" {
            let (_, options) = ui.file_dialog().unwrap();
            assert_eq!(options.filters[0].1, vec!["glb"]);
            ui.resolve_file_dialog_files(None).unwrap();
        }
        if tab != LeftTab::Props {
            assert_eq!(ui.state.stage3d.ui.mode, StageMode::Dynamic);
        }
        assert_eq!(ui.state.session.jobs.receipts().count(), 0);
    }
}

#[test]
fn selected_cards_keep_real_actions_at_low_window_fit_scales() {
    for (kind, role, keys) in [
        (
            Kind::Video,
            None,
            &[
                "card-upload-1",
                "card-assets-1",
                "card-reference-1",
                "card-first-last-1",
                "card-video-reference-1",
            ][..],
        ),
        (
            Kind::Image,
            None,
            &[
                "card-upload-1",
                "card-assets-1",
                "card-prompt-1",
                "card-reference-1",
                "card-retouch-1",
            ][..],
        ),
        (
            Kind::Text,
            None,
            &[
                "card-mention-1",
                "card-write-1",
                "text-storyboard-1",
                "text-roles-1",
                "text-expand-1",
            ][..],
        ),
        (
            Kind::Image,
            Some(AssetRole::Scene),
            &["scene-board-1", "scene-weather-1", "scene-empty-1"][..],
        ),
        (
            Kind::Image,
            Some(AssetRole::Character),
            &[
                "card-upload-1",
                "character-card-1",
                "character-outfit-1",
                "card-reference-1",
                "character-audio-1",
            ][..],
        ),
        (
            Kind::Audio,
            None,
            &[
                "audio-import-1",
                "audio-gen-open-1",
                "audio-effect-1",
                "audio-music-1",
            ][..],
        ),
        (
            Kind::Stage3D,
            None,
            &[
                "stage3d-upload-1",
                "stage3d-assets-1",
                "stage3d-set-1",
                "stage3d-preview-1",
                "stage3d-motion-1",
                "stage3d-seed-1",
                "stage3d-open-1",
            ][..],
        ),
    ] {
        let fixture = Fixture::new();
        let mut ui = fixture.start(false, (840., 560.));
        let [w, h] = ui.state.session.creative_size(kind, role);
        let z = 120. / h;
        ui.state.session.board.view.zoom = z;
        add(&mut ui, kind, role, [448. - w * z * 0.5, 199.]);
        click(&mut ui, "handle-1");
        let body = if kind == Kind::Stage3D {
            "stage3d-card-1"
        } else {
            "node-body-1"
        };
        for (idx, key) in keys.iter().enumerate() {
            union_contains(&ui, body, key);
            apart(&ui, "shot-tools", key);
            apart(&ui, "edit-panel", key);
            for other in &keys[idx + 1..] {
                apart(&ui, key, other);
            }
        }
    }
}

#[test]
fn stage_cta_stays_clear_of_the_lower_editor_with_or_without_a_poster() {
    for template in [None, Some("dialogue")] {
        let fixture = Fixture::new();
        let mut ui = fixture.start(false, (840., 560.));
        ui.state
            .session
            .stage_create([340., 180.], Some("预演"), template)
            .unwrap();
        ui.state.after_edit();
        step(&mut ui);
        apart(&ui, "stage3d-open-1", "edit-panel");
        click(&mut ui, "stage3d-open-1");
        assert!(ui.state.stage_is_open());
    }
}
