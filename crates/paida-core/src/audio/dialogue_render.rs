//! Local FFmpeg sample-accurate dialogue track alignment & WAV preparation
//! (`dialogue_prepare_audio`) plus shared safe freezing and filter-chain helpers
//! reused by `video_dialogue_mix` and `video_retake_prepare`.
use crate::{
    Session,
    audio::{
        AudioAsset, AudioCapability, MAX_AUDIO_RUNTIME, NORMALIZED_SAMPLE_RATE,
        cleanup_audio_asset, normalize_audio_file, open_normalized_wav,
    },
    canvas::{Id, Kind},
    continuity::validate_safe_line,
    dialogue::{DialogueDelivery, DialogueLine, MAX_DIALOGUE_LINES, MAX_DIALOGUE_MS},
    generation::sha256_hex,
    jobs::{Destination, ResultMedia},
    media,
    project::{MEDIA, checked_subdir, uid},
    session::Result,
    stage::check_safe_existing_file,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(crate) const MIN_PREPARE_DURATION_MS: u32 = 30;
const MAX_TEMP_WAV_BYTES: u64 = 601 * 48_000 * 2 * 2 + 65_536;

fn phone_filter_default() -> bool {
    true
}

/// Request to render selected lines from a video node's `DialogueTrack` into a
/// single aligned 44.1 kHz PCM-16 `Kind::Audio` node linked to the video node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DialoguePrepareAudio {
    pub node_id: Id,
    /// Optional explicit subset of `line_id`s. Omit to render all unmuted lines.
    #[serde(default)]
    pub line_ids: Option<Vec<Id>>,
    /// Output duration in milliseconds (`30..=600_000`).
    pub target_duration_ms: u32,
    /// Apply 300-3400 Hz telephony filter to `phone_line` entries (default true).
    #[serde(default = "phone_filter_default")]
    pub apply_phone_filter: bool,
    #[serde(default)]
    pub title: Option<String>,
}

impl DialoguePrepareAudio {
    pub fn validate(&self) -> Result<()> {
        if self.node_id == 0 {
            return Err("请选择有效的视频节点".into());
        }
        if !(MIN_PREPARE_DURATION_MS..=MAX_DIALOGUE_MS).contains(&self.target_duration_ms) {
            return Err(format!(
                "目标时长需在 {MIN_PREPARE_DURATION_MS} 至 {MAX_DIALOGUE_MS} 毫秒之间"
            ));
        }
        if let Some(ids) = &self.line_ids {
            if ids.is_empty() || ids.len() > MAX_DIALOGUE_LINES {
                return Err(format!("请选择 1 至 {MAX_DIALOGUE_LINES} 句对白"));
            }
            let mut seen = BTreeSet::new();
            for &id in ids {
                if id == 0 || !seen.insert(id) {
                    return Err("指定的对白句编号无效或重复".into());
                }
            }
        }
        if let Some(title) = &self.title {
            validate_safe_line(title, "音频节点标题", 64)?;
        }
        Ok(())
    }
}

/// Immutable source-verification snapshot for a frozen project audio node.
#[derive(Clone, Debug)]
pub(crate) struct FrozenAudioCheck {
    pub node_id: Id,
    pub asset_id: u64,
    pub rel: PathBuf,
    pub sha256: String,
}

impl FrozenAudioCheck {
    pub(crate) fn verify(&self, session: &Session, label: &str) -> Result<()> {
        let node = session
            .board
            .project_node(self.node_id)
            .ok_or_else(|| format!("{label}音频节点 {} 已删除或所在画布已移除", self.node_id))?;
        if node.kind != Kind::Audio {
            return Err(format!("{label}节点 {} 不再是音频节点", self.node_id));
        }
        let asset = node
            .audio
            .as_ref()
            .ok_or_else(|| format!("{label}音频节点 {} 已清空音频", self.node_id))?;
        if asset.id != self.asset_id || asset.file != self.rel {
            return Err(format!("{label}音频在合成期间已更换，未写入画布"));
        }
        let path = check_safe_existing_file(&session.root, &asset.file)?
            .ok_or_else(|| format!("{label}音频源文件缺失"))?;
        let wav = open_normalized_wav(&path, &AtomicBool::new(false))?;
        let frames = wav.frames;
        let pcm = wav.prefix(frames, Some(&asset.peaks))?;
        if sha256_hex(&pcm) != self.sha256 {
            return Err(format!("{label}音频内容在合成期间发生变化，未写入画布"));
        }
        Ok(())
    }
}

