//! Real pointer/keyboard regression for short drama, including links and undo.
use super::*;

fn choose(ui: &mut Ui, index: u32) {
    click(ui, "production-add");
    click(ui, &format!("production-choice-{index}"));
}

fn new_story(ui: &mut Ui) {
    blank(ui);
    choose(ui, 1);
    assert_eq!(ui.state.board.nodes.len(), 2);
    assert_eq!(ui.state.node(1).unwrap().kind, Kind::Video);
    assert_eq!(ui.state.node(2).unwrap().role(), AssetRole::Storyboard);
    assert_eq!(ui.state.board.inputs(2), [1]);
    assert_eq!(ui.state.session.selected, [2]);
}

#[test]
fn story_add_and_append_are_each_one_undoable_action() {
    run((1370., 932.), true, |ui| {
        new_story(ui);
        key(ui, Key::Command('z'));
        assert!(ui.state.board.nodes.is_empty());
        ui.state.redo();
        step(ui);
        assert_eq!(ui.state.board.inputs(2), [1]);
        click(ui, "story-add-2-1");
        assert_eq!(ui.state.board.inputs(2), [1, 3]);
        assert_eq!(ui.state.node(3).unwrap().kind, Kind::Video);
        assert_eq!(ui.state.session.selected, [2]);
        key(ui, Key::Command('z'));
        assert!(ui.state.board.get(3).is_none());
        assert_eq!(ui.state.board.inputs(2), [1]);
        assert!(ui.find("story-edit-2-1").is_some());
    });
}

#[test]
fn story_edits_the_actual_video_and_cannot_overwrite_its_neighbour() {
    for dark in [true, false] {
        run((1370., 932.), dark, |ui| {
            new_story(ui);
            click(ui, "story-edit-2-1");
            assert!(ui.find("story-prompt").is_some());
            ui.ime(Ime::Commit("点头。".into()));
            key(ui, Key::Backspace);
            ui.state.sync_text();
            assert_eq!(ui.state.node(1).unwrap().prompt, "点头");
            assert!(ui.state.node(2).unwrap().prompt.is_empty());
            click(ui, "story-add-2-1");
            click(ui, "story-edit-2-3");
            ui.ime(Ime::Commit("放下电话".into()));
            key(ui, Key::Escape);
            assert_eq!(ui.state.node(3).unwrap().prompt, "放下电话");
            assert!(ui.find("story-prompt").is_none());
            click(ui, "story-clip-2-1");
            assert!(ui.find("story-edit-2-1").is_some());
            click(ui, "storyboard-mode");
            click(ui, "production-choice-1");
            assert!(ui.find("story-edit-2-1").is_some());
            assert!(ui.find("story-edit-2-3").is_some());
            click(ui, "storyboard-mode");
            click(ui, "production-choice-0");
            click(ui, "storyboard-expand");
            assert!(ui.find("storyboard-fullscreen").is_some());
            click(ui, "story-edit-2-1");
            ui.ime(Ime::Commit("，回正。".into()));
            key(ui, Key::Escape);
            assert!(ui.find("storyboard-fullscreen").is_some());
            key(ui, Key::Escape);
            assert!(ui.find("storyboard-fullscreen").is_none());
            click(ui, "story-spec-2-1");
            assert_eq!(ui.state.session.selected, [1]);
            ui.state.flush().unwrap();
            let disk = ui
                .state
                .session
                .storage
                .project
                .as_ref()
                .unwrap()
                .load()
                .unwrap()
                .unwrap();
            assert_eq!(disk.inputs(2), [1, 3]);
            assert_eq!(disk.get(1).unwrap().prompt, "点头，回正。");
            assert_eq!(disk.get(3).unwrap().prompt, "放下电话");
            assert!(disk.get(2).unwrap().prompt.is_empty());
        })
    }
}

#[test]
fn story_fits_compact_and_desktop_windows_and_menu_follows_dock() {
    for &size in WINDOWS {
        run(size, true, |ui| {
            new_story(ui);
            within(
                ui,
                &[
                    "storyboard-toolbar",
                    "story-edit-2-1",
                    "story-add-2-1",
                    "story-spec-2-1",
                ],
                size,
            );
            click(ui, "storyboard-expand");
            within(
                ui,
                &["storyboard-toolbar", "story-edit-2-1", "story-clip-2-1"],
                size,
            );
            click(ui, "storyboard-expand");
            click(ui, "production-add");
            within(ui, &["production-menu"], size);
            let [x, y, w, h] = rect(ui, "production-menu");
            let [dx, dy, dw, _] = rect(ui, "production-dock");
            assert!((x + w / 2. - dx - dw / 2.).abs() < 1.);
            assert!(y + h <= dy + 1.);
            key(ui, Key::Up);
            key(ui, Key::Enter);
            assert_eq!(ui.state.node(3).unwrap().kind, Kind::Timeline);
        });
    }
}

