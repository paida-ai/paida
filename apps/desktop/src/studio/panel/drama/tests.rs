//! Interact through Rune's regular pointer, IME and keyboard dispatcher on
//! isolated drama projects. No live service or writable user library is used.
use super::*;
use crate::canvas::{AssetRole, ProjectKind};
use rune::{Env, Ime, Mods, Runtime};
use std::{fs, path::PathBuf};

type Ui = Runtime<Studio>;
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn fixture(
    kind: Kind,
    role: Option<AssetRole>,
    size: (f32, f32),
    dark: bool,
    x: f32,
    y: f32,
) -> (Temp, Ui, Id) {
    let tmp =
        Temp(std::env::temp_dir().join(format!("paida-rune-shot-{}", paida_core::project::uid())));
    let root = paida_core::Session::create_project(&tmp.0, ProjectKind::Drama)
        .unwrap()
        .root
        .clone();
    let mut studio = Studio::open_project(root).unwrap();
    let scale = 5. / 6.;
    let id = studio
        .session
        .create_with_role(kind, [x / scale, y / scale], "试镜", "", role)
        .unwrap();
    studio.session.board.view.zoom = scale;
    studio.session.board.view.offset = [0., 0.];
    studio.session.selected = vec![id];
    studio.after_edit();
    assert!(studio.drama_canvas());
    let mut ui = Ui::new(
        studio,
        |s, cx| crate::studio::view(s, cx).key_layer(crate::studio::on_key),
        size,
        Env::new(dark, 1.),
    );
    frame(&mut ui);
    (tmp, ui, id)
}
fn frame(ui: &mut Ui) {
    ui.invalidate();
    ui.frame(0.02);
}
fn click(ui: &mut Ui, key: &str) {
    let (x, y) = ui
        .find(key)
        .unwrap_or_else(|| panic!("missing hit target {key}"));
    ui.pointer_move(x, y);
    ui.pointer_down(x, y);
    ui.pointer_up(x, y);
    frame(ui);
}
fn close(ui: &mut Ui) {
    ui.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    frame(ui);
}
fn rect(ui: &Ui, key: &str) -> [f32; 4] {
    ui.presented(key)
        .unwrap_or_else(|| panic!("missing {key}"))
        .0
}
fn inside(ui: &Ui, key: &str, size: (f32, f32)) {
    let a = rect(ui, key);
    assert!(
        a[0] >= 0. && a[1] >= 44. && a[0] + a[2] <= size.0 + 0.5 && a[1] + a[3] <= size.1 + 0.5,
        "{key} {a:?} at {size:?}"
    );
}
fn apart(ui: &Ui, key: &str, other: &str) {
    let a = rect(ui, key);
    let b = rect(ui, other);
    assert!(
        a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1],
        "{key} {a:?} overlaps {other} {b:?}"
    );
}
fn provider(ui: &mut Ui) {
    use paida_generation::{Catalogue, Settings, install_plugin};
    let mut p = install_plugin(
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../plugins/creative-provider/provider.js"
        ))
        .to_owned(),
        "local".into(),
    )
    .unwrap();
    p.base_url = "http://127.0.0.1:1".into();
    let defaults = p.capabilities.iter().map(|&c| (c, p.id.clone())).collect();
    ui.state.session.services = Catalogue::new(Settings {
        version: 1,
        services: vec![p],
        defaults,
    })
    .unwrap();
    frame(ui);
}