/// Validated, immutable 44.1 kHz PCM slice frozen from a project audio node.
#[derive(Clone)]
pub(crate) struct FrozenAudioTrack {
    pub check: FrozenAudioCheck,
    pub channels: u8,
    pub duration_ms: u64,
    pub pcm_44k: Arc<[u8]>,
}

/// Validated, immutable dialogue line ready for offline FFmpeg mixing.
#[derive(Clone)]
pub(crate) struct FrozenDialogueLine {
    pub line_id: Id,
    pub speaker_node_id: Option<Id>,
    pub delivery: DialogueDelivery,
    pub check: FrozenAudioCheck,
    pub channels: u8,
    pub start_ms: u32,
    pub end_ms: u32,
    pub gain_deci_db: i16,
    pub pcm_44k: Arc<[u8]>,
}

pub(crate) struct DialogueAudioResult {
    video_node_id: Id,
    title: String,
    summary: String,
    asset: AudioAsset,
    checks: Vec<FrozenAudioCheck>,
}

pub(crate) struct TempPcm {
    root: PathBuf,
    path: PathBuf,
    created: bool,
}

impl TempPcm {
    pub(crate) fn new(root: &Path, stem: &str, ext: &str) -> Result<Self> {
        checked_subdir(root, Path::new(MEDIA)).map_err(|_| "项目素材目录不可用")?;
        let path = root
            .join(MEDIA)
            .join(format!(".{stem}-{}.part.{ext}", uid()));
        match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self {
                root: root.to_path_buf(),
                path,
                created: false,
            }),
            _ => Err("临时音频路径已被占用".into()),
        }
    }

    pub(crate) fn write_bytes(&mut self, bytes: &[u8]) -> Result<&Path> {
        let mut file = File::create_new(&self.path).map_err(|_| "无法创建临时音频文件")?;
        self.created = true;
        file.write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| "无法写入临时音频文件")?;
        Ok(&self.path)
    }

    pub(crate) fn mark_created(&mut self) -> &Path {
        self.created = true;
        &self.path
    }
}

impl Drop for TempPcm {
    fn drop(&mut self) {
        if self.created
            && let Ok(rel) = self.path.strip_prefix(&self.root)
            && let Ok(Some(path)) = check_safe_existing_file(&self.root, rel)
        {
            let _ = fs::remove_file(path);
        }
    }
}

/// Freezes a single live project `Kind::Audio` node (cross-canvas safe).
pub(crate) fn freeze_single_audio(
    session: &Session,
    node_id: Id,
    label: &str,
) -> Result<FrozenAudioTrack> {
    let node = session
        .board
        .project_node(node_id)
        .ok_or_else(|| format!("找不到{label}音频节点 {node_id}（或所在画布已删除）"))?;
    if node.kind != Kind::Audio {
        return Err(format!("{label}节点 {node_id} 必须是音频节点"));
    }
    let asset = node
        .audio
        .as_ref()
        .ok_or_else(|| format!("{label}音频节点 {node_id} 尚未导入或生成音频"))?;
    if !asset.valid() {
        return Err(format!("{label}音频节点 {node_id} 元数据无效，请重新导入"));
    }
    let path = check_safe_existing_file(&session.root, &asset.file)
        .map_err(|_| format!("{label}音频路径不安全"))?
        .ok_or_else(|| format!("{label}音频源文件缺失，请重新导入"))?;
    let wav = open_normalized_wav(&path, &AtomicBool::new(false))
        .map_err(|_| format!("{label}音频文件损坏或已替换，请重新导入"))?;
    if wav.duration_ms != asset.duration_ms
        || asset.channels.is_some_and(|c| c != wav.channels)
        || asset
            .sample_rate
            .is_some_and(|r| r != NORMALIZED_SAMPLE_RATE)
    {
        return Err(format!("{label}音频与导入时的信息不一致，请重新选择"));
    }
    let channels = wav.channels;
    let duration_ms = wav.duration_ms;
    let frames = wav.frames;
    let pcm = wav.prefix(frames, Some(&asset.peaks))?;
    let sha256 = sha256_hex(&pcm);
    Ok(FrozenAudioTrack {
        check: FrozenAudioCheck {
            node_id,
            asset_id: asset.id,
            rel: asset.file.clone(),
            sha256,
        },
        channels,
        duration_ms,
        pcm_44k: pcm.into(),
    })
}

