use paida_core::Session;
use paida_ui::controls::ButtonExt;
use paida_ui::{paint::c, tokens as tone};
#[cfg(feature = "verify")]
mod inspect;
#[cfg(feature = "verify")]
mod meter;
mod movie;
use movie::movie;
mod audio;
mod bridge;
mod commands;
mod compare;
mod controls;
mod lab;
#[cfg(any(target_os = "linux", test))]
mod linux_start;

mod panel;
mod playback;
mod posters;
mod probe;
mod recut;
mod retake;
mod services;
mod shell;
#[cfg(feature = "software-preview")]
mod software;
mod stage3d;
pub use stage3d::StageCompositor;
mod storage;
mod surface;
mod tasks;
mod timeline;
use crate::canvas::{Board, Kind};
use crate::video::{Clip, Deck, Mode, Target};
use rune::{
    AppSpec, Cursor, Cx, El, ImageCache, Key, KeyEvent, Phase, Player, PlayerState, SurfaceFit,
    TextStyle, Tx, Waker, el,
};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

pub struct Studio {
    #[cfg(feature = "software-preview")]
    software: Option<software::Raster>,
    shell: shell::Shell,
    transition: Option<storage::Transition>,
    over: Option<Target>,
    posters: posters::Posters,
    missing: std::collections::HashSet<PathBuf>,
    draft: panel::Draft,
    pub session: Session,
    bridge: bridge::Bridge,
    gen_ui: services::Services,
    audio: audio::AudioState,
    timeline: timeline::State,
    lab: lab::Lab,
    pub(super) stage3d: stage3d::StageWorkspace,
    covered: Option<Instant>,
    probe: Option<probe::Probe>,
    editor: surface::Editor,
    pub deck: Deck,
    player: Option<(Target, Player)>,
    preroll: Option<Instant>,
    #[cfg(any(target_os = "linux", test))]
    linux_start: linux_start::Attempt,
    waiting_for_draw: bool,
    paused_preroll: Option<Duration>,
    last_fast_seek: Option<Instant>,
    pictures: ImageCache,
    snapshot: bool,
    waker: Option<Waker>,
    started: Instant,
    last_time: f64,
    last_picture: Option<(Target, f64)>,
    last_state: Option<PlayerState>,
    scrub: Option<f64>,
    controls_active: Instant,
    controls_dimmed: bool,
    pointer_on_controls: bool,
    pub compare: Option<(u64, usize)>,
    pub compare_grid: bool,
    pub compare_reference: Option<Target>,
    recut: Option<recut::Editor>,
    retake: Option<retake::Editor>,
    retake_sources: retake::SourceCache,
    compare_context: Option<compare::ReviewRun>,
    pub tasks_menu: bool,
    pub tasks_filter_node: Option<u64>,
}
impl std::ops::Deref for Studio {
    type Target = Session;
    fn deref(&self) -> &Session {
        &self.session
    }
}
impl std::ops::DerefMut for Studio {
    fn deref_mut(&mut self) -> &mut Session {
        &mut self.session
    }
}
pub fn launch() {
    let app = rune::App::new(AppSpec {
        min_size: Some((840., 560.)),
        setup: Some(setup),
        scenes: &[
            ("compare", |s| s.compare = Some((3, 0))),
            ("playing", |s| s.play(Target { node: 3, take: 1 })),
            ("expanded", |s| {
                let target = Target { node: 3, take: 1 };
                s.deck.enlarge(target);
                s.reconcile();
            }),
            ("stage3d-card", |s| s.stage_scene_preset("stage3d-card")),
            ("stage3d-editor", |s| s.stage_scene_preset("stage3d-editor")),
            ("stage3d-pose", |s| s.stage_scene_preset("stage3d-pose")),
            ("stage3d-camview", |s| {
                s.stage_scene_preset("stage3d-camview")
            }),
            ("stage3d-dynamic", |s| {
                s.stage_scene_preset("stage3d-dynamic")
            }),
            ("stage3d-plan2d", |s| s.stage_scene_preset("stage3d-plan2d")),
            ("stage3d-history", |s| {
                s.stage_scene_preset("stage3d-history")
            }),
            ("stage3d-env", |s| s.stage_scene_preset("stage3d-env")),
            ("stage3d-modal", |s| s.stage_scene_preset("stage3d-modal")),
            ("stage3d-yunjing", |s| {
                s.stage_scene_preset("stage3d-yunjing")
            }),
            ("stage3d-furniture", |s| {
                s.stage_scene_preset("stage3d-furniture")
            }),
            ("stage3d-shortcuts", |s| {
                s.stage_scene_preset("stage3d-shortcuts")
            }),
        ],
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("拍嗒 · Paida", (1360., 850.), Studio::startup, view)
    });
    // CPU-to-GPU handover while the first video is attached can drop the
    // entire card for one paint. Start the normal desktop on its video
    // backend. The software comparison can still use the CPU throughout.
    let app = if std::env::var_os("PAIDA_SAMPLE_DIR").is_none()
        && std::env::var_os("PAIDA_SMOKE_REPORT").is_none()
    {
        paida_ui::desktop(app)
    } else {
        app
    };
    let app = app.cpu_first(rune::CpuFirst::Off);
    #[cfg(feature = "verify")]
    let tree_only = inspect::structure_only();
    #[cfg(not(feature = "verify"))]
    let tree_only = false;
    let app = if tree_only {
        app
    } else {
        app.compositor(stage3d::StageCompositor::default())
    };
    let app = app
        // --settle uses a virtual frame clock. Wait for device writes to be
        // consumed, without waiting for external probes or generation jobs.
        .settle_ready(Duration::from_secs(5), |s| !s.gen_ui.device_write_pending())
        .on_close_request(Studio::on_close_request)
        .on_quit_request(Studio::on_quit_request);
    let app = app.on_window_event(|s, event, tx| {
        match event {
            rune::WindowEvent::Key(k)
                if k.physical_key == rune::PhysicalKey::Code(rune::PhysicalKeyCode::Space) =>
            {
                s.lab.space = k.pressed;
            }
            rune::WindowEvent::Key(k) if !k.pressed => {
                if let rune::PhysicalKey::Code(code) = k.physical_key {
                    s.stage_on_window_key_up(code);
                }
            }
            rune::WindowEvent::Focused(false) => {
                s.lab.space = false;
                s.stage3d.ui.roam.clear();
                s.shell.reset_hover();
            }
            rune::WindowEvent::Occluded(covered) => {
                if s.probe.is_some() {
                    eprintln!(
                        "Window covered={covered} at {}ms, pts={:?}",
                        s.now(),
                        s.shown_time()
                    );
                }
                s.set_covered(*covered);
                tx.instant();
            }
            _ => {}
        }
        false
    });
    #[cfg(feature = "verify")]
    let app = meter::attach(app);
    #[cfg(feature = "software-preview")]
    let app = if software::requested() {
        app.cpu_first(rune::CpuFirst::Only)
    } else {
        app
    };
    app.run();
}
impl Studio {
    pub fn collect_media(&mut self) -> bool {
        let changed = self.session.collect_media();
        for path in self.session.jobs.ready_posters.drain(..) {
            self.posters.ready.insert(path);
        }
        changed
    }
    pub fn demo() -> Self {
        let mut board = Board::default();
        let actress = board.add(Kind::Image, [100., 122.], "角色  ·  林岚");
        let environment = board.add(Kind::Image, [100., 430.], "场景  ·  雨夜");
        board.nodes.get_mut(&actress).unwrap().image = Some("samples/portrait.jpg".into());
        board.nodes.get_mut(&environment).unwrap().image = Some("samples/tram.jpg".into());
        let video = board.add(Kind::Video, [503., 194.], "视频 03  ·  窗边");
        let mut node = board.get(video).unwrap().clone();
        node.size = [576., 324.];
        node.prompt = "林岚望向窗外，夜色与霓虹掠过玻璃。".into();
        board.put(node);
        board.receive(
            video,
            Clip::new(1, "samples/window.mp4".into(), [512, 288], 2.),
        );
        board.receive(
            video,
            Clip::new(2, "samples/turn.mp4".into(), [512, 288], 2.),
        );
        board.connect(actress, video);
        board.connect(environment, video);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root")
            .to_path_buf();
        let mut session = Session::preview(board, root);
        session.selected = vec![3];
        Self::from_session(session)
    }

