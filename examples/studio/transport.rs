//! Native video is always placed above the SDR still for that very take.
use super::*;
use rune::{Player, PlayerState, Waker};
use std::path::PathBuf;
use std::time::{Duration, Instant};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Source {
    Node(usize),
    Screen,
    Preview,
}
#[derive(Default)]
pub struct PlayerView {
    pub awake: Option<Waker>,
    pub pending: Option<(Instant, usize)>,
    pub media: Option<Player>,
    pub place: Option<Source>,
    pub art: usize,
    pub hover: bool,
    pub running: bool,
    pub audible: bool,
    pub offset: f64,
    pub len: f64,
    pub tick: Option<Instant>,
    pub hovered: Option<usize>,
}
fn video_path(pic: usize) -> PathBuf {
    let name = match pic {
        18 => "window.preview.mp4",
        19 => "turn.preview.mp4",
        _ => "rain.mp4",
    };
    // Prefer the self-contained review bundle. Cargo runs directly against the checked in fixtures.
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for path in [dir.join("../Resources/samples"), dir.join("samples")] {
            if path.join(name).is_file() {
                return path.join(name);
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../samples")
        .join(name)
}
impl PlayerView {
    pub fn release(&mut self) {
        if let Some(p) = self.media.take() {
            p.pause()
        }
        self.running = false;
        self.tick = None;
        self.hover = false;
        self.place = None;
        self.pending = None;
        self.hovered = None;
    }
    pub fn pause(&mut self) {
        self.running = false;
        if let Some(p) = &self.media {
            p.pause()
        }
    }
    pub fn silence(&mut self) {
        self.hover = false;
        self.audible = !self.audible;
        if let Some(p) = &self.media {
            p.set_muted(!self.audible)
        }
    }
}
impl Desk {
    pub fn stop_media(&mut self) {
        self.tv.release();
    }
    pub fn toggle_node(&mut self, i: usize) {
        self.tv.pending = None;
        if self.tv.hover && self.tv.place == Some(Source::Node(i)) {
            self.tv.hover = false;
            if let Some(p) = &self.tv.media {
                p.set_looping(false);
            }
            return;
        }
        let Some(item) = self.board().nodes.get(i) else {
            return;
        };
        let art = item.art;
        if !TAKES.contains(&art) {
            return;
        }
        self.open_player(Source::Node(i), art, 0., duration(art), false);
    }
    pub fn toggle_screen(&mut self) {
        if self.sequence().shots.is_empty() {
            return;
        }
        let shot = self.shot();
        let showing = self.stage() == Stage::Shot && shot.preview != shot.chosen;
        let art = if showing {
            shot.sample()
        } else {
            shot.picture()
        };
        let (offset, len) = if showing {
            (0., duration(art))
        } else {
            (shot.start, shot.length())
        };
        let muted = !shot.sound;
        self.open_player(Source::Screen, art, offset, len, false);
        if muted && let Some(p) = &self.tv.media {
            p.set_muted(true)
        }
    }
    pub fn open_player(&mut self, place: Source, art: usize, start: f64, len: f64, hover: bool) {
        let same = self.tv.place == Some(place) && self.tv.art == art;
        if same && self.tv.running {
            self.tv.pause();
            self.tv.hover = false;
            return;
        }
        if !same {
            self.stop_media();
            if matches!(place, Source::Node(_) | Source::Preview) {
                self.active().cursor = 0.
            }
            self.tv.place = Some(place);
            self.tv.art = art;
            if TAKES.contains(&art) {
                let path = video_path(art);
                if !path.is_file() {
                    self.alert("未找到本机样片");
                    self.stop_media();
                    return;
                }
                let p = Player::file(path);
                if let Some(w) = &self.tv.awake {
                    p.set_waker(w.clone())
                }
                self.tv.media = Some(p);
            }
        }
        let mut at = self.state().cursor;
        if at + 0.01 >= len {
            at = 0.;
            self.active().cursor = 0.;
        }
        self.tv.offset = start;
        self.tv.len = len;
        self.tv.hover = hover;
        self.tv.tick = Some(Instant::now());
        self.tv.running = true;
        if let Some(p) = &self.tv.media {
            p.set_muted(hover || !self.tv.audible);
            p.set_looping(hover);
            if start + at > 0.01 || same {
                p.seek(start + at);
            }
            p.play();
        }
    }
    pub fn seek_to(&mut self, ratio: f64) {
        let t = ratio.clamp(0., 1.) * self.tv.len;
        self.active().cursor = t;
        self.tv.hover = false;
        if let Some(p) = &self.tv.media {
            p.set_looping(false);
            p.seek((self.tv.offset + t).min(self.tv.offset + self.tv.len - 0.02))
        }
    }
    pub fn node_hover(&mut self, i: usize, over: bool, tx: &mut Tx) {
        if over {
            self.tv.hovered = Some(i);
            if self.settings[1] && self.tv.place.is_none() && self.dialog == Dialog::None {
                self.tv.pending = Some((Instant::now(), i));
                tx.wake_after(Duration::from_millis(260));
            }
        } else if self.tv.hovered == Some(i) {
            self.tv.pending = None;
            self.tv.hovered = None;
            if self.tv.hover && self.tv.place == Some(Source::Node(i)) {
                self.stop_media()
            }
        }
        tx.instant();
    }
    pub fn tick_video(&mut self, tx: &mut Tx) -> bool {
        if let Some((since, index)) = self.tv.pending {
            if self.dialog != Dialog::None || self.tv.hovered != Some(index) {
                self.tv.pending = None;
            } else if since.elapsed() >= Duration::from_millis(245) {
                self.tv.pending = None;
                if let Some(n) = self.board().nodes.get(index)
                    && TAKES.contains(&n.art)
                {
                    self.open_player(Source::Node(index), n.art, 0., duration(n.art), true);
                    self.tv.hovered = Some(index);
                }
                return true;
            } else {
                tx.wake_after(Duration::from_millis(40));
            }
        }
        if !self.tv.running {
            return false;
        }
        if !matches!(
            self.dialog,
            Dialog::None | Dialog::Zoom | Dialog::Compare | Dialog::Asset(_)
        ) {
            self.tv.pause();
            return true;
        }
        let now = Instant::now();
        let delta = self.tv.tick.map_or(0., |t| (now - t).as_secs_f64());
        self.tv.tick = Some(now);
        let at = if let Some(p) = &self.tv.media {
            match p.state() {
                PlayerState::Failed(_) => {
                    self.stop_media();
                    self.alert("这份样片暂时无法播放，保留封面");
                    return true;
                }
                PlayerState::Ended => self.tv.len,
                _ => p.time() - self.tv.offset,
            }
        } else {
            self.state().cursor + delta
        };
        self.active().cursor = at.clamp(0., self.tv.len);
        if !self.tv.hover && at >= self.tv.len - 0.004 {
            if self.tv.place == Some(Source::Screen)
                && self.stage() == Stage::Cut
                && self.sequence().active + 1 < self.sequence().shots.len()
            {
                self.stop_media();
                self.seq().active += 1;
                self.active().cursor = 0.;
                self.toggle_screen();
            } else {
                self.tv.pause()
            }
        }
        if self.tv.running {
            tx.wake_after(Duration::from_millis(18));
        }
        tx.instant();
        true
    }
}
pub fn screen(s: &Desk, place: Source, art: usize, w: f32, h: f32, r: f32) -> El {
    let mut picture = el()
        .size(w, h)
        .radius(r)
        .clip_rounded(r)
        .fill(c(INPUT))
        .child(s.img(art, 0., 0., w, h, r));
    if s.tv.place == Some(place)
        && art == s.tv.art
        && let Some(p) = &s.tv.media
    {
        picture = picture.child(
            box_at(0., 0., w, h)
                .key(format!("native-video-{place:?}-{art}"))
                .video(p, SurfaceFit::Fit),
        );
    }
    picture
}
pub fn code(t: f64) -> String {
    let f = (t.max(0.) * 24.).round() as usize;
    format!("{:02}:{:02}:{:02}", f / 1440, (f / 24) % 60, f % 24)
}
pub fn poll(s: &mut Desk, clock: f64, tx: &mut Tx) -> bool {
    if !s.chrome_ready {
        s.chrome_ready = true;
        if s.appearance != Appearance::System {
            tx.set_color_scheme(appearance::native(s.appearance));
        }
    }
    let mut dirty = s.tick_video(tx);
    dirty |= motion::Motion::poll(s, clock, tx);
    if s.intro > 0.
        && s.intro < 1.32
        && s.is_canvas()
        && s.board().is_empty()
        && s.dialog == Dialog::None
    {
        s.intro = s.cue.elapsed(clock) + 0.01;
        tx.wake_after(Duration::from_millis(16));
        dirty = true;
    } else {
        s.intro = 0.;
    }
    if let Some((born, _)) = &mut s.toast {
        if born.elapsed(clock) > 3. {
            s.toast = None;
            dirty = true
        } else {
            tx.wake_after(Duration::from_millis(180));
        }
    }
    if s.jobs.iter().any(|job| !job.finished) {
        dirty |= s.tick_jobs(clock);
        tx.wake_after(Duration::from_millis(100));
    }
    dirty
}