/// Slices a frozen 44.1 kHz track to `[source_start_ms, source_end_ms)` capped
/// to the line's `[start_ms, end_ms)` window.
#[allow(clippy::too_many_arguments)]
pub(crate) fn slice_frozen_line(
    track: &FrozenAudioTrack,
    line_id: Id,
    speaker_node_id: Option<Id>,
    delivery: DialogueDelivery,
    start_ms: u32,
    end_ms: u32,
    source_start_ms: u32,
    source_end_ms: Option<u32>,
    gain_deci_db: i16,
) -> Result<FrozenDialogueLine> {
    if start_ms >= end_ms {
        return Err(format!("对白句 #{line_id} 时间区间无效"));
    }
    if u64::from(source_start_ms) >= track.duration_ms {
        return Err(format!(
            "对白句 #{line_id} 的源音频起点 ({source_start_ms} ms) 超出音频时长 ({} ms)",
            track.duration_ms
        ));
    }
    let stride = usize::from(track.channels) * 2;
    let total_frames = track.pcm_44k.len() / stride;
    let sr = u64::from(NORMALIZED_SAMPLE_RATE);
    let src_start = ((u64::from(source_start_ms) * sr) / 1000) as usize;
    let src_end = match source_end_ms {
        Some(end) => {
            if end <= source_start_ms {
                return Err(format!("对白句 #{line_id} 源音频裁剪起点必须小于终点"));
            }
            (((u64::from(end) * sr) / 1000) as usize).min(total_frames)
        }
        None => total_frames,
    };
    if src_start >= src_end {
        return Err(format!("对白句 #{line_id} 裁剪后的源音频为空"));
    }
    let max_line_frames = ((u64::from(end_ms - start_ms) * sr).div_ceil(1000)) as usize;
    let keep_frames = (src_end - src_start).min(max_line_frames).max(1);
    let byte_start = src_start * stride;
    let byte_end = (src_start + keep_frames) * stride;
    let sliced: Arc<[u8]> = track.pcm_44k[byte_start..byte_end].into();
    Ok(FrozenDialogueLine {
        line_id,
        speaker_node_id,
        delivery,
        check: track.check.clone(),
        channels: track.channels,
        start_ms,
        end_ms,
        gain_deci_db,
        pcm_44k: sliced,
    })
}

