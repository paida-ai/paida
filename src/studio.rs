use crate::canvas::{Board, Kind};
use crate::video::{Clip, Deck, Mode, Target};
use rune::{
    AppSpec, Color, Cursor, Cx, El, ImageCache, Key, KeyEvent, Phase, Player, PlayerState,
    SurfaceFit, TextStyle, Tx, Waker, el, text,
};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

pub struct Studio {
    pub board: Board,
    pub deck: Deck,
    pub root: PathBuf,
    player: Option<(Target, Player)>,
    pictures: ImageCache,
    waker: Option<Waker>,
    started: Instant,
    last_time: f64,
    last_state: Option<PlayerState>,
    scrub: Option<f64>,
    pub compare: Option<(u64, usize)>,
}
pub fn launch() {
    rune::run(AppSpec {
        min_size: Some((840., 560.)),
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("拍嗒 · Paida", (1360., 850.), Studio::demo, view)
    });
}
impl Studio {
    pub fn demo() -> Self {
        let mut board = Board::default();
        let actress = board.add(Kind::Image, [100., 122.], "角色  ·  林岚");
        let environment = board.add(Kind::Image, [100., 430.], "场景  ·  雨夜");
        board.nodes.get_mut(&actress).unwrap().image = Some("samples/portrait.jpg".into());
        board.nodes.get_mut(&environment).unwrap().image = Some("samples/rain.jpg".into());
        let video = board.add(Kind::Video, [503., 194.], "视频 03  ·  窗边");
        let mut node = board.get(video).unwrap().clone();
        node.size = [576., 324.];
        node.prompt = "林岚望向窗外，夜色与霓虹掠过玻璃。".into();
        board.put(node);
        board.receive(
            video,
            Clip::new(1, "samples/rain.mp4".into(), [512, 288], 3.),
        );
        board.receive(
            video,
            Clip::new(2, "samples/sync.mp4".into(), [384, 216], 3.),
        );
        board.connect(actress, video);
        board.connect(environment, video);
        Self {
            board,
            deck: Deck::default(),
            root: PathBuf::from(env!("CARGO_MANIFEST_DIR")),
            player: None,
            pictures: ImageCache::new(Arc::new(|| {})),
            waker: None,
            started: Instant::now(),
            last_time: 0.,
            last_state: None,
            scrub: None,
            compare: None,
        }
    }

    fn now(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }
    fn reconcile(&mut self) {
        let Some(target) = self.deck.active() else {
            if let Some((_, p)) = self.player.take() {
                p.pause();
            }
            self.last_state = None;
            return;
        };
        let Some(c) = self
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
            let player = Player::file(self.root.join(&c.file));
            if let Some(waker) = self.waker.clone() {
                player.set_waker(waker);
            }
            self.player = Some((target, player));
            self.scrub = None;
            self.last_state = None;
        }
        if let Some((_, p)) = &self.player {
            p.set_muted(self.deck.muted());
            p.set_looping(self.deck.mode() == Mode::Preview);
            match self.deck.mode() {
                Mode::Playing | Mode::Preview => p.play(),
                _ => p.pause(),
            }
        }
    }
    fn play(&mut self, t: Target) {
        self.deck.toggle(t);
        self.reconcile();
    }
    fn player_for(&self, t: Target) -> Option<&Player> {
        self.player
            .as_ref()
            .and_then(|(target, p)| (*target == t).then_some(p))
    }
}

