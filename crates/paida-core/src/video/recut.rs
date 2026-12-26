//! Local, non-destructive retiming of an explicitly chosen MP4 take. The
//! only inputs are frame numbers and existing assets on the current canvas.
//! A fresh take has no generation receipt and never becomes the main take.
use super::Clip;
use crate::{
    Session,
    audio::ambience::Ambience,
    canvas::{Id, Kind},
    generation::sha256_hex,
    jobs::{Destination, ResultMedia},
    media::{self, PendingVideo},
    project::{MEDIA, checked_subdir, uid},
    session::{Change, Result},
    stage::{check_safe_existing_file, read_bounded},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const MAX_FRAMES: u32 = 900;
const MAX_SOURCE_BYTES: usize = 128 * 1024 * 1024;
const MAX_SPANS: usize = 32;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RecutSpan {
    /// Inclusive source indices, zero based, in presentation order.
    pub source_start: u32,
    pub source_end: u32,
    /// Inclusive destination indices. Gaps between spans use motion interpolation.
    pub output_start: u32,
    pub output_end: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Recut {
    pub node_id: Id,
    /// The exact source candidate. Never infer the source from the current main take.
    pub take_id: Id,
    /// Replace the soundtrack of the new candidate only, beginning at sample zero.
    pub ambience_node_id: Id,
    /// Integer FPS shared by the CFR source and the output, 12 through 60.
    pub fps: u32,
    /// Ordered non-overlapping spans, each at least two frames. Start the output at 0.
    pub spans: Vec<RecutSpan>,
}

impl Recut {
    fn validate(&self) -> Result<u32> {
        if !(12..=60).contains(&self.fps) {
            return Err("重剪需要 12 至 60 的整数帧率".into());
        }
        if self.spans.is_empty() || self.spans.len() > MAX_SPANS {
            return Err("请提供 1 至 32 段重剪范围".into());
        }
        let mut input = 0;
        let mut output = 0;
        for span in &self.spans {
            if span.source_end >= MAX_FRAMES
                || span.output_end >= MAX_FRAMES
                || span.source_start >= span.source_end
                || span.output_start >= span.output_end
                || span.source_start < input
                || span.output_start < output
            {
                return Err(
                    "原片和输出区间需按顺序排列，互不重叠，每段至少两帧且在 0 至 899 帧内".into(),
                );
            }
            if output == 0 && span.output_start != 0 {
                return Err("重剪输出必须从第 0 帧开始".into());
            }
            if span.output_start - output > self.fps {
                return Err("相邻片段间的补帧范围不能超过一秒".into());
            }
            input = span.source_end + 1;
            output = span.output_end + 1;
        }
        Ok(output)
    }

    /// Express time in thousandths of a frame so ramps do not collapse to
    /// identical timestamps. Select by original display index, before interpolation.
    fn filters(&self, frames: u32) -> String {
        let mut selected = Vec::new();
        // setpts is evaluated once more at EOF. Returning zero there would
        // rewind tpad's clock and make the interpolator lose the last frame.
        let mut timing = frames.to_string();
        let mut kept = 0;
        for span in self.spans.iter().rev() {
            let RecutSpan {
                source_start: a,
                source_end: b,
                output_start: x,
                output_end: y,
            } = *span;
            selected.push(format!("between(n,{a},{b})"));
            kept += b - a + 1;
            timing = format!("if(lte(N,{b}),{x}+(N-{a})*{}/{},{timing})", y - x, b - a);
        }
        let select = selected.join("+");
        let fps = self.fps;
        let clock = fps * 1000;
        let pts = format!("settb=1/{clock},setpts='({timing})*1000',select='{select}'");
        // Supply lookahead at the last frame, then trim off the padded tail.
        // Integer interpolation timestamps keep the original endpoint images.
        let tail = format!(
            "tpad=stop_mode=clone:stop=3,setpts='if(gte(N,{kept}),({frames}+N-{kept})*1000,PTS)'"
        );
        let motion = format!(
            "minterpolate=fps={fps}:mi_mode=mci:mc_mode=aobmc:me_mode=bidir:me=epzs:mb_size=8:search_param=20:vsbmc=1:scd=none"
        );
        format!("{pts},{tail},{motion},trim=end_frame={frames},setpts=N/({fps}*TB)")
    }

    fn note(&self) -> String {
        let sections = self
            .spans
            .iter()
            .map(|s| {
                format!(
                    "{}–{} → {}–{}",
                    s.source_start, s.source_end, s.output_start, s.output_end
                )
            })
            .collect::<Vec<_>>();
        format!(
            "本地重剪 · {} 帧/秒 · 环境声节点 {} · 原片帧 → 输出帧（从 0 开始） {}",
            self.fps,
            self.ambience_node_id,
            sections.join("、")
        )
    }
}

pub(crate) struct RecutResult {
    recipe: Recut,
    original: Clip,
    digest: String,
    ambience: Ambience,
    clip: Clip,
    pending: PendingVideo,
}

// Freeze just the approved take. A link, a path supplied over the wire or a
// later edit to the source can never become an alternate FFmpeg input.
fn read_source(root: &Path, clip: &Clip) -> Result<Vec<u8>> {
    if !clip.file.starts_with(MEDIA)
        || !clip
            .file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
    {
        return Err("请先导入项目内的 MP4 原片".into());
    }
    let path = check_safe_existing_file(root, &clip.file)?.ok_or("待重剪的原片缺失")?;
    read_bounded(&path, MAX_SOURCE_BYTES)
}

struct Temporary {
    root: PathBuf,
    rel: PathBuf,
}

impl Temporary {
    fn create(root: &Path, bytes: &[u8]) -> Result<Self> {
        checked_subdir(root, Path::new(MEDIA)).map_err(|_| "素材目录不可用")?;
        let rel = Path::new(MEDIA).join(format!(".recut-{}.part.mp4", uid()));
        let mut f = File::create_new(root.join(&rel)).map_err(|_| "无法准备重剪素材")?;
        let item = Self {
            root: root.to_owned(),
            rel,
        };
        f.write_all(bytes).map_err(|_| "写入重剪素材失败")?;
        Ok(item)
    }
    fn path(&self) -> Result<PathBuf> {
        check_safe_existing_file(&self.root, &self.rel)?.ok_or_else(|| "重剪素材不可用".into())
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        if let Ok(p) = self.path() {
            let _ = fs::remove_file(p);
        }
    }
}

fn verify_source(path: &Path, recipe: &Recut, stop: &AtomicBool) -> Result<()> {
    let mut probe = Command::new(media::binary("ffprobe"));
    probe.args([
        "-v", "error", "-protocol_whitelist", "file", "-f", "mov", "-enable_drefs", "0",
        "-select_streams", "v", "-read_intervals", "%+#901",
        "-show_entries", "stream=codec_name,width,height,avg_frame_rate,nb_frames:frame=best_effort_timestamp_time",
        "-of", "json",
    ]).arg(path);
    let out = media::capture_bounded(&mut probe, Duration::from_secs(30), Some(stop))
        .map_err(|_| "无法核对原片时间戳")?;
    let data: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|_| "原片轨道信息无效")?;
    let tracks = data["streams"].as_array().ok_or("原片缺少视频轨道")?;
    let frames = data["frames"].as_array().ok_or("原片帧时间戳缺失")?;
    if tracks.len() != 1 || tracks[0]["codec_name"] != "h264" {
        return Err("当前重剪需要一条 H.264 画面轨".into());
    }
    let video = &tracks[0];
    let (w, h) = (
        video["width"].as_u64().unwrap_or_default(),
        video["height"].as_u64().unwrap_or_default(),
    );
    if !(32..=2048).contains(&w) || !(32..=2048).contains(&h) || w % 2 != 0 || h % 2 != 0 {
        return Err("重剪画面的宽高应为 32 至 2048 之间的偶数".into());
    }
    let actual = video["nb_frames"]
        .as_str()
        .and_then(|s| s.parse::<usize>().ok());
    if actual != Some(frames.len())
        || frames.len() > MAX_FRAMES as usize
        || recipe
            .spans
            .iter()
            .any(|s| s.source_end as usize >= frames.len())
    {
        return Err("原片帧数与所选区间不符或超过 900 帧".into());
    }
    if video["avg_frame_rate"] != format!("{}/1", recipe.fps) {
        return Err("重剪帧率必须与原片相同".into());
    }
    let mut first = None;
    for (i, row) in frames.iter().enumerate() {
        let time = row["best_effort_timestamp_time"]
            .as_str()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|t| t.is_finite())
            .ok_or("原片时间戳无效")?;
        let start = first.get_or_insert(time);
        if ((time - *start) * f64::from(recipe.fps) - i as f64).abs() > 0.01 {
            return Err("画面不是指定的恒定帧率，无法按帧重剪".into());
        }
    }
    Ok(())
}

