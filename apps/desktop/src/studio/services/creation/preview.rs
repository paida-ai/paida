//! Standalone previews have their own short-lived decoder. No canvas node
//! or imported asset is needed to inspect a locally staged video.
use super::{CreateMode, CreationState, HistoryEntry, Studio};
use paida_ui::{controls, glyph::icon, paint::*, tokens::*};
use rune::{Cursor, El, Phase, Player, PlayerState, SurfaceFit, Tx, el};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Clone)]
pub(in crate::studio) struct VideoSource {
    pub path: PathBuf,
    pub duration: f64,
}

pub(super) fn inspect(temp: &Path, file: &Path, id: u64) -> (Option<PathBuf>, Option<VideoSource>) {
    let Some(rel) = file.strip_prefix(temp).ok().map(Path::to_path_buf) else {
        return (None, None);
    };
    let Ok(clip) = crate::media::inspect_video(temp, rel, id) else {
        return (None, None);
    };
    let poster = temp.join(clip.poster());
    let playback = VideoSource {
        path: crate::media::playback_path(temp, &clip),
        duration: clip.duration,
    };
    (poster.is_file().then_some(poster), Some(playback))
}

pub(super) struct Preview {
    id: u64,
    player: Player,
    running: bool,
    #[cfg(feature = "software-preview")]
    software: Option<crate::studio::software::Raster>,
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.player.pause();
    }
}

impl CreationState {
    pub(in crate::studio::services) fn stop_preview(&mut self) {
        self.preview = None;
    }

    fn seek_preview(&mut self, id: u64, seconds: f64, fast: bool) {
        if let Some(view) = self.preview.as_mut().filter(|p| p.id == id) {
            view.running = false;
            view.player.pause();
            if fast {
                if !view.player.is_seeking() {
                    view.player.seek_fast(seconds);
                }
            } else {
                view.player.seek(seconds);
            }
        }
    }
}

impl Studio {
    fn play_creation(&mut self, id: u64) {
        if self.gen_ui.page() != Some(CreateMode::Video)
            || self.gen_ui.creation.selected_history != Some(id)
        {
            return;
        }
        self.stop_audio_playback();
        let cs = &mut self.gen_ui.creation;
        if let Some(view) = cs.preview.as_mut().filter(|v| v.id == id) {
            if view.running {
                view.player.pause();
            } else {
                view.player.play();
            }
            view.running = !view.running;
            return;
        }
        let Some(asset) = cs
            .history
            .iter()
            .find(|e| e.id == id)
            .and_then(|e| e.playback.as_ref())
            .filter(|asset| asset.path.is_file())
        else {
            cs.error = Some("本地视频不可用，请检查暂存素材".into());
            return;
        };
        let player = Player::file(asset.path.clone());
        if let Some(wake) = self.waker.clone() {
            player.set_waker(wake);
        }
        player.set_muted(cs.preview_muted);
        player.play();
        cs.preview = Some(Preview {
            id,
            player,
            running: true,
            #[cfg(feature = "software-preview")]
            software: self
                .waker
                .clone()
                .and_then(crate::studio::software::Raster::create),
        });
    }

    pub(super) fn preview_tick(&mut self, tx: &mut Tx) -> bool {
        let visible = self.gen_ui.page() == Some(CreateMode::Video)
            && !self.gen_ui.visible()
            && !self.shell.preferences
            && self.covered.is_none();
        let cs = &mut self.gen_ui.creation;
        let Some(view) = &mut cs.preview else {
            return false;
        };
        if !visible
            || cs.selected_history != Some(view.id)
            || cs.confirm_open
            || !cs.history.iter().any(|e| e.id == view.id)
        {
            cs.stop_preview();
            return true;
        }
        let state = view.player.state();
        if matches!(state, PlayerState::Failed(_)) {
            cs.error = Some("本机无法播放该视频，请检查素材或解码器".into());
            cs.stop_preview();
            return true;
        }
        let ended = matches!(state, PlayerState::Ended) && view.running;
        if ended {
            view.running = false;
        }
        #[cfg(feature = "software-preview")]
        if let Some(buffer) = &mut view.software {
            if buffer.update(Some(&view.player), tx) {
                return true;
            }
        }
        if view.running || view.player.is_seeking() {
            tx.wake_after(Duration::from_millis(65));
            return true;
        }
        ended
    }
}

fn layer(view: &Preview, w: f32, h: f32) -> El {
    let layer = el().key("creation-video-layer").size(w, h).absolute(0., 0.);
    #[cfg(feature = "software-preview")]
    if let Some(buffer) = &view.software
        && buffer.slot.enabled()
    {
        return if let Some(pixels) = buffer.slot.pixels.as_ref() {
            layer.pixels_fit(pixels, SurfaceFit::Fit)
        } else {
            layer
        };
    }
    layer.video(&view.player, SurfaceFit::Fit)
}

fn time(value: f64) -> String {
    let n = (value.max(0.) * 10.).floor() as u64;
    format!("{}:{:02}.{}", n / 600, n / 10 % 60, n % 10)
}

