//! Video playback lifecycle, transport controls and side-by-side take comparison.
use super::*;

impl Studio {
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
    pub(super) fn reconcile(&mut self) {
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
    pub(super) fn play(&mut self, t: Target) {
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
    pub(super) fn show_controls(&mut self, near_bottom: bool) {
        self.controls_active = Instant::now();
        self.controls_dimmed = false;
        self.pointer_on_controls = near_bottom;
    }
    pub(super) fn seek_media(&mut self, t: Target, at: f64, rough: bool) {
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
    pub(super) fn single_step(&mut self, t: Target, delta: i32) {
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
    pub(super) fn retry(&mut self, t: Target) {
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
    pub(super) fn release_outside_view(&mut self) {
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
    pub(super) fn player_for(&self, t: Target) -> Option<&Player> {
        self.player
            .as_ref()
            .and_then(|(target, p)| (*target == t).then_some(p))
    }
    pub(super) fn video_element(&self, p: &Player, layer: El) -> El {
        #[cfg(feature = "software-preview")]
        if let Some(buffer) = self.software.as_ref().filter(|v| v.enabled()) {
            if let Some(px) = &buffer.pixels {
                return layer.pixels_fit(px, SurfaceFit::Fit);
            }
            return layer;
        }
        layer.video(p, SurfaceFit::Fit)
    }
    pub(super) fn software_presentations(&self) -> Option<usize> {
        #[cfg(feature = "software-preview")]
        if let Some(buffer) = &self.software {
            return Some(buffer.rendered);
        }
        None
    }
}

pub(super) fn player_key(s: &mut Studio, e: &KeyEvent) -> bool {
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

pub(super) fn compare_view(s: &Studio, w: f32, h: f32, mut root: El) -> Option<El> {
    let (id, index) = s.compare?;
    let node = s.session.board.get(id)?;
    let main = node.roll.main()?;
    if node.roll.len() <= 1 {
        return None;
    }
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
    Some(
        root.child(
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
        ),
    )
}