    fn from_session(session: Session) -> Self {
        Self {
            #[cfg(feature = "software-preview")]
            software: None,
            shell: Default::default(),
            transition: None,
            over: None,
            posters: Default::default(),
            missing: Default::default(),
            draft: panel::Draft::new(&session.board, session.selected.first().copied()),
            session,
            probe: None,
            editor: surface::Editor::new(),
            bridge: Default::default(),
            gen_ui: Default::default(),
            audio: Default::default(),
            timeline: Default::default(),
            lab: Default::default(),
            stage3d: Default::default(),
            covered: None,
            deck: Deck::default(),
            player: None,
            preroll: None,
            #[cfg(any(target_os = "linux", test))]
            linux_start: linux_start::Attempt::default(),
            waiting_for_draw: false,
            paused_preroll: None,
            last_fast_seek: None,
            snapshot: std::env::args_os().any(|arg| arg == "--snap"),
            pictures: ImageCache::new(Arc::new(|| {})),
            waker: None,
            started: Instant::now(),
            last_time: 0.,
            last_picture: None,
            last_state: None,
            scrub: None,
            controls_active: Instant::now(),
            controls_dimmed: false,
            pointer_on_controls: false,
            compare: None,
            compare_grid: false,
            compare_reference: None,
            recut: None,
            retake: None,
            retake_sources: Default::default(),
            compare_context: None,
            tasks_menu: false,
            tasks_filter_node: None,
        }
    }

