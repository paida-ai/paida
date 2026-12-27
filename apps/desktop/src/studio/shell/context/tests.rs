//! Targeted tests for canvas image/video single-node context menus,
//! availability guards, 840x560 four-edge reachability, keyboard focus, hover,
//! and media parity across drama and regular projects, and unchanged non-media menus.
use super::*;
use crate::{project::uid, video::Clip};
use paida_core::imagery::{Lens, Method, Operation as ImageOp, Recipe};
use paida_ui::glyph;
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};
use std::path::PathBuf;

fn key_view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    crate::studio::view(s, cx).key_layer(crate::studio::on_key)
}

struct Harness {
    dir: PathBuf,
    rt: Runtime<Studio>,
}

impl Harness {
    fn open(size: (f32, f32), dark: bool) -> Self {
        let dir = std::env::temp_dir().join(format!("paida-ctx-media-{}", uid()));
        let s = Studio::open_project(dir.clone()).unwrap();
        let mut rt = Runtime::new(s, key_view, size, Env::new(dark, 1.));
        rt.frame(0.);
        Self { dir, rt }
    }

    fn step(&mut self) {
        self.rt.invalidate();
        self.rt.frame(0.);
    }

    fn click(&mut self, key: &str) {
        self.step();
        let (x, y) = self
            .rt
            .find(key)
            .unwrap_or_else(|| panic!("missing clickable element {key}"));
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.step();
    }

    fn hover(&mut self, key: &str) {
        self.step();
        let (x, y) = self
            .rt
            .find(key)
            .unwrap_or_else(|| panic!("missing hover element {key}"));
        self.rt.pointer_move(x, y);
        self.step();
    }

    fn press_key(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.step();
    }

    fn rect(&self, key: &str) -> [f32; 4] {
        self.rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing presented rect {key}"))
            .0
    }

    fn dismiss(&mut self) {
        self.rt.pointer_down(2., 2.);
        self.rt.pointer_up(2., 2.);
        self.step();
        assert!(self.rt.state.shell.popup.is_none());
    }