fn recut(
    root: PathBuf,
    recipe: Recut,
    original: Clip,
    frozen: Vec<u8>,
    ambience: Ambience,
    frames: u32,
    stop: &AtomicBool,
) -> Result<ResultMedia> {
    let digest = sha256_hex(&frozen);
    let input = Temporary::create(&root, &frozen)?;
    drop(frozen);
    verify_source(&input.path()?, &recipe, stop)?;
    let output = Temporary::create(&root, &[])?;
    let mut cmd = Command::new(media::binary("ffmpeg"));
    cmd.args([
        "-nostdin",
        "-xerror",
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-f",
        "mov",
        "-enable_drefs",
        "0",
        "-i",
    ])
    .arg(input.path()?);
    let pcm = ambience.add_input(&root, &mut cmd)?;
    // The filter expressions consist solely of validated integer frame indices.
    cmd.args([
        "-vf",
        &recipe.filters(frames),
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "14",
        "-bf",
        "0",
        "-g",
        "12",
        "-pix_fmt",
        "yuv420p",
        "-map_chapters",
        "-1",
        "-fps_mode",
        "passthrough",
        "-movflags",
        "+faststart",
        "-y",
    ])
    .arg(output.path()?);
    media::capture_bounded(&mut cmd, Duration::from_secs(600), Some(stop))
        .map_err(|_| "本地重剪失败或已停止，原片未改动")?;
    if sha256_hex(&read_bounded(&input.path()?, MAX_SOURCE_BYTES)?) != digest {
        return Err("处理中原片已变化，未加入候选".into());
    }
    ambience.verify_track(&pcm, &output.path()?, frames, stop)?;
    let rel = Path::new(MEDIA).join(format!("recut-{}.mp4", uid()));
    let dest = root.join(&rel);
    // Create the destination exclusively. Do not overwrite an existing asset.
    let mut writer = File::create_new(&dest).map_err(|_| "不能创建重剪结果")?;
    let pending = PendingVideo {
        root: root.clone(),
        rel: rel.clone(),
        attached: AtomicBool::new(false),
    };
    let mut reader = File::open(output.path()?).map_err(|_| "无法读取重剪成片")?;
    std::io::copy(&mut reader, &mut writer)
        .and_then(|_| writer.sync_all())
        .map_err(|_| "保存重剪结果失败")?;
    drop(writer);
    let mut clip = media::inspect_video(&root, rel, uid())?;
    clip.prompt = Some(recipe.note());
    Ok(ResultMedia::Recut(Box::new(RecutResult {
        recipe,
        original,
        digest,
        ambience,
        clip,
        pending,
    })))
}

