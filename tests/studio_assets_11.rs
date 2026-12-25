#![cfg(feature = "verify")]
use paida::{
    canvas::Kind,
    project::uid,
    studio::{Studio, view},
};
use rune::{Env, Ime, Runtime};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

struct Harness {
    app: Runtime<Studio>,
    base: PathBuf,
}

impl Harness {
    fn new(size: (f32, f32), dark: bool) -> Self {
        let base = std::env::temp_dir().join(format!("paida-assets11-{}", uid()));
        fs::create_dir(&base).unwrap();
        let mut app = Runtime::new(Studio::home(base.clone()), view, size, Env::new(dark, 1.));
        app.frame(0.);
        Self { app, base }
    }

    fn settle(&mut self) {
        let start = Instant::now();
        while self.app.state.project_transition_pending() {
            self.app.state.poll_project_transition();
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::yield_now();
        }
        self.refresh();
    }

    fn refresh(&mut self) {
        self.app.invalidate();
        self.app.frame(0.);
    }

    fn rect(&mut self, key: &str) -> [f32; 4] {
        self.refresh();
        self.app
            .presented(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .0
    }

    fn click(&mut self, key: &str) {
        self.refresh();
        let (x, y) = self
            .app
            .find(key)
            .unwrap_or_else(|| panic!("missing {key}"));
        self.app.pointer_down(x, y);
        self.app.pointer_up(x, y);
        self.app.frame(0.);
        self.settle();
    }

    fn dispose(self) {
        drop(self.app);
        fs::remove_dir_all(self.base).unwrap();
    }
}

fn overlaps(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

fn inside(rect: [f32; 4], w: f32, h: f32) -> bool {
    rect[0] >= 0. && rect[1] >= 0. && rect[0] + rect[2] <= w && rect[1] + rect[3] <= h
}

#[test]
fn shelf_chrome_tabs_toolbar_resize_and_close_work_in_both_themes() {
    for dark in [true, false] {
        let mut h = Harness::new((1360., 850.), dark);
        h.click("new-canvas");
        h.click("open-assets");

        let panel = h.rect("project-assets");
        assert!(
            (panel[2] - 320.).abs() < 0.5,
            "expected width 320, got {panel:?}"
        );
        for tab in ["library-tab-0", "library-tab-1", "library-tab-2"] {
            let r = h.rect(tab);
            assert!(
                (r[3] - 36.).abs() < 0.5,
                "{tab} height must be 36, got {r:?}"
            );
        }
        assert!(h.app.find("rename-project").is_some());
        assert!(h.app.find("project-actions").is_some());
        assert!(h.app.find("library-search").is_some());
        for action in ["library-action-0", "library-action-1", "library-action-2"] {
            assert!(h.app.find(action).is_some(), "missing {action}");
        }

        // Drag splitter to widen the panel.
        let s = h.rect("library-splitter");
        let sx = s[0] + s[2] * 0.5;
        let sy = s[1] + s[3] * 0.5;
        h.app.pointer_down(sx, sy);
        h.app.pointer_move(sx + 80., sy);
        h.app.pointer_up(sx + 80., sy);
        let widened = h.rect("project-assets");
        assert!(widened[2] > 380., "expected widened panel, got {widened:?}");

        // Close and reopen.
        h.click("library-close");
        h.refresh();
        assert!(h.app.find("project-assets").is_none());
        h.click("open-assets");
        assert!(h.app.find("project-assets").is_some());
        h.dispose();
    }
}

#[test]
fn canvas_search_filter_layout_pagination_and_multi_locate() {
    let mut h = Harness::new((1360., 850.), true);
    h.click("new-canvas");

    let mut ids = Vec::new();
    for i in 0..27 {
        let kind = match i % 3 {
            0 => Kind::Image,
            1 => Kind::Video,
            _ => Kind::Text,
        };
        let title = if i == 26 {
            "雨夜霓虹".to_owned()
        } else {
            format!("素材 {i:02}")
        };
        let pos = [(i % 6) as f32 * 420., (i / 6) as f32 * 360.];
        ids.push(h.app.state.session.create(kind, pos, &title, "").unwrap());
    }
    h.click("open-assets");

    // Pagination across 27 nodes (24 per page).
    assert!(h.app.find(&format!("locate-node-{}", ids[26])).is_some());
    assert!(h.app.find(&format!("locate-node-{}", ids[0])).is_none());
    h.click("asset-page-1");
    h.refresh();
    assert!(h.app.find(&format!("locate-node-{}", ids[0])).is_some());
    h.click("asset-page-0");

    // Inline type filter chips.
    h.click("asset-filter-3");
    h.refresh();
    assert!(h.app.find(&format!("locate-node-{}", ids[2])).is_some());
    assert!(h.app.find(&format!("locate-node-{}", ids[0])).is_none());
    h.click("asset-filter-0");

    // Popover filter and layout switch.
    h.click("library-action-1");
    assert!(h.app.find("library-popover").is_some());
    h.click("filter-video");
    h.refresh();
    assert!(h.app.find(&format!("locate-node-{}", ids[1])).is_some());
    assert!(h.app.find(&format!("locate-node-{}", ids[0])).is_none());
    h.click("filters-reset");
    h.refresh();
    assert!(h.app.find("library-popover").is_none());

    h.click("library-action-2");
    h.click("layout-grid");
    h.refresh();
    assert!(h.app.find(&format!("locate-node-{}", ids[26])).is_some());
    let grid_card = h.rect(&format!("locate-node-{}", ids[26]));
    assert!(
        grid_card[2] < 180.,
        "compact grid card expected, got {grid_card:?}"
    );
    h.click("library-action-2");
    h.click("layout-list");

    // Multi-select real locate & cancel.
    h.app.state.session.selected.clear();
    h.click("library-action-0");
    assert!(h.app.find("asset-multi-bar").is_some());
    // Locate button is disabled when nothing is picked.
    assert!(
        h.app.state.session.selected.is_empty(),
        "initial selection was {:?}",
        h.app.state.session.selected
    );
    h.click("asset-multi-locate");
    assert!(
        h.app.state.session.selected.is_empty(),
        "selection after disabled control: {:?}",
        h.app.state.session.selected
    );

    let before_view = h.app.state.board.view;
    h.click(&format!("locate-node-{}", ids[26]));
    h.click(&format!("locate-node-{}", ids[25]));
    h.click("asset-multi-locate");
    assert!(h.app.state.session.selected.contains(&ids[26]));
    assert!(h.app.state.session.selected.contains(&ids[25]));
    assert_eq!(h.app.state.session.selected.len(), 2);
    assert_ne!(h.app.state.board.view, before_view);

    h.click("asset-multi-cancel");
    h.refresh();
    assert!(h.app.find("asset-multi-bar").is_none());

    // Single-node locate.
    h.click(&format!("locate-node-{}", ids[24]));
    assert_eq!(h.app.state.session.selected, vec![ids[24]]);

    // Search + clear.
    h.click("library-search");
    h.app.ime(Ime::Commit("雨夜".into()));
    h.refresh();
    assert!(h.app.find(&format!("locate-node-{}", ids[26])).is_some());
    assert!(h.app.find(&format!("locate-node-{}", ids[25])).is_none());
    h.click("library-search-clear");
    h.refresh();
    assert!(h.app.find(&format!("locate-node-{}", ids[25])).is_some());
    h.dispose();
}

#[test]
fn all_assets_shows_only_open_projects_and_switches_without_mutating() {
    let mut h = Harness::new((1360., 850.), true);
    h.click("new-canvas");
    let first = h.app.state.root.clone();
    let a_id = h
        .app
        .state
        .session
        .create(Kind::Text, [0., 0.], "甲项目脚本", "第一场")
        .unwrap();

    h.click("tab-create");
    let second = h.app.state.root.clone();
    let b_id = h
        .app
        .state
        .session
        .create(Kind::Image, [120., 80.], "乙项目分镜", "")
        .unwrap();

    // Open a third project, add a node, then close it so it is no longer open.
    h.click("tab-create");
    h.app
        .state
        .session
        .create(Kind::Text, [0., 0.], "已关闭项目", "")
        .unwrap();
    h.click("project-actions");
    h.click("project-close");
    assert_eq!(h.app.state.root, second);

    h.click("open-assets");
    h.click("library-tab-1");
    h.refresh();

    assert!(h.app.find(&format!("all-asset-0-{a_id}")).is_some());
    assert!(h.app.find(&format!("all-asset-1-{b_id}")).is_some());
    assert!(h.app.find("all-asset-2-1").is_none());

    // Clicking a cross-project entry switches cleanly without opening assistant.
    h.click(&format!("all-asset-0-{a_id}"));
    assert_eq!(h.app.state.root, first);
    assert!(h.app.find("assistant").is_none());
    assert_eq!(h.app.state.session.selected, vec![a_id]);
    assert_eq!(h.app.state.board.nodes.len(), 1);
    assert_eq!(h.app.state.board.get(a_id).unwrap().title, "甲项目脚本");
    h.dispose();
}

#[test]
fn folders_tab_stays_unlinked_until_user_chooses_and_coexists_with_assistant_and_studio() {
    let mut h = Harness::new((1360., 850.), true);
    h.click("new-canvas");
    h.app
        .state
        .session
        .create(Kind::Text, [10., 10.], "场景说明", "")
        .unwrap();
    h.click("open-assets");

    // Folders tab never accesses any path automatically.
    h.click("library-tab-2");
    h.refresh();
    assert!(h.app.find("library-folder-empty").is_some());
    assert!(h.app.find("library-folder-pick").is_some());
    assert!(h.app.find("library-folder-card").is_none());

    // Coexistence with assistant on desktop width.
    h.click("library-tab-0");
    h.click("agent-on");
    h.refresh();
    let panel = h.rect("project-assets");
    let assistant = h.rect("assistant");
    assert!(
        !overlaps(panel, assistant),
        "{panel:?} overlaps {assistant:?}"
    );

    // Coexistence with drama studio.
    h.click("fixed-home");
    h.click("nav-studio");
    h.click("latest-drama");
    h.refresh();
    assert!(h.app.find("project-assets").is_none());
    h.click("return-canvas");
    h.refresh();
    assert!(h.app.find("return-canvas").is_none());
    h.dispose();
}

#[test]
fn narrow_window_840x560_keeps_shelf_and_chrome_non_overlapping() {
    let mut h = Harness::new((840., 560.), true);
    h.click("new-canvas");
    h.app
        .state
        .session
        .create(Kind::Image, [0., 0.], "角色定妆", "")
        .unwrap();
    h.click("open-assets");
    h.refresh();

    let panel = h.rect("project-assets");
    assert!(inside(panel, 840., 560.), "panel clipped: {panel:?}");
    for key in [
        "library-close",
        "library-tab-0",
        "library-tab-1",
        "library-tab-2",
        "library-search",
        "library-action-0",
        "library-action-1",
        "library-action-2",
        "asset-filter-0",
        "asset-filter-1",
        "asset-filter-2",
        "asset-filter-3",
    ] {
        let r = h.rect(key);
        assert!(inside(r, 840., 560.), "{key} clipped: {r:?}");
        assert!(
            r[0] >= panel[0] && r[0] + r[2] <= panel[0] + panel[2],
            "{key} escaped panel: {r:?} vs {panel:?}"
        );
    }

    assert!(h.app.find("join-screen").is_none());
    for chrome in [
        "tasks-menu",
        "preferences",
        "canvas-tools",
        "view-controls",
        "agent-on",
    ] {
        let r = h.rect(chrome);
        assert!(inside(r, 840., 560.), "{chrome} clipped: {r:?}");
        assert!(
            !overlaps(panel, r),
            "panel {panel:?} overlapped {chrome} {r:?}"
        );
    }
    h.dispose();
}