    fn close(self) {
        drop(self.rt);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn assert_within_safe_bounds(rect: [f32; 4], (w, h): (f32, f32), label: &str) {
    let [x, y, rw, rh] = rect;
    assert!(
        rw > 0. && rh > 0.,
        "{label} has non-positive size: {rect:?}"
    );
    assert!(
        x >= 0. && x + rw <= w + 0.5,
        "{label} horizontally outside {w}: {rect:?}"
    );
    assert!(
        y >= TOP_SAFE_MARGIN - 0.5 && y + rh <= h - BOTTOM_TOOLBAR_RESERVE + 0.5,
        "{label} vertically outside [{TOP_SAFE_MARGIN}, {}]: {rect:?}",
        h - BOTTOM_TOOLBAR_RESERVE
    );
}

fn assert_separate(a: [f32; 4], b: [f32; 4], label: &str) {
    let disjoint = a[0] + a[2] <= b[0] + 0.5
        || b[0] + b[2] <= a[0] + 0.5
        || a[1] + a[3] <= b[1] + 0.5
        || b[1] + b[3] <= a[1] + 0.5;
    assert!(disjoint, "{label} overlapped: {a:?} vs {b:?}");
}

fn assert_media_rows(state: &Studio, id: Id, rows: &[Entry]) {
    assert_eq!(
        rows,
        &[
            Entry::Copy,
            Entry::Clone,
            Entry::Paste,
            Entry::PreviewMedia(id),
            Entry::InspectPrompt(id),
            Entry::ExportMedia(id),
            Entry::SubmenuRefs(id),
            Entry::SubmenuDeps(id),
            Entry::Mention(id),
            Entry::Group,
            Entry::Redo,
            Entry::Undo,
            Entry::DeleteSelection,
        ]
    );
    let seps: Vec<usize> = (0..rows.len())
        .filter(|&i| entries::section_before(state, Target::Single(id), 0, i))
        .collect();
    assert_eq!(seps, vec![3, 6, 10, 12]);
}

#[test]
fn canvas_media_single_menu_groups_separators_icons_shortcuts_and_a11y() {
    let mut h = Harness::open((1370., 932.), true);
    let img =
        h.rt.state
            .create(Kind::Image, [180., 220.], "角色图", "林岚站台")
            .unwrap();
    let vid =
        h.rt.state
            .create(Kind::Video, [520., 220.], "镜头一", "推镜")
            .unwrap();
    h.rt.state.board.nodes.get_mut(&img).unwrap().image = Some("samples/portrait.jpg".into());
    h.rt.state.board.receive(
        vid,
        Clip::new(1, "samples/window.mp4".into(), [512, 288], 2.),
    );

    for id in [img, vid] {
        h.rt.state.session.selected = vec![id];
        h.rt.state.after_edit();
        let rows = entries::single_entries(&h.rt.state, id);
        assert_media_rows(&h.rt.state, id, &rows);

        for entry in &rows {
            let (key, title, drawing, shortcut) = entry.spec(&h.rt.state);
            assert!(!key.is_empty() && !title.is_empty());
            assert!(
                glyph::icon_path(drawing).is_some(),
                "missing self-drawn icon {drawing} for {key}"
            );
            assert!(!entry.a11y_label(&h.rt.state).is_empty());
            match entry {
                Entry::PreviewMedia(_)
                | Entry::InspectPrompt(_)
                | Entry::ExportMedia(_)
                | Entry::SubmenuRefs(_)
                | Entry::SubmenuDeps(_)
                | Entry::Mention(_) => {
                    assert!(
                        shortcut.is_empty(),
                        "{key} must not claim a fake shortcut: {shortcut:?}"
                    );
                }
                _ => assert!(!shortcut.is_empty(), "{key} missing real shortcut"),
            }
        }
        assert!(Entry::PreviewMedia(id).allowed(&h.rt.state));
        assert!(Entry::InspectPrompt(id).allowed(&h.rt.state));
        assert!(Entry::ExportMedia(id).allowed(&h.rt.state));
        assert!(
            Entry::SubmenuRefs(id)
                .a11y_label(&h.rt.state)
                .contains("子菜单")
        );
    }

    // Grouped media single node replaces Group with Ungroup(gid) in place.
    let gid =
        h.rt.state
            .session
            .group_nodes(&[img], Some("角色组".into()), None)
            .unwrap();
    h.rt.state.session.selected = vec![img];
    let grouped = entries::single_entries(&h.rt.state, img);
    assert_eq!(grouped.len(), 13);
    assert_eq!(grouped[9], Entry::Ungroup(gid));
    assert!(!grouped.contains(&Entry::Group));
    h.close();
}

#[test]
fn media_availability_and_non_selected_guard_prevent_invalid_edit_or_export() {
    let mut h = Harness::open((1000., 620.), true);
    let empty_img =
        h.rt.state
            .create(Kind::Image, [140., 180.], "空图", "")
            .unwrap();
    let empty_vid =
        h.rt.state
            .create(Kind::Video, [440., 180.], "空视频", "")
            .unwrap();
    let pano =
        h.rt.state
            .create(Kind::Image, [140., 400.], "全景", "")
            .unwrap();
    {
        let n = h.rt.state.board.nodes.get_mut(&pano).unwrap();
        n.image = Some("samples/pano.png".into());
        n.recipe = Some(Recipe {
            source: "samples/pano.png".into(),
            operation: ImageOp::Scene {
                method: Method::Existing,
                placement: Lens::default(),
                camera: Lens::default(),
                seed: 0,
            },
        });
    }

    // Empty image & empty video disable preview and export, keep inspect prompt enabled.
    for id in [empty_img, empty_vid] {
        h.rt.state.open_node_popup(id, [300., 220.]);
        h.step();
        assert!(!Entry::PreviewMedia(id).allowed(&h.rt.state));
        assert!(Entry::InspectPrompt(id).allowed(&h.rt.state));
        assert!(!Entry::ExportMedia(id).allowed(&h.rt.state));
        assert!(
            Entry::PreviewMedia(id)
                .a11y_label(&h.rt.state)
                .contains("暂无素材")
        );
        assert!(
            Entry::ExportMedia(id)
                .a11y_label(&h.rt.state)
                .contains("暂无素材")
        );

        // Clicking disabled preview/export does not close the menu or queue jobs.
        h.click("menu-preview");
        assert!(h.rt.state.shell.popup.is_some());
        h.click("menu-export");
        assert!(h.rt.state.shell.popup.is_some());
        assert_eq!(h.rt.state.session.jobs.receipts().count(), 0);

        // Clicking enabled inspect prompt closes menu without auto-generating.
        h.click("menu-inspect-prompt");
        assert!(h.rt.state.shell.popup.is_none());
        assert_eq!(h.rt.state.session.selected, vec![id]);
        assert!(!h.rt.state.busy());
        assert_eq!(h.rt.state.session.jobs.receipts().count(), 0);
    }

    // A panorama keeps the existing camera actions, with no flat-image editor.
    h.rt.state.open_node_popup(pano, [300., 220.]);
    h.step();
    assert!(h.rt.find("menu-inspect-prompt").is_none());
    assert!(h.rt.find("menu-preview").is_none());
    assert!(!Entry::InspectPrompt(pano).allowed(&h.rt.state));
    h.dismiss();

    // Non-selected guard: if selection changes away from the target while menu is open,
    // preview / prompt edit / export are all blocked and never act on a non-selected node.
    h.rt.state.board.nodes.get_mut(&empty_img).unwrap().image = Some("samples/portrait.jpg".into());
    h.rt.state.open_node_popup(empty_img, [300., 220.]);
    h.step();
    assert!(Entry::PreviewMedia(empty_img).allowed(&h.rt.state));
    assert!(Entry::InspectPrompt(empty_img).allowed(&h.rt.state));
    assert!(Entry::ExportMedia(empty_img).allowed(&h.rt.state));

    for bad_sel in [vec![], vec![empty_vid], vec![empty_img, empty_vid]] {
        h.rt.state.session.selected = bad_sel;
        h.step();
        assert!(!Entry::PreviewMedia(empty_img).allowed(&h.rt.state));
        assert!(!Entry::InspectPrompt(empty_img).allowed(&h.rt.state));
        assert!(!Entry::ExportMedia(empty_img).allowed(&h.rt.state));
        h.click("menu-inspect-prompt");
        assert!(h.rt.state.shell.popup.is_some());
        h.click("menu-export");
        assert!(h.rt.state.shell.popup.is_some());
        h.click("menu-preview");
        assert!(h.rt.state.shell.popup.is_some());
    }
    h.close();
}

#[test]
fn drama_shares_media_actions_and_other_canvas_menus_remain_unchanged() {
    let mut h = Harness::open((1370., 932.), true);
    let text =
        h.rt.state
            .create(Kind::Text, [100., 160.], "剧本", "台词")
            .unwrap();
    let audio =
        h.rt.state
            .create(Kind::Audio, [360., 160.], "配乐", "")
            .unwrap();
    let img =
        h.rt.state
            .create(Kind::Image, [640., 160.], "角色", "")
            .unwrap();
    let vid =
        h.rt.state
            .create(Kind::Video, [940., 160.], "视频", "")
            .unwrap();
    h.rt.state.link(text, img, true).unwrap();

    // Text & Audio on regular canvas keep exact legacy single-node menu.
    for id in [text, audio] {
        h.rt.state.session.selected = vec![id];
        let rows = entries::single_entries(&h.rt.state, id);
        assert_eq!(
            rows,
            vec![
                Entry::Copy,
                Entry::Clone,
                Entry::Group,
                Entry::SubmenuRefs(id),
                Entry::SubmenuDeps(id),
                Entry::Mention(id),
                Entry::DeleteSelection,
            ]
        );
        let seps: Vec<usize> = (0..rows.len())
            .filter(|&i| entries::section_before(&h.rt.state, Target::Single(id), 0, i))
            .collect();
        assert_eq!(seps, vec![3, 5]);
    }

    // Drama uses the same image/video actions. Empty cards allow prompt inspection only.
    let drama = paida_core::Session::create_project(
        &h.dir.join("test-projects"),
        crate::canvas::ProjectKind::Drama,
    )
    .unwrap();
    let path = drama.root.clone();
    drop(drama);
    let mut other = Studio::open_project(path).unwrap();
    assert_eq!(other.shell.work.stage, Stage::Assets);
    let drama_image = other.create(Kind::Image, [640., 160.], "角色", "").unwrap();
    let drama_video = other.create(Kind::Video, [940., 160.], "视频", "").unwrap();
    for id in [drama_image, drama_video] {
        other.session.selected = vec![id];
        let rows = entries::single_entries(&other, id);
        assert_media_rows(&other, id, &rows);
        assert!(Entry::InspectPrompt(id).allowed(&other));
        assert!(!Entry::PreviewMedia(id).allowed(&other));
        assert!(!Entry::ExportMedia(id).allowed(&other));
    }
    other.board.nodes.get_mut(&drama_image).unwrap().image = Some("samples/portrait.jpg".into());
    other.board.receive(
        drama_video,
        Clip::new(1, "samples/window.mp4".into(), [512, 288], 2.),
    );
    for id in [drama_image, drama_video] {
        other.session.selected = vec![id];
        assert!(Entry::PreviewMedia(id).allowed(&other));
        assert!(Entry::ExportMedia(id).allowed(&other));
    }

    drop(other);
    // The other project left the regular canvas unchanged.
    h.rt.state.open_popup([300., 260.], false);
    h.step();
    assert!(h.rt.find("submenu-create").is_some());
    assert!(h.rt.find("menu-preview").is_none());
    h.click("dismiss-menu");

    h.rt.state.session.selected = vec![img, vid];
    h.rt.state.open_node_popup(img, [300., 260.]);
    h.step();
    assert!(h.rt.find("menu-align-left").is_some());
    assert!(h.rt.find("menu-preview").is_none());
    h.click("dismiss-menu");

    let gid =
        h.rt.state
            .session
            .group_nodes(&[img], Some("分组".into()), None)
            .unwrap();
    h.rt.state.open_group_popup(gid, [300., 260.]);
    h.step();
    assert!(h.rt.find("menu-group-rename").is_some());
    assert!(h.rt.find("menu-preview").is_none());
    h.click("dismiss-menu");

    h.rt.state.open_link_popup(text, img, [300., 260.]);
    h.step();
    assert!(h.rt.find("menu-unlink").is_some());
    assert!(h.rt.find("menu-preview").is_none());
    h.close();
}

#[test]
fn narrow_window_840x560_four_edge_layout_and_submenu_reachability() {
    for dark in [true, false] {
        for size in [(840., 560.), (1370., 932.)] {
            let mut h = Harness::open(size, dark);
            let target =
                h.rt.state
                    .create(Kind::Video, [360., 220.], "主镜头", "慢推")
                    .unwrap();
            h.rt.state.board.receive(
                target,
                Clip::new(1, "samples/window.mp4".into(), [512, 288], 2.),
            );
            let mut ups = Vec::new();
            for i in 0..12 {
                let src =
                    h.rt.state
                        .create(
                            Kind::Image,
                            [40. + (i % 4) as f32 * 60., 80. + (i / 4) as f32 * 60.],
                            &format!("参考 {i}"),
                            "",
                        )
                        .unwrap();
                h.rt.state.link(src, target, true).unwrap();
                ups.push(src);
            }
            let down =
                h.rt.state
                    .create(Kind::Image, [720., 220.], "下游图", "")
                    .unwrap();
            h.rt.state.link(target, down, true).unwrap();

            let (w, height) = size;
            let corners = [
                ("top-left", [10., 16.]),
                ("top-right", [w - 10., 16.]),
                ("bottom-left", [10., height - 16.]),
                ("bottom-right", [w - 10., height - 16.]),
            ];
            for (corner_name, at) in corners {
                h.rt.state.open_node_popup(target, at);
                h.step();
                let main_panel = h.rect("menu-panel-0");
                assert_within_safe_bounds(main_panel, size, &format!("{corner_name} main"));
                for key in [
                    "menu-copy",
                    "menu-clone",
                    "menu-paste",
                    "menu-preview",
                    "menu-inspect-prompt",
                    "menu-export",
                    "submenu-refs",
                    "submenu-deps",
                    "menu-mention",
                    "menu-group",
                    "menu-redo",
                    "menu-undo",
                    "menu-delete",
                ] {
                    assert_within_safe_bounds(
                        h.rect(key),
                        size,
                        &format!("{corner_name} item {key}"),
                    );
                }

                // Open tall 12-item upstream submenu and verify 4-edge fit & non-overlap.
                h.click("submenu-refs");
                let p0 = h.rect("menu-panel-0");
                let p1 = h.rect("menu-panel-1");
                assert_within_safe_bounds(p0, size, &format!("{corner_name} main w/ refs"));
                assert_within_safe_bounds(p1, size, &format!("{corner_name} refs submenu"));
                assert_separate(p0, p1, &format!("{corner_name} refs panels"));
                assert_within_safe_bounds(
                    h.rect(&format!("menu-jump-{}", ups[0])),
                    size,
                    &format!("{corner_name} first ref"),
                );
                assert_within_safe_bounds(
                    h.rect(&format!("menu-jump-{}", ups[11])),
                    size,
                    &format!("{corner_name} last ref"),
                );

                // Switch to downstream submenu and verify fit & non-overlap.
                h.click("submenu-deps");
                let p0 = h.rect("menu-panel-0");
                let p1 = h.rect("menu-panel-1");
                assert_within_safe_bounds(p0, size, &format!("{corner_name} main w/ deps"));
                assert_within_safe_bounds(p1, size, &format!("{corner_name} deps submenu"));
                assert_separate(p0, p1, &format!("{corner_name} deps panels"));
                assert_within_safe_bounds(
                    h.rect(&format!("menu-jump-{down}")),
                    size,
                    &format!("{corner_name} dep item"),
                );
                h.dismiss();
            }

            // Narrow docked-director & squeezed canvas viewport widths still keep both panels inside.
            if size == (840., 560.) {
                for vw in [504., 400.] {
                    h.rt.state.editor.viewport.set([vw, 560.]);
                    h.rt.state.open_node_popup(target, [vw - 10., 520.]);
                    let mut pop = h.rt.state.shell.popup.unwrap();
                    pop.select(0, 6, Some(SubKind::Upstream(target)));
                    let (_, cols) = measure_popup(&h.rt.state, pop, 840., 560.);
                    assert_eq!(cols.len(), 2);
                    assert_within_safe_bounds(cols[0].rect, (vw, 560.), "narrow main");
                    assert_within_safe_bounds(cols[1].rect, (vw, 560.), "narrow sub");
                    assert_separate(cols[0].rect, cols[1].rect, "narrow panels");
                }
            }

            h.close();
        }
    }
}

#[test]
fn keyboard_navigation_focus_hover_and_real_actions_work_end_to_end() {
    let mut h = Harness::open((840., 560.), true);
    let up =
        h.rt.state
            .create(Kind::Text, [120., 220.], "剧本", "开场")
            .unwrap();
    let img =
        h.rt.state
            .create(Kind::Image, [420., 220.], "主角", "站台")
            .unwrap();
    h.rt.state.board.nodes.get_mut(&img).unwrap().image = Some("samples/portrait.jpg".into());
    h.rt.state.link(up, img, true).unwrap();

    // Open menu on img (clipboard empty, redo unavailable, downstream empty).
    h.rt.state.open_node_popup(img, [440., 260.]);
    h.step();

    // Check ARIA roles on popover, panel, and menu items.
    let elements = h.rt.elements();
    assert_eq!(
        elements
            .iter()
            .find(|e| e.key.as_deref() == Some("canvas-popover"))
            .expect("canvas-popover")
            .role,
        "dialog"
    );
    assert_eq!(
        elements
            .iter()
            .find(|e| e.key.as_deref() == Some("menu-panel-0"))
            .expect("menu-panel-0")
            .role,
        "menu"
    );
    for key in [
        "menu-copy",
        "menu-preview",
        "menu-inspect-prompt",
        "menu-export",
    ] {
        assert_eq!(
            elements
                .iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"))
                .role,
            "menuitem"
        );
    }

    // Hovering disabled Paste must not select it; hovering enabled Copy selects index 0.
    h.hover("menu-paste");
    assert_eq!(h.rt.state.shell.popup.unwrap().hot[0], None);
    h.hover("menu-copy");
    assert_eq!(h.rt.state.shell.popup.unwrap().hot[0], Some(0));

    // Down -> Clone (1), Down -> skips disabled Paste (2) and lands on PreviewMedia (3).
    h.press_key(Key::Down, Mods::default());
    assert_eq!(h.rt.state.shell.popup.unwrap().hot[0], Some(1));
    h.press_key(Key::Down, Mods::default());
    assert_eq!(h.rt.state.shell.popup.unwrap().hot[0], Some(3));

    // Advance via Tab to SubmenuRefs (6), then Right enters submenu and focuses first jump item.
    for expected in [4, 5, 6] {
        h.press_key(Key::Tab, Mods::default());
        assert_eq!(h.rt.state.shell.popup.unwrap().hot[0], Some(expected));
    }
    h.press_key(Key::Right, Mods::default());
    let pop = h.rt.state.shell.popup.unwrap();
    assert_eq!(pop.level, 1);
    assert_eq!(pop.hot[1], Some(0));
    assert!(h.rt.find(&format!("menu-jump-{up}")).is_some());

    // Left returns to main menu level 0; Down moves to SubmenuDeps (7) whose submenu is empty.
    h.press_key(Key::Left, Mods::default());
    assert_eq!(h.rt.state.shell.popup.unwrap().level, 0);
    h.press_key(Key::Down, Mods::default());
    assert_eq!(h.rt.state.shell.popup.unwrap().hot[0], Some(7));
    h.press_key(Key::Right, Mods::default());
    let pop = h.rt.state.shell.popup.unwrap();
    assert_eq!(pop.level, 1);
    assert_eq!(pop.hot[1], None);
    // Enter on empty-only submenu does not execute or close menu.
    h.press_key(Key::Enter, Mods::default());
    assert!(h.rt.state.shell.popup.is_some());

    // Escape closes submenu first, second Escape closes main menu.
    h.press_key(Key::Escape, Mods::default());
    assert!(h.rt.state.shell.popup.is_some());
    assert!(h.rt.state.shell.popup.unwrap().sub.is_none());
    h.press_key(Key::Escape, Mods::default());
    assert!(h.rt.state.shell.popup.is_none());

    // Real actions: Copy -> Paste -> Undo -> Redo -> Clone -> Group -> Ungroup -> Mention -> Delete.
    h.rt.state.open_node_popup(img, [440., 260.]);
    h.step();
    h.click("menu-copy");
    assert_eq!(h.rt.state.editor.clipboard, vec![img]);

    h.rt.state.open_node_popup(img, [440., 260.]);
    h.step();
    assert!(Entry::Paste.allowed(&h.rt.state));
    h.click("menu-paste");
    assert_eq!(h.rt.state.board.nodes.len(), 3);

    h.rt.state.open_node_popup(img, [440., 260.]);
    h.step();
    h.click("menu-undo");
    assert_eq!(h.rt.state.board.nodes.len(), 2);

    h.rt.state.open_node_popup(img, [440., 260.]);
    h.step();
    assert!(Entry::Redo.allowed(&h.rt.state));
    h.click("menu-redo");
    assert_eq!(h.rt.state.board.nodes.len(), 3);

    h.rt.state.open_node_popup(img, [440., 260.]);
    h.step();
    h.click("menu-clone");
    assert_eq!(h.rt.state.board.nodes.len(), 4);

    h.rt.state.open_node_popup(img, [440., 260.]);
    h.step();
    h.click("menu-group");
    assert!(h.rt.state.board.group_of(img).is_some());

    h.rt.state.open_node_popup(img, [440., 260.]);
    h.step();
    assert!(h.rt.find("menu-ungroup").is_some());
    assert!(h.rt.find("menu-group").is_none());
    h.click("menu-ungroup");
    assert!(h.rt.state.board.group_of(img).is_none());

    h.rt.state.open_node_popup(img, [440., 260.]);
    h.step();
    h.click("menu-mention");
    assert!(h.rt.state.shell.work.assistant);
    assert!(h.rt.state.shell.work.refs.contains(&img));
    h.rt.state.hide_director();

    let count_before_delete = h.rt.state.board.nodes.len();
    h.rt.state.open_node_popup(img, [440., 260.]);
    h.step();
    h.click("menu-delete");
    assert_eq!(h.rt.state.board.nodes.len(), count_before_delete - 1);
    assert!(h.rt.state.board.get(img).is_none());
    assert_eq!(h.rt.state.session.jobs.receipts().count(), 0);
    h.close();
}

#[test]
fn a_long_reference_list_reveals_the_last_item_and_locates_it_without_edits() {
    let mut h = Harness::open((840., 560.), true);
    let target =
        h.rt.state
            .create(Kind::Video, [380., 200.], "主镜头", "入站")
            .unwrap();
    let mut inputs = Vec::new();
    for i in 0..23 {
        let id =
            h.rt.state
                .create(Kind::Image, [50., 40. + i as f32 * 192.], "车站", "")
                .unwrap();
        h.rt.state.link(id, target, true).unwrap();
        inputs.push(id);
    }
    let last = *inputs.last().unwrap();
    h.rt.state.open_node_popup(target, [481., 242.]);
    h.step();
    h.click("submenu-refs");
    let panel = h.rect("menu-panel-1");
    let scroll = h.rect(&format!("references-in-{target}"));
    assert_eq!(h.rt.state.shell.popup.unwrap().hot[1], Some(0));
    h.press_key(Key::Up, Mods::default());
    h.rt.frame(0.3);
    h.step();
    assert_eq!(
        h.rt.state.shell.popup.unwrap().hot[1],
        Some(inputs.len() - 1)
    );
    let row = h.rect(&format!("menu-jump-{last}"));
    assert!(
        row[1] >= scroll[1] - 0.5 && row[1] + row[3] <= scroll[1] + scroll[3] + 0.5,
        "{row:?} outside {scroll:?}"
    );
    assert_within_safe_bounds(panel, (840., 560.), "long submenu");
    h.press_key(Key::Enter, Mods::default());
    assert_eq!(h.rt.state.session.selected, [last]);
    assert_eq!(h.rt.state.board.inputs(target), inputs);
    assert!(h.rt.state.shell.popup.is_none());
    h.close();
}

#[test]
fn right_enters_the_unfocused_create_menu_near_the_bottom_right_edge() {
    let mut h = Harness::open((840., 560.), false);
    h.rt.state.open_popup([795., 504.], false);
    h.step();
    let base = h.rect("menu-panel-0");
    assert_eq!(h.rt.state.shell.popup.unwrap().hot[0], None);
    h.press_key(Key::Right, Mods::default());
    let child = h.rect("menu-panel-1");
    assert_eq!(h.rect("menu-panel-0"), base);
    assert!(child[0] + child[2] <= base[0]);
    assert_within_safe_bounds(child, (840., 560.), "create submenu");
    h.press_key(Key::Down, Mods::default());
    h.press_key(Key::Enter, Mods::default());
    assert_eq!(h.rt.state.board.nodes.len(), 1);
    assert_eq!(h.rt.state.board.nodes[&1].kind, Kind::Image);
    h.close();
}