#[test]
fn selected_video_preserves_the_reference_geometry_while_menus_are_open() {
    let size = (2560., 1329.);
    for dark in [true, false] {
        let (_tmp, mut ui, id) = fixture(Kind::Video, None, size, dark, 896., 756.);
        provider(&mut ui);
        let [x, y, w, h] = rect(&ui, &format!("node-body-{id}"));
        let top = rect(&ui, "shot-tools");
        let card = rect(&ui, "edit-panel");
        assert!((top[2] - 1198.).abs() <= 1. && top[3] == 40., "{top:?}");
        assert_eq!([card[2], card[3]], [960., 228.]);
        assert!((top[0] + top[2] / 2. - x - w / 2.).abs() < 1.);
        assert!((top[1] + top[3] - y + 39.5).abs() < 1., "{top:?} {y}");
        assert!((card[1] - y - h - 13.5).abs() <= 1., "{card:?} {y} {h}");
        assert!(
            (top[0] - 534.).abs() < 1. && (top[1] - 676.5).abs() < 1.,
            "{top:?}"
        );
        assert!(
            (card[0] - 652.).abs() < 1. && (card[1] - 1036.).abs() < 1.,
            "{card:?}"
        );
        let plus = rect(&ui, "add-ref");
        assert_eq!([plus[2], plus[3]], [48., 48.]);
        click(&mut ui, "node-params-trigger");
        let panel = rect(&ui, "node-params-popover");
        let trigger = rect(&ui, "node-params-trigger");
        assert_eq!([panel[2], panel[3]], [434., 284.]);
        assert!(
            (panel[0] - trigger[0]).abs() < 1.1
                && (panel[1] + panel[3] + 12. - trigger[1]).abs() < 1.1,
            "{panel:?} {trigger:?}"
        );
        assert_eq!(rect(&ui, "shot-tools"), top);
        assert_eq!(rect(&ui, "edit-panel"), card);
        for key in [
            "node-duration-slider",
            "node-duration-input",
            "node-duration-add",
            "shot-ratios",
            "shot-resolutions",
        ] {
            inside(&ui, key, size);
        }
        for i in 0..7 {
            inside(&ui, &format!("node-ratio-{i}"), size);
        }
        close(&mut ui);
        assert!(ui.find("node-params-popover").is_none());
        for menu in [
            "shot-source",
            "shot-picture",
            "shot-sound",
            "shot-cut",
            "shot-clip",
            "shot-edit",
            "shot-stage",
            "node-style",
            "shot-camera",
            "shot-prompt-tools",
            "shot-polish",
        ] {
            click(&mut ui, menu);
            inside(&ui, &format!("{menu}-menu"), size);
            assert_eq!(rect(&ui, "shot-tools"), top);
            close(&mut ui);
        }
        assert_eq!(ui.state.session.jobs.receipts().count(), 0);
    }
}

#[test]
fn compact_video_editor_names_the_reference_mode_without_covering_send() {
    for dark in [true, false] {
        let (_tmp, mut ui, _) = fixture(Kind::Video, None, (440., 560.), dark, 86., 146.);
        assert!(rect(&ui, "edit-panel")[2] < 425.);
        assert!(ui.find_by_role("button", "全能参考").is_ok());
        let r = rect(&ui, "node-video-mode-trigger");
        assert!(r[2] >= 4. * font::CAPTION);
        apart(&ui, "node-params-trigger", "node-video-mode-trigger");
        apart(&ui, "node-video-mode-trigger", "generate");
        click(&mut ui, "node-video-mode-trigger");
        inside(&ui, "video-mode-reference", (440., 560.));
    }
}

#[test]
fn narrow_video_keeps_the_card_controls_clear_and_opens_the_selected_node() {
    for size in [
        (840., 560.),
        (900., 600.),
        (932., 620.),
        (1110., 680.),
        (1370., 932.),
        (1440., 900.),
        (1920., 1080.),
    ] {
        for dark in [true, false] {
            let (_tmp, mut ui, id) = fixture(Kind::Video, None, size, dark, 162., 150.);
            for key in [
                "shot-tools",
                "edit-panel",
                "node-prompt",
                "pick-provider",
                "node-params-trigger",
                "node-video-mode-trigger",
                "node-audio-toggle",
                "generate",
                "node-expand",
            ] {
                inside(&ui, key, size);
            }
            for name in [
                "card-mention",
                "card-upload",
                "card-assets",
                "card-first-last",
                "card-video-reference",
                "card-reference",
                "node-tag",
                "node-title",
            ] {
                apart(&ui, "shot-tools", &format!("{name}-{id}"));
            }
            for pair in [
                ("pick-provider", "node-params-trigger"),
                ("node-params-trigger", "node-video-mode-trigger"),
                ("node-audio-toggle", "generate"),
                ("edit-panel", "production-dock"),
            ] {
                apart(&ui, pair.0, pair.1);
            }
            click(&mut ui, &format!("card-mention-{id}"));
            assert!(ui.state.draft.popover_open());
            close(&mut ui);
            click(&mut ui, "node-params-trigger");
            inside(&ui, "node-params-popover", size);
            close(&mut ui);
            assert!(ui.state.gen_ui.review.is_none());
        }
    }
}