#[test]
fn ten_choices_create_eleven_nodes_including_the_linked_video() {
    for night in [true, false] {
        run((1920., 1080.), night, |ui| {
            blank(ui);
            for (i, index) in [0, 1, 2, 3, 9, 5, 6, 7, 8, 11].into_iter().enumerate() {
                choose(ui, index);
                assert_eq!(
                    ui.state.board.nodes.len(),
                    i + 1 + usize::from(i >= 1),
                    "menu {index}"
                );
            }
            let expected = [
                (Kind::Text, AssetRole::Script),
                (Kind::Video, AssetRole::Plain),
                (Kind::Text, AssetRole::Storyboard),
                (Kind::Image, AssetRole::Character),
                (Kind::Image, AssetRole::Scene),
                (Kind::Stage3D, AssetRole::Plain),
                (Kind::Text, AssetRole::Plain),
                (Kind::Image, AssetRole::Plain),
                (Kind::Video, AssetRole::Plain),
                (Kind::Audio, AssetRole::Plain),
                (Kind::Timeline, AssetRole::Plain),
            ];
            ui.state.flush().unwrap();
            let disk = ui
                .state
                .session
                .storage
                .project
                .as_ref()
                .unwrap()
                .load()
                .unwrap()
                .unwrap();
            assert_eq!(disk.inputs(3), [2]);
            for (i, (kind, role)) in expected.into_iter().enumerate() {
                let node = disk.get((i + 1) as u64).unwrap();
                assert_eq!((node.kind, node.role()), (kind, role));
                for prev in disk.nodes.values().filter(|p| p.id < node.id) {
                    assert!(
                        (0..2).any(|axis| node.pos[axis] + node.size[axis] <= prev.pos[axis]
                            || prev.pos[axis] + prev.size[axis] <= node.pos[axis]),
                        "overlap between {} and {}",
                        prev.id,
                        node.id
                    );
                }
            }
        });
    }
}

#[test]
fn paged_strip_keeps_add_distinct_from_navigation_and_retains_fullscreen() {
    run((1370., 932.), true, |ui| {
        new_story(ui);
        click(ui, "storyboard-expand");
        let mut current = 1;
        for count in 2..=17 {
            click(ui, &format!("story-add-2-{current}"));
            current = count + 1;
            assert!(ui.find("storyboard-fullscreen").is_some());
            assert_eq!(ui.state.board.inputs(2).len(), count);
            if count == 9 || count == 17 {
                click(ui, "story-prev-2");
                let add = format!("story-add-2-{}", current - 1);
                separate(ui, &add, "story-next-2");
                separate(
                    ui,
                    "story-next-2",
                    &format!("story-expand-2-{}", current - 1),
                );
                if count == 17 {
                    separate(ui, "story-prev-2", "story-next-2");
                }
                click(ui, "story-next-2");
                assert!(ui.find(&format!("story-edit-2-{current}")).is_some());
            }
        }
    });
}

#[test]
fn right_click_anchor_checks_both_rectangles_before_placing_the_story() {
    run((1920., 1080.), true, |ui| {
        blank(ui);
        let old = ui
            .state
            .session
            .create(Kind::Video, [0., 0.], "原片", "")
            .unwrap();
        ui.state.after_edit();
        ui.state
            .add_asset(AssetRole::Storyboard, Some([1280., 160.]), "");
        let story = ui.state.session.selected[0];
        let video = ui.state.board.inputs(story)[0];
        assert_eq!(ui.state.board.nodes[&old].pos, [0., 0.]);
        let a = &ui.state.board.nodes[&old];
        for id in [video, story] {
            let b = &ui.state.board.nodes[&id];
            assert!(
                (0..2)
                    .any(|i| a.pos[i] + a.size[i] <= b.pos[i] || b.pos[i] + b.size[i] <= a.pos[i])
            );
        }
    });
}

#[test]
fn storyboard_exports_main_even_when_another_take_is_paused() {
    use crate::video::{Clip, Target};
    run((1370., 932.), true, |ui| {
        new_story(ui);
        let files = ui.state.root.join("episodes/ep01/assets");
        std::fs::create_dir_all(&files).unwrap();
        for id in [1, 2] {
            let rel = PathBuf::from(format!("episodes/ep01/assets/movie-{id}.mp4"));
            let src = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/studio11")
                .join(if id == 1 { "tram-a.mp4" } else { "tram-b.mp4" });
            std::fs::copy(src, ui.state.root.join(&rel)).unwrap();
            assert!(
                ui.state
                    .session
                    .board
                    .receive(1, Clip::new(id, rel, [640, 360], 2.))
            );
        }
        ui.state.after_edit();
        ui.state.deck.pause(Target { node: 1, take: 2 });
        step(ui);
        assert_eq!(
            ui.state.visible_clip(&ui.state.board.nodes[&1]).unwrap().id,
            2
        );
        assert_eq!(ui.state.board.nodes[&1].roll.main().unwrap().id, 1);
        click(ui, "storyboard-export");
        click(ui, "production-choice-0");
        let dst = files.join("chosen.mp4");
        ui.resolve_file_dialog(Some(dst.clone())).unwrap();
        step(ui);
        let a = std::fs::read(files.join("movie-1.mp4")).unwrap();
        let b = std::fs::read(files.join("movie-2.mp4")).unwrap();
        assert!(a != b && std::fs::read(dst).unwrap() == a);
        assert_eq!(ui.state.board.nodes[&1].roll.main().unwrap().id, 1);
    });
}

