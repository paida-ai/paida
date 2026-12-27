//! Interactions run through Rune hit testing and the same project session used
//! by the desktop. These tests have no generation service, account or network.
use super::*;
use crate::canvas::{AssetRole, NodeTag, ProjectKind};
use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

type Ui = Runtime<Studio>;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("paida-card-{}", crate::project::uid())))
    }

    fn start(&self, dark: bool, size: (f32, f32)) -> Ui {
        let mut s = Studio::home(self.0.clone());
        s.session = paida_core::Session::create_project(&self.0, ProjectKind::Drama).unwrap();
        s.shell.bind_document(&mut s.session);
        assert!(s.drama_canvas());
        s.session.board.view.zoom = 5. / 6.;
        let mut ui = Runtime::new(
            s,
            |s, cx| crate::studio::view(s, cx).key_layer(crate::studio::on_key),
            size,
            Env::new(dark, 1.),
        );
        step(&mut ui);
        ui
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn step(ui: &mut Ui) {
    ui.invalidate();
    ui.frame(0.02);
}

fn click(ui: &mut Ui, key: &str) {
    let (x, y) = ui.find(key).unwrap_or_else(|| panic!("missing {key}"));
    ui.pointer_move(x, y);
    ui.pointer_down(x, y);
    ui.pointer_up(x, y);
    step(ui);
}

fn key(ui: &mut Ui, key: Key) {
    ui.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    step(ui);
}

fn rect(ui: &Ui, key: &str) -> [f32; 4] {
    ui.presented(key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .0
}

fn union_contains(ui: &Ui, outer: &str, inner: &str) {
    let [x, y, w, h] = rect(ui, outer);
    let [a, b, c, d] = rect(ui, inner);
    assert!(
        a >= x - 0.1 && a + c <= x + w + 0.1 && b >= y - 0.1 && b + d <= y + h + 0.1,
        "{inner} outside {outer}"
    );
}

fn apart(ui: &Ui, one: &str, two: &str) {
    let [x, y, w, h] = rect(ui, one);
    let [a, b, c, d] = rect(ui, two);
    assert!(
        x + w <= a + 0.1 || y + h <= b + 0.1 || a + c <= x + 0.1 || b + d <= y + 0.1,
        "{one} overlaps {two} at {:?} and {:?}",
        rect(ui, one),
        rect(ui, two)
    );
}

fn add(ui: &mut Ui, kind: Kind, role: Option<AssetRole>, at: Point) -> Id {
    let z = ui.state.board.view.zoom;
    let id = ui
        .state
        .session
        .create_with_role(kind, at.map(|v| v / z), "新卡片", "", role)
        .unwrap();
    ui.state.session.selected.clear();
    ui.state.after_edit();
    step(ui);
    id
}

mod interactions;
mod transfer;

#[test]
fn video_card_at_eighty_three_percent_has_operable_anchors_and_prompt_in_both_themes() {
    for (size, dark, at) in [
        ((1370., 932.), true, [424., 292.]),
        ((840., 560.), false, [176., 186.]),
    ] {
        let fixture = Fixture::new();
        let mut ui = fixture.start(dark, size);
        assert_eq!(add(&mut ui, Kind::Video, None, at), 1);
        assert!(ui.find("node-tag-1").is_none());
        click(&mut ui, "handle-1");
        let [x, y, w, h] = rect(&ui, "node-body-1");
        assert!((w - 568. * 5. / 6.).abs() < 0.1 && (h - 320. * 5. / 6.).abs() < 0.1);
        let (left, cy) = ui.find("port-1-false").unwrap();
        let (right, _) = ui.find("port-1-true").unwrap();
        assert!((cy - (y + h / 2.)).abs() < 0.1 && left < x && right > x + w);
        assert!((x - left - (right - x - w)).abs() < 0.1);
        apart(&ui, "handle-1", "node-tag-1");
        let keys = [
            "card-mention-1",
            "card-upload-1",
            "card-assets-1",
            "card-reference-1",
            "card-first-last-1",
            "card-video-reference-1",
        ];
        for (i, key) in keys.iter().enumerate() {
            union_contains(&ui, "node-body-1", key);
            for other in &keys[i + 1..] {
                apart(&ui, key, other);
            }
            apart(&ui, key, "shot-tools");
            apart(&ui, key, "edit-panel");
        }
        click(&mut ui, "node-tag-1");
        click(&mut ui, "tag-pick-2");
        assert_eq!(ui.state.board.nodes[&1].tag, NodeTag::Purple);
        click(&mut ui, "card-mention-1");
        assert!(ui.find("node-ref-popover").is_some());
        key(&mut ui, Key::Escape);
        click(&mut ui, "card-reference-1");
        assert!(ui.find("node-ref-popover").is_some());
        key(&mut ui, Key::Escape);
        for shortcut in ["card-first-last-1", "card-video-reference-1"] {
            click(&mut ui, shortcut);
            assert!(ui.state.draft.popover_open());
            key(&mut ui, Key::Escape);
        }
        click(&mut ui, "node-prompt");
        ui.ime(Ime::Commit("电车驶入车站".into()));
        step(&mut ui);
        assert_eq!(ui.state.draft.input.text, "电车驶入车站");
        click(&mut ui, "card-assets-1");
        assert!(ui.find("production-drawer").is_some());
        assert_eq!(ui.state.board.nodes[&1].prompt, "电车驶入车站");
        assert_eq!(ui.state.session.jobs.receipts().count(), 0);
    }
}

#[test]
fn upload_uses_the_native_picker_and_busy_cards_have_no_second_action() {
    let fixture = Fixture::new();
    let mut ui = fixture.start(true, (1370., 932.));
    add(
        &mut ui,
        Kind::Image,
        Some(AssetRole::Character),
        [455., 211.],
    );
    click(&mut ui, "card-upload-1");
    assert!(ui.file_dialog_multiple());
    ui.resolve_file_dialog_files(None).unwrap();
    step(&mut ui);
    assert!(ui.state.board.nodes[&1].image.is_none());
    let path = fixture.0.join("portrait.jpg");
    fs::write(
        &path,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../samples/portrait.jpg"
        )),
    )
    .unwrap();
    click(&mut ui, "card-upload-1");
    ui.resolve_file_dialog_files(Some(vec![path])).unwrap();
    step(&mut ui);
    assert!(ui.state.session.jobs.waiting(1));
    assert!(ui.find("working-1").is_some());
    apart(&ui, "working-1", "character-heading-1");
    assert!(ui.find("card-mention-1").is_none());
    assert!(ui.find("card-upload-1").is_none());
    let begin = Instant::now();
    while ui.state.session.jobs.waiting(1) {
        assert!(begin.elapsed() < Duration::from_secs(10));
        ui.state.session.collect_media();
        std::thread::yield_now();
    }
    ui.state.after_edit();
    step(&mut ui);
    let node = &ui.state.board.nodes[&1];
    assert_eq!(node.role(), AssetRole::Character);
    assert!(ui.state.root.join(node.image.as_ref().unwrap()).is_file());
    assert!(ui.find("working-1").is_none());
    assert!(ui.find("card-upload-1").is_none());
}