#[test]
fn all_drama_roles_keep_their_editors_and_type_specific_commands() {
    for (kind, role) in [
        (Kind::Text, None),
        (Kind::Text, Some(AssetRole::Script)),
        (Kind::Text, Some(AssetRole::Storyboard)),
        (Kind::Text, Some(AssetRole::Dialogue)),
        (Kind::Text, Some(AssetRole::Note)),
        (Kind::Image, None),
        (Kind::Image, Some(AssetRole::Character)),
        (Kind::Image, Some(AssetRole::Scene)),
        (Kind::Image, Some(AssetRole::Prop)),
        (Kind::Audio, None),
    ] {
        for (size, dark) in [((1370., 932.), true), ((840., 560.), false)] {
            let (_tmp, mut ui, id) = fixture(kind, role, size, dark, 185., 186.);
            provider(&mut ui);
            if role == Some(AssetRole::Storyboard) {
                assert!(ui.find("edit-panel").is_none());
                continue;
            }
            if role == Some(AssetRole::Script) {
                assert!(ui.find("edit-panel").is_none());
                assert!(ui.find("shot-tools").is_none());
                click(&mut ui, &format!("script-ai-{id}"));
            }
            for key in [
                "shot-tools",
                "edit-panel",
                "node-prompt",
                "pick-provider",
                "node-expand",
            ] {
                inside(&ui, key, size);
            }
            apart(&ui, "shot-tools", "edit-panel");
            apart(&ui, "production-dock", "edit-panel");
            if kind == Kind::Text {
                click(&mut ui, "node-prompt");
                ui.ime(Ime::Commit("写出眼神和动作。".into()));
                frame(&mut ui);
                for key in [
                    "text-expand",
                    "node-paper",
                    "text-generate",
                    "node-to-director",
                ] {
                    inside(&ui, key, size);
                }
                click(&mut ui, "node-paper");
                inside(&ui, "shot-tools", size);
                close(&mut ui);
                assert!(ui.find("node-params-trigger").is_none());
            } else {
                inside(&ui, "node-params-trigger", size);
                inside(&ui, "generate", size);
                apart(&ui, "generate", "node-params-trigger");
                click(&mut ui, "node-params-trigger");
                inside(&ui, "shot-tools", size);
                if kind == Kind::Image {
                    inside(&ui, "shot-ratios", size);
                    assert!(ui.find("node-duration-slider").is_none());
                }
                close(&mut ui);
            }
            click(&mut ui, "node-expand");
            assert!(ui.state.draft.expanded);
            inside(&ui, "node-expand", size);
            close(&mut ui);
            assert!(!ui.state.draft.expanded);
            assert_eq!(ui.state.draft.owner, Some(id));
            assert!(!ui.state.gen_ui.visible());
        }
    }
}

#[test]
fn style_camera_and_standard_choices_can_be_previewed_without_sending() {
    let (_tmp, mut ui, id) = fixture(Kind::Video, None, (1370., 932.), true, 424., 292.);
    provider(&mut ui);
    click(&mut ui, "node-style");
    click(&mut ui, "node-style-item-1");
    assert_eq!(ui.state.drama_style(), Some("国产都市写实"));
    click(&mut ui, "shot-camera");
    click(&mut ui, "shot-camera-item-1");
    assert!(ui.state.draft.input.text.contains("缓慢推进"));
    click(&mut ui, "node-prompt");
    ui.ime(Ime::Commit("雨停了。".into()));
    frame(&mut ui);
    let original = ui.state.draft.input.text.clone();
    let (prompt, _) = ui.state.drama_shot_prompt(&ui.state.board.nodes[&id]);
    assert_eq!(prompt.matches("国产都市写实").count(), 1);
    let mut node = ui.state.board.nodes[&id].clone();
    node.prompt = prompt.clone();
    assert_eq!(ui.state.drama_shot_prompt(&node).0, prompt);
    click(&mut ui, "production-ratio");
    click(&mut ui, "production-choice-2");
    assert_eq!(ui.state.drama_ratio(), Some("16:9"));
    let (_, ratio) = ui.state.drama_shot_prompt(&ui.state.board.nodes[&id]);
    assert_eq!(ratio, Some("16:9"));
    click(&mut ui, "node-params-trigger");
    click(&mut ui, "node-ratio-1");
    assert!(ui.find("node-params-popover").is_some());
    assert!(
        ui.state
            .draft
            .prefs_for(id)
            .and_then(|p| p.aspect_ratio.as_ref())
            .is_none()
    );
    click(&mut ui, "node-ratio-4");
    assert_eq!(
        ui.state
            .draft
            .prefs_for(id)
            .unwrap()
            .aspect_ratio
            .as_deref(),
        Some("1:1")
    );
    assert_eq!(
        ui.state.drama_shot_prompt(&ui.state.board.nodes[&id]).1,
        None
    );
    close(&mut ui);
    click(&mut ui, "node-audio-toggle");
    assert!(
        ui.state
            .draft
            .prefs_for(id)
            .unwrap()
            .generate_audio
            .is_some()
    );
    click(&mut ui, "shot-price");
    assert!(ui.state.gen_ui.review.is_some());
    assert_eq!(ui.state.session.jobs.receipts().count(), 0);
    assert_eq!(ui.state.board.nodes[&id].prompt, original);
    click(&mut ui, "back-canvas");
    click(&mut ui, "node-style-clear");
    assert_eq!(ui.state.drama_style(), None);
    assert_eq!(
        ui.state.drama_shot_prompt(&ui.state.board.nodes[&id]).0,
        original
    );
}

