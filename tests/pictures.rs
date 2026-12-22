//! Exercise real Rune hit-testing and worker completions in an isolated project.
use paida::{
    project::uid,
    studio::{Studio, view},
    video::Mode,
};
use rune::{Env, Runtime};
use std::{
    fs,
    path::PathBuf,
    thread::sleep,
    time::{Duration, Instant},
};

struct Run {
    rt: Runtime<Studio>,
    dir: PathBuf,
}
impl Run {
    fn new(size: (f32, f32)) -> Self {
        let dir = std::env::temp_dir().join(format!("Paida gestures {}", uid()));
        let model = Studio::open_project(dir.clone()).unwrap();
        let mut rt = Runtime::new(model, view, size, Env::new(true, 1.));
        for _ in 0..3 {
            rt.frame(0.);
        }
        Self { rt, dir }
    }
    fn update(&mut self) {
        let media = self.rt.state.collect_media();
        let preview = self.rt.state.refresh_pictures();
        if media || preview {
            self.rt.invalidate();
        }
        self.rt.frame(0.02);
    }
    fn click(&mut self, key: &str) {
        let (x, y) = self.rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.update();
    }
    fn wait_for(&mut self, key: &str) {
        let now = Instant::now();
        while self.rt.find(key).is_none() {
            self.update();
            assert!(
                now.elapsed() < Duration::from_secs(7),
                "waiting for {key}: {}",
                self.rt.state.media_message()
            );
            sleep(Duration::from_millis(6));
        }
    }
    fn finish(&mut self) {
        let now = Instant::now();
        while self.rt.state.busy() {
            self.update();
            sleep(Duration::from_millis(6));
            assert!(
                now.elapsed() < Duration::from_secs(9),
                "{}",
                self.rt.state.media_message()
            );
        }
        self.update();
    }
    fn drag(&mut self, key: &str, dx: f32, dy: f32) {
        let (x, y) = self.rt.find(key).unwrap();
        self.rt.pointer_down(x, y);
        self.rt.pointer_move(x + dx, y + dy);
        self.update();
        self.rt.pointer_up(x + dx, y + dy);
        self.update();
    }
}
impl Drop for Run {
    fn drop(&mut self) {
        self.rt.state.flush().unwrap();
        let old = std::mem::replace(&mut self.rt.state, Studio::demo());
        drop(old);
        let _ = fs::remove_dir_all(&self.dir);
    }
}
#[test]
fn mask_preview_undo_and_export_work_at_minimum_and_default_size() {
    for size in [(840., 560.), (1360., 850.)] {
        let mut demo = Run::new(size);
        let orig = demo.rt.state.board.view;
        demo.click("node-body-2");
        demo.click("image-edit");
        demo.wait_for("mask-surface");
        for key in [
            "mask-surface",
            "close-picture",
            "confirm-picture",
            "mask-brush",
            "edit-2",
            "export-mask",
        ] {
            let [x, y, w, h] = demo.rt.presented(key).unwrap().0;
            assert!(
                x >= 0. && y >= 0. && x + w <= size.0 + 0.1 && y + h <= size.1 + 0.1,
                "{key} {x} {y} {w} {h}"
            );
        }
        demo.drag("mask-surface", 70., 12.);
        demo.click("mask-undo");
        demo.click("mask-redo");
        demo.click("tone-4");
        demo.click("edit-2");
        demo.wait_for("image-instruction");
        demo.click("edit-0");
        demo.click("mask-erase");
        demo.drag("mask-surface", 0., 20.);
        demo.click("confirm-picture");
        demo.finish();
        let s = &mut demo.rt.state;
        assert_eq!(s.board.nodes.len(), 4, "{}", s.media_message());
        assert_eq!(s.board.inputs(4), vec![2]);
        assert_eq!(s.board.view, orig);
        let n = s.board.get(4).unwrap();
        assert!(s.root.join(n.image.as_ref().unwrap()).is_file());
        s.undo();
        assert_eq!(s.board.nodes.len(), 3);
        s.redo();
        assert_eq!(s.board.inputs(4), vec![2]);
    }
}
#[test]
fn image_to_panorama_returns_a_shot_and_does_not_pan_the_board() {
    let mut demo = Run::new((1360., 850.));
    demo.click("node-body-2");
    demo.click("image-scene");
    demo.wait_for("scene-method-1");
    demo.click("scene-method-1");
    demo.drag("panorama-view", 41., -4.);
    demo.click("confirm-picture");
    demo.finish();
    assert!(demo.rt.state.node(4).unwrap().camera().is_some());
    demo.wait_for("locate-picture");
    demo.click("locate-picture");
    demo.wait_for("orbit-open");
    let before = demo.rt.state.board.view;
    let original = demo.rt.state.node(4).unwrap().camera().unwrap();
    demo.click("orbit-open");
    demo.wait_for("panorama-view");
    demo.drag("panorama-view", 70., 38.);
    let (x, y) = demo.rt.find("panorama-view").unwrap();
    demo.rt.wheel_event(rune::WheelEvent::new(0., 44.).at(x, y));
    demo.update();
    demo.click("aspect-1");
    demo.click("confirm-picture");
    demo.finish();
    let s = &demo.rt.state;
    assert_eq!(s.board.view, before);
    let modified = s.node(4).unwrap().camera().unwrap();
    assert_ne!(original.yaw, modified.yaw);
    assert_ne!(original.fov, modified.fov);
    assert_eq!(s.board.inputs(5), vec![4]);
    assert!(s.node(5).unwrap().size[1] > s.node(5).unwrap().size[0]);
    assert_eq!(s.deck.mode(), Mode::Idle);
}
#[test]
fn local_bridge_defaults_to_closed_and_can_be_revoked() {
    let mut r = Run::new((840., 560.));
    r.click("mcp-menu");
    r.click("mcp-enable");
    r.wait_for("mcp-off");
    assert!(r.rt.find("mcp-copy-1").is_some());
    r.click("mcp-off");
    assert!(r.rt.find("mcp-enable").is_some());
}
#[test]
fn open_folder_flushes_the_old_project_and_never_carries_an_mcp_grant() {
    let mut run = Run::new((1080., 680.));
    let new = std::env::temp_dir().join(format!("paida next {}", uid()));
    {
        let mut other = Studio::open_project(new.clone()).unwrap();
        other
            .session
            .edit_text(3, Some("另一个项目".into()), None)
            .unwrap();
    }
    run.rt
        .state
        .session
        .edit_text(2, Some("已保存的原图".into()), None)
        .unwrap();
    run.click("mcp-menu");
    run.click("mcp-enable");
    assert!(run.rt.state.switch_project(new.clone()).is_err());
    run.click("mcp-off");
    run.rt.state.switch_project(new.clone()).unwrap();
    assert_eq!(run.rt.state.node(3).unwrap().title, "另一个项目");
    let previous = Studio::open_project(run.dir.clone()).unwrap();
    assert_eq!(previous.node(2).unwrap().title, "已保存的原图");
    drop(previous);
    drop(run);
    fs::remove_dir_all(new).unwrap();
}