#[test]
fn notes_and_dialogue_keep_editable_content_separate_from_instructions() {
    for role in [AssetRole::Plain, AssetRole::Dialogue, AssetRole::Note] {
        let fixture = Fixture::new();
        let mut ui = fixture.start(true, (1370., 932.));
        add(&mut ui, Kind::Text, Some(role), [430., 263.]);
        union_contains(&ui, "node-body-1", "card-write-1");
        click(&mut ui, "card-write-1");
        assert!(ui.find("text-body-input").is_some());
        assert_eq!(ui.state.session.selected, vec![1]);
        let body = "车站，外景。\n远处传来铃声。";
        ui.ime(Ime::Commit(body.into()));
        key(&mut ui, Key::Escape);
        assert_eq!(ui.state.board.nodes[&1].prompt, body);
        assert!(ui.state.instruction(1).text.is_empty());
        assert!(ui.find("card-write-1").is_none());
        union_contains(&ui, "node-body-1", "node-content-1");
        assert_eq!(ui.state.session.jobs.receipts().count(), 0);
    }
}

#[test]
fn audio_and_stage_cards_open_the_real_editors_without_submitting_a_request() {
    let fixture = Fixture::new();
    let mut ui = fixture.start(false, (1370., 932.));
    add(&mut ui, Kind::Audio, None, [511., 228.]);
    apart(&ui, "audio-import-1", "audio-gen-open-1");
    click(&mut ui, "audio-import-1");
    assert!(ui.file_dialog().is_some());
    ui.resolve_file_dialog_files(None).unwrap();
    step(&mut ui);
    click(&mut ui, "audio-gen-open-1");
    assert!(ui.find("audio-gen-dialog").is_some());
    click(&mut ui, "audio-gen-close");
    add(&mut ui, Kind::Stage3D, None, [512., 390.]);
    click(&mut ui, "stage3d-open-2");
    assert!(ui.state.stage_is_open());
    assert_eq!(ui.state.session.jobs.receipts().count(), 0);
}

