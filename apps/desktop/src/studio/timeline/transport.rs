//! A single active edit owns its decoder and bounded parallel sound lanes.
//! Each play/seek resolves the chosen takes, never an arbitrary source path.
use super::*;
use crate::canvas::TimelineItem;
use rune::{Player, PlayerState, SurfaceFit};
use std::{
    path::Path,
    time::{Duration, Instant},
};

struct Stream {
    cue: TimelineItem,
    player: Player,
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.player.pause();
    }
}

pub(super) struct Playback {
    pub running: bool,
    video: Option<Stream>,
    audio: Vec<Stream>,
    last_sync: Instant,
    #[cfg(feature = "software-preview")]
    software: Option<crate::studio::software::Raster>,
}

fn local_file(root: &Path, path: &Path) -> Option<PathBuf> {
    let relative = path.strip_prefix(root).ok()?;
    let mut file = root.to_owned();
    for part in relative.components() {
        if !matches!(part, std::path::Component::Normal(_)) {
            return None;
        }
        file.push(part);
        if file.symlink_metadata().ok()?.is_symlink() {
            return None;
        }
    }
    file.is_file().then_some(file)
}

fn open(s: &Studio, cue: TimelineItem) -> Result<Stream, &'static str> {
    let node = s.board.project_node(cue.node_id).ok_or("素材节点已移除")?;
    let player = match node.kind {
        Kind::Video => {
            let clip = node
                .roll
                .main()
                .filter(|v| Some(v.id) == cue.media_id)
                .ok_or("请重新选择视频候选")?;
            let path = local_file(&s.root, &crate::media::playback_path(&s.root, clip))
                .ok_or("视频文件不可用，请检查项目素材")?;
            Player::file(path)
        }
        Kind::Audio => {
            let sound = node
                .audio
                .as_ref()
                .filter(|a| {
                    Some(a.id) == cue.media_id && paida_core::audio::is_safe_audio_path(&a.file)
                })
                .ok_or("声音素材不可用")?;
            let path = local_file(&s.root, &s.root.join(&sound.file))
                .ok_or("音频文件不可用，请检查项目素材")?;
            Player::audio(path)
        }
        _ => return Err("此素材无法加入剪辑预览"),
    };
    if let Some(wake) = s.waker.clone() {
        player.set_waker(wake);
    }
    player.set_looping(false);
    player.preload();
    Ok(Stream { cue, player })
}

impl Playback {
    fn new(s: &Studio) -> Result<Self, &'static str> {
        let audio = s
            .timeline
            .snapshot
            .audio
            .iter()
            .filter(|v| v.duration > 0.)
            .map(|v| open(s, *v))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            running: false,
            video: None,
            audio,
            last_sync: Instant::now(),
            #[cfg(feature = "software-preview")]
            software: s
                .waker
                .clone()
                .and_then(crate::studio::software::Raster::create),
        })
    }

    pub(super) fn video_layer(&self, w: f32, h: f32) -> Option<El> {
        let player = &self.video.as_ref()?.player;
        let layer = box_at(0., 0., w, h).key("timeline-live-picture");
        #[cfg(feature = "software-preview")]
        if let Some(buffer) = &self.software
            && buffer.slot.enabled()
        {
            return Some(if let Some(px) = buffer.slot.pixels.as_ref() {
                layer.pixels_fit(px, SurfaceFit::Fit)
            } else {
                layer
            });
        }
        Some(layer.video(player, SurfaceFit::Fit))
    }

    fn set_volume(&self, s: &State) {
        if let Some(stream) = &self.video {
            stream.player.set_muted(s.silent);
        }
        for stream in &self.audio {
            stream
                .player
                .set_muted(s.silent || s.muted.contains(&stream.cue.node_id));
        }
    }
    fn pause(&mut self) {
        self.running = false;
        for stream in self.video.iter().chain(&self.audio) {
            stream.player.pause();
        }
    }
    fn position(
        &mut self,
        s: &Studio,
        at: f64,
        run: bool,
        rough: bool,
    ) -> Result<(), &'static str> {
        self.pause();
        let target = s.timeline.snapshot.at(at);
        if self.video.as_ref().map(|v| v.cue) != target {
            self.video = target.map(|cue| open(s, cue)).transpose()?;
        }
        self.set_volume(&s.timeline);
        if let Some(v) = &self.video {
            let local = (at - v.cue.start).clamp(0., v.cue.duration);
            if rough {
                if !v.player.is_seeking() {
                    v.player.seek_fast(local);
                }
            } else {
                v.player.seek(local);
            }
            if run {
                v.player.play();
            }
        }
        if !rough {
            for lane in &self.audio {
                if at < lane.cue.end() {
                    lane.player.seek(at);
                    if run {
                        lane.player.play();
                    }
                }
            }
        }
        self.running = run;
        self.last_sync = Instant::now();
        Ok(())
    }
    fn sync_lanes(&mut self, at: f64) {
        if self.last_sync.elapsed() < Duration::from_millis(450) {
            return;
        }
        self.last_sync = Instant::now();
        for lane in &self.audio {
            if at >= lane.cue.end() {
                lane.player.pause();
                continue;
            }
            if !lane.player.is_seeking() && (lane.player.time() - at).abs() > 0.18 {
                lane.player.seek(at);
                lane.player.play();
            }
        }
    }
}

