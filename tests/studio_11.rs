//! The 05 shell must be usable in the actual application, even before a
//! model service is configured. All projects below live in temporary folders.
use paida::{
    project::uid,
    studio::{Studio, view},
};
use rune::{Env, Runtime};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

struct Trial {
    ui: Runtime<Studio>,
    root: PathBuf,
}
impl Trial {
    fn new(dark: bool, size: (f32, f32)) -> Self {
        let root = std::env::temp_dir().join(format!("paida-11-{}", uid()));
        let mut ui = Runtime::new(Studio::home(root.clone()), view, size, Env::new(dark, 1.));
        ui.frame(0.);
        Self { ui, root }
    }
    fn click(&mut self, id: &str) {
        let (x, y) = self.ui.find(id).unwrap_or_else(|| panic!("missing {id}"));
        self.ui.pointer_move(x, y);
        self.ui.pointer_down(x, y);
        self.ui.pointer_up(x, y);
        self.ui.frame(0.);
        let start = Instant::now();
        while self.ui.state.project_transition_pending() {
            self.ui.state.poll_project_transition();
            assert!(start.elapsed() < Duration::from_secs(8));
            std::thread::yield_now();
        }
        self.ui.invalidate();
        self.ui.frame(0.);
    }
    fn close(self) {
        drop(self.ui);
        if self.root.exists() {
            fs::remove_dir_all(self.root).unwrap();
        }
    }
}
#[test]
fn both_themes_keep_the_full_navigation_and_reach_the_workspaces() {
    for dark in [true, false] {
        for (w, h) in [(840., 560.), (1370., 932.), (1920., 1080.)] {
            let mut trial = Trial::new(dark, (w, h));
            for key in [
                "nav-home",
                "nav-explore",
                "nav-tools",
                "nav-library",
                "nav-create-image",
                "nav-create-video",
                "nav-studio",
                "nav-edit",
                "new-canvas",
                "idea",
                "home-skill-0",
                "work-create-image",
                "work-create-video",
                "local-folder",
                "preferences",
                "home-help",
            ] {
                let [x, y, width, height] = trial
                    .ui
                    .presented(key)
                    .unwrap_or_else(|| panic!("missing {key} on {w}"))
                    .0;
                assert!(
                    x >= 0. && y >= 44. && x + width <= w + 1. && y + height <= h + 1.,
                    "{key} outside {w} by {h}: {x} {y} {width} {height}"
                );
            }
            for (entry, id) in [
                ("nav-explore", "explore-view"),
                ("nav-tools", "tools-view"),
                ("nav-studio", "drama-idea"),
                ("nav-edit", "edit-view"),
                ("nav-home", "new-canvas"),
            ] {
                trial.click(entry);
                assert!(trial.ui.find(id).is_some(), "failed to open {entry} at {w}");
            }
            assert!(trial.ui.state.session.storage.project.is_none());
            assert!(!trial.ui.state.busy());
            trial.click("new-canvas");
            assert!(trial.ui.find("agent-on").is_some());
            assert!(trial.ui.find("join-screen").is_some());
            assert!(trial.ui.state.session.board.nodes.is_empty());
            trial.close();
        }
    }
}

