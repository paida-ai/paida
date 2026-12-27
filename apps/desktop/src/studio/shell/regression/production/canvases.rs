//! Exercise the actual production selector, text input, mode changes and tabs.
use super::*;

fn type_name(ui: &mut Ui, value: &str) {
    assert!(ui.find("canvas-name").is_some());
    ui.ime(Ime::Commit(value.into()));
    step(ui);
}

fn add_page(ui: &mut Ui, value: &str) {
    click(ui, "production-switch");
    click(ui, "production-canvas-new");
    type_name(ui, value);
    key(ui, Key::Enter);
    assert_eq!(ui.state.board.active_canvas_name(), value);
    assert_eq!(ui.state.shell.work.stage, Stage::Assets);
    assert!(ui.state.session.selected.is_empty());
    assert!(ui.find("production-welcome").is_some());
}

#[test]
fn project_canvas_selector_changes_the_graph_not_the_tab_or_project_title() {
    for (size, night) in [((840., 560.), true), ((1370., 932.), false)] {
        run(size, night, |ui| {
            blank(ui);
            let project = ui.state.root.clone();
            let name = ui.state.project_title();
            let tabs = ui.state.shell.desk.order.clone();
            click(ui, "start-asset-1-0");
            // A new scene is fitted below the shot toolbar. Switching pages
            // must preserve that actual working view, even at laptop height.
            within(ui, &["node-body-1", "shot-tools", "edit-panel"], size);
            let view = ui.state.board.view;
            let original = ui.state.board.nodes.clone();
            assert_eq!(original.len(), 1);
            add_page(ui, "角色设计");
            let actors = ui.state.board.active_canvas_id();
            assert_eq!(actors, 1);
            assert!(ui.state.board.nodes.is_empty());
            click(ui, "start-asset-0-0");
            let actor = *ui.state.board.nodes.keys().next().unwrap();
            assert!(!original.contains_key(&actor));
            click(ui, "production-switch");
            click(ui, "canvas-more-1");
            click(ui, "production-canvas-rename");
            type_name(ui, "主画布");
            key(ui, Key::Enter);
            assert!(ui.find("canvas-name").is_some());
            assert_eq!(ui.state.board.active_canvas_name(), "角色设计");
            key(ui, Key::Escape);
            click(ui, "production-switch");
            click(ui, "canvas-more-1");
            click(ui, "production-canvas-rename");
            type_name(ui, "角色 · 林岚");
            click(ui, "rename-confirm");
            assert_eq!(ui.state.board.active_canvas_name(), "角色 · 林岚");
            assert_eq!(ui.state.project_title(), name);
            click(ui, "production-list");
            click(ui, "production-switch");
            within(
                ui,
                &[
                    "production-canvas-0",
                    "production-canvas-1",
                    "production-canvas-new",
                    "production-canvas-search",
                    "canvas-more-1",
                ],
                size,
            );
            click(ui, "production-canvas-0");
            assert_eq!(ui.state.shell.work.stage, Stage::Assets);
            assert_eq!(ui.state.board.nodes, original);
            assert_eq!(ui.state.board.view, view);
            assert_eq!(ui.state.shell.desk.order, tabs);
            assert_eq!(ui.state.root, project);
            click(ui, "production-switch");
            click(ui, "production-canvas-1");
            assert_eq!(ui.state.board.active_canvas_name(), "角色 · 林岚");
            assert!(ui.state.board.get(actor).is_some());
            ui.state.flush().unwrap();
            let saved = crate::canvas::Board::from_json(
                &std::fs::read(project.join("episodes/ep01/canvases/main.canvas.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(saved.active_canvas_id(), actors);
            assert_eq!(saved.canvas_pages().len(), 2);
            assert_eq!(saved.project_nodes().count(), 2);
        });
    }
}

#[test]
fn ordinary_and_drama_recents_do_not_cross_or_convert_on_resume() {
    run((1370., 932.), true, |ui| {
        blank(ui);
        let drama = ui.state.root.clone();
        add_page(ui, "分镜");
        click(ui, "tab-create");
        let ordinary = ui.state.root.clone();
        click(ui, "add-video");
        assert_ne!(drama, ordinary);
        click(ui, "project-actions");
        assert!(ui.find("visit-project-1").is_none());
        key(ui, Key::Escape);
        click(ui, "fixed-home");
        click(ui, "nav-home");
        assert!(ui.find("recent-0").is_some());
        assert!(ui.find("recent-1").is_none());
        click(ui, "nav-studio");
        assert_eq!(ui.state.recent_indices(true).collect::<Vec<_>>(), vec![1]);
        assert!(ui.find("stage-project-0").is_none());
        click(ui, "latest-drama");
        assert_eq!(ui.state.root, drama);
        click(ui, "stage-1");
        assert_eq!(ui.state.board.active_canvas_name(), "分镜");
        click(ui, "project-tab-1");
        assert_eq!(ui.state.root, ordinary);
        assert_eq!(ui.state.board.nodes.len(), 1);
        assert_eq!(ui.state.shell.work.stage, Stage::Canvas);
        assert!(ui.find("production-switch").is_none());
        assert!(ui.find("join-screen").is_none());
        click(ui, "fixed-home");
        click(ui, "nav-studio");
        click(ui, "intake-2");
        click(ui, "open-drama");
        assert_ne!(ui.state.root, ordinary);
        assert_ne!(ui.state.root, drama);
        assert_eq!(ui.state.board.canvas_pages().len(), 1);
        assert_eq!(ui.state.board.active_canvas_name(), "主画布");
        assert_eq!(ui.state.shell.desk.order.len(), 3);
    });
}

#[test]
fn page_drafts_retain_references_only_on_the_originating_canvas() {
    run((1370., 932.), true, |ui| {
        blank(ui);
        click(ui, "start-asset-1-0");
        click(ui, "agent-on");
        click(ui, "agent-prefs");
        click(ui, "agent-options");
        click(ui, "director-input");
        ui.ime(Ime::Commit("场景草稿".into()));
        step(ui);
        assert_eq!(ui.state.director_refs(), [1]);
        add_page(ui, "人物");
        assert!(ui.state.director_refs().is_empty());
        assert_eq!(ui.state.director_draft_text(), "");
        click(ui, "director-input");
        ui.ime(Ime::Commit("人物草稿".into()));
        step(ui);
        click(ui, "production-switch");
        click(ui, "production-canvas-0");
        assert_eq!(ui.state.director_draft_text(), "场景草稿");
        assert_eq!(ui.state.director_refs(), [1]);
        click(ui, "production-switch");
        click(ui, "production-canvas-1");
        assert_eq!(ui.state.director_draft_text(), "人物草稿");
        assert!(ui.state.director_refs().is_empty());
    });
}

#[test]
fn long_canvas_menu_scrolls_and_keeps_actions_reachable_by_keyboard() {
    run((840., 560.), false, |ui| {
        blank(ui);
        for n in 1..=16 {
            ui.state
                .session
                .create_canvas(&format!("第{n}集 · 车站与新人物的场景设计"))
                .unwrap();
        }
        step(ui);
        click(ui, "production-switch");
        within(
            ui,
            &["production-canvas-new", "production-canvas-search"],
            (840., 560.),
        );
        key(ui, Key::Escape);
        assert_eq!(ui.state.board.active_canvas_id(), 16);
        click(ui, "production-switch");
        for _ in 0..14 {
            key(ui, Key::Down);
        }
        for _ in 0..4 {
            ui.frame(0.18);
        }
        within(ui, &["production-canvas-13"], (840., 560.));
        key(ui, Key::Enter);
        assert_eq!(ui.state.board.active_canvas_id(), 13);
        click(ui, "production-switch");
        click(ui, "production-canvas-new");
        key(ui, Key::Escape);
        assert_eq!(ui.state.board.canvas_pages().len(), 17);
        assert_eq!(ui.state.board.active_canvas_id(), 13);
    });
}

#[test]
fn two_drama_tabs_use_different_books_even_with_identical_page_numbers() {
    run((1370., 932.), true, |ui| {
        blank(ui);
        let first = ui.state.root.clone();
        add_page(ui, "第一部的人设");
        add_page(ui, "第一部的分镜");
        click(ui, "fixed-home");
        blank(ui);
        let second = ui.state.root.clone();
        add_page(ui, "第二部的场景");
        for (i, path, expected) in [
            (0, &first, vec!["主画布", "第一部的人设", "第一部的分镜"]),
            (1, &second, vec!["主画布", "第二部的场景"]),
        ] {
            click(ui, &format!("project-tab-{i}"));
            assert_eq!(&ui.state.root, path);
            click(ui, "project-actions");
            assert!(ui.find("visit-project-1").is_none());
            assert!(ui.find("project-open").is_none());
            key(ui, Key::Escape);
            click(ui, "production-switch");
            let names = ui
                .state
                .board
                .canvas_pages()
                .into_iter()
                .map(|p| p.name)
                .collect::<Vec<_>>();
            assert_eq!(names, expected);
            for n in 0..expected.len() {
                assert!(ui.find(&format!("production-canvas-{n}")).is_some());
            }
            assert!(
                ui.find(&format!("production-canvas-{}", expected.len()))
                    .is_none()
            );
            click(ui, "production-canvas-1");
            assert_eq!(ui.state.board.active_canvas_name(), expected[1]);
            assert_eq!(ui.state.shell.desk.order.len(), 2);
        }
    });
}

#[test]
fn drama_library_create_keeps_its_kind_and_old_workspaces_keep_their_type() {
    run((1370., 932.), true, |ui| {
        click(ui, "new-canvas");
        let normal = ui.state.root.clone();
        click(ui, "fixed-home");
        blank(ui);
        let first = ui.state.root.clone();
        click(ui, "fixed-home");
        click(ui, "nav-studio");
        click(ui, "browse-drama");
        assert!(ui.find("library-project-0").is_some());
        assert!(ui.find("library-project-1").is_none());
        click(ui, "library-create");
        assert_eq!(ui.state.board.project_kind(), ProjectKind::Drama);
        assert_eq!(ui.state.shell.work.stage, Stage::Assets);
        assert_ne!(first, ui.state.root);
        assert_ne!(normal, ui.state.root);
        assert_eq!(ui.state.recent_indices(true).count(), 2);
        assert_eq!(ui.state.recent_indices(false).count(), 1);
        click(ui, "project-actions");
        click(ui, "project-menu-home");
        assert!(ui.state.shell.home_visible);
        click(ui, "nav-home");
        click(ui, "all-projects");
        assert!(ui.find("library-project-0").is_none());
        assert!(ui.find("library-project-1").is_none());
        assert!(ui.find("library-project-2").is_some());
    });
}

fn page_order(ui: &Ui) -> Vec<u64> {
    ui.state
        .board
        .canvas_pages()
        .into_iter()
        .map(|p| p.id)
        .collect()
}

#[test]
fn picker_search_filters_without_switching_and_keyboard_selects_only_a_hit() {
    for (size, night) in [((840., 560.), false), ((1370., 932.), true)] {
        run(size, night, |ui| {
            blank(ui);
            add_page(ui, "人物 · Alpha");
            add_page(ui, "站台分镜");
            click(ui, "production-switch");
            separate(ui, "production-canvas-0", "production-canvas-1");
            separate(ui, "production-canvas-1", "production-canvas-2");
            click(ui, "production-canvas-search");
            ui.ime(Ime::Commit("不存在".into()));
            step(ui);
            within(
                ui,
                &[
                    "canvas-search-input",
                    "canvas-no-results",
                    "canvas-search-cancel",
                ],
                size,
            );
            assert!(ui.find("production-canvas-0").is_none());
            key(ui, Key::Enter);
            assert_eq!(ui.state.board.active_canvas_id(), 2);
            click(ui, "canvas-search-cancel");
            click(ui, "production-canvas-search");
            ui.ime(Ime::Commit("aLPHa".into()));
            step(ui);
            assert!(ui.find("production-canvas-0").is_none());
            assert!(ui.find("production-canvas-1").is_some());
            assert!(ui.find("production-canvas-2").is_none());
            key(ui, Key::Enter);
            assert_eq!(ui.state.board.active_canvas_id(), 1);
            click(ui, "production-switch");
            click(ui, "production-canvas-search");
            ui.ime(Ime::Commit("站台".into()));
            step(ui);
            key(ui, Key::Escape);
            assert!(ui.find("production-canvas-list").is_none());
            assert_eq!(ui.state.board.active_canvas_id(), 1);
            assert_eq!(page_order(ui), [0, 1, 2]);
        });
    }
}

#[test]
fn picker_drag_and_pin_update_order_without_moving_the_selection() {
    run((1370., 932.), true, |ui| {
        blank(ui);
        add_page(ui, "人物");
        add_page(ui, "站台");
        click(ui, "start-asset-1-0");
        let active = ui.state.session.selected.clone();
        click(ui, "production-switch");
        drag(ui, "canvas-grip-2", 0., -2. * metrics::CANVAS_LIST_ROW);
        assert_eq!(page_order(ui), [2, 0, 1]);
        click(ui, "canvas-more-1");
        within(
            ui,
            &[
                "production-canvas-pin",
                "production-canvas-rename",
                "production-canvas-delete",
            ],
            (1370., 932.),
        );
        click(ui, "production-canvas-pin");
        assert_eq!(page_order(ui), [1, 2, 0]);
        assert!(ui.state.board.canvas_pages()[0].pinned);
        drag(ui, "canvas-grip-1", 0., metrics::CANVAS_LIST_ROW);
        assert_eq!(page_order(ui), [1, 2, 0]);
        click(ui, "canvas-more-1");
        click(ui, "production-canvas-rename");
        type_name(ui, "其他人物");
        key(ui, Key::Enter);
        assert_eq!(ui.state.board.canvas_name(1), Some("其他人物"));
        assert_eq!(ui.state.board.active_canvas_id(), 2);
        assert_eq!(ui.state.session.selected, active);
        click(ui, "production-switch");
        click(ui, "canvas-more-1");
        click(ui, "production-canvas-pin");
        assert!(!ui.state.board.canvas_pages()[0].pinned);
        key(ui, Key::Escape);
        click(ui, "production-switch");
        key(ui, Key::Down);
        ui.key(KeyEvent {
            key: Key::Down,
            mods: Mods {
                alt: true,
                ..Default::default()
            },
        });
        step(ui);
        assert_eq!(page_order(ui), [2, 1, 0]);
    });
}

#[test]
fn removing_canvas_requires_confirmation_and_restore_recovers_original_graph() {
    run((840., 560.), false, |ui| {
        blank(ui);
        click(ui, "production-switch");
        click(ui, "canvas-more-0");
        click(ui, "production-canvas-delete");
        assert!(ui.find("canvas-delete-dialog").is_none());
        assert_eq!(page_order(ui), [0]);
        key(ui, Key::Escape);
        key(ui, Key::Escape);
        add_page(ui, "临时分镜");
        click(ui, "start-asset-0-0");
        let graph = ui.state.board.nodes.clone();
        click(ui, "production-switch");
        click(ui, "canvas-more-1");
        click(ui, "production-canvas-delete");
        within(
            ui,
            &[
                "canvas-delete-dialog",
                "canvas-delete-confirm",
                "canvas-delete-cancel",
            ],
            (840., 560.),
        );
        key(ui, Key::Escape);
        assert_eq!(ui.state.board.nodes, graph);
        click(ui, "production-canvas-delete");
        click(ui, "canvas-delete-confirm");
        assert_eq!(page_order(ui), [0]);
        assert!(ui.state.board.nodes.is_empty());
        click(ui, "production-switch");
        assert!(ui.find("production-canvas-1").is_none());
        click(ui, "canvas-trash");
        click(ui, "canvas-restore-1");
        assert_eq!(ui.state.board.active_canvas_id(), 0);
        click(ui, "production-canvas-1");
        assert_eq!(ui.state.board.nodes, graph);
        assert!(ui.state.board.deleted_canvases().is_empty());
    });
}

fn insert_clip(ui: &mut Ui, label: &str) -> u64 {
    let id = ui
        .state
        .session
        .create(Kind::Video, [400., 260.], label, "")
        .unwrap();
    let file = PathBuf::from(format!("episodes/ep01/assets/clip-{id}.mp4"));
    let cover = ui.state.root.join(file.with_extension("poster.png"));
    std::fs::create_dir_all(cover.parent().unwrap()).unwrap();
    std::fs::write(
        &cover,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../samples/window.poster.png"
        )),
    )
    .unwrap();
    let clip = crate::video::Clip::new(1, file, [640, 360], 2.);
    assert!(ui.state.board.receive(id, clip));
    ui.state.after_edit();
    step(ui);
    id
}

#[test]
fn task_result_returns_to_its_video_and_keeps_the_selected_take() {
    run((1370., 932.), true, |ui| {
        blank(ui);
        let id = insert_clip(ui, "开场");
        for take in [2, 3] {
            let file = PathBuf::from(format!("episodes/ep01/assets/take-{take}.mp4"));
            let clip = crate::video::Clip::new(take, file, [640, 360], 2.);
            assert!(ui.state.board.receive(id, clip));
        }
        let directory = ui.state.root.clone();
        add_page(ui, "第二幕");
        click(ui, "production-list");
        assert_eq!(ui.state.shell.work.stage, Stage::AssetList);
        ui.state.open_task_target(Some(id), Some(3));
        assert_eq!(ui.state.root, directory);
        assert_eq!(ui.state.shell.work.stage, Stage::Assets);
        assert_eq!(ui.state.board.active_canvas_id(), 0);
        assert_eq!(ui.state.compare, Some((id, 1)));
        assert_eq!(ui.state.board.nodes[&id].roll.main().unwrap().id, 1);
    });
}

#[test]
fn task_navigation_does_not_reveal_deleted_nodes_or_interrupt_project_switches() {
    run((840., 560.), false, |ui| {
        blank(ui);
        let removed = insert_clip(ui, "废弃镜头");
        ui.state.session.delete(&[removed]).unwrap();
        let original = insert_clip(ui, "开场");
        add_page(ui, "第二幕");
        let local = insert_clip(ui, "第二幕镜头");
        ui.state.focus_task_node(removed);
        assert!(ui.state.jobs.message.contains("原节点已不存在"));
        ui.state.open_task_target(Some(removed), Some(1));
        assert_eq!(ui.state.jobs.message, "原节点已移除");
        assert_eq!(ui.state.board.active_canvas_id(), 1);
        assert!(ui.state.compare.is_none());

        ui.state.new_canvas().unwrap();
        assert!(ui.state.project_transition_pending());
        let view = ui.state.board.view;
        let selected = ui.state.session.selected.clone();
        ui.state.focus_task_node(original);
        ui.state.open_task_target(Some(local), Some(1));
        assert_eq!(ui.state.board.active_canvas_id(), 1);
        assert_eq!(ui.state.board.view, view);
        assert_eq!(ui.state.session.selected, selected);
        assert!(ui.state.compare.is_none());
    });
}

#[test]
fn project_asset_scope_and_classification_resolve_the_exact_origin() {
    run((1370., 932.), true, |ui| {
        blank(ui);
        click(ui, "start-asset-0-0");
        let first = ui.state.selected[0];
        add_page(ui, "场景构图");
        click(ui, "start-asset-1-0");
        let second = ui.state.selected[0];
        let a = format!("production-asset-{first}");
        let b = format!("production-asset-{second}");
        click(ui, "production-list");
        within(
            ui,
            &[&a, &b, "asset-scope-0", "asset-scope-1"],
            (1370., 932.),
        );
        separate(ui, "asset-scope", "catalog-shots");
        click(ui, "asset-scope-1");
        assert!(ui.find(&a).is_none());
        assert!(ui.find(&b).is_some());
        click(ui, "asset-scope-0");
        click(ui, "catalog-find");
        ui.ime(Ime::Commit("主画布".into()));
        step(ui);
        assert!(ui.find(&a).is_some() && ui.find(&b).is_none());
        click(ui, &a);
        assert_eq!(ui.state.board.active_canvas_id(), 0);
        assert_eq!(ui.state.selected, [first]);
        click(ui, "production-list");
        click(ui, &format!("production-asset-menu-{second}"));
        click(ui, "production-choice-3");
        assert_eq!(ui.state.board.active_canvas_id(), 1);
        assert_eq!(ui.state.shell.work.stage, Stage::AssetList);
        assert_eq!(ui.state.board.get(second).unwrap().role(), AssetRole::Prop);
        assert_eq!(
            ui.state.board.project_node(first).unwrap().role(),
            AssetRole::Character
        );
        click(ui, "production-canvas");
        click(ui, "production-library");
        click(ui, &a);
        assert_eq!(ui.state.board.active_canvas_id(), 0);
        assert_eq!(ui.state.selected, [first]);
    });
}

#[test]
fn scripts_storyboards_and_media_keep_separate_roles_across_project_pages() {
    run((1370., 932.), true, |ui| {
        blank(ui);
        let id = ui
            .state
            .session
            .create_with_role(
                Kind::Text,
                [260., 310.],
                "开场",
                "雨",
                Some(AssetRole::Script),
            )
            .unwrap();
        let unrelated = ui
            .state
            .session
            .create(Kind::Text, [575., 310.], "背景说明", "")
            .unwrap();
        ui.state.after_edit();
        step(ui);
        add_page(ui, "人物设定");
        let board = ui
            .state
            .session
            .create_with_role(
                Kind::Text,
                [282., 302.],
                "动作",
                "近景",
                Some(AssetRole::Storyboard),
            )
            .unwrap();
        ui.state.after_edit();
        step(ui);
        let count = ui.state.board.project_nodes().count();
        click(ui, "stage-0");
        assert_eq!(ui.state.board.active_canvas_id(), 1);
        assert!(ui.find(&format!("chapter-{board}")).is_none());
        assert!(ui.find(&format!("chapter-{unrelated}")).is_none());
        click(ui, &format!("chapter-{id}"));
        assert_eq!(ui.state.board.active_canvas_id(), 0);
        assert_eq!(ui.state.shell.work.stage, Stage::Script);
        assert_eq!(ui.state.draft.input.text, "雨");
        click(ui, "stage-2");
        assert!(ui.find(&format!("chapter-{id}")).is_none());
        click(ui, &format!("chapter-{board}"));
        assert_eq!(ui.state.board.active_canvas_id(), 1);
        assert_eq!(ui.state.draft.input.text, "近景");
        assert!(ui.find("script-field").is_some());
        click(ui, "stage-3");
        assert_eq!(ui.state.board.project_nodes().count(), count);
        assert!(ui.state.board.cut_ids().is_empty());
        click(ui, "stage-2");
        click(ui, "new-page");
        assert_eq!(ui.state.board.project_nodes().count(), count + 1);
        assert_eq!(
            ui.state.board.get(ui.state.selected[0]).unwrap().role(),
            AssetRole::Storyboard
        );
    });
}

#[test]
fn opening_shots_from_character_page_and_choosing_clips_in_order() {
    for (size, dark) in [((840., 560.), false), ((1370., 932.), true)] {
        run(size, dark, |ui| {
            blank(ui);
            let first = insert_clip(ui, "开场");
            add_page(ui, "第二幕");
            let second = insert_clip(ui, "下雨");
            add_page(ui, "人物设定");
            let view = ui.state.board.view;
            let project = ui.state.root.clone();
            let revision = ui.state.revision;
            let first_key = format!("fragment-{first}");
            let second_key = format!("fragment-{second}");
            click(ui, "stage-2");
            assert_eq!(ui.state.board.active_canvas_id(), 2);
            within(
                ui,
                &["project-videos", "storyboard-list", &first_key, &second_key],
                size,
            );
            separate(ui, "shot-collections", "cut-add");
            assert!(ui.find("open-project-clip").is_some());
            click(ui, "stage-3");
            assert_eq!(ui.state.revision, revision);
            assert_eq!(ui.state.board.view, view);
            assert_eq!(ui.state.root, project);
            assert!(ui.state.board.cut_ids().is_empty());
            click(ui, &second_key);
            assert_eq!(ui.state.board.active_canvas_id(), 1);
            assert_eq!(ui.state.shell.work.stage, Stage::Edit);
            assert!(ui.find(&format!("movie-{second}-1")).is_some());
            click(ui, "cut-add");
            click(ui, &first_key);
            click(ui, "cut-add");
            click(ui, "cut-sequence");
            assert_eq!(ui.state.board.cut_ids(), [second, first]);
            assert!(rect(ui, &second_key)[0] < rect(ui, &first_key)[0]);
            separate(ui, "shot-collections", "cut-remove");
            separate(ui, "cut-summary", &first_key);
            click(ui, "cut-move-left");
            assert_eq!(ui.state.board.cut_ids(), [first, second]);
            click(ui, "cut-remove");
            assert_eq!(ui.state.board.cut_ids(), [second]);
            assert!(ui.find(&first_key).is_none());
            assert_eq!(ui.state.board.project_nodes().count(), 2);
            ui.state.flush().unwrap();
            let disk = crate::canvas::Board::from_json(
                &std::fs::read(project.join("episodes/ep01/canvases/main.canvas.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(disk.cut_ids(), [second]);
            assert_eq!(disk.canvas_pages().len(), 3);
        });
    }
}

#[test]
fn shortcut_paste_on_a_second_canvas_forks_the_selected_stage() {
    run((1370., 932.), true, |ui| {
        blank(ui);
        click(ui, "production-add");
        click(ui, "production-choice-9");
        let source = ui.state.selected[0];
        let before = ui.state.stage_load(source).unwrap();
        key(ui, Key::Command('c'));
        add_page(ui, "第二集");
        key(ui, Key::Command('v'));
        let pasted = ui.state.selected[0];
        assert_ne!(source, pasted);
        let copy = ui.state.stage_load(pasted).unwrap();
        assert_ne!(copy.id, before.id);
        assert_eq!(before.actors, copy.actors);
        assert_eq!(before.cameras, copy.cameras);
        key(ui, Key::Command('z'));
        assert!(ui.state.board.nodes.is_empty());
        click(ui, "production-switch");
        click(ui, "production-canvas-0");
        assert_eq!(ui.state.stage_load(source).unwrap(), before);
    });
}

#[test]
fn all_canvas_tools_stay_inside_the_rail_when_stage_is_available() {
    for &size in WINDOWS {
        run(size, true, |ui| {
            click(ui, "new-canvas");
            let [rx, ry, rw, rh] = rect(ui, "canvas-tools");
            for name in ["add-text", "add-stage3d", "image-scene", "import"] {
                let [x, y, w, h] = rect(ui, name);
                assert!(
                    x >= rx && y >= ry && x + w <= rx + rw + 0.5 && y + h <= ry + rh + 0.5,
                    "{name} outside the tool rail at {size:?}"
                );
            }
            click(ui, "add-stage3d");
            let stage = ui.state.selected[0];
            assert_eq!(ui.state.node(stage).unwrap().kind, Kind::Stage3D);
            click(ui, &format!("stage3d-open-{stage}"));
            assert!(ui.state.stage_is_open());
            click(ui, "stage3d-back");
            assert!(!ui.state.stage_is_open());
        });
    }
}