pub(super) fn video(s: &Studio, entry: &HistoryEntry, w: f32, h: f32) -> El {
    let cs = &s.gen_ui.creation;
    let id = entry.id;
    let mut card = el()
        .key(format!("create-result-{id}"))
        .size(w, h)
        .radius(radius::MENU)
        .clip_rounded(radius::MENU)
        .fill(c(MEDIA));
    let Some(src) = entry.playback.as_ref() else {
        return card.center().child(
            label("已暂存视频 · 本机未能解码预览", font::CAPTION, ON_MEDIA)
                .max_w(w - 24.)
                .wrap(),
        );
    };
    if let Some(path) = &entry.poster_path {
        let image = s.pictures.file_resized(
            path,
            [(w * 2.).min(1536.), (h * 2.).min(864.)],
            1.,
            SurfaceFit::Fit,
        );
        if s.snapshot {
            let _ = image.wait();
        }
        card = card.pixels_fit(image.pixels(), SurfaceFit::Fit);
    }
    let preview = cs.preview.as_ref().filter(|p| p.id == id);
    let running = preview.is_some_and(|v| v.running);
    let pos = preview.map_or(0., |v| {
        v.player.presented_time().unwrap_or_else(|| v.player.time())
    });
    let len = src.duration.max(0.001);
    let title = if running {
        "暂停视频".to_owned()
    } else {
        format!("播放视频 · {:.1} KiB", entry.byte_len as f64 / 1024.)
    };
    if let Some(view) = preview {
        card = card.child(layer(view, w, h));
    }
    let surface = controls::action(
        "creation-video-play",
        &title,
        w,
        h,
        move |s: &mut Studio, tx| {
            s.play_creation(id);
            tx.wake_after(Duration::from_millis(24));
        },
    )
    .focus_ring(1.5, 1., c(ON_MEDIA))
    .radius(radius::MENU)
    .hover_fill(c(MEDIA).alpha(0.06))
    .press_fill(c(MEDIA).alpha(0.16));
    let symbol = if running { "pause" } else { "play" };
    let (x, y, side) = if running {
        (10., h - 41., 28.)
    } else {
        ((w - 40.) / 2., (h - 40.) / 2., 40.)
    };
    card = card
        .child(box_at(0., h - 64., w, 64.).linear_gradient(
            std::f32::consts::PI,
            [(0., c(MEDIA).alpha(0.)), (1., c(MEDIA).alpha(0.72))],
        ))
        .child(paida_ui::hint::<Studio>(
            surface,
            "creation-video-play",
            &title,
        ))
        .child(
            rect(x, y, side, side, side * 0.5, MEDIA)
                .fill(c(MEDIA).alpha(0.64))
                .center()
                .child(icon(symbol, if running { 14. } else { 19. }, ON_MEDIA)),
        );
    if w >= 218. {
        card = card.child(
            label(
                format!("{} / {}", time(pos), time(len)),
                font::MICRO,
                ON_MEDIA_SECONDARY,
            )
            .absolute(if running { 45. } else { 13. }, h - 34.)
            .single_line(),
        );
    }
    let no_sound = preview.is_some_and(|p| p.player.has_sound() == Some(false));
    let muted = cs.preview_muted || no_sound;
    let hint = if no_sound {
        "当前视频没有音轨"
    } else if muted {
        "取消预览静音"
    } else {
        "预览静音"
    };
    let mute = controls::action(
        "creation-video-mute",
        hint,
        29.,
        29.,
        move |s: &mut Studio, _| {
            let cs = &mut s.gen_ui.creation;
            cs.preview_muted = !cs.preview_muted;
            if let Some(p) = &cs.preview {
                p.player.set_muted(cs.preview_muted);
            }
        },
    )
    .disabled(no_sound)
    .radius(radius::CONTROL)
    .focus_ring(1.5, 1., c(ON_MEDIA))
    .fill(c(MEDIA).alpha(0.55))
    .hover_fill(c(MEDIA).alpha(0.85))
    .press_fill(c(MEDIA_BUTTON))
    .center()
    .child(icon(if muted { "mute" } else { "volume" }, 15., ON_MEDIA));
    card = card.child(
        paida_ui::hint::<Studio>(mute, "creation-video-mute", hint).absolute(w - 40., h - 42.),
    );
    if preview.is_some() {
        let span = (w - 24.).max(1.);
        let track = el()
            .key("creation-video-progress")
            .role("slider")
            .label("预览进度")
            .range_value(pos, 0., len)
            .range_step(1. / 24.)
            .cursor(Cursor::Pointer)
            .size(span, 16.)
            .absolute(12., h - 16.)
            .child(rect(0., 6., span, 3., 1.5, ON_MEDIA).fill(c(ON_MEDIA).alpha(0.32)))
            .child(rect(
                0.,
                6.,
                span * (pos / len).clamp(0., 1.) as f32,
                3.,
                1.5,
                ON_MEDIA,
            ))
            .on_set_value(move |s: &mut Studio, v, tx| {
                s.gen_ui.creation.seek_preview(id, v.clamp(0., len), false);
                tx.instant();
            })
            .on_drag(move |s: &mut Studio, d, tx| {
                if d.phase == Phase::Down {
                    d.data = pos as f32;
                }
                let seconds = if d.cancelled() {
                    f64::from(d.data)
                } else {
                    f64::from((d.x / span).clamp(0., 1.)) * len
                };
                s.gen_ui
                    .creation
                    .seek_preview(id, seconds, d.phase != Phase::Up);
                tx.instant();
            });
        card = card.child(track);
    }
    card
}
