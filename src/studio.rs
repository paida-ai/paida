use paida_core::Session;
use paida_ui::controls::ButtonExt;
use paida_ui::{paint::c, tokens as tone};
#[cfg(feature = "verify")]
mod meter;
mod movie;
use movie::movie;
mod bridge;
mod commands;
mod controls;
mod lab;

mod panel;
mod posters;
mod probe;
mod services;
mod shell;
#[cfg(feature = "software-preview")]
mod software;
mod storage;
mod surface;
use crate::canvas::{Board, Kind};
use crate::video::{Clip, Deck, Mode, Target};
use rune::{
    AppSpec, Color, Cursor, Cx, El, ImageCache, Key, KeyEvent, Phase, Player, PlayerState,
    SurfaceFit, TextStyle, Tx, Waker, el,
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
    lab: lab::Lab,
    covered: Option<Instant>,
    probe: Option<probe::Probe>,
    editor: surface::Editor,
    pub deck: Deck,
    player: Option<(Target, Player)>,
    preroll: Option<Instant>,
    waiting_for_draw: bool,
    last_fast_seek: Option<Instant>,
    pictures: ImageCache,
    snapshot: bool,
    waker: Option<Waker>,
    started: Instant,
    last_time: f64,
    last_state: Option<PlayerState>,
    scrub: Option<f64>,
    controls_active: Instant,
    controls_dimmed: bool,
    pointer_on_controls: bool,
    pub compare: Option<(u64, usize)>,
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
    let app = app.on_window_event(|s, event, tx| {
        match event {
            rune::WindowEvent::Key(k)
                if k.physical_key == rune::PhysicalKey::Code(rune::PhysicalKeyCode::Space) =>
            {
                s.lab.space = k.pressed;
            }
            rune::WindowEvent::Focused(false) => {
                s.lab.space = false;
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
        let mut session = Session::preview(board, PathBuf::from(env!("CARGO_MANIFEST_DIR")));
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
            lab: Default::default(),
            covered: None,
            deck: Deck::default(),
            player: None,
            preroll: None,
            waiting_for_draw: false,
            last_fast_seek: None,
            snapshot: std::env::args_os().any(|arg| arg == "--snap"),
            pictures: ImageCache::new(Arc::new(|| {})),
            waker: None,
            started: Instant::now(),
            last_time: 0.,
            last_state: None,
            scrub: None,
            controls_active: Instant::now(),
            controls_dimmed: false,
            pointer_on_controls: false,
            compare: None,
        }
    }

    fn poster(&self, path: &std::path::Path, size: f32) -> rune::Pixels {
        let img = self.pictures.file(self.session.root.join(path), size, 1.);
        // The single-shot render has no event loop in which an async image can wake us.
        if self.snapshot {
            let _ = img.wait();
        }
        img.pixels().clone()
    }
    fn now(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }
    pub fn set_covered(&mut self, hidden: bool) {
        if hidden {
            if self.covered.is_some() {
                return;
            }
            self.covered = Some(Instant::now());
            self.deck.cancel_pending();
            if self.deck.mode() == Mode::Preview {
                self.deck.stop();
                self.reconcile();
            } else if let Some((_, p)) = &self.player {
                p.pause();
            }
        } else if let Some(since) = self.covered.take() {
            if let Some(probe) = &mut self.probe {
                probe.uncovered(since.elapsed());
            }
            if let Some(t) = self.preroll.as_mut() {
                *t += since.elapsed();
            }
            self.reconcile();
        }
    }
    fn reconcile(&mut self) {
        let Some(target) = self.deck.active() else {
            self.preroll = None;
            if let Some((_, p)) = self.player.take() {
                p.pause();
            }
            self.last_state = None;
            return;
        };
        let Some(c) = self
            .session
            .board
            .get(target.node)
            .and_then(|n| n.roll.clip(target.take))
        else {
            self.deck.stop();
            self.player = None;
            return;
        };
        if self.player.as_ref().map(|(t, _)| *t) != Some(target) {
            if let Some((_, p)) = self.player.take() {
                p.pause();
            }
            // A rapid hover on an old take must not open its original file
            // while the matching color-converted preview is being prepared.
            if self.preparing_preview(c) {
                self.preroll = None;
                self.last_state = None;
                return;
            }
            let player = Player::file(crate::media::playback_path(&self.session.root, c));
            self.last_fast_seek = None;
            self.waiting_for_draw = false;
            self.preroll = None;
            if let Some(waker) = self.waker.clone() {
                player.set_waker(waker);
                // On macOS preload() shows a second, ColorSync-converted
                // AVAssetImageGenerator poster. Keep our cover until the
                // actual video output arrives. Other hosts need preroll
                // while a cold software GPU builds its first pipeline.
                if !cfg!(target_os = "macos") {
                    self.preroll = Some(Instant::now());
                    player.preload();
                }
            }
            self.player = Some((target, player));
            self.scrub = None;
            self.last_state = None;
        }
        if let Some((_, p)) = &self.player {
            if self.covered.is_some() {
                p.pause();
                return;
            }
            p.set_muted(self.deck.muted());
            p.set_looping(self.deck.mode() == Mode::Preview);
            match self.deck.mode() {
                Mode::Playing | Mode::Preview if self.preroll.is_none() => p.play(),
                Mode::Playing | Mode::Preview => (),
                _ => {
                    self.preroll = None;
                    p.pause();
                }
            }
        }
    }
    fn play(&mut self, t: Target) {
        self.show_controls(false);
        if self
            .player_for(t)
            .is_some_and(|p| matches!(p.state(), PlayerState::Ended))
        {
            self.deck.ended(t);
        }
        if self.compare.is_none() && !self.deck.expanded() {
            self.session.selected = vec![t.node];
            self.sync_text();
        }
        self.deck.toggle(t);
        self.reconcile();
    }
    fn show_controls(&mut self, near_bottom: bool) {
        self.controls_active = Instant::now();
        self.controls_dimmed = false;
        self.pointer_on_controls = near_bottom;
    }
    fn seek_media(&mut self, t: Target, at: f64, rough: bool) {
        let Some(p) = self.player_for(t) else { return };
        if cfg!(target_os = "windows") && self.waker.is_some() {
            // A software Media Foundation reader can shut its source down
            // during an in-place seek (MF_E_SHUTDOWN). Supply
            // the request before opening a fresh reader on the same take.
            // Only sample pointer moves; always land the release precisely.
            if rough
                && (p.is_seeking()
                    || self
                        .last_fast_seek
                        .is_some_and(|v| v.elapsed() < Duration::from_millis(110)))
            {
                return;
            }
            let Some(clip) = self
                .session
                .board
                .get(t.node)
                .and_then(|n| n.roll.clip(t.take))
            else {
                return;
            };
            let seconds = at.clamp(
                0.,
                (clip.duration - p.frame_duration().unwrap_or(0.04) * 0.5).max(0.),
            );
            p.pause();
            let next = Player::file(crate::media::playback_path(&self.session.root, clip));
            if let Some(w) = self.waker.clone() {
                next.set_waker(w);
            }
            next.set_muted(self.deck.muted());
            if rough {
                next.seek_fast(seconds);
            } else {
                next.seek(seconds);
            }
            self.preroll = None;
            self.last_state = None;
            self.last_fast_seek = rough.then(Instant::now);
            self.player = Some((t, next.clone()));
            next.preload();
        } else if rough {
            p.seek_fast(at);
        } else {
            p.seek(at);
        }
    }
    fn single_step(&mut self, t: Target, delta: i32) {
        self.deck.pause(t);
        self.reconcile();
        if let Some(p) = self.player_for(t) {
            if let Some(at) = crate::video::step_position(p, delta) {
                self.seek_media(t, at, false);
            } else {
                p.step(delta);
            }
        }
    }
    fn retry(&mut self, t: Target) {
        let Some(clip) = self
            .session
            .board
            .get(t.node)
            .and_then(|n| n.roll.clip(t.take))
        else {
            return;
        };
        if !self.session.root.join(&clip.file).is_file() {
            self.session
                .jobs
                .note("仍找不到原片，可还原文件后再试或导入新候选");
            return;
        }
        self.missing.remove(&clip.file);
        let large = self.deck.expanded();
        self.deck.stop();
        self.reconcile();
        self.deck.toggle(t);
        if large {
            self.deck.enlarge(t);
        }
        self.reconcile();
    }
    fn release_outside_view(&mut self) {
        if self.compare.is_some() || self.deck.expanded() {
            return;
        }
        self.deck.cancel_pending();
        let Some(t) = self.deck.active() else { return };
        let [w, h] = self.editor.viewport.get();
        let z = self.session.board.view.zoom;
        let visible = self.session.board.get(t.node).is_some_and(|n| {
            let [x, y] = self.session.board.view.screen(n.pos);
            z >= 0.22 && x < w && y < h && x + n.size[0] * z > 0. && y + n.size[1] * z > 0.
        });
        if !visible {
            self.deck.stop();
            self.over = None;
            self.reconcile();
        }
    }
    pub fn shown_time(&self) -> Option<f64> {
        self.player.as_ref()?.1.presented_time()
    }
    pub fn playback_state(&self) -> Option<PlayerState> {
        self.player.as_ref().map(|(_, p)| p.state())
    }
    fn player_for(&self, t: Target) -> Option<&Player> {
        self.player
            .as_ref()
            .and_then(|(target, p)| (*target == t).then_some(p))
    }
    fn video_element(&self, p: &Player, layer: El) -> El {
        #[cfg(feature = "software-preview")]
        if let Some(buffer) = self.software.as_ref().filter(|v| v.enabled()) {
            if let Some(px) = &buffer.pixels {
                return layer.pixels_fit(px, SurfaceFit::Fit);
            }
            return layer;
        }
        layer.video(p, SurfaceFit::Fit)
    }
    fn software_presentations(&self) -> Option<usize> {
        #[cfg(feature = "software-preview")]
        if let Some(buffer) = &self.software {
            return Some(buffer.rendered);
        }
        None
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
fn poll(s: &mut Studio, clock: f64, tx: &mut Tx) -> bool {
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
    media_change |= s.title_tick(tx);
    media_change |= s.shell.poll(clock, tx);
    media_change |= s.collect_media();
    media_change |= s.copies_tick(tx);
    media_change |= s.services_tick(tx);
    media_change |= s.drain_bridge(tx);
    media_change |= s.picture_tick(tx);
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
    if !s.session.jobs.message.is_empty() && !s.busy() {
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
                        if s.preroll != Some(began) {
                            return;
                        }
                        s.waiting_for_draw = false;
                        if result.is_presented()
                            && let Some((_, p)) = &s.player
                        {
                            s.preroll = None;
                            p.play();
                            s.show_controls(false);
                        }
                        tx.instant();
                    });
                    return true;
                }
            }
        }
        let now = p.time();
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
        let update = s.controls_dimmed != dim
            || s.last_state.as_ref() != Some(&state)
            || (now - s.last_time).abs() > 0.008;
        s.controls_dimmed = dim;
        s.last_state = Some(state);
        s.last_time = now;
        return update || changed || test_change || storage_change;
    }
    changed || test_change || storage_change
}
fn on_key(s: &mut Studio, e: &KeyEvent, tx: &mut Tx) -> bool {
    if s.project_transition_pending() {
        return true;
    }
    if s.gen_ui.visible() {
        if e.key == Key::Escape {
            s.close_service_dialog();
            tx.instant();
            return true;
        }
        return false;
    }
    if s.lab.owns_keys() {
        return s.picture_key(e, tx);
    }
    if s.bridge.menu {
        if e.key == Key::Escape {
            s.bridge.menu = false;
            tx.instant();
        }
        return !matches!(e.key, Key::Tab | Key::Enter);
    }
    if s.shell_key(e, tx) {
        return true;
    }
    if matches!(
        tx.focused(),
        Some("node-prompt" | "library-search" | "project-name" | "project-search")
    ) || s.draft.input.focused
    {
        return false;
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
        if e.is_command('z') {
            if e.mods.shift {
                s.redo()
            } else {
                s.undo()
            }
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
                _ => return player_key(s, e),
            }
            return true;
        }
    }
    player_key(s, e)
}
fn player_key(s: &mut Studio, e: &KeyEvent) -> bool {
    match &e.key {
        Key::Escape if s.deck.expanded() => s.deck.collapse(),
        Key::Escape if s.compare.is_some() => {
            s.compare = None;
            s.deck.stop();
            s.reconcile();
        }
        Key::Text(k) if k == " " => {
            if let Some(t) = s.deck.active() {
                s.play(t)
            } else if let [node] = s.session.selected.as_slice()
                && let Some(c) = s.session.board.get(*node).and_then(|n| n.roll.main())
            {
                s.play(Target {
                    node: *node,
                    take: c.id,
                });
            }
        }
        Key::Text(k) if k == "m" => {
            if let Some(t) = s.deck.active() {
                s.deck.silence(t);
                s.reconcile()
            }
        }
        Key::Left | Key::Right => {
            if let Some(t) = s.deck.active() {
                s.single_step(t, if e.key == Key::Right { 1 } else { -1 })
            }
        }
        _ => return false,
    }
    true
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

fn workspace(s: &Studio, w: f32, h: f32) -> El {
    if s.gen_ui.settings() {
        return services::settings_view(s, w, h);
    }
    if s.gen_ui.review.is_some() {
        return services::confirmation_view(s, w, h);
    }
    if s.lab.expanded {
        return lab::view(s, w, h);
    }
    let mut root = el().size(w, h).fill(c(tone::BG));
    if s.deck.expanded()
        && let Some(t) = s.deck.active()
    {
        return root.child(movie(s, t, w, h, true).absolute(0., 0.));
    }
    if let Some((id, index)) = s.compare
        && let Some(node) = s.session.board.get(id)
        && let Some(main) = node.roll.main()
        && node.roll.len() > 1
    {
        let n = node.roll.len() - 1;
        let other = node
            .roll
            .iter()
            .filter(|c| c.id != main.id)
            .nth(index % n)
            .unwrap();
        let cw = ((w - 100.) * 0.5).min((h - 160.) * 16. / 9.);
        let ch = cw * 9. / 16.;
        let x = (w - 2. * cw - 20.) / 2.;
        let y = (h - ch) / 2.;
        for (slot, clip) in [main, other].into_iter().enumerate() {
            let dx = x + slot as f32 * (cw + 20.);
            let target = Target {
                node: id,
                take: clip.id,
            };
            root = root
                .child(movie(s, target, cw, ch, false).absolute(dx, y))
                .child(
                    label(
                        if slot == 0 {
                            "当前主视频".to_string()
                        } else {
                            format!("候选  {} / {}", index % n + 1, n)
                        },
                        16.,
                        tone::INK,
                    )
                    .absolute(dx, y - 38.),
                );
        }
        let chosen = other.id;
        return root
            .child(
                button("close-history", "返回画布", 100., |s| {
                    s.compare = None;
                    s.deck.stop();
                    s.reconcile();
                })
                .absolute(x, y + ch + 22.),
            )
            .child(
                button("prev-take", "上一版", 84., move |s| {
                    s.compare = Some((id, (index + n - 1) % n));
                    s.deck.stop();
                    s.reconcile();
                })
                .absolute(w / 2. - 88., y + ch + 22.),
            )
            .child(
                button("next-take", "下一版", 84., move |s| {
                    s.compare = Some((id, (index + 1) % n));
                    s.deck.stop();
                    s.reconcile();
                })
                .absolute(w / 2. + 4., y + ch + 22.),
            )
            .child(
                button(
                    format!("choose-{id}-{chosen}"),
                    "设为主视频",
                    118.,
                    move |s| {
                        s.choose(id, chosen);
                    },
                )
                .fill(c(tone::ACCENT_SOFT))
                .absolute(w - x - 118., y + ch + 22.),
            );
    }
    let content = lab::status(s, w, h, root.child(surface::draw(s, w, h)));
    if s.shell.enabled {
        content
    } else {
        bridge::menu(s, w, h, content)
    }
}