    fn source_picture(&self, path: &std::path::Path, size: f32) -> rune::Image {
        // Rune decodes raster originals at full resolution, but includes the
        // requested size in its cache key. Reuse the same handle in the card,
        // reference strip and enlarged view. Vector artwork still needs a size.
        let vector = path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("svg") || ext.eq_ignore_ascii_case("svgz"));
        let request = if vector { size } else { 360. };
        let img = self
            .pictures
            .file(self.session.root.join(path), request, 1.);
        // The single-shot render has no event loop in which an async image can wake us.
        if self.snapshot {
            let _ = img.wait();
        }
        img
    }
    fn now(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }
}

fn setup(s: &mut Studio, w: Waker) {
    #[cfg(feature = "software-preview")]
    {
        s.software = software::Raster::create(w.clone());
    }
    s.pictures = ImageCache::new(w.clone());
    s.waker = Some(w.clone());
    s.session.wake = Some(w.clone());
    s.probe = probe::Probe::start();
    s.start_remote();
    if let Some((_, p)) = &s.player {
        p.set_waker(w);
    }
}
pub(in crate::studio) fn poll(s: &mut Studio, clock: f64, tx: &mut Tx) -> bool {
    #[cfg(feature = "verify")]
    if meter::complete(tx) {
        return false;
    }
    #[cfg(feature = "verify")]
    if meter::pan(s, tx) {
        return true;
    }
    s.update_viewport();
    let mut media_change = s.poll_project_transition();
    media_change |= s.shell.loading(s.project_transition_pending());
    if s.project_transition_pending() {
        tx.wake_after(Duration::from_millis(40));
    }
    let reduce = s.shell.reduce_motion();
    media_change |= s.title_tick(tx);
    let empty_cue = s.board.nodes.is_empty()
        && s.shell.work.stage == shell::Stage::Canvas
        && !s.shell.preferences
        && s.gen_ui.page().is_none();
    media_change |= s.shell.poll(clock, tx, empty_cue);
    media_change |= s.tick_director(tx);
    media_change |= s.collect_media();
    media_change |= s.session.director_tick();
    media_change |= s.poll_intake(tx);
    media_change |= s.copies_tick(tx);
    media_change |= s.gen_ui_poll(clock, reduce, tx);
    media_change |= s.poll_audio(clock, tx);
    media_change |= timeline::tick(s, tx);
    media_change |= s.editor_poll(clock, reduce, tx);
    media_change |= s.drain_bridge(tx);
    media_change |= s.poll_recut(tx);
    media_change |= s.poll_retake(tx);
    media_change |= s.picture_tick(tx);
    media_change |= s.stage_poll(tx);
    if s.posters.collect() {
        if s.player.is_none() && s.deck.active().is_some() {
            s.reconcile();
        }
        media_change = true;
    }
    #[cfg(feature = "software-preview")]
    if let Some(buffer) = &mut s.software {
        media_change |= buffer.update(s.player.as_ref().map(|v| &v.1), tx);
    }
    if s.busy() {
        tx.wake_after(Duration::from_millis(150));
    }
    if s.session.director_busy() {
        tx.wake_after(Duration::from_millis(40));
    }
    if !s.session.jobs.message.is_empty() && !s.session.jobs.has_work_outside_canvas_generation() {
        if let Some(remaining) =
            Duration::from_secs(6).checked_sub(s.session.jobs.changed.elapsed())
        {
            tx.wake_after(remaining);
        } else {
            s.session.jobs.message.clear();
            media_change = true;
        }
    }
    let text_changed = s.sync_text();
    let storage_change = s.storage_tick(tx) || media_change || text_changed;
    if s.covered.is_some() {
        return storage_change;
    }
    let test_change = if let Some(mut probe) = s.probe.take() {
        let changed = probe.tick(s, tx);
        s.probe = Some(probe);
        changed
    } else {
        false
    };
    let old = s.deck.active();
    s.deck.clock(s.now());
    let changed = old != s.deck.active();
    if changed {
        s.reconcile();
    }
    if s.deck.pending() {
        tx.wake_after(Duration::from_millis(20));
    }
    #[cfg(any(target_os = "linux", test))]
    if s.recover_linux_start(Instant::now()) {
        tx.instant();
        return true;
    }
    if compare::tick(s, tx) {
        return true;
    }
    if let Some((target, p)) = s.player.as_ref() {
        let state = p.state();
        if let Some(began) = s.preroll {
            if matches!(state, PlayerState::Failed(_)) {
                s.preroll = None;
            } else if began.elapsed() > Duration::from_secs(12) {
                s.preroll = None;
                p.play();
            } else {
                tx.wake_after(Duration::from_millis(12));
                if p.presented_time().is_some() && !s.waiting_for_draw {
                    s.waiting_for_draw = true;
                    tx.after_presented(move |s: &mut Studio, result, tx| {
                        if s.finish_preroll(began, result.is_presented()) {
                            tx.instant();
                        }
                    });
                    return true;
                }
            }
        }
        let now = p.time();
        // Ignore hover preroll, a loaded poster and a failed play request.
        // Only a displayed frame in an explicit playback counts in this tab.
        let reviewed = s.shell.enabled
            && s.deck.mode() == Mode::Playing
            && p.is_playing()
            && p.presented_time().is_some_and(|time| time > 0.)
            && s.shell.work.viewed.insert(*target);
        if matches!(state, PlayerState::Ended) {
            s.deck.ended(*target);
        }
        if p.is_playing() || p.is_seeking() || matches!(state, PlayerState::Loading) {
            tx.wake_after(Duration::from_millis(33));
        }
        let dim = p.is_playing()
            && s.deck.mode() == Mode::Playing
            && s.scrub.is_none()
            && !s.pointer_on_controls
            && s.controls_active.elapsed() >= Duration::from_millis(1550);
        // A seek can update the player clock before the new picture is visible.
        // Refresh the paused frame number and the comparison readout on presentation.
        let picture = if s.compare.is_some() && !p.is_seeking() {
            p.presented_time()
                .filter(|t| t.is_finite())
                .map(|seconds| (*target, seconds))
        } else {
            None
        };
        let update = s.controls_dimmed != dim
            || s.last_picture != picture
            || s.last_state.as_ref() != Some(&state)
            || (now - s.last_time).abs() > 0.008;
        s.controls_dimmed = dim;
        s.last_state = Some(state);
        s.last_time = now;
        s.last_picture = picture;
        return reviewed || update || changed || test_change || storage_change;
    }
    s.last_picture = None;
    changed || test_change || storage_change
}
fn on_key(s: &mut Studio, e: &KeyEvent, tx: &mut Tx) -> bool {
    if s.project_transition_pending() {
        return true;
    }
    if s.retake.is_some() {
        return s.retake_key(e, tx);
    }
    if s.recut.is_some() {
        return s.recut_key(e, tx);
    }
    if s.previewing_still().is_some() {
        if e.key == Key::Escape {
            s.close_still(tx);
            return true;
        }
        return !matches!(e.key, Key::Enter | Key::Tab);
    }
    if let Some(handled) = s.gen_ui_key(e, tx) {
        return handled;
    }
    if let Some(handled) = s.audio_key(e, tx) {
        return handled;
    }
    if s.lab.owns_keys() {
        return s.picture_key(e, tx);
    }
    if s.stage3d.owns_keys() {
        return s.stage_key(e, tx);
    }
    if timeline::expanded(s) {
        return timeline::full_key(s, e, tx);
    }
    if s.tasks_menu {
        if e.key == Key::Escape {
            s.tasks_menu = false;
            s.tasks_filter_node = None;
            tx.instant();
        }
        return !matches!(e.key, Key::Tab | Key::Enter);
    }
    if s.bridge.menu {
        if e.key == Key::Escape {
            s.bridge.menu = false;
            tx.instant();
        }
        return !matches!(e.key, Key::Tab | Key::Enter);
    }
    if let Some(handled) = s.text_card_keys(e, tx) {
        return handled;
    }
    if s.thinking_menu_key(e, tx) {
        return true;
    }
    if e.key == Key::Escape
        && (s.draft.popover_open() || s.draft.expanded)
        && !s.prompt_composing()
        && !s.draft.model_search.is_composing()
    {
        // A floating or pinned conversation can present its own menu above
        // a canvas popover. Escape dismisses just the foremost layer.
        if !s.shell.blocking()
            && !s.editor_blocking()
            && let Some(handled) = s.director_key(e, tx)
        {
            return handled;
        }
        if s.draft.popover_open() {
            s.draft.close_popover();
        } else {
            s.draft.expanded = false;
        }
        tx.blur();
        tx.instant();
        return true;
    }
    if panel::duration_key(s, e, tx) {
        return true;
    }
    if tx.focused() == Some("node-model-search") {
        return false;
    }
    if s.editor_blocking() {
        return s.editor_key(e, tx);
    }
    if s.shell_key(e, tx) {
        return true;
    }
    if s.shell.blocking() || s.shell.home_visible || s.writing_field(tx) {
        return false;
    }
    if matches!(
        tx.focused(),
        Some(
            "node-prompt"
                | "production-search"
                | "library-search"
                | "project-name"
                | "project-search"
                | "group-name"
        )
    ) || s.draft.input.focused
    {
        return false;
    }
    if timeline::key(s, e, tx) {
        return true;
    }
    if e.is_command('o') {
        if e.mods.shift {
            s.choose_folder(tx);
        } else {
            s.pick(None, tx);
        }
        return true;
    }
    if e.is_command('s') {
        if let Err(err) = s.flush() {
            s.session.jobs.note(err.to_string());
        }
        return true;
    }
    tx.instant();
    if !s.deck.expanded() && s.compare.is_none() {
        if s.editor_key(e, tx) {
            return true;
        }
        if matches!(e.key, Key::Delete | Key::Backspace) {
            s.delete_selection();
            return true;
        }
        if let Key::Text(key) = &e.key {
            match key.as_str() {
                "v" => s.editor.select_tool = true,
                "h" => s.editor.select_tool = false,
                "f" => s.fit(),
                "i" => s.add_node(Kind::Image),
                "t" => s.add_node(Kind::Text),
                "n" => s.add_node(Kind::Video),
                "+" | "=" => s.zoom(1.18),
                "-" => s.zoom(1. / 1.18),
                _ => return playback::player_key(s, e),
            }
            return true;
        }
    }
    playback::player_key(s, e)
}