fn setup(s: &mut Studio, w: Waker) {
    s.pictures = ImageCache::new(w.clone());
    s.waker = Some(w.clone());
    if let Some((_, p)) = &s.player {
        p.set_waker(w);
    }
}
fn poll(s: &mut Studio, _dt: f64, tx: &mut Tx) -> bool {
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
        let now = p.time();
        if matches!(state, PlayerState::Ended) {
            s.deck.ended(*target);
        }
        if p.is_playing() || p.is_seeking() || matches!(state, PlayerState::Loading) {
            tx.wake_after(Duration::from_millis(33));
        }
        let update = s.last_state.as_ref() != Some(&state) || (now - s.last_time).abs() > 0.008;
        s.last_state = Some(state);
        s.last_time = now;
        return update || changed;
    }
    changed
}
fn on_key(s: &mut Studio, e: &KeyEvent, _: &mut Tx) -> bool {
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
            }
        }
        Key::Text(k) if k == "m" => {
            if let Some(t) = s.deck.active() {
                s.deck.silence(t);
                s.reconcile()
            }
        }
        Key::Left | Key::Right => {
            if let Some((t, p)) = &s.player {
                p.pause();
                s.deck.pause(*t);
                p.step(if e.key == Key::Right { 1 } else { -1 })
            }
        }
        _ => return false,
    }
    true
}