impl Session {
    /// Local Write operation. The previous soundtrack is kept on the original take.
    pub fn video_recut(&mut self, recipe: Recut) -> Result<Id> {
        let frames = recipe.validate()?;
        if self.storage.project.is_none() {
            return Err("请先打开可写项目".into());
        }
        media::check_helpers()?;
        self.jobs.admission(recipe.node_id)?;
        let node = self.node(recipe.node_id)?;
        if node.kind != Kind::Video || node.roll.main().is_none() {
            return Err("请选择已有主片的视频节点".into());
        }
        let original = node
            .roll
            .clip(recipe.take_id)
            .ok_or("该视频节点没有指定的原片")?
            .clone();
        let frozen = read_source(&self.root, &original)?;
        let ambience = Ambience::freeze(self, recipe.ambience_node_id, frames, recipe.fps)?;
        let root = self.root.clone();
        let task = uid();
        let stop = Arc::new(AtomicBool::new(false));
        let worker = stop.clone();
        self.jobs.note("正在本地重剪画面并铺设环境声…");
        self.jobs.start(
            task,
            stop,
            Destination::Recut(recipe.node_id),
            self.wake.clone(),
            move || recut(root, recipe, original, frozen, ambience, frames, &worker),
        );
        Ok(task)
    }

    pub(crate) fn publish_recut(
        &mut self,
        result: RecutResult,
    ) -> Result<(Id, Option<Id>, &'static str)> {
        let node_id = result.recipe.node_id;
        let before = self.node(node_id)?;
        if before.kind != Kind::Video
            || before.roll.main().is_none()
            || before.roll.clip(result.original.id) != Some(&result.original)
            || sha256_hex(&read_source(&self.root, &result.original)?) != result.digest
        {
            return Err("待重剪的候选已改变，未写入结果".into());
        }
        result.ambience.check_source(self)?;
        let previous = before.clone();
        let take = result.clip.id;
        let file = result.clip.file.clone();
        if !self.board.receive(node_id, result.clip) {
            return Err("重剪候选未加入原视频节点".into());
        }
        self.record(Change::Replace(Box::new(previous)));
        result.pending.attached.store(true, Ordering::Release);
        self.jobs.ready_posters.push(file);
        Ok((node_id, Some(take), "已添加本地重剪候选，主片不变"))
    }
}
