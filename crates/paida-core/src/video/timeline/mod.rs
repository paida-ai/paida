//! Local, non-destructive, project-bound timeline rendering. Callers choose
//! a timeline and a presentation format, never paths, URLs or FFmpeg flags.
//! Both the input identity and current edit are checked before publishing.
mod files;
mod render;

use super::Clip;
use crate::{
    Session,
    audio::{AudioAsset, NORMALIZED_SAMPLE_RATE},
    canvas::{Id, Kind, TimelineInfo},
    jobs::{Destination, ResultMedia},
    media::{self, PendingVideo},
    project::uid,
    session::Result,
};
use files::Source;
use schemars::JsonSchema;
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// Integral frame and audio sample boundaries avoid drift at repeated cuts.
const FPS: u32 = 24;
const SAMPLE_RATE: u32 = 48_000;
const MAX_CLIPS: usize = 32;
const MAX_SECONDS: f64 = 600.;
const MAX_INPUT_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, JsonSchema, Deserialize)]
pub enum TimelineAspect {
    #[default]
    #[serde(rename = "source")]
    Source,
    #[serde(rename = "16:9")]
    Wide,
    #[serde(rename = "9:16")]
    Vertical,
    #[serde(rename = "1:1")]
    Square,
}
impl TimelineAspect {
    pub fn dimensions(self, source: [u32; 2]) -> [u32; 2] {
        let [w, h] = source;
        let long = w.max(h).clamp(64, 1920) & !1;
        let short = |x: f64| ((f64::from(long) * x / 2.).round() as u32 * 2).clamp(2, long);
        match self {
            Self::Wide => [long, short(9. / 16.)],
            Self::Vertical => [short(9. / 16.), long],
            Self::Square => [long, long],
            Self::Source if w >= h => [long, short(f64::from(h) / f64::from(w.max(1)))],
            Self::Source => [short(f64::from(w) / f64::from(h.max(1))), long],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, JsonSchema, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineExport {
    /// Existing timeline on the active short-drama canvas.
    pub node_id: Id,
    /// Fit all shots within the first clip's frame or a specified format.
    #[serde(default)]
    pub aspect_ratio: TimelineAspect,
    /// Remove the videos' embedded sound, preserving unmuted sound layers.
    #[serde(default)]
    pub mute_original_audio: bool,
    /// Only audio input nodes of this timeline can be muted.
    #[serde(default)]
    pub muted_audio_node_ids: Vec<Id>,
}

#[derive(PartialEq)]
struct Video {
    input: Source,
    frames: u32,
    size: [u32; 2],
    seconds: f64,
    matroska: bool,
}
#[derive(PartialEq)]
struct Lane {
    input: Source,
    asset: AudioAsset,
}
#[derive(PartialEq)]
struct Plan {
    request: TimelineExport,
    timeline: TimelineInfo,
    videos: Vec<Video>,
    lanes: Vec<Lane>,
    size: [u32; 2],
    pictures: u32,
    frames: u32,
}

impl Plan {
    fn resolve(s: &Session, request: TimelineExport) -> Result<Self> {
        let timeline = s
            .board
            .timeline(request.node_id)
            .ok_or("请选择当前短剧画布中的多轨剪辑器")?;
        if timeline.videos.is_empty() || timeline.videos.len() > MAX_CLIPS {
            return Err(format!("导出需要 1 至 {MAX_CLIPS} 个视频片段"));
        }
        if !timeline.duration.is_finite() || timeline.duration > MAX_SECONDS {
            return Err("单次导出最长 10 分钟".into());
        }
        let mut muted = BTreeSet::new();
        for &id in &request.muted_audio_node_ids {
            if !muted.insert(id) || !timeline.audio.iter().any(|v| v.node_id == id) {
                return Err("请只指定本剪辑器内不重复的声音轨".into());
            }
        }
        let mut videos = Vec::new();
        let mut lanes = Vec::new();
        let mut pictures = 0;
        let mut bytes = 0;
        for cue in &timeline.videos {
            let clip = s
                .board
                .project_node(cue.node_id)
                .and_then(|n| n.roll.main())
                .ok_or("请先为每个镜头选定主片，再导出剪辑")?;
            let size = [clip.width, clip.height];
            if size.iter().any(|d| !(16..=8192).contains(d))
                || clip.width * clip.height > 16_777_216
            {
                return Err("原片分辨率超出本地剪辑支持范围".into());
            }
            // Round cumulative boundaries, not each duration in isolation.
            let end = (cue.end() * f64::from(FPS)).round() as u32;
            if end <= pictures || !clip.duration.is_finite() {
                return Err("存在时长不足一帧的片段".into());
            }
            let input = Source::project(&s.root, &clip.file)?;
            let matroska = match input.extension().as_str() {
                "mp4" | "m4v" | "mov" => false,
                "webm" | "mkv" => true,
                _ => return Err("请选择项目内的 MP4、MOV、M4V、WebM 或 MKV 原片".into()),
            };
            bytes += input.length;
            videos.push(Video {
                input,
                size,
                frames: end - pictures,
                seconds: cue.duration,
                matroska,
            });
            pictures = end;
        }
        for cue in &timeline.audio {
            if muted.contains(&cue.node_id) {
                continue;
            }
            let asset = s
                .node(cue.node_id)?
                .audio
                .as_ref()
                .filter(|a| a.valid() && a.sample_rate.is_none_or(|r| r == NORMALIZED_SAMPLE_RATE))
                .ok_or("存在未就绪的声音轨，请重新导入或静音")?;
            let input = Source::project(&s.root, &asset.file)?;
            if input.extension() != "wav" {
                return Err("声音轨需要项目内的 WAV 音频".into());
            }
            bytes += input.length;
            lanes.push(Lane {
                input,
                asset: asset.clone(),
            });
        }
        if bytes > MAX_INPUT_BYTES {
            return Err("单次导出的源文件总量不能超过 1 GiB".into());
        }
        let frames = (timeline.duration * f64::from(FPS)).round() as u32;
        let size = request.aspect_ratio.dimensions(videos[0].size);
        if size.iter().any(|d| *d < 16) {
            return Err("原片过窄，请选择横屏、竖屏或方形比例".into());
        }
        Ok(Self {
            request,
            timeline,
            videos,
            lanes,
            size,
            pictures,
            frames,
        })
    }
}

pub(crate) struct TimelineResult {
    plan: Plan,
    clip: Clip,
    pending: PendingVideo,
}

/// Packaged installations only ever use their own local helper pair.
pub fn timeline_export_available() -> bool {
    use std::sync::OnceLock;
    static READY: OnceLock<bool> = OnceLock::new();
    *READY.get_or_init(|| {
        media::check_helpers().is_ok()
            && ["ffmpeg", "ffprobe"].iter().all(|name| {
                let file = media::binary(name);
                if file.components().count() > 1 {
                    return file.is_file();
                }
                std::env::var_os("PATH").is_some_and(|paths| {
                    std::env::split_paths(&paths).any(|p| p.join(&file).is_file())
                })
            })
    })
}

impl Session {
    /// Render to a new project video, leaving every source and selection intact.
    pub fn timeline_export(&mut self, request: TimelineExport) -> Result<Id> {
        if self.storage.project.is_none() {
            return Err("请先打开可写项目".into());
        }
        if !timeline_export_available() {
            return Err("本地剪辑需要可用的 FFmpeg 和 FFprobe".into());
        }
        self.jobs.admission(request.node_id)?;
        let plan = Plan::resolve(self, request)?;
        let root = self.root.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let worker = stop.clone();
        let task = uid();
        self.jobs.note("正在本地合成剪辑和声音轨…");
        self.jobs.start(
            task,
            stop,
            Destination::Timeline(plan.request.node_id),
            self.wake.clone(),
            move || {
                let result = render::run(&root, plan, &worker)?;
                Ok(ResultMedia::Timeline(Box::new(result)))
            },
        );
        Ok(task)
    }

    pub(crate) fn publish_timeline(
        &mut self,
        result: TimelineResult,
    ) -> Result<(Id, Option<Id>, &'static str)> {
        if Plan::resolve(self, result.plan.request.clone())? != result.plan {
            return Err("导出时剪辑、选片或源文件已变化，未加入旧版成片".into());
        }
        let size = self.creative_size(Kind::Video, None);
        let position = self.beside(result.plan.request.node_id, size)?;
        let file = result.clip.file.clone();
        let take = result.clip.id;
        let id = self.transaction(|s| {
            let selection = s.selected.clone();
            let id = s.create(Kind::Video, position, "剪辑成片", "")?;
            if !s.board.receive(id, result.clip) {
                return Err("无法添加剪辑成片".into());
            }
            s.selected = selection;
            Ok(id)
        })?;
        result.pending.attached.store(true, Ordering::Release);
        self.jobs.ready_posters.push(file);
        Ok((
            id,
            Some(take),
            "剪辑已导出为项目内的新视频，原素材和剪辑顺序保留",
        ))
    }
}