/// Selects and freezes active dialogue lines from `node_id`'s `DialogueTrack`.
pub(crate) fn select_and_freeze_lines(
    session: &Session,
    node_id: Id,
    line_ids: Option<&[Id]>,
    target_duration_ms: u32,
) -> Result<Vec<FrozenDialogueLine>> {
    let node = session.node(node_id)?;
    if node.kind != Kind::Video {
        return Err("请选择视频节点".into());
    }
    let track = node
        .dialogue
        .as_deref()
        .ok_or("该视频节点尚未配置对白轨")?;
    let selected: Vec<&DialogueLine> = match line_ids {
        Some(ids) => {
            let mut out = Vec::with_capacity(ids.len());
            for &id in ids {
                let line = track
                    .line(id)
                    .ok_or_else(|| format!("对白轨中找不到对白句 #{id}"))?;
                if !line.muted {
                    out.push(line);
                }
            }
            out.sort_by_key(|l| (l.start_ms, l.line_id));
            out
        }
        None => track.lines.iter().filter(|l| !l.muted).collect(),
    };
    if selected.is_empty() {
        return Err("没有可合成的非静音对白句".into());
    }
    let mut frozen = Vec::with_capacity(selected.len());
    for line in selected {
        if line.start_ms >= target_duration_ms {
            return Err(format!(
                "对白句 #{} 起始时间 ({} ms) 超出目标时长 ({} ms)",
                line.line_id, line.start_ms, target_duration_ms
            ));
        }
        let effective_end = line.end_ms.min(target_duration_ms);
        let audio_id = session.resolve_line_audio_node(line).ok_or_else(|| {
            format!(
                "对白句 #{} 尚未绑定音频且发声角色未配置默认声线",
                line.line_id
            )
        })?;
        let track_data =
            freeze_single_audio(session, audio_id, &format!("对白句 #{}", line.line_id))?;
        frozen.push(slice_frozen_line(
            &track_data,
            line.line_id,
            line.speaker_node_id,
            line.delivery,
            line.start_ms,
            effective_end,
            line.source_start_ms.unwrap_or(0),
            line.source_end_ms,
            line.gain_deci_db,
        )?);
    }
    Ok(frozen)
}

/// Builds the per-line FFmpeg filter chain at `target_sr` stereo `fltp`.
/// Uses exact sample-count `adelay` and cascaded 2nd-order 300-3400 Hz phone
/// bandpass + compressor when `apply_phone_filter && delivery == PhoneLine`.
pub(crate) fn line_filter_chain(
    input_idx: usize,
    line: &FrozenDialogueLine,
    target_sr: u32,
    total_samples: u64,
    apply_phone_filter: bool,
    out_label: &str,
) -> String {
    let sr = u64::from(target_sr);
    let start_sample = (u64::from(line.start_ms) * sr) / 1000;
    let line_frames_44k = line.pcm_44k.len() as u64 / (u64::from(line.channels) * 2);
    let est_out_samples = (line_frames_44k * sr)
        .div_ceil(u64::from(NORMALIZED_SAMPLE_RATE))
        .max(1);
    let max_window_samples = ((u64::from(line.end_ms - line.start_ms) * sr) / 1000).max(1);
    let clip_samples = est_out_samples.min(max_window_samples);

    let mut chain = format!(
        "[{input_idx}:a]aresample={target_sr}:first_pts=0,\
         aformat=sample_fmts=fltp:channel_layouts=stereo,\
         atrim=start_sample=0:end_sample={clip_samples},asetpts=PTS-STARTPTS"
    );
    if apply_phone_filter && line.delivery == DialogueDelivery::PhoneLine {
        // Cascaded 2nd-order Butterworth stages give 4th-order (-24 dB/oct)
        // PSTN roll-off: >15 dB attenuation at both 100 Hz and 6000 Hz vs 1 kHz.
        chain.push_str(
            ",highpass=f=300:poles=2,highpass=f=300:poles=2,\
             lowpass=f=3400:poles=2,lowpass=f=3400:poles=2,\
             acompressor=threshold=0.125:ratio=3:attack=5:release=60:makeup=1",
        );
    }
    let fade_samples = (sr / 1000).max(1);
    if clip_samples >= fade_samples * 6 {
        let fade_out_start = clip_samples - fade_samples;
        chain.push_str(&format!(
            ",afade=t=in:ss=0:ns={fade_samples}:curve=tri,\
             afade=t=out:ss={fade_out_start}:ns={fade_samples}:curve=tri"
        ));
    }
    if line.gain_deci_db != 0 {
        let db = f64::from(line.gain_deci_db) / 10.0;
        chain.push_str(&format!(",volume={db:.1}dB"));
    }
    if start_sample > 0 {
        chain.push_str(&format!(",adelay=delays={start_sample}S:all=1"));
    }
    chain.push_str(&format!(
        ",apad=whole_len={total_samples},\
         atrim=start_sample=0:end_sample={total_samples},\
         asetpts=PTS-STARTPTS[{out_label}]"
    ));
    chain
}