#[test]
fn tela_model_changes_actual_pixels_and_frames_without_freezing_the_draft() {
    use crate::studio::services::shot_ui::fixtures::tela_catalogue;
    for (size, dark, x, y) in [
        ((840., 560.), false, 162., 150.),
        ((1370., 932.), true, 424., 292.),
    ] {
        let (_tmp, mut ui, id) = fixture(Kind::Video, None, size, dark, x, y);
        ui.state.session.services = tela_catalogue();
        frame(&mut ui);
        click(&mut ui, "node-params-trigger");
        let check = |ui: &Ui, key: &str, needle: &str| {
            inside(ui, key, size);
            assert!(
                ui.elements().iter().any(|e| !e.exiting
                    && e.path.contains(key)
                    && e.text.as_deref().is_some_and(|v| v.contains(needle))),
                "{key} missing {needle}"
            );
        };
        check(&ui, "shot-output-size", "672 × 384");
        check(&ui, "shot-output-timing", "56 帧");
        check(&ui, "shot-output-timing", "2.33 秒");
        for (prefix, count) in [("node-ratio", 8), ("node-res", 6)] {
            let origin = rect(&ui, &format!("{prefix}-0"));
            for i in 1..count {
                let key = format!("{prefix}-{i}");
                inside(&ui, &key, size);
                apart(&ui, &format!("{prefix}-{}", i - 1), &key);
                let cell = rect(&ui, &key);
                assert_eq!(cell[1], origin[1], "{key} wrapped to a separate row");
                assert!((cell[2] - origin[2]).abs() < 1.);
            }
        }
        apart(&ui, "shot-output-size", "node-generation-options");
        apart(&ui, "shot-output-timing", "node-duration-input");
        click(&mut ui, "node-ratio-6");
        click(&mut ui, "node-res-4");
        check(&ui, "shot-output-size", "736 × 1280");
        assert!(ui.state.draft.prefs_for(id).unwrap().seconds.is_none());
        click(&mut ui, "node-duration-add");
        assert_eq!(ui.state.draft.prefs_for(id).unwrap().seconds, Some(3));
        check(&ui, "shot-output-timing", "73 帧");
        click(&mut ui, "shot-defaults");
        check(&ui, "shot-output-size", "672 × 384");
        check(&ui, "shot-output-timing", "56 帧");
        close(&mut ui);
        click(&mut ui, "node-audio-toggle");
        assert_eq!(
            ui.state.draft.prefs_for(id).unwrap().generate_audio,
            Some(false)
        );
        assert!(ui.state.jobs.generating_all(id).is_empty());
        assert!(ui.state.gen_ui.review.is_none());
    }
}

#[test]
fn the_duration_slider_stepper_and_text_entry_only_accept_supported_values() {
    let (_tmp, mut ui, id) = fixture(Kind::Video, None, (1370., 932.), true, 424., 292.);
    provider(&mut ui);
    click(&mut ui, "node-params-trigger");
    let current = |u: &Ui| u.state.draft.prefs_for(id).and_then(|p| p.seconds);
    let [x, y, w, h] = rect(&ui, "node-duration-slider");
    ui.pointer_down(x + 1., y + h / 2.);
    ui.pointer_move(x + w - 1., y + h / 2.);
    ui.pointer_up(x + w - 1., y + h / 2.);
    frame(&mut ui);
    assert_eq!(current(&ui), Some(10));
    ui.key(KeyEvent {
        key: Key::Left,
        mods: Mods::default(),
    });
    frame(&mut ui);
    assert_eq!(current(&ui), Some(5));
    click(&mut ui, "node-duration-add");
    assert_eq!(current(&ui), Some(10));
    click(&mut ui, "node-duration-sub");
    assert_eq!(current(&ui), Some(5));
    for (input, expected) in [("8", 5), ("10", 10)] {
        click(&mut ui, "node-duration-input");
        ui.key(KeyEvent {
            key: Key::Text("a".into()),
            mods: Mods {
                cmd: cfg!(target_os = "macos"),
                ctrl: !cfg!(target_os = "macos"),
                ..Default::default()
            },
        });
        ui.ime(Ime::Commit(input.into()));
        frame(&mut ui);
        assert_eq!(
            ui.state
                .draft
                .duration_edit
                .as_ref()
                .map(|input| input.text.as_str()),
            Some(input)
        );
        ui.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::default(),
        });
        frame(&mut ui);
        assert_eq!(current(&ui), Some(expected), "{input}");
    }
    assert!(ui.find("node-params-popover").is_some());
    click(&mut ui, "shot-defaults");
    assert_eq!(current(&ui), None);
    assert!(!ui.state.gen_ui.visible());
}