use rune::{Ime, Key, KeyEvent, Mods};
impl Trial {
    fn refresh(&mut self) {
        self.ui.invalidate();
        self.ui.frame(0.);
    }
    fn paste(&mut self, key: &str, text: &str) {
        self.click(key);
        self.ui.ime(Ime::Commit(text.into()));
        self.refresh();
    }
    fn key(&mut self, key: Key) {
        self.ui.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.refresh();
    }
    fn go(&mut self, path: &std::path::Path) {
        self.ui.state.begin_open(path.to_path_buf()).unwrap();
        let start = Instant::now();
        while self.ui.state.project_transition_pending() {
            self.ui.state.poll_project_transition();
            assert!(start.elapsed() < Duration::from_secs(8));
            std::thread::yield_now();
        }
        self.refresh();
    }
    fn separate(&self, a: &str, b: &str) {
        let [x, y, w, h] = self.ui.presented(a).unwrap_or_else(|| panic!("no {a}")).0;
        let [left, top, r, d] = self.ui.presented(b).unwrap_or_else(|| panic!("no {b}")).0;
        assert!(
            x + w <= left || y + h <= top || x >= left + r || y >= top + d,
            "overlap {a} {b}"
        );
    }
}
#[test]
fn physical_navigation_hits_and_full_project_workspace_survive_tab_switches() {
    for (w, h) in [(840., 560.), (1110., 740.), (1370., 932.)] {
        let mut t = Trial::new(w > 840., (w, h));
        t.click("nav-studio");
        t.paste("drama-idea", "片段一  末班电车");
        t.click("intake-0");
        t.click("intake-tool-3");
        t.click("intent-opt-2");
        t.click("open-drama");
        assert!(t.ui.find("script-field").is_some());
        t.separate("project-actions", "return-canvas");
        t.separate("agent-on", "return-canvas");
        assert!(
            t.ui.state
                .node(1)
                .unwrap()
                .prompt
                .contains("片段一  末班电车")
        );
        assert!(t.ui.state.node(1).unwrap().prompt.contains("9:16"));
        let first = t.ui.state.root.clone();
        t.paste("script-field", "追加动作");
        t.click("stage-2");
        assert!(t.ui.state.node(1).unwrap().prompt.contains("追加动作"));
        t.click("shot-mode");
        assert!(t.ui.find("cut-desk").is_some());
        t.key(Key::Delete);
        t.key(Key::Text("i".into()));
        assert_eq!(t.ui.state.board.nodes.len(), 1);
        t.click("tab-create");
        assert_ne!(t.ui.state.root, first);
        assert!(t.ui.find("surface").is_some() && t.ui.find("cut-desk").is_none());
        t.click("add-text");
        t.go(&first);
        assert!(t.ui.find("cut-desk").is_some());
        t.click("stage-0");
        t.click("return-canvas");
        assert!(
            t.ui.find("node-body-1").is_some(),
            "node missing at width {w}"
        );
        assert!(!t.ui.state.busy());
        t.close();
    }
}
#[test]
fn director_uses_local_text_nodes_and_keeps_unsent_text_and_refs_in_their_own_tab() {
    let mut t = Trial::new(true, (1370., 932.));
    t.paste("idea", "雨天的海边");
    t.click("send-idea");
    assert!(t.ui.find("assistant").is_some());
    assert_eq!(t.ui.state.board.nodes.len(), 1);
    assert_eq!(&t.ui.state.node(1).unwrap().prompt, "雨天的海边");
    assert!(t.ui.find("drop-ref-1").is_some());
    let first = t.ui.state.root.clone();
    t.paste("director-input", "保留车铃");
    t.click("agent-close");
    t.click("tab-create");
    let second = t.ui.state.root.clone();
    t.click("add-text");
    t.click("agent-on");
    assert!(t.ui.find("drop-ref-1").is_none());
    t.click("agent-mention");
    t.click("mention-1");
    t.paste("director-input", "另一个项目");
    t.go(&first);
    t.click("agent-on");
    t.click("director-save");
    assert_eq!(t.ui.state.node(2).unwrap().prompt, "保留车铃");
    assert_eq!(t.ui.state.board.inputs(2), vec![1]);
    assert!(t.ui.find("drop-ref-1").is_none());
    t.ui.state.undo();
    assert!(t.ui.state.board.get(2).is_none());
    assert!(t.ui.state.board.get(1).is_some());
    t.go(&second);
    t.click("director-save");
    assert_eq!(t.ui.state.node(2).unwrap().prompt, "另一个项目");
    assert_eq!(t.ui.state.board.inputs(2), vec![1]);
    assert_eq!(t.ui.state.jobs.receipts().count(), 0);
    t.close();
}
#[test]
fn director_panel_does_not_respond_to_clicks_behind_the_narrow_drawer() {
    let mut t = Trial::new(false, (840., 560.));
    t.click("new-canvas");
    t.click("add-video");
    t.click("agent-on");
    let [x, y, w, h] = t.ui.presented("assistant").unwrap().0;
    let old = t.ui.state.board.view;
    t.ui.secondary_down(x + w / 2., y + h * 0.28);
    t.ui.secondary_up(x + w / 2., y + h * 0.28);
    t.refresh();
    assert!(t.ui.find("canvas-popover").is_none());
    assert_eq!(old, t.ui.state.board.view);
    t.click("agent-close");
    t.click("open-assets");
    t.separate("canvas-tools", "view-controls");
    t.separate("join-screen", "tasks-menu");
    t.separate("agent-on", "edit-panel");
    t.close();
}
#[test]
fn menu_at_the_lower_right_has_reachable_rows_and_preserves_world_position() {
    let mut t = Trial::new(true, (840., 560.));
    t.click("new-canvas");
    let (x, y) = (766., 422.);
    let world = t.ui.state.board.view.world([x, y]);
    t.ui.secondary_down(x, y);
    t.ui.secondary_up(x, y);
    t.refresh();
    t.click("submenu-create");
    for key in [
        "create-video",
        "create-sound",
        "create-note",
        "create-subject",
    ] {
        let [a, b, c, d] =
            t.ui.presented(key)
                .unwrap_or_else(|| panic!("{key} missing"))
                .0;
        assert!(a >= 0. && a + c <= 840. && b >= 44. && b + d <= 560.);
    }
    t.click("create-note");
    let node = t.ui.state.node(1).unwrap();
    assert!(node.title.contains("便签"));
    for axis in [0, 1] {
        assert!((node.pos[axis] + node.size[axis] / 2. - world[axis]).abs() < 0.01);
    }
    t.close();
}
#[test]
fn collapsed_navigation_and_the_dialog_picker_leave_project_state_alone() {
    for dark in [true, false] {
        let mut t = Trial::new(dark, (840., 560.));
        t.click("side-toggle");
        t.click("nav-explore");
        t.click("idea-0");
        t.click("skills-all");
        t.click("skill-4");
        t.click("ref-home");
        t.click("dismiss-hub");
        t.click("nav-tools");
        t.click("tool-3");
        assert!(t.ui.find("intake-image").is_some());
        t.key(Key::Escape);
        assert!(t.ui.state.storage.project.is_none());
        t.click("nav-home");
        t.click("send-idea");
        assert!(
            t.ui.state
                .node(1)
                .unwrap()
                .prompt
                .starts_with("/ 电影感运镜")
        );
        assert!(t.ui.state.node(1).unwrap().prompt.contains("雪"));
        assert_eq!(t.ui.state.jobs.receipts().count(), 0);
        t.close();
    }
}