/// Builds the final mix + zero-latency limiter stage (`level=false:latency=true`
/// prevents the 5 ms lookahead sample shift of FFmpeg's default `alimiter`).
pub(crate) fn mix_limiter_stage(labels: &[String], total_samples: u64, out_label: &str) -> String {
    if labels.len() == 1 {
        format!(
            "[{}]alimiter=limit=0.95:attack=5:release=50:level=false:latency=true,\
             atrim=start_sample=0:end_sample={total_samples},asetpts=PTS-STARTPTS[{out_label}]",
            labels[0]
        )
    } else {
        let joined: String = labels.iter().map(|l| format!("[{l}]")).collect();
        format!(
            "{joined}amix=inputs={}:duration=first:dropout_transition=0:normalize=0,\
             alimiter=limit=0.95:attack=5:release=50:level=false:latency=true,\
             atrim=start_sample=0:end_sample={total_samples},asetpts=PTS-STARTPTS[{out_label}]",
            labels.len()
        )
    }
}

/// Renders frozen dialogue lines into a normalized 44.1 kHz PCM-16 `AudioAsset`
/// committed inside `<root>/episodes/ep01/assets/`.
pub(crate) fn render_aligned_dialogue_wav(
    root: &Path,
    lines: &[FrozenDialogueLine],
    target_duration_ms: u32,
    apply_phone_filter: bool,
    stop: &AtomicBool,
) -> Result<AudioAsset> {
    if stop.load(Ordering::Acquire) {
        return Err("已取消对白音频合成".into());
    }
    media::check_helpers()?;
    let sr = NORMALIZED_SAMPLE_RATE;
    let total_samples = ((u64::from(target_duration_ms) * u64::from(sr)).div_ceil(1000)).max(1);
    let mut temps = Vec::with_capacity(lines.len());
    let mut cmd = Command::new(media::binary("ffmpeg"));
    cmd.args(["-nostdin", "-v", "error", "-xerror"]);

    for (idx, line) in lines.iter().enumerate() {
        let mut tmp = TempPcm::new(root, &format!("dlg-line-{idx}"), "pcm")?;
        let path = tmp.write_bytes(&line.pcm_44k)?.to_path_buf();
        cmd.args([
            "-protocol_whitelist",
            "file",
            "-format_whitelist",
            "s16le",
            "-f",
            "s16le",
            "-ar",
        ])
        .arg(sr.to_string())
        .arg("-ac")
        .arg(line.channels.to_string())
        .arg("-i")
        .arg(path);
        temps.push(tmp);
    }

    let mut stages = Vec::with_capacity(lines.len() + 1);
    let mut labels = Vec::with_capacity(lines.len());
    for (idx, line) in lines.iter().enumerate() {
        let label = format!("dl{idx}");
        stages.push(line_filter_chain(
            idx,
            line,
            sr,
            total_samples,
            apply_phone_filter,
            &label,
        ));
        labels.push(label);
    }
    stages.push(mix_limiter_stage(&labels, total_samples, "mix"));
    let filter_complex = stages.join(";");

    let mut out_wav = TempPcm::new(root, "dlg-aligned", "wav")?;
    let out_path = out_wav.mark_created().to_path_buf();
    cmd.args([
        "-filter_complex",
        &filter_complex,
        "-map",
        "[mix]",
        "-map_metadata",
        "-1",
        "-ar",
    ])
    .arg(sr.to_string())
    .args([
        "-ac",
        "2",
        "-c:a",
        "pcm_s16le",
        "-f",
        "wav",
        "-fs",
        &MAX_TEMP_WAV_BYTES.to_string(),
        "-n",
    ])
    .arg(&out_path);

    let res = media::capture_bounded(&mut cmd, MAX_AUDIO_RUNTIME, Some(stop))
        .map_err(|_| "对白对齐音频渲染失败或已取消")?;
    if !res.stderr.is_empty() {
        return Err("对白对齐音频渲染出现媒体错误".into());
    }
    drop(temps);
    let mut asset = normalize_audio_file(root, &out_path, uid(), stop)?;
    asset.capability = Some(AudioCapability::Speech);
    Ok(asset)
}