#[test]
fn character_sheets_apply_visible_text_or_cancel_and_board_modes_replace_each_other() {
    let (_tmp, mut ui, id) = fixture(
        Kind::Image,
        Some(AssetRole::Character),
        (1370., 932.),
        true,
        482.,
        160.,
    );
    provider(&mut ui);
    for (key, w, h) in [
        ("shot-character-card", 364., 44.),
        ("shot-character-outfit", 364., 44.),
    ] {
        let rect = rect(&ui, key);
        assert_eq!([rect[2], rect[3]], [w, h]);
    }
    click(&mut ui, "shot-character-card");
    click(&mut ui, "shot-character-field-0");
    ui.ime(Ime::Commit("林岚，夜班电车司机".into()));
    frame(&mut ui);
    click(&mut ui, "shot-character-apply");
    let original = ui.state.board.nodes[&id].prompt.clone();
    assert!(original.contains("夜班电车司机"));
    click(&mut ui, "shot-character-outfit");
    click(&mut ui, "shot-costume-1");
    close(&mut ui);
    assert_eq!(ui.state.board.nodes[&id].prompt, original);
    click(&mut ui, "shot-character-outfit");
    click(&mut ui, "shot-costume-0");
    click(&mut ui, "shot-character-apply");
    assert!(ui.state.board.nodes[&id].prompt.contains("深灰短外套"));
    click(&mut ui, "shot-character-board");
    click(&mut ui, "shot-character-board-item-1");
    click(&mut ui, "shot-character-board");
    click(&mut ui, "shot-character-board-item-2");
    let text = &ui.state.board.nodes[&id].prompt;
    assert_eq!(text.matches("角色板：").count(), 1);
    assert!(text.contains("悲伤表情") && text.contains("深灰短外套"));
    click(&mut ui, "shot-design");
    click(&mut ui, "shot-design-item-0");
    assert!(ui.find("shot-character-editor").is_some());
    close(&mut ui);
    assert_eq!(ui.state.session.jobs.receipts().count(), 0);
}

#[test]
fn profile_edits_retain_manual_lines_and_annotations() {
    let source = "她望向站台。\n角色身份：林岚\n  @图片[7] 手写批注\n服装造型：深灰色";
    let mut editor = super::character::Editor::read(15, source, super::character::Sheet::Profile);
    assert_eq!(editor.apply(), source);
    editor.fields[0] = TextEdit::new("黎明");
    assert_eq!(editor.apply(), source.replace("林岚", "黎明"));
}

#[test]
fn open_menus_can_switch_in_one_click_and_never_hide_the_toolbar() {
    for (size, y) in [((840., 560.), 186.), ((1370., 932.), 276.)] {
        let (_tmp, mut ui, id) = fixture(Kind::Video, None, size, true, 162., y);
        provider(&mut ui);
        apart(&ui, "shot-tools", "production-library");
        let bar = rect(&ui, "shot-tools");
        for (key, menu) in [
            ("shot-clip", "shot-clip-menu"),
            ("shot-stage", "shot-stage-menu"),
            ("node-params-trigger", "node-params-popover"),
            ("node-video-mode-trigger", "node-video-mode-popover"),
        ] {
            click(&mut ui, key);
            assert_eq!(bar, rect(&ui, "shot-tools"));
            if key == "node-video-mode-trigger" {
                assert!(ui.find("video-mode-first_last_frame").is_some());
            } else {
                inside(&ui, menu, size);
            }
        }
        click(&mut ui, "video-mode-first_last_frame");
        assert_eq!(
            ui.state.draft.prefs_for(id).unwrap().video_mode,
            paida_core::render::VideoMode::FirstLastFrame
        );
        for key in ["slot-first-frame", "slot-last-frame", "node-params-trigger"] {
            inside(&ui, key, size);
        }
        assert!(ui.state.gen_ui.review.is_none());
    }
}

