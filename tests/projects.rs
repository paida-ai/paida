#![cfg(feature = "verify")]
use paida::{
    canvas::Kind,
    project::{Project, uid},
    studio::{Studio, view},
};
use rune::{Env, Runtime};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

struct Workspace {
    app: Runtime<Studio>,
    base: PathBuf,
}
impl Workspace {
    fn new(dark: bool) -> Self {
        let base = std::env::temp_dir().join(format!("paida-tabs-{}", uid()));
        fs::create_dir(&base).unwrap();
        let mut app = Runtime::new(
            Studio::home(base.clone()),
            view,
            (1370., 932.),
            Env::new(dark, 1.),
        );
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
        self.app.invalidate();
        self.app.frame(0.);
    }
    fn click(&mut self, key: &str) {
        self.app.invalidate();
        self.app.frame(0.);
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

#[test]
fn two_projects_keep_independent_selection_history_and_view_until_closed() {
    for dark in [true, false] {
        let mut run = Workspace::new(dark);
        run.click("new-canvas");
        let first = run.app.state.root.clone();
        run.click("add-text");
        run.app.state.session.board.view.zoom = 1.75;
        run.click("tab-create");
        let second = run.app.state.root.clone();
        assert_ne!(first, second);
        assert!(
            Project::open(first.clone()).is_err(),
            "parked tab still owns its project"
        );
        run.click("add-image");
        run.app.state.begin_open(first.clone()).unwrap();
        run.settle();
        assert_eq!(run.app.state.node(1).unwrap().kind, Kind::Text);
        assert_eq!(run.app.state.session.board.view.zoom, 1.75);
        assert_eq!(run.app.state.session.selected, vec![1]);
        assert!(run.app.state.session.undo());
        run.app.state.begin_open(second.clone()).unwrap();
        run.settle();
        assert_eq!(run.app.state.node(1).unwrap().kind, Kind::Image);
        run.app.state.begin_open(first.clone()).unwrap();
        run.settle();
        assert!(run.app.state.session.redo());
        run.click("project-actions");
        run.click("project-close");
        assert_eq!(run.app.state.root, second);
        let reopened = Studio::open_project(first).unwrap();
        assert_eq!(reopened.node(1).unwrap().kind, Kind::Text);
        drop(reopened);
        run.dispose();
    }
}