#[test]
fn timeline_only_exposes_an_input_and_rejects_a_reverse_wire_without_mutation() {
    let fixture = Fixture::new();
    let mut ui = fixture.start(true, (1370., 932.));
    add(&mut ui, Kind::Timeline, None, [172., 192.]);
    add(&mut ui, Kind::Video, None, [430., 557.]);
    click(&mut ui, "handle-1");
    assert!(ui.find("port-1-true").is_none());
    click(&mut ui, "port-1-false");
    assert!(ui.find("node-ref-opt-2").is_some());
    key(&mut ui, Key::Escape);
    click(&mut ui, "handle-2");
    let (x, y) = ui.find("port-2-false").unwrap();
    let (a, b) = ui.find("node-body-1").unwrap();
    ui.pointer_down(x, y);
    ui.pointer_move(a, b);
    ui.pointer_up(a, b);
    step(&mut ui);
    assert_eq!(ui.state.board.link_count(), 0);
    assert!(ui.state.media_message().contains("只接收"));
}

#[test]
fn image_roles_open_references_and_prompt_on_the_clicked_node_not_the_old_selection() {
    for role in [AssetRole::Character, AssetRole::Prop, AssetRole::Plain] {
        let fixture = Fixture::new();
        let mut ui = fixture.start(true, (1370., 932.));
        add(&mut ui, Kind::Video, None, [120., 210.]);
        add(&mut ui, Kind::Image, Some(role), [720., 197.]);
        click(&mut ui, "handle-1");
        click(&mut ui, "card-reference-2");
        assert_eq!(ui.state.session.selected, vec![2]);
        assert!(ui.find("node-ref-popover").is_some());
        key(&mut ui, Key::Escape);
        if role == AssetRole::Character {
            click(&mut ui, "character-card-2");
            assert!(ui.find("shot-character-editor").is_some());
            click(&mut ui, "shot-character-cancel");
            click(&mut ui, "node-prompt");
        } else {
            click(&mut ui, "card-prompt-2");
        }
        assert!(ui.state.draft.input.focused);
        ui.ime(Ime::Commit("试拍".into()));
        click(&mut ui, "handle-1");
        assert_eq!(ui.state.board.nodes[&2].prompt, "试拍");
        assert!(ui.state.board.nodes[&1].prompt.is_empty());
        assert_eq!(ui.state.board.nodes[&2].role(), role);
    }
}

#[test]
fn tiny_cards_have_no_hidden_actions_and_the_title_is_draggable() {
    let fixture = Fixture::new();
    let mut ui = fixture.start(false, (1370., 932.));
    add(&mut ui, Kind::Image, None, [562., 320.]);
    let start = ui.state.board.nodes[&1].pos;
    let (x, y) = ui.find("handle-1").unwrap();
    ui.pointer_down(x, y);
    ui.pointer_move(x + 48., y - 22.);
    ui.pointer_up(x + 48., y - 22.);
    step(&mut ui);
    assert_ne!(ui.state.board.nodes[&1].pos, start);
    ui.state.session.selected.clear();
    ui.state.session.board.view.zoom = 0.32;
    ui.state.session.board.view.offset = [206., 184.];
    step(&mut ui);
    assert!(ui.find("node-body-1").is_some());
    for key in [
        "card-upload-1",
        "card-assets-1",
        "card-reference-1",
        "card-prompt-1",
        "card-mention-1",
    ] {
        assert!(ui.find(key).is_none(), "{key} visible on a thumbnail");
    }
}

#[test]
fn panorama_does_not_show_blank_image_actions_and_missing_clips_do_not_look_empty() {
    use paida_core::imagery::{Lens, Method, Operation as Effect, Recipe};
    let fixture = Fixture::new();
    let mut ui = fixture.start(true, (1370., 932.));
    add(&mut ui, Kind::Image, Some(AssetRole::Scene), [130., 250.]);
    add(&mut ui, Kind::Video, None, [728., 250.]);
    let rel = PathBuf::from("episodes/ep01/assets/example.jpg");
    let file = ui.state.root.join(&rel);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(
        file,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../samples/portrait.jpg"
        )),
    )
    .unwrap();
    let mut photo = ui.state.board.nodes[&1].clone();
    photo.image = Some(rel.clone());
    photo.recipe = Some(Recipe {
        source: rel,
        operation: Effect::Scene {
            method: Method::Existing,
            placement: Lens::default(),
            camera: Lens::default(),
            seed: 1,
        },
    });
    ui.state.session.board.put(photo);
    let relative = PathBuf::from("episodes/ep01/assets/missing.mp4");
    let clip = crate::video::Clip::new(1, relative.clone(), [768, 448], 2.);
    assert!(ui.state.session.board.receive(2, clip));
    ui.state.missing.insert(relative);
    step(&mut ui);
    union_contains(&ui, "node-body-1", "pano-badge-1");
    union_contains(&ui, "node-body-2", "missing-2");
    for key in [
        "card-upload-1",
        "card-mention-1",
        "card-upload-2",
        "card-mention-2",
    ] {
        assert!(ui.find(key).is_none());
    }
}