fn c(color: u32) -> Color {
    Color::srgb(color)
}
fn label(value: impl Into<String>, size: f32, color: u32) -> El {
    text(value.into())
        .font(TextStyle::new(size, 500.))
        .color(c(color))
}
fn button(key: impl Into<String>, name: &str, w: f32, act: impl Fn(&mut Studio) + 'static) -> El {
    el().key(key.into())
        .size(w, 32.)
        .center()
        .role("button")
        .label(name.to_owned())
        .cursor(Cursor::Pointer)
        .fill(Color::srgba(0x101316b8))
        .hover(c(0x35383f))
        .radius(16.)
        .child(label(name, 13., 0xffffff))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            tx.instant();
            act(s)
        })
}
fn timecode(t: f64) -> String {
    let t = t.floor() as u32;
    format!("{:02}:{:02}", t / 60, t % 60)
}
fn movie(s: &Studio, t: Target, w: f32, h: f32, large: bool) -> El {
    let node = s.board.get(t.node).unwrap();
    let clip = node.roll.clip(t.take).unwrap();
    let side_by_side = !large && s.compare.is_some();
    let name = if side_by_side {
        format!("{}-{}", t.node, t.take)
    } else {
        t.node.to_string()
    };
    let player = s.player_for(t);
    let mut card = el()
        .key(format!("movie-{}-{}", t.node, t.take))
        .size(w, h)
        .fill(c(0x151719))
        .clip_rounded(13.)
        .radius(13.);
    let mut picture = el()
        .key(format!("play-{name}"))
        .role("button")
        .label("播放或暂停")
        .size(w, h)
        .cursor(Cursor::Pointer)
        .absolute(0., 0.)
        .on_press(move |s: &mut Studio| s.play(t));
    picture = if let Some(p) = player {
        picture.video(p, SurfaceFit::Fit)
    } else {
        let poster = s
            .pictures
            .file(s.root.join(clip.file.with_extension("jpg")), w, 1.);
        picture.pixels_fit(poster.pixels(), SurfaceFit::Fit)
    };
    card = card.child(picture);
    if !large {
        card = card.on_hover_change(move |s: &mut Studio, inside, tx| {
            if inside {
                s.deck.hover(t, s.now());
                tx.wake_after(Duration::from_millis(170));
            } else {
                let prev = s.deck.active();
                s.deck.leave(t);
                if prev != s.deck.active() {
                    s.reconcile();
                }
            }
        });
    }
    if w < 160. {
        return card;
    }
    let duration = player
        .and_then(|p| p.duration())
        .unwrap_or(clip.duration)
        .max(0.001);
    let sec = player
        .map(|p| s.scrub.unwrap_or_else(|| p.time()))
        .unwrap_or(0.);
    let play_mark = if player.is_some_and(|p| p.is_playing()) {
        "Ⅱ"
    } else {
        "▶"
    };
    if !large && !side_by_side && node.roll.len() > 1 {
        card = card.child(
            button(
                format!("open-history-{}", t.node),
                &format!("{}  ﹀", node.roll.len()),
                54.,
                move |s| {
                    s.compare = Some((t.node, 0));
                    s.deck.stop();
                    s.reconcile();
                },
            )
            .absolute(w - 66., 12.),
        );
    }
    card = card
        .child(
            button(
                format!("toggle-{name}"),
                &format!("{play_mark}   {} / {}", timecode(sec), timecode(duration)),
                134.,
                move |s| s.play(t),
            )
            .absolute(12., h - 48.),
        )
        .child(
            button(
                format!("mute-{name}"),
                if s.deck.muted() { "静" } else { "声" },
                32.,
                move |s| {
                    s.deck.silence(t);
                    s.reconcile();
                },
            )
            .absolute(w - 88., h - 48.),
        )
        .child(
            button(
                if large {
                    "collapse".into()
                } else {
                    format!("expand-{name}")
                },
                if large { "返回" } else { "放大" },
                48.,
                move |s| {
                    if large {
                        s.deck.collapse();
                    } else {
                        s.deck.enlarge(t);
                        s.reconcile();
                    }
                },
            )
            .absolute(w - 54., h - 48.),
        );
    card.child(
        el().key(format!("scrub-{name}"))
            .size(w, 13.)
            .absolute(0., h - 13.)
            .cursor(Cursor::Pointer)
            .child(
                el().size(w, 3.)
                    .absolute(0., 9.)
                    .fill(Color::srgba(0xffffff44)),
            )
            .child(
                el().size(w * (sec / duration).clamp(0., 1.) as f32, 3.)
                    .absolute(0., 9.)
                    .fill(Color::WHITE),
            )
            .on_drag(move |s: &mut Studio, d, _| {
                if matches!(d.phase, Phase::Down) {
                    if s.deck.active() != Some(t) {
                        s.deck.pause(t);
                        s.reconcile();
                    }
                    d.data = s.player_for(t).map_or(0., |p| p.time() as f32);
                }
                let pos = (d.x / w).clamp(0., 1.) as f64 * duration;
                if matches!(d.phase, Phase::Up) {
                    s.scrub = None;
                    if let Some(p) = s.player_for(t) {
                        p.seek(if d.cancelled() { d.data as f64 } else { pos });
                    }
                } else {
                    s.scrub = Some(pos);
                    if let Some(p) = s.player_for(t) {
                        p.seek_fast(pos);
                    }
                }
            }),
    )
}
pub fn view(s: &Studio, cx: &mut Cx<Studio>) -> El {
    let (w, h) = cx.window_size();
    let mut root = el().size(w, h).fill(c(0x101114));
    if s.deck.expanded()
        && let Some(t) = s.deck.active()
    {
        return root.child(movie(s, t, w, h, true).absolute(0., 0.));
    }
    if let Some((id, index)) = s.compare
        && let Some(node) = s.board.get(id)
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
                        0xeeeef2,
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
                        s.board.nodes.get_mut(&id).unwrap().roll.choose(chosen);
                        s.deck.stop();
                        s.reconcile();
                        s.compare = None;
                    },
                )
                .fill(c(0x25785f))
                .absolute(w - x - 118., y + ch + 22.),
            );
    }
    let eye = s.board.view;
    for id in s.board.visible([w, h]) {
        let n = s.board.get(id).unwrap();
        let [x, y] = eye.screen(n.pos);
        let (nw, nh) = (n.size[0] * eye.zoom, n.size[1] * eye.zoom);
        let body = if let Some(clip) = n.roll.main() {
            movie(
                s,
                Target {
                    node: id,
                    take: clip.id,
                },
                nw,
                nh,
                false,
            )
        } else if let Some(path) = &n.image {
            el().size(nw, nh).radius(10.).clip_rounded(10.).pixels_fit(
                s.pictures.file(s.root.join(path), nw, 1.).pixels(),
                SurfaceFit::Fill,
            )
        } else {
            el().size(nw, nh).fill(c(0x1e2023)).radius(11.)
        };
        root = root
            .child(label(&n.title, 13., 0xbac1c8).absolute(x, y - 26.))
            .child(body.absolute(x, y));
    }
    root
}