impl Session {
    /// Local-only FFmpeg alignment of selected dialogue lines into a linked
    /// `Kind::Audio` node (44.1 kHz PCM-16 WAV). Single-step undoable on publish.
    pub fn dialogue_prepare_audio(&mut self, req: DialoguePrepareAudio) -> Result<Id> {
        req.validate()?;
        if self.storage.project.is_none() {
            return Err("请先打开可写项目".into());
        }
        media::check_helpers()?;
        self.jobs.admission(req.node_id)?;
        let frozen = select_and_freeze_lines(
            self,
            req.node_id,
            req.line_ids.as_deref(),
            req.target_duration_ms,
        )?;
        let checks: Vec<FrozenAudioCheck> = frozen.iter().map(|f| f.check.clone()).collect();
        let title = req
            .title
            .as_deref()
            .map(|t| t.trim().to_owned())
            .unwrap_or_else(|| format!("对白轨音频 · {}句", frozen.len()));
        let summary = format!(
            "本地对齐对白音频 · {} 句 · {} ms",
            frozen.len(),
            req.target_duration_ms
        );
        let root = self.root.clone();
        let target_duration_ms = req.target_duration_ms;
        let apply_phone_filter = req.apply_phone_filter;
        let video_node_id = req.node_id;
        let task = uid();
        let stop = Arc::new(AtomicBool::new(false));
        let worker = stop.clone();
        self.jobs.note("正在对齐并合成对白音频…");
        self.jobs.start(
            task,
            stop,
            Destination::DialogueAudio(video_node_id),
            self.wake.clone(),
            move || {
                let mut asset = render_aligned_dialogue_wav(
                    &root,
                    &frozen,
                    target_duration_ms,
                    apply_phone_filter,
                    &worker,
                )?;
                asset.prompt = Some(summary.clone());
                Ok(ResultMedia::DialogueAudio(Box::new(DialogueAudioResult {
                    video_node_id,
                    title,
                    summary,
                    asset,
                    checks,
                })))
            },
        );
        Ok(task)
    }

    pub(crate) fn publish_dialogue_audio(
        &mut self,
        res: DialogueAudioResult,
    ) -> Result<(Id, Option<Id>, &'static str)> {
        let publish = (|| -> Result<(Id, Option<Id>, &'static str)> {
            if self.storage.project.is_none() {
                return Err("请先打开可写项目".into());
            }
            let video = self.node(res.video_node_id)?;
            if video.kind != Kind::Video {
                return Err("目标视频节点类型已变更，未写入对白音频".into());
            }
            for check in &res.checks {
                check.verify(self, "对白")?;
            }
            if !res.asset.valid()
                || check_safe_existing_file(&self.root, &res.asset.file)?.is_none()
            {
                return Err("生成的对白音频文件缺失或元数据无效".into());
            }
            let video_pos = video.pos;
            let video_size = video.size;
            let size = Kind::Audio.default_size();
            let center = [
                video_pos[0] - size[0] * 0.5 - 110.,
                video_pos[1] + video_size[1] * 0.5,
            ];
            let pos = self.centered_slot(size, center);
            let asset_id = res.asset.id;
            let asset = res.asset.clone();
            let title = res.title.clone();
            let summary = res.summary.clone();
            let video_id = res.video_node_id;
            let new_id = self.transaction(|s| {
                let id = s.create_sized(Kind::Audio, pos, &title, &summary, None, size)?;
                s.board.nodes.get_mut(&id).unwrap().audio = Some(asset);
                s.link(id, video_id, true)?;
                Ok(id)
            })?;
            Ok((new_id, Some(asset_id), "已生成并连接对齐对白音频"))
        })();
        if publish.is_err() {
            cleanup_audio_asset(&self.root, &res.asset);
        }
        publish
    }
}