#[test]
fn script_buttons_offer_writing_upload_and_paste_without_auto_generation() {
    for (dark, source) in [(false, "ai"), (false, "paste"), (true, "upload")] {
        let fixture = Fixture::new();
        let mut ui = fixture.start(dark, (1370., 932.));
        ui.state.session.board.view.zoom = 1.;
        add(&mut ui, Kind::Text, Some(AssetRole::Script), [416., 254.]);
        click(&mut ui, "handle-1");
        assert!(ui.find("edit-panel").is_none());
        let mut last: Option<f32> = None;
        for key in ["script-ai-1", "script-upload-1", "script-paste-1"] {
            union_contains(&ui, "node-body-1", key);
            let [_, y, w, h] = rect(&ui, key);
            assert!((w - 160.).abs() < 0.1 && (h - 36.).abs() < 0.1);
            if let Some(prev) = last {
                assert!((y - prev - 8_f32).abs() < 0.1);
            }
            last = Some(y + h);
        }
        click(&mut ui, &format!("script-{source}-1"));
        let text = "外景，站台。\n林岚回头。";
        if source == "ai" {
            assert!(ui.find("node-prompt").is_some());
            ui.ime(Ime::Commit("写一场重逢".into()));
            step(&mut ui);
            assert_eq!(ui.state.instruction(1).text, "写一场重逢");
            assert!(ui.state.board.nodes[&1].prompt.is_empty());
        } else {
            if source == "paste" {
                let requests = ui.take_clipboard_read_requests();
                assert_eq!(requests.len(), 1);
                assert!(
                    ui.complete_clipboard_read(requests[0].id, rune::ClipboardContent::new(text))
                );
            } else {
                assert!(!ui.file_dialog_multiple());
                let file = fixture.0.join("台词.md");
                fs::write(&file, format!("\u{feff}{}", text.replace('\n', "\r\n"))).unwrap();
                ui.resolve_file_dialog(Some(file)).unwrap();
            }
            step(&mut ui);
            assert_eq!(ui.state.board.nodes[&1].prompt, text);
            apart(&ui, "card-heading-1", "node-content-1");
            assert!(ui.state.instruction(1).text.is_empty());
            ui.state.undo();
            step(&mut ui);
            assert!(ui.state.board.nodes[&1].prompt.is_empty());
        }
        assert_eq!(ui.state.session.jobs.receipts().count(), 0);
    }
}

#[test]
fn stale_script_input_and_non_audio_character_file_are_never_applied() {
    let fixture = Fixture::new();
    let mut ui = fixture.start(true, (1370., 932.));
    add(&mut ui, Kind::Text, Some(AssetRole::Script), [180., 256.]);
    add(
        &mut ui,
        Kind::Image,
        Some(AssetRole::Character),
        [745., 262.],
    );
    click(&mut ui, "script-paste-1");
    let request = ui.take_clipboard_read_requests().remove(0);
    ui.state
        .session
        .type_prompt(1, "已修改".into(), None)
        .unwrap();
    assert!(ui.complete_clipboard_read(request.id, rune::ClipboardContent::new("新剧本")));
    step(&mut ui);
    assert_eq!(ui.state.board.nodes[&1].prompt, "已修改");
    click(&mut ui, "handle-2");
    apart(&ui, "character-audio-2", "edit-panel");
    click(&mut ui, "character-audio-2");
    let (_, options) = ui.file_dialog().unwrap();
    assert!(
        options.filters[0]
            .1
            .iter()
            .all(|ext| paida_core::audio::is_audio_extension(ext))
    );
    ui.resolve_file_dialog(Some(fixture.0.join("unexpected.png")))
        .unwrap();
    step(&mut ui);
    assert!(ui.state.board.inputs(2).is_empty());
    assert!(!ui.state.session.jobs.waiting(2));
    assert_eq!(ui.state.session.jobs.receipts().count(), 0);
}