#[test]
fn reference_picker_tracks_the_real_anchor_and_has_two_slots_with_the_same_gap() {
    for (y, below) in [(292., true), (754., false)] {
        let size = (2560., 1329.);
        let (_tmp, mut ui, _id) = fixture(Kind::Video, None, size, true, 895., y);
        provider(&mut ui);
        click(&mut ui, "node-video-mode-trigger");
        let trigger = rect(&ui, "node-video-mode-trigger");
        let menu = rect(&ui, "node-video-mode-popover");
        assert_eq!([menu[2], menu[3]], [192., 80.]);
        let reference = rect(&ui, "video-mode-reference");
        let first_last = rect(&ui, "video-mode-first_last_frame");
        assert_eq!(first_last[1] - reference[1], 36.);
        assert!((menu[0] - trigger[0]).abs() <= 1.);
        if below {
            assert!(
                (menu[1] - trigger[1] - trigger[3] - 8.).abs() <= 1.,
                "{trigger:?} {menu:?}"
            );
        } else {
            assert!(
                (menu[1] + menu[3] + 8. - trigger[1]).abs() <= 1.,
                "{trigger:?} {menu:?}"
            );
        }
        click(&mut ui, "video-mode-first_last_frame");
        let first = rect(&ui, "slot-first-frame");
        let last = rect(&ui, "slot-last-frame");
        let add = rect(&ui, "add-ref");
        assert_eq!([first[2], first[3], last[2], last[3]], [80., 48., 80., 48.]);
        assert_eq!([add[2], add[3]], [48., 48.]);
        assert!((last[0] - first[0] - 88.).abs() < 1.);
        assert!((add[0] - last[0] - 88.).abs() < 1.);
        click(&mut ui, "add-ref");
        assert_eq!(ui.state.draft.popover, Some(NodePopover::FrameSlot(true)));
        assert!(ui.state.gen_ui.review.is_none());
    }
}

#[test]
fn text_formats_are_reversible_and_never_rewrite_an_ai_instruction() {
    let size = (1370., 932.);
    let (_tmp, mut ui, id) = fixture(Kind::Text, None, size, true, 411., 295.);
    let composer = rect(&ui, "edit-panel");
    assert_eq!([composer[2], composer[3]], [800., 142.]);
    for key in [
        "add-ref",
        "node-ref-mention",
        "node-paper",
        "text-expand",
        "download",
        "format-divider",
        "format-link",
        "format-clear",
    ] {
        inside(&ui, key, size);
    }
    click(&mut ui, "node-prompt");
    ui.ime(Ime::Commit("写一个电车站的故事。".into()));
    frame(&mut ui);
    ui.state.draft.input.insert("夜班车\n窗外一盏灯");
    ui.state.sync_text();
    frame(&mut ui);
    let a = "夜班车\n".len();
    ui.state.draft.input.set_selection(a, a + "窗外".len());
    click(&mut ui, "format-bold");
    assert_eq!(ui.state.board.nodes[&id].prompt, "夜班车\n**窗外**一盏灯");
    click(&mut ui, "format-bold");
    assert_eq!(ui.state.board.nodes[&id].prompt, "夜班车\n窗外一盏灯");
    click(&mut ui, "format-h2");
    assert_eq!(ui.state.board.nodes[&id].prompt, "夜班车\n## 窗外一盏灯");
    click(&mut ui, "format-bold");
    assert_eq!(
        ui.state.board.nodes[&id].prompt,
        "夜班车\n## **窗外一盏灯**"
    );
    click(&mut ui, "format-bold");
    click(&mut ui, "format-quote");
    assert_eq!(ui.state.board.nodes[&id].prompt, "夜班车\n> 窗外一盏灯");
    click(&mut ui, "format-clear");
    assert_eq!(ui.state.board.nodes[&id].prompt, "夜班车\n窗外一盏灯");
    click(&mut ui, "format-link");
    assert!(ui.state.draft.input.focused && ui.find("text-body-input").is_some());
    ui.ime(Ime::Commit("站台".into()));
    frame(&mut ui);
    assert_eq!(ui.state.draft.input.text, "夜班车\n[窗外一盏灯](站台)");
    close(&mut ui);
    assert_eq!(
        ui.state.board.nodes[&id].prompt,
        "夜班车\n[窗外一盏灯](站台)"
    );
    assert_eq!(ui.state.instruction(id).text, "写一个电车站的故事。");
    assert_eq!(ui.state.session.jobs.receipts().count(), 0);
}