fn label(value: impl Into<String>, size: f32, color: tone::Swatch) -> El {
    paida_ui::paint::caption(value, size, tone::font::MEDIUM, color)
}
fn button(key: impl Into<String>, name: &str, w: f32, act: impl Fn(&mut Studio) + 'static) -> El {
    el().key(key.into())
        .size(w, 32.)
        .center()
        .button_role()
        .label(name.to_owned())
        .cursor(Cursor::Pointer)
        .fill(c(tone::PAPER))
        .hover(c(tone::ROW.hover))
        .press(c(tone::ROW.pressed))
        .radius(16.)
        .child(label(name, tone::font::BODY, tone::INK))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            tx.instant();
            act(s)
        })
}
pub fn view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    let dark = s.shell.appearance.is_dark(cx.system_dark());
    paida_ui::appearance::render(dark, || shell::window(s, cx))
}

fn workspace(s: &Studio, w: f32, h: f32, insets: rune::ChromeInsets) -> El {
    if s.gen_ui.generation.is_some() {
        return services::generation_view(s, w, h);
    }
    if s.gen_ui.settings() {
        return services::settings_view(s, w, h);
    }
    if s.gen_ui.review.is_some() {
        return services::generation_options_view(s, w, h);
    }
    if s.lab.expanded {
        return lab::view(s, w, h);
    }
    if s.stage3d.is_open() {
        return stage3d::view::draw(s, w, h);
    }
    let root = el().size(w, h).fill(c(tone::BG));
    if s.deck.expanded()
        && let Some(t) = s.deck.active()
    {
        return root.child(movie(s, t, w, h, true).absolute(0., 0.));
    }
    if let Some(editor) = &s.retake {
        return retake::view(s, editor, w, h, insets);
    }
    if let Some(editor) = &s.recut {
        return recut::view(s, editor, w, h, insets);
    }
    if let Some(compare) =
        playback::compare_view(s, w, h, insets, el().size(w, h).fill(c(tone::BG)))
    {
        return compare;
    }
    let content = lab::status(s, w, h, root.child(surface::draw(s, w, h)));
    let content = timeline::overlay(s, w, h, content);
    if s.shell.enabled {
        content
    } else {
        audio::overlay(s, w, h, bridge::menu(s, w, h, content))
    }
}