#[test]
fn audition_renders_the_requested_alternate_without_changing_the_selected_take() {
    for dark in [false, true] {
        let mut ui = Runtime::new(Studio::demo(), view, (1370., 932.), Env::new(dark, 1.));
        ui.frame(0.);
        assert!(ui.find("movie-3-1").is_some());
        ui.state
            .deck
            .hover(paida::video::Target { node: 3, take: 2 }, 0);
        ui.state.deck.clock(180);
        ui.invalidate();
        ui.frame(0.);
        assert!(ui.find("movie-3-2").is_some());
        assert!(ui.find("audition-3").is_some());
        assert_eq!(ui.state.node(3).unwrap().roll.main().unwrap().id, 1);
        ui.state.deck.stop();
        ui.invalidate();
        ui.frame(0.);
        assert!(ui.find("movie-3-1").is_some());
        assert!(ui.find("audition-3").is_none());
        assert_eq!(ui.state.node(3).unwrap().roll.main().unwrap().id, 1);
    }
}

#[test]
fn pinning_a_director_note_does_not_replace_the_active_script() {
    let mut t = Trial::new(false, (1370., 932.));
    t.click("nav-studio");
    t.paste("drama-idea", "原剧本");
    t.click("open-drama");
    t.click("script-mention");
    t.paste("director-input", "保留对白，改成远景");
    t.click("director-save");
    assert_eq!(t.ui.state.session.selected, vec![1]);
    assert_eq!(t.ui.state.node(1).unwrap().prompt, "原剧本");
    assert_eq!(t.ui.state.node(2).unwrap().prompt, "保留对白，改成远景");
    assert_eq!(t.ui.state.board.inputs(2), vec![1]);
    assert!(t.ui.find("script-field").is_some());
    assert!(t.ui.find("manuscript-text-1").is_some());
    t.close();
}
#[test]
fn home_asset_tabs_follow_real_open_documents_and_never_duplicate_them() {
    for size in [(1370., 932.), (840., 560.)] {
        let mut t = Trial::new(true, size);
        t.click("new-canvas");
        let root = t.ui.state.root.clone();
        t.click("start-2");
        t.click("fixed-home");
        t.click("nav-library");
        for i in 0..6 {
            assert!(t.ui.find(&format!("shelf-{i}")).is_some());
        }
        t.click("shelf-3");
        t.click("subject-0-1");
        assert_eq!(t.ui.state.root, root);
        assert_eq!(t.ui.state.session.selected, vec![1]);
        assert_eq!(t.ui.state.board.nodes.len(), 1);
        t.click("fixed-home");
        t.click("shelf-4");
        assert!(t.ui.find("recent-director").is_some());
        t.click("shelf-1");
        assert!(t.ui.find("library-grid").is_some());
        t.click("shelf-2");
        assert!(t.ui.find("drama-idea").is_some());
        t.close();
    }
}