#[test]
fn stage_handoff_is_a_draft_only_and_keeps_the_existing_director_message() {
    let size = (1370., 932.);
    let (_tmp, mut ui, id) = fixture(Kind::Stage3D, None, size, true, 544., 273.);
    let composer = rect(&ui, "edit-panel");
    assert_eq!([composer[2], composer[3]], [800., 230.]);
    for key in [
        "shot-tools",
        "shot-stage-export",
        "add-ref",
        "node-ref-mention",
        "pick-provider",
        "stage-cast",
        "stage-ratio",
        "node-to-director",
    ] {
        inside(&ui, key, size);
    }
    click(&mut ui, "node-prompt");
    ui.ime(Ime::Commit("空旷的雨夜电车站。".into()));
    frame(&mut ui);
    click(&mut ui, "stage-cast");
    click(&mut ui, "stage-cast-item-2");
    click(&mut ui, "stage-ratio");
    click(&mut ui, "stage-ratio-item-1");
    assert_eq!(scene::stage_choices(&ui.state, id), ("无人物", "9:16"));
    ui.state.shell.work.message.insert("保留原稿。");
    click(&mut ui, "node-to-director");
    let text = ui.state.director_draft_text();
    for part in ["保留原稿。", "空旷的雨夜电车站。", "无人物", "9:16"] {
        assert_eq!(text.matches(part).count(), 1, "{text}");
    }
    assert_eq!(ui.state.board.nodes[&id].prompt, "空旷的雨夜电车站。");
    assert_eq!(ui.state.session.jobs.receipts().count(), 0);
    assert!(!ui.state.session.director_busy());
}

#[test]
fn stage_export_opens_the_real_review_and_cancel_never_renders() {
    let size = (1370., 932.);
    let (_tmp, mut ui, id) = fixture(Kind::Stage3D, None, size, true, 544., 273.);
    let scene = ui.state.session.stage_load(id).unwrap();
    click(&mut ui, "shot-stage-export");
    assert!(ui.state.stage_is_open());
    inside(&ui, "stage3d-export-picker", size);
    inside(&ui, "stage3d-export-confirm", size);
    click(&mut ui, "stage3d-export-cancel");
    assert!(ui.find("stage3d-export-picker").is_none());
    assert!(!ui.state.session.jobs.waiting(id));
    assert_eq!(ui.state.session.stage_load(id).unwrap(), scene);
}

#[test]
fn audio_exposes_voice_controls_and_blocks_missing_service_without_opening_a_review() {
    let size = (1370., 932.);
    let (_tmp, mut ui, id) = fixture(Kind::Audio, None, size, true, 545., 233.);
    ui.state.session.services =
        paida_generation::Catalogue::new(paida_generation::Settings::default()).unwrap();
    frame(&mut ui);
    let composer = rect(&ui, "edit-panel");
    assert_eq!([composer[2], composer[3]], [800., 142.]);
    for key in [
        "replace",
        "pick-provider",
        "node-params-trigger",
        "audio-rate",
        "audio-format",
        "generate",
    ] {
        inside(&ui, key, size);
    }
    for key in ["audio-rate", "audio-format", "generate"] {
        click(&mut ui, key);
        assert!(ui.state.draft.popover.is_none());
    }
    click(&mut ui, "node-params-trigger");
    assert_eq!(ui.state.draft.popover, Some(NodePopover::Params));
    close(&mut ui);
    click(&mut ui, "node-prompt");
    ui.ime(Ime::Commit("请在下一站下车。".into()));
    frame(&mut ui);
    click(&mut ui, "generate");
    assert_eq!(ui.state.board.nodes[&id].prompt, "请在下一站下车。");
    assert!(!ui.state.session.jobs.waiting(id));
    assert!(ui.state.audio.draft.is_none());
    assert!(ui.find("audio-gen-dialog").is_none());
    assert!(
        ui.state.jobs.message.contains("音频服务"),
        "{}",
        ui.state.jobs.message
    );
    assert_eq!(ui.state.jobs.receipts().count(), 0);
}

#[test]
fn short_window_tools_never_cover_card_titles_tags_or_the_text_edit_button() {
    for (kind, role) in [
        (Kind::Text, None),
        (Kind::Image, Some(AssetRole::Character)),
        (Kind::Image, Some(AssetRole::Scene)),
        (Kind::Image, Some(AssetRole::Prop)),
        (Kind::Audio, None),
        (Kind::Stage3D, None),
    ] {
        let size = (840., 560.);
        let (_tmp, mut ui, id) = fixture(kind, role, size, true, 298., 150.);
        for key in ["node-title", "node-tag"] {
            apart(&ui, "shot-tools", &format!("{key}-{id}"));
        }
        inside(&ui, "shot-tools", size);
        apart(&ui, "shot-tools", "production-library");
        apart(&ui, "shot-tools", "production-canvas");
        if kind == Kind::Text {
            let key = format!("card-write-{id}");
            apart(&ui, "shot-tools", &key);
            click(&mut ui, &key);
            assert!(ui.find("text-body-input").is_some());
        }
    }
}