#[test]
fn hiding_the_player_preserves_the_take_and_user_pause() {
    let mut run = Run::new((1360., 850.));
    run.click("play-3");
    let active = run.rt.state.deck.active();
    run.rt.state.set_covered(true);
    run.rt.state.set_covered(false);
    assert_eq!(run.rt.state.deck.active(), active);
    assert_eq!(run.rt.state.deck.mode(), Mode::Playing);
    run.click("toggle-3");
    run.rt.state.set_covered(true);
    run.rt.state.set_covered(false);
    assert_eq!(run.rt.state.deck.active(), active);
    assert_eq!(run.rt.state.deck.mode(), Mode::Paused);
}

#[test]
fn selecting_a_cold_scene_and_dragging_never_loses_release() {
    use paida_core::imagery::{Lens, Method, Work};
    let mut demo = Run::new((1360., 850.));
    demo.rt
        .state
        .derive_image(
            2,
            Work::Scene {
                method: Method::Frame,
                placement: Lens::default(),
            },
            String::new(),
            None,
        )
        .unwrap();
    demo.finish();
    let mut scene = demo.rt.state.node(4).unwrap().clone();
    scene.pos = [560., 527.];
    demo.rt.state.board.put(scene);
    demo.rt.invalidate();
    demo.update();
    let (x, y) = demo.rt.find("node-body-4").unwrap();
    // Start a second gesture before the asynchronous first projection can
    // complete. Defer the loader until after release or retain the camera.
    demo.rt.pointer_down(x, y);
    demo.rt.pointer_up(x, y);
    demo.update();
    demo.rt.pointer_down(x, y);
    for step in 1..=16 {
        sleep(Duration::from_millis(7));
        demo.rt.pointer_move(x + step as f32 * 4., y + 5.);
        demo.update();
    }
    demo.rt.pointer_up(x + 64., y + 5.);
    demo.update();
    demo.wait_for("orbit-open");
    let eye = demo.rt.state.board.view;
    let pos = demo.rt.state.node(4).unwrap().pos;
    let before = demo.rt.state.node(4).unwrap().camera().unwrap();
    sleep(Duration::from_millis(90));
    demo.update();
    demo.drag("node-body-4", -73., 12.);
    assert_ne!(
        demo.rt.state.node(4).unwrap().camera().unwrap().yaw,
        before.yaw
    );
    assert_eq!(demo.rt.state.node(4).unwrap().pos, pos);
    assert_eq!(eye, demo.rt.state.board.view);
    demo.click("orbit-open");
    demo.wait_for("panorama-view");
}