impl State {
    pub(super) fn apply_volume(&self) {
        if let Some(p) = &self.playback {
            p.set_volume(self);
        }
    }
    pub(super) fn running(&self, id: Id) -> bool {
        self.owner == Some(id) && self.playback.as_ref().is_some_and(|v| v.running)
    }
}

/// Dragging is a paused inspection gesture. Only a separate play command
/// resumes transport. Fast seeks are replaced by one exact seek on release.
pub(super) fn seek(s: &mut Studio, id: Id, position: f64, run: bool, rough: bool) {
    if !position.is_finite() || !bind(s, id) {
        return;
    }
    let duration = s.timeline.snapshot.duration;
    if duration <= 0. {
        return;
    }
    let cursor = position.clamp(0., duration);
    s.timeline.cursor = cursor;
    if !rough {
        s.timeline.reveal();
    }
    s.stop_audio_playback();
    s.deck.stop();
    s.reconcile();
    let result = s
        .timeline
        .playback
        .take()
        .map_or_else(|| Playback::new(s), Ok)
        .and_then(|mut playback| {
            playback.position(s, cursor, run && cursor < duration, rough)?;
            Ok(playback)
        });
    match result {
        Ok(playback) => s.timeline.playback = Some(playback),
        Err(reason) => {
            if !rough {
                s.session.jobs.note(reason);
            }
        }
    }
}

pub(super) fn toggle(s: &mut Studio, id: Id) {
    if s.timeline.running(id)
        && let Some(p) = &mut s.timeline.playback
    {
        p.pause();
    } else {
        let cursor = if s.timeline.cursor >= s.timeline.snapshot.duration {
            0.
        } else {
            s.timeline.cursor
        };
        seek(s, id, cursor, true, false);
    }
}

fn available(s: &Studio, id: Id) -> bool {
    s.root == s.timeline.project
        && (s.timeline.screen.open || s.session.selected.as_slice() == [id])
        && s.shell.work.stage.on_canvas()
        && !s.shell.home_visible
        && !s.shell.preferences
        && !s.gen_ui.visible()
        && s.gen_ui.page().is_none()
        && s.recut.is_none()
        && s.compare.is_none()
        && !s.stage3d.is_open()
        && !s.lab.expanded
        && !s.project_transition_pending()
}

pub(in crate::studio) fn tick(s: &mut Studio, tx: &mut Tx) -> bool {
    let Some(id) = s.timeline.owner else {
        return false;
    };
    if !available(s, id) || s.board.get(id).is_none_or(|n| n.kind != Kind::Timeline) {
        if s.timeline.screen.open {
            full::leave(s, tx);
        }
        s.timeline = State::default();
        return true;
    }
    // Occlusion (including a native open/save sheet) suspends playback,
    // but must not discard a draft annotation or close the editor.
    if s.covered.is_some() {
        return s.timeline.playback.take().is_some();
    }
    if let Some(info) = s.board.timeline(id)
        && s.timeline.snapshot != info
    {
        s.timeline.updated(info);
        return true;
    }
    let Some(play) = s.timeline.playback.as_mut() else {
        return false;
    };
    if s.deck.active().is_some() || s.audio.engine.active_target().is_some() {
        s.timeline.playback = None;
        return true;
    }
    #[cfg(not(feature = "software-preview"))]
    let changed = false;
    #[cfg(feature = "software-preview")]
    let changed = play
        .software
        .as_mut()
        .is_some_and(|software| software.update(play.video.as_ref().map(|v| &v.player), tx));
    if play
        .video
        .iter()
        .chain(&play.audio)
        .any(|v| matches!(v.player.state(), PlayerState::Failed(_)))
    {
        s.timeline.playback = None;
        s.session
            .jobs
            .note("剪辑预览未能解码，请检查关联的项目素材");
        return true;
    }
    if !play.running {
        if play.video.as_ref().is_some_and(|v| v.player.is_seeking()) {
            tx.wake_after(Duration::from_millis(32));
            return true;
        }
        return changed;
    }
    // A real decoder is the clock, so a cold start or buffering cannot
    // advance the playhead ahead of the image.
    let primary = play.video.as_ref().or_else(|| {
        play.audio
            .iter()
            .max_by(|l, r| l.cue.duration.total_cmp(&r.cue.duration))
    });
    let Some(source) = primary else {
        play.pause();
        return true;
    };
    let ended = matches!(source.player.state(), PlayerState::Ended);
    let at = if ended {
        source.cue.end()
    } else {
        (source.cue.start + source.player.time()).clamp(source.cue.start, source.cue.end())
    };
    let duration = s.timeline.snapshot.duration;
    if at >= duration || ended && source.cue.end() >= duration {
        play.pause();
        s.timeline.cursor = duration;
    } else if ended || (play.video.is_some() && at >= source.cue.end()) {
        // Target the next half-open interval without a second press.
        let next = source.cue.end();
        seek(s, id, next, true, false);
    } else if at.is_finite() && !source.player.is_seeking() {
        play.sync_lanes(at);
        s.timeline.cursor = at;
    }
    s.timeline.reveal();
    tx.wake_after(Duration::from_millis(30));
    true
}