#[test]
fn stale_fullscreen_selection_cannot_block_the_live_board() {
    run((1370., 932.), false, |ui| {
        new_story(ui);
        click(ui, "storyboard-expand");
        click(ui, "story-edit-2-1");
        ui.ime(Ime::Commit("片段一".into()));
        ui.state.sync_text();
        ui.state.undo();
        ui.state.undo();
        ui.state.after_edit();
        ui.state.sync_text();
        step(ui);
        assert!(ui.find("storyboard-fullscreen").is_none());
        assert!(!ui.state.shell.blocking());
        assert!(ui.state.board.nodes.is_empty());
        choose(ui, 0);
        assert_eq!(ui.state.board.nodes.len(), 1);
    });
}

#[test]
fn storyboard_reflects_explicit_reference_order_and_vacant_frame_slots() {
    use paida_core::render::VideoMode;
    run((1370., 932.), true, |ui| {
        new_story(ui);
        let files = ui.state.root.join("episodes/ep01/assets");
        std::fs::create_dir_all(&files).unwrap();
        let mut add_image = |image: &str| {
            let id = ui
                .state
                .session
                .create(Kind::Image, [0., 0.], image, "")
                .unwrap();
            let file = PathBuf::from("episodes/ep01/assets").join(image);
            let src = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/studio11/tram-reference.png");
            std::fs::copy(src, ui.state.root.join(&file)).unwrap();
            let mut node = ui.state.board.get(id).unwrap().clone();
            node.image = Some(file);
            ui.state.session.board.put(node);
            ui.state.link(id, 1, true).unwrap();
            id
        };
        let a = add_image("a.png");
        let b = add_image("b.png");
        ui.state.session.selected = vec![2];
        ui.state.after_edit();
        let pa = ui.state.draft.prefs_mut(1);
        pa.video_mode = VideoMode::FirstLastFrame;
        pa.keyframes = Some((Some(b), Some(a)));
        let first = format!("story-ref-{b}-2-1");
        let last = format!("story-ref-{a}-2-1");
        step(ui);
        assert!(rect(ui, &first)[0] < rect(ui, &last)[0]);
        ui.state.draft.prefs_mut(1).keyframes = Some((None, Some(a)));
        step(ui);
        assert!(ui.find(&first).is_none());
        assert!(rect(ui, "story-slot-first-2-1")[0] < rect(ui, &last)[0]);
        let p = ui.state.draft.prefs_mut(1);
        p.video_mode = VideoMode::Reference;
        p.keyframes = None;
        p.image_reference_ids = Some(vec![b]);
        step(ui);
        assert!(ui.find(&first).is_some() && ui.find(&last).is_none());
        ui.state.draft.prefs_mut(1).image_reference_ids = Some(vec![]);
        step(ui);
        assert!(ui.find(&first).is_none() && ui.find(&last).is_none());
        assert_eq!(ui.state.board.inputs(1), [a, b]);
    })
}

#[test]
fn empty_story_script_control_selects_the_card_before_editing() {
    run((1370., 932.), true, |ui| {
        new_story(ui);
        ui.state.link(1, 2, false).unwrap();
        ui.state.session.selected.clear();
        ui.state.after_edit();
        step(ui);
        click(ui, "story-notes-2-0");
        assert!(ui.find("text-document").is_some());
        assert_eq!(ui.state.session.selected, [2]);
    })
}

#[test]
fn project_ideas_memory_and_suggestions_work_without_generating() {
    run((1370., 932.), false, |ui| {
        blank(ui);
        click(ui, "project-suggestions");
        click(ui, "suggest-1");
        assert_eq!(ui.state.board.inputs(2), [1]);
        click(ui, "project-memory");
        click(ui, "memory-node-2");
        assert_eq!(ui.state.session.selected, [2]);
        click(ui, "project-suggestions");
        click(ui, "suggest-1");
        assert_eq!(ui.state.board.nodes.len(), 2);
        click(ui, "project-memory");
        click(ui, "project-add-note");
        let id = ui.state.session.selected[0];
        assert_eq!(ui.state.board.nodes[&id].role(), AssetRole::Note);
        assert!(ui.find("text-document").is_some());
        click(ui, "text-body-done");
        click(ui, "project-ideas");
        click(ui, "idea-card-0");
        assert!(ui.state.shell.work.assistant);
        assert!(!ui.state.director_draft_text().is_empty());
        assert_eq!(ui.state.board.nodes.len(), 3);
    });
}