#[test]
fn character_editor_and_clothes_are_reachable_and_the_audio_bar_stays_below_the_portrait() {
    for (dark, zoom) in [(true, 0.66), (false, 1.)] {
        let fixture = Fixture::new();
        let mut ui = fixture.start(dark, (1370., 932.));
        ui.state.session.board.view.zoom = zoom;
        add(
            &mut ui,
            Kind::Image,
            Some(AssetRole::Character),
            [435., 200.],
        );
        for k in [
            "card-upload-1",
            "character-card-1",
            "character-outfit-1",
            "card-reference-1",
        ] {
            union_contains(&ui, "character-portrait-1", k);
        }
        apart(&ui, "character-heading-1", "character-portrait-1");
        apart(&ui, "character-audio-1", "character-portrait-1");
        click(&mut ui, "character-edit-1");
        assert!(ui.find("shot-character-editor").is_some());
        click(&mut ui, "shot-character-cancel");
        click(&mut ui, "character-outfit-1");
        assert!(ui.find("shot-character-editor").is_some());
        click(&mut ui, "shot-character-field-0");
        ui.ime(Ime::Commit("蓝色雨衣".into()));
        step(&mut ui);
        click(&mut ui, "shot-character-apply");
        assert!(ui.state.board.nodes[&1].prompt.contains("蓝色雨衣"));
        assert_eq!(ui.state.session.jobs.receipts().count(), 0);
    }
}

#[test]
fn focused_script_action_is_keyboard_operable_and_a_late_file_stays_on_its_canvas() {
    let fixture = Fixture::new();
    let mut ui = fixture.start(true, (1370., 932.));
    let first = ui.state.board.active_canvas_id();
    add(&mut ui, Kind::Text, Some(AssetRole::Script), [355., 210.]);
    ui.update(|_, tx| tx.focus("script-upload-1", true));
    step(&mut ui);
    key(&mut ui, Key::Enter);
    assert!(ui.file_dialog().is_some());
    let file = fixture.0.join("台词.txt");
    fs::write(&file, "别写入另一张画布").unwrap();
    ui.state.session.create_canvas("第二场").unwrap();
    ui.state.after_edit();
    ui.resolve_file_dialog(Some(file)).unwrap();
    step(&mut ui);
    assert!(ui.state.board.nodes.is_empty());
    ui.state.session.switch_canvas(first).unwrap();
    assert!(ui.state.board.nodes[&1].prompt.is_empty());
}

#[test]
fn an_actual_reference_click_links_to_the_correct_shot_and_does_not_issue_a_request() {
    let fixture = Fixture::new();
    let mut ui = fixture.start(true, (1370., 932.));
    add(&mut ui, Kind::Image, None, [140., 240.]);
    add(&mut ui, Kind::Video, None, [720., 254.]);
    let mut source = ui.state.board.nodes[&1].clone();
    let path = PathBuf::from("episodes/ep01/assets/车站.png");
    let full = ui.state.session.root.join(&path);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    fs::write(
        full,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/studio11/tram-reference.png"
        )),
    )
    .unwrap();
    source.image = Some(path);
    ui.state.session.board.put(source);
    step(&mut ui);
    click(&mut ui, "card-mention-2");
    click(&mut ui, "node-ref-opt-1");
    assert_eq!(ui.state.board.inputs(2), vec![1]);
    assert_eq!(ui.state.session.selected, vec![2]);
    assert_eq!(ui.state.session.jobs.receipts().count(), 0);
    assert!(ui.find("node-ref-popover").is_none());
}

#[test]
fn compact_character_all_four_inputs_stay_above_the_prompt_and_keep_their_actions() {
    let fixture = Fixture::new();
    let mut ui = fixture.start(false, (840., 560.));
    ui.state.session.board.view.zoom = 0.8;
    add(
        &mut ui,
        Kind::Image,
        Some(AssetRole::Character),
        [226., 182.],
    );
    click(&mut ui, "handle-1");
    let controls = [
        "card-upload-1",
        "character-card-1",
        "character-outfit-1",
        "card-reference-1",
        "character-audio-1",
    ];
    for (i, key) in controls.iter().enumerate() {
        union_contains(&ui, "node-body-1", key);
        apart(&ui, key, "edit-panel");
        apart(&ui, key, "shot-tools");
        for other in controls.iter().skip(i + 1) {
            apart(&ui, key, other);
        }
    }
    click(&mut ui, "character-audio-1");
    assert!(ui.file_dialog().is_some());
    ui.resolve_file_dialog(None).unwrap();
    assert_eq!(ui.state.session.jobs.receipts().count(), 0);
}