#[test]
fn the_toolbox_copies_the_original_shot_without_starting_generation() {
    let (_tmp, mut ui, id) = fixture(Kind::Video, None, (1370., 932.), true, 429., 255.);
    provider(&mut ui);
    click(&mut ui, "node-prompt");
    ui.ime(Ime::Commit("蓝色的旧电车".into()));
    frame(&mut ui);
    click(&mut ui, "node-params-trigger");
    click(&mut ui, "node-ratio-2");
    close(&mut ui);
    click(&mut ui, "shot-toolbox");
    assert!(ui.state.is_tool_saved(id));
    assert_eq!(ui.state.board.nodes[&id].prompt, "蓝色的旧电车");
    let old = ui.state.board.nodes[&id].clone();
    assert!(old.shot.is_some());
    click(&mut ui, "production-toolbox");
    click(&mut ui, "production-choice-0");
    let copy = ui.state.session.selected[0];
    assert_ne!(copy, id);
    assert!(!ui.state.is_tool_saved(copy));
    assert_eq!(ui.state.board.nodes[&copy].prompt, old.prompt);
    assert_eq!(ui.state.board.nodes[&copy].shot, old.shot);
    click(&mut ui, "node-prompt");
    ui.ime(Ime::Commit(" · 侧面".into()));
    frame(&mut ui);
    ui.state.sync_text();
    assert_eq!(ui.state.board.nodes[&id], old);
    assert_ne!(ui.state.board.nodes[&copy].prompt, old.prompt);
    assert_eq!(ui.state.session.jobs.receipts().count(), 0);
}

#[test]
fn narrow_toolbars_keep_local_save_and_remove_on_each_type() {
    for kind in [
        Kind::Audio,
        Kind::Text,
        Kind::Stage3D,
        Kind::Image,
        Kind::Video,
    ] {
        let size = (840., 560.);
        let (_tmp, mut ui, id) = fixture(kind, None, size, true, 263., 150.);
        for key in ["shot-send-copy", "shot-toolbox"] {
            inside(&ui, key, size);
            apart(&ui, key, &format!("node-tag-{id}"));
        }
        let revision = ui.state.session.revision;
        click(&mut ui, "shot-toolbox");
        assert!(ui.state.is_tool_saved(id), "{kind:?}");
        click(&mut ui, "shot-toolbox");
        assert!(!ui.state.is_tool_saved(id), "{kind:?}");
        assert_eq!(ui.state.session.revision, revision);
        assert!(ui.state.board.get(id).is_some());
    }
}

#[test]
fn single_and_multi_send_share_the_native_destination_dialog_and_cancel_is_local() {
    let size = (1370., 932.);
    let (_tmp, mut ui, id) = fixture(Kind::Video, None, size, true, 380., 222.);
    click(&mut ui, "shot-send-copy");
    assert!(ui.find("send-canvas-picker").is_none());
    let current = ui.state.board.active_canvas_id();
    let next = ui.state.session.create_canvas("第二幕").unwrap();
    ui.state.session.switch_canvas(current).unwrap();
    let other = ui
        .state
        .session
        .create(Kind::Text, [810., 300.], "片名", "电车")
        .unwrap();
    for selected in [vec![id], vec![id, other]] {
        ui.state.session.selected = selected.clone();
        ui.state.after_edit();
        frame(&mut ui);
        let rev = ui.state.session.revision;
        click(&mut ui, "shot-send-copy");
        inside(&ui, "send-canvas-picker", size);
        click(&mut ui, &format!("send-canvas-target-{next}"));
        assert_eq!(ui.state.board.active_canvas_id(), current);
        click(&mut ui, "send-canvas-cancel");
        assert!(ui.find("send-canvas-picker").is_none());
        assert_eq!(ui.state.session.revision, rev);
        assert_eq!(ui.state.session.selected, selected);
        assert_eq!(ui.state.board.project_nodes().count(), 2);
        assert_eq!(ui.state.session.jobs.receipts().count(), 0);
    }
}

mod consistency_1211;
mod dialogue_1212;
mod imports;
mod popup_bounds;
