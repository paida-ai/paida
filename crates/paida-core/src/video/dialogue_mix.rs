//! Local, non-destructive 48 kHz sample-accurate multi-track dialogue mixing
//! onto an explicitly chosen video take (`video_dialogue_mix`). Preserves
//! H.264 packets bit-for-bit via stream copy whenever eligible and appends the
//! mix as a new candidate without altering the main take.
use super::{Clip, packet_verify};
use crate::{
    Session,
    audio::dialogue_render::{
        FrozenAudioCheck, FrozenAudioTrack, FrozenDialogueLine, MIN_PREPARE_DURATION_MS, TempPcm,
        freeze_single_audio, line_filter_chain, mix_limiter_stage, select_and_freeze_lines,
    },
    canvas::{Id, Kind},
    dialogue::{
        DEFAULT_AMBIENCE_GAIN_DECI_DB, DialogueDelivery, MAX_AMBIENCE_GAIN_DECI_DB,
        MAX_DIALOGUE_LINES, MAX_DIALOGUE_MS, MIN_AMBIENCE_GAIN_DECI_DB,
    },
    generation::sha256_hex,
    jobs::{Destination, ResultMedia},
    media::{self, PendingVideo},
    project::{MEDIA, checked_subdir, uid},
    session::{Change, Result},
    stage::{check_safe_existing_file, read_bounded},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

pub const DIALOGUE_MIX_SAMPLE_RATE: u32 = 48_000;
const MAX_VIDEO_BYTES: usize = 128 * 1024 * 1024;
const MAX_FRAMES: u32 = 900;
const MIX_LABEL: &str = "对白合轨 · ";

fn phone_filter_default() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DialogueMix {
    pub node_id: Id,
    /// Explicit base take. Main selection remains unchanged after mixing.
    pub take_id: Id,
    /// Optional explicit subset of dialogue lines; omit to mix all unmuted lines.
    #[serde(default)]
    pub line_ids: Option<Vec<Id>>,
    /// Keep and mix the source take's original audio stream if present.
    #[serde(default)]
    pub include_original_audio: bool,
    /// Original audio gain in tenths of a dB (`-360..=60`, default `0`).
    #[serde(default)]
    pub original_gain_deci_db: i16,
    /// Optional room-tone/ambience node override (falls back to `DialogueTrack.ambience_node_id`).
    #[serde(default)]
    pub ambience_node_id: Option<Id>,
    /// Ambience gain in tenths of a dB (`-360..=60`, falls back to track setting or `-180`).
    #[serde(default)]
    pub ambience_gain_deci_db: Option<i16>,
    /// Apply 300-3400 Hz telephony filter to `phone_line` entries (default true).
    #[serde(default = "phone_filter_default")]
    pub phone_filter_enabled: bool,
}

impl DialogueMix {
    pub fn validate(&self) -> Result<()> {
        if self.node_id == 0 || self.take_id == 0 {
            return Err("请明确选择目标视频节点与原片候选".into());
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
        if !(MIN_AMBIENCE_GAIN_DECI_DB..=MAX_AMBIENCE_GAIN_DECI_DB)
            .contains(&self.original_gain_deci_db)
        {
            return Err("原声增益需在 -36.0 dB 至 +6.0 dB 之间".into());
        }
        if let Some(aid) = self.ambience_node_id
            && aid == 0
        {
            return Err("环境声节点编号无效".into());
        }
        if let Some(gain) = self.ambience_gain_deci_db
            && !(MIN_AMBIENCE_GAIN_DECI_DB..=MAX_AMBIENCE_GAIN_DECI_DB).contains(&gain)
        {
            return Err("环境声增益需在 -36.0 dB 至 +6.0 dB 之间".into());
        }
        Ok(())
    }
}

/// Immutable per-line provenance entry inside `DialogueMixRecord`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DialogueMixLineRecord {
    pub line_id: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker_node_id: Option<Id>,
    pub delivery: DialogueDelivery,
    pub audio_node_id: Id,
    pub audio_asset_id: Id,
    pub start_ms: u32,
    pub end_ms: u32,
    pub start_sample: u64,
    pub phone_filtered: bool,
    pub gain_deci_db: i16,
}

/// Immutable local dialogue-mix provenance attached to `Clip.dialogue_mix`.
/// Contains no host paths, URLs, or credentials.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DialogueMixRecord {
    pub source_take_id: Id,
    source_sha256: String,
    pub fps: u32,
    pub frames: u32,
    pub sample_rate: u32,
    pub copied_video: bool,
    pub kept_original_audio: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ambience_node_id: Option<Id>,
    pub lines: Vec<DialogueMixLineRecord>,
}

impl DialogueMixRecord {
    pub fn valid(&self) -> bool {
        let digest_ok = self.source_sha256.len() == 64
            && self.source_sha256.bytes().all(|b| b.is_ascii_hexdigit());
        self.source_take_id != 0
            && digest_ok
            && (12..=60).contains(&self.fps)
            && (2..=MAX_FRAMES).contains(&self.frames)
            && self.sample_rate == DIALOGUE_MIX_SAMPLE_RATE
            && !self.lines.is_empty()
            && self.lines.len() <= MAX_DIALOGUE_LINES
            && self.lines.iter().all(|l| {
                l.line_id != 0
                    && l.audio_node_id != 0
                    && l.audio_asset_id != 0
                    && l.start_ms < l.end_ms
                    && l.end_ms <= MAX_DIALOGUE_MS
                    && l.start_sample == u64::from(l.start_ms) * u64::from(DIALOGUE_MIX_SAMPLE_RATE) / 1000
            })
    }
}

impl Clip {
    pub fn is_local_dialogue_mix(&self) -> bool {
        self.generation.is_none()
            && self.recut.is_none()
            && self.retake.is_none()
            && self.file.parent() == Some(Path::new(MEDIA))
            && self.file.extension().is_some_and(|v| v == "mp4")
            && self
                .file
                .file_stem()
                .and_then(|v| v.to_str())
                .and_then(|v| v.strip_prefix("dialogue-mix-"))
                .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
            && self.prompt.as_deref().is_some_and(|v| v.starts_with(MIX_LABEL))
            && self
                .dialogue_mix
                .as_deref()
                .is_some_and(|v| v.source_take_id != self.id && v.valid())
    }
}

pub(crate) struct DialogueMixResult {
    node_id: Id,
    original: Clip,
    original_sha256: String,
    audio_checks: Vec<FrozenAudioCheck>,
    clip: Clip,
    pending: PendingVideo,
    output_hash: String,
}

#[derive(Clone, Debug)]
struct ProbedVideo {
    width: u32,
    height: u32,
    fps: u32,
    frames: u32,
    has_audio: bool,
}

fn check_stop(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::Acquire) {
        return Err("已取消本地对白合轨".into());
    }
    Ok(())
}

fn read_clip_bytes(root: &Path, clip: &Clip) -> Result<Vec<u8>> {
    if clip.file.parent() != Some(Path::new(MEDIA))
        || !clip
            .file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
    {
        return Err("对白合轨只能选择当前项目内的 MP4 候选".into());
    }
    let path = check_safe_existing_file(root, &clip.file)?.ok_or("找不到原片候选文件")?;
    read_bounded(&path, MAX_VIDEO_BYTES)
}

fn parse_u32(v: &Value) -> Result<u32> {
    v.as_str()
        .and_then(|s| s.parse().ok())
        .or_else(|| v.as_u64()?.try_into().ok())
        .ok_or_else(|| "无法读取视频流参数".into())
}

fn probe_video(path: &Path, clip: &Clip, stop: &AtomicBool) -> Result<ProbedVideo> {
    check_stop(stop)?;
    let mut cmd = Command::new(media::binary("ffprobe"));
    cmd.args([
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-f",
        "mov",
        "-enable_drefs",
        "0",
        "-show_entries",
        "stream=codec_type,codec_name,width,height,nb_frames,avg_frame_rate,start_pts,sample_rate,channels:stream_disposition=attached_pic",
        "-of",
        "json",
    ])
    .arg(path);
    let out = media::capture_bounded(&mut cmd, Duration::from_secs(30), Some(stop))
        .map_err(|_| "无法核验原片音视频轨道")?;
    if !out.stderr.is_empty() {
        return Err("原片存在解码错误，无法合轨".into());
    }
    let doc: Value = serde_json::from_slice(&out.stdout).map_err(|_| "无法解析原片元数据")?;
    let streams = doc["streams"].as_array().ok_or("原片缺少轨道信息")?;
    let videos: Vec<&Value> = streams
        .iter()
        .filter(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] == 0)
        .collect();
    let audios: Vec<&Value> = streams
        .iter()
        .filter(|s| s["codec_type"] == "audio")
        .collect();
    if videos.len() != 1 || audios.len() > 1 || streams.len() != videos.len() + audios.len() {
        return Err("对白合轨需要单条视频轨与至多一条音轨的 MP4".into());
    }
    let v = videos[0];
    let width = parse_u32(&v["width"])?;
    let height = parse_u32(&v["height"])?;
    let frames = parse_u32(&v["nb_frames"])?;
    let fps = v["avg_frame_rate"]
        .as_str()
        .and_then(|s| s.strip_suffix("/1"))
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|n| (12..=60).contains(n))
        .ok_or("对白合轨需要 12 至 60 的整数恒定帧率原片")?;
    if width != clip.width
        || height != clip.height
        || !(32..=2048).contains(&width)
        || !(32..=2048).contains(&height)
        || !width.is_multiple_of(2)
        || !height.is_multiple_of(2)
        || !(2..=MAX_FRAMES).contains(&frames)
    {
        return Err("原片画幅或帧数超出对白合轨支持范围".into());
    }
    let has_audio = if let Some(a) = audios.first() {
        a["codec_name"] == "aac" && parse_u32(&a["channels"]).is_ok_and(|c| (1..=8).contains(&c))
    } else {
        false
    };
    Ok(ProbedVideo {
        width,
        height,
        fps,
        frames,
        has_audio,
    })
}

fn pcm_peak(bytes: &[u8]) -> u16 {
    let mut peak = 0u16;
    for chunk in bytes.as_chunks::<2>().0 {
        let v = i16::from_le_bytes(*chunk).unsigned_abs();
        if v > peak {
            peak = v;
        }
    }
    peak
}

/// Silence-friendly output verification (never uses `Ambience::check_coverage`,
/// which rejects sparse dialogue pauses). Checks stream geometry, exact frame
/// count, 48 kHz stereo AAC output, decoded length, and energy inside active lines.
fn verify_mixed_output(
    root: &Path,
    out_path: &Path,
    info: &ProbedVideo,
    total_samples: u64,
    lines: &[FrozenDialogueLine],
    stop: &AtomicBool,
) -> Result<()> {
    check_stop(stop)?;
    let mut probe = Command::new(media::binary("ffprobe"));
    probe
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-f",
            "mov",
            "-enable_drefs",
            "0",
            "-show_entries",
            "stream=codec_type,codec_name,width,height,nb_frames,sample_rate,channels",
            "-of",
            "json",
        ])
        .arg(out_path);
    let probed = media::capture_bounded(&mut probe, Duration::from_secs(30), Some(stop))
        .map_err(|_| "无法核验合轨输出的音视频轨道")?;
    let data: Value =
        serde_json::from_slice(&probed.stdout).map_err(|_| "无法解析合轨输出元数据")?;
    let streams = data["streams"].as_array().ok_or("合轨输出缺少轨道")?;
    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video")
        .ok_or("合轨输出缺少画面轨")?;
    let audio = streams
        .iter()
        .find(|s| s["codec_type"] == "audio")
        .ok_or("合轨输出缺少对白音轨")?;
    if streams.len() != 2
        || parse_u32(&video["width"])? != info.width
        || parse_u32(&video["height"])? != info.height
        || parse_u32(&video["nb_frames"])? != info.frames
        || audio["codec_name"] != "aac"
        || parse_u32(&audio["channels"])? != 2
        || parse_u32(&audio["sample_rate"])? != DIALOGUE_MIX_SAMPLE_RATE
    {
        return Err("合轨输出的画面帧数或 48 kHz 立体声音轨不符合预期".into());
    }

    let mut decoded = TempPcm::new(root, "dlgmix-verify", "pcm")?;
    let dec_path = decoded.mark_created().to_path_buf();
    let max_pcm_bytes = (total_samples + 8192) * 4;
    let mut dec_cmd = Command::new(media::binary("ffmpeg"));
    dec_cmd
        .args([
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-protocol_whitelist",
            "file",
            "-f",
            "mov",
            "-enable_drefs",
            "0",
            "-i",
        ])
        .arg(out_path)
        .args([
            "-map",
            "0:a:0",
            "-ar",
            "48000",
            "-ac",
            "2",
            "-c:a",
            "pcm_s16le",
            "-f",
            "s16le",
            "-fs",
            &max_pcm_bytes.to_string(),
            "-n",
        ])
        .arg(&dec_path);
    media::capture_bounded(&mut dec_cmd, Duration::from_secs(60), Some(stop))
        .map_err(|_| "无法解码核验合轨音轨")?;
    let pcm = read_bounded(&dec_path, max_pcm_bytes as usize)?;
    let decoded_frames = (pcm.len() / 4) as u64;
    if decoded_frames == 0 || decoded_frames + 2048 < total_samples {
        return Err("合轨音轨长度短于视频时长".into());
    }
    let has_audible_input = lines.iter().any(|l| pcm_peak(&l.pcm_44k) >= 64);
    if has_audible_input {
        let mut active_peak = 0u16;
        for line in lines {
            if pcm_peak(&line.pcm_44k) < 64 {
                continue;
            }
            let s0 = (u64::from(line.start_ms) * 48).saturating_sub(1024) as usize;
            let s1 = ((u64::from(line.end_ms) * 48) + 1024).min(decoded_frames) as usize;
            if s0 < s1 {
                active_peak = active_peak.max(pcm_peak(&pcm[s0 * 4..s1 * 4]));
            }
        }
        if active_peak == 0 {
            return Err("合轨输出在对白区间内无声音能量，已中止写入".into());
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn run_mix_ffmpeg(
    root: &Path,
    src_mp4: &Path,
    out_mp4: &Path,
    info: &ProbedVideo,
    lines: &[FrozenDialogueLine],
    ambience: Option<(&FrozenAudioTrack, i16)>,
    include_original: bool,
    original_gain_deci_db: i16,
    phone_filter_enabled: bool,
    total_samples: u64,
    copy_video: bool,
    stop: &AtomicBool,
) -> Result<()> {
    check_stop(stop)?;
    let mut temps = Vec::with_capacity(lines.len() + usize::from(ambience.is_some()));
    let mut cmd = Command::new(media::binary("ffmpeg"));
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-xerror",
        "-protocol_whitelist",
        "file",
        "-f",
        "mov",
        "-enable_drefs",
        "0",
        "-i",
    ])
    .arg(src_mp4);

    for (idx, line) in lines.iter().enumerate() {
        let mut tmp = TempPcm::new(root, &format!("dlgmix-l{idx}"), "pcm")?;
        let p = tmp.write_bytes(&line.pcm_44k)?.to_path_buf();
        cmd.args([
            "-protocol_whitelist",
            "file",
            "-format_whitelist",
            "s16le",
            "-f",
            "s16le",
            "-ar",
            "44100",
            "-ac",
        ])
        .arg(line.channels.to_string())
        .arg("-i")
        .arg(p);
        temps.push(tmp);
    }

    let amb_idx = if let Some((amb, _)) = ambience {
        let mut tmp = TempPcm::new(root, "dlgmix-amb", "pcm")?;
        let p = tmp.write_bytes(&amb.pcm_44k)?.to_path_buf();
        cmd.args([
            "-protocol_whitelist",
            "file",
            "-format_whitelist",
            "s16le",
            "-f",
            "s16le",
            "-ar",
            "44100",
            "-ac",
        ])
        .arg(amb.channels.to_string())
        .arg("-i")
        .arg(p);
        temps.push(tmp);
        Some(1 + lines.len())
    } else {
        None
    };

    let mut stages = Vec::with_capacity(lines.len() + 3);
    let mut labels = Vec::with_capacity(lines.len() + 2);
    for (idx, line) in lines.iter().enumerate() {
        let label = format!("dl{idx}");
        stages.push(line_filter_chain(
            1 + idx,
            line,
            DIALOGUE_MIX_SAMPLE_RATE,
            total_samples,
            phone_filter_enabled,
            &label,
        ));
        labels.push(label);
    }
    if include_original && info.has_audio {
        let vol = if original_gain_deci_db != 0 {
            format!(",volume={:.1}dB", f64::from(original_gain_deci_db) / 10.0)
        } else {
            String::new()
        };
        stages.push(format!(
            "[0:a:0]aresample=48000:first_pts=0,aformat=sample_fmts=fltp:channel_layouts=stereo{vol},\
             apad=whole_len={total_samples},atrim=start_sample=0:end_sample={total_samples},\
             asetpts=PTS-STARTPTS[orig]"
        ));
        labels.push("orig".into());
    }
    if let (Some(idx), Some((_, gain))) = (amb_idx, ambience) {
        let vol = if gain != 0 {
            format!(",volume={:.1}dB", f64::from(gain) / 10.0)
        } else {
            String::new()
        };
        stages.push(format!(
            "[{idx}:a]aresample=48000:first_pts=0,aformat=sample_fmts=fltp:channel_layouts=stereo{vol},\
             apad=whole_len={total_samples},atrim=start_sample=0:end_sample={total_samples},\
             asetpts=PTS-STARTPTS[amb]"
        ));
        labels.push("amb".into());
    }
    stages.push(mix_limiter_stage(&labels, total_samples, "sound"));
    let filter_complex = stages.join(";");

    cmd.args(["-filter_complex", &filter_complex, "-map", "0:v:0"]);
    if copy_video {
        cmd.args(["-c:v", "copy"]);
    } else {
        cmd.args([
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-crf",
            "14",
            "-bf",
            "0",
            "-g",
            &info.fps.to_string(),
            "-pix_fmt",
            "yuv420p",
            "-r",
            &info.fps.to_string(),
            "-fps_mode",
            "cfr",
        ]);
    }
    cmd.args([
        "-map",
        "[sound]",
        "-c:a",
        "aac",
        "-ar",
        "48000",
        "-ac",
        "2",
        "-b:a",
        "192k",
        "-movie_timescale",
        "48000",
        "-map_metadata",
        "-1",
        "-map_metadata:s",
        "-1",
        "-map_chapters",
        "-1",
        "-movflags",
        "+faststart",
        "-fs",
        &MAX_VIDEO_BYTES.to_string(),
        "-n",
    ])
    .arg(out_mp4);

    let res = media::capture_bounded(&mut cmd, Duration::from_secs(300), Some(stop))
        .map_err(|_| "本地对白合轨渲染失败或已取消")?;
    drop(temps);
    if !res.stderr.is_empty() {
        return Err("本地对白合轨出现媒体错误".into());
    }
    Ok(())
}

fn commit_mix_mp4(root: &Path, temp_mp4: &Path, stop: &AtomicBool) -> Result<(PendingVideo, String)> {
    check_stop(stop)?;
    let bytes = read_bounded(temp_mp4, MAX_VIDEO_BYTES)?;
    let digest = sha256_hex(&bytes);
    checked_subdir(root, Path::new(MEDIA)).map_err(|_| "项目素材目录不可用")?;
    let rel = Path::new(MEDIA).join(format!("dialogue-mix-{}.mp4", uid()));
    for suffix in ["preview.mp4", "display.mp4", "poster.png"] {
        if check_safe_existing_file(root, &rel.with_extension(suffix))?.is_some() {
            return Err("合轨结果路径被占用".into());
        }
    }
    let mut file = File::create_new(root.join(&rel)).map_err(|_| "无法保存对白合轨结果")?;
    let pending = PendingVideo {
        root: root.to_path_buf(),
        rel,
        attached: AtomicBool::new(false),
    };
    let written = file.write_all(&bytes).and_then(|_| file.sync_all());
    drop(file);
    written.map_err(|_| "写入对白合轨结果失败")?;
    check_stop(stop)?;
    Ok((pending, digest))
}

#[allow(clippy::too_many_arguments)]
fn assemble_mix(
    root: PathBuf,
    req: DialogueMix,
    original: Clip,
    original_bytes: Vec<u8>,
    original_sha256: String,
    lines: Vec<FrozenDialogueLine>,
    ambience: Option<(FrozenAudioTrack, i16)>,
    audio_checks: Vec<FrozenAudioCheck>,
    stop: &AtomicBool,
) -> Result<ResultMedia> {
    let mut src_tmp = TempPcm::new(&root, "dlgmix-src", "mp4")?;
    let src_path = src_tmp.write_bytes(&original_bytes)?.to_path_buf();
    drop(original_bytes);
    let info = probe_video(&src_path, &original, stop)?;
    let exact_dur_ms = ((u64::from(info.frames) * 1000).div_ceil(u64::from(info.fps))) as u32;
    let clamped_lines: Vec<FrozenDialogueLine> = lines
        .into_iter()
        .map(|mut l| {
            if l.start_ms >= exact_dur_ms {
                return Err(format!(
                    "对白句 #{} 起始时间 ({} ms) 超出原片时长 ({} ms)",
                    l.line_id, l.start_ms, exact_dur_ms
                ));
            }
            l.end_ms = l.end_ms.min(exact_dur_ms);
            Ok(l)
        })
        .collect::<Result<_>>()?;
    let total_samples =
        (u64::from(info.frames) * u64::from(DIALOGUE_MIX_SAMPLE_RATE)).div_ceil(u64::from(info.fps));
    let amb_ref = ambience.as_ref().map(|(t, g)| (t, *g));
    let kept_original_audio = req.include_original_audio && info.has_audio;

    let before_packets = packet_verify::probe_h264_packets(&src_path, info.fps, info.frames, stop);
    let mut out_copy = TempPcm::new(&root, "dlgmix-copy", "mp4")?;
    let mut out_enc = TempPcm::new(&root, "dlgmix-enc", "mp4")?;
    let (final_tmp_path, copied_video) = if let Some(ref before) = before_packets {
        let p = out_copy.mark_created().to_path_buf();
        let copy_ok = run_mix_ffmpeg(
            &root,
            &src_path,
            &p,
            &info,
            &clamped_lines,
            amb_ref,
            kept_original_audio,
            req.original_gain_deci_db,
            req.phone_filter_enabled,
            total_samples,
            true,
            stop,
        )
        .is_ok()
            && packet_verify::probe_h264_packets(&p, info.fps, info.frames, stop).as_ref()
                == Some(before)
            && verify_mixed_output(&root, &p, &info, total_samples, &clamped_lines, stop).is_ok();
        if copy_ok {
            (p, true)
        } else {
            let p2 = out_enc.mark_created().to_path_buf();
            run_mix_ffmpeg(
                &root,
                &src_path,
                &p2,
                &info,
                &clamped_lines,
                amb_ref,
                kept_original_audio,
                req.original_gain_deci_db,
                req.phone_filter_enabled,
                total_samples,
                false,
                stop,
            )?;
            verify_mixed_output(&root, &p2, &info, total_samples, &clamped_lines, stop)?;
            (p2, false)
        }
    } else {
        let p2 = out_enc.mark_created().to_path_buf();
        run_mix_ffmpeg(
            &root,
            &src_path,
            &p2,
            &info,
            &clamped_lines,
            amb_ref,
            kept_original_audio,
            req.original_gain_deci_db,
            req.phone_filter_enabled,
            total_samples,
            false,
            stop,
        )?;
        verify_mixed_output(&root, &p2, &info, total_samples, &clamped_lines, stop)?;
        (p2, false)
    };

    let (pending, output_hash) = commit_mix_mp4(&root, &final_tmp_path, stop)?;
    let mut clip = media::inspect_video(&root, pending.rel.clone(), uid())?;
    check_stop(stop)?;
    let phone_count = clamped_lines
        .iter()
        .filter(|l| req.phone_filter_enabled && l.delivery == DialogueDelivery::PhoneLine)
        .count();
    let mode_tag = if copied_video { "画面无损" } else { "重编画面" };
    let phone_tag = if phone_count > 0 {
        format!(" · 电话滤波 {phone_count}句")
    } else {
        String::new()
    };
    clip.prompt = Some(format!(
        "{MIX_LABEL}{}句{phone_tag} · {mode_tag}",
        clamped_lines.len()
    ));
    let line_records = clamped_lines
        .iter()
        .map(|l| DialogueMixLineRecord {
            line_id: l.line_id,
            speaker_node_id: l.speaker_node_id,
            delivery: l.delivery,
            audio_node_id: l.check.node_id,
            audio_asset_id: l.check.asset_id,
            start_ms: l.start_ms,
            end_ms: l.end_ms,
            start_sample: u64::from(l.start_ms) * u64::from(DIALOGUE_MIX_SAMPLE_RATE) / 1000,
            phone_filtered: req.phone_filter_enabled && l.delivery == DialogueDelivery::PhoneLine,
            gain_deci_db: l.gain_deci_db,
        })
        .collect();
    clip.dialogue_mix = Some(Box::new(DialogueMixRecord {
        source_take_id: original.id,
        source_sha256: original_sha256.clone(),
        fps: info.fps,
        frames: info.frames,
        sample_rate: DIALOGUE_MIX_SAMPLE_RATE,
        copied_video,
        kept_original_audio,
        ambience_node_id: ambience.as_ref().map(|(a, _)| a.check.node_id),
        lines: line_records,
    }));

    Ok(ResultMedia::DialogueMix(Box::new(DialogueMixResult {
        node_id: req.node_id,
        original,
        original_sha256,
        audio_checks,
        clip,
        pending,
        output_hash,
    })))
}

impl Session {
    /// Local-only 48 kHz sample-accurate multi-track dialogue mix onto a video
    /// take. Appends a new candidate without modifying the main take.
    pub fn video_dialogue_mix(&mut self, req: DialogueMix) -> Result<Id> {
        req.validate()?;
        if self.storage.project.is_none() {
            return Err("请先打开可写项目".into());
        }
        media::check_helpers()?;
        self.jobs.admission(req.node_id)?;
        let node = self.node(req.node_id)?;
        if node.kind != Kind::Video || node.roll.main().is_none() {
            return Err("对白合轨需要已有主片的视频节点".into());
        }
        let original = node
            .roll
            .clip(req.take_id)
            .ok_or("未找到指定的视频候选")?
            .clone();
        let track = node
            .dialogue
            .as_deref()
            .ok_or("该视频节点尚未配置对白轨")?;
        let amb_node_id = req.ambience_node_id.or(track.ambience_node_id);
        let amb_gain = req
            .ambience_gain_deci_db
            .or(track.ambience_gain_deci_db)
            .unwrap_or(DEFAULT_AMBIENCE_GAIN_DECI_DB);
        if !(MIN_AMBIENCE_GAIN_DECI_DB..=MAX_AMBIENCE_GAIN_DECI_DB).contains(&amb_gain) {
            return Err("环境声增益需在 -36.0 dB 至 +6.0 dB 之间".into());
        }
        let approx_dur_ms = ((original.duration * 1000.0).ceil() as u32)
            .clamp(MIN_PREPARE_DURATION_MS, MAX_DIALOGUE_MS);
        let frozen_lines =
            select_and_freeze_lines(self, req.node_id, req.line_ids.as_deref(), approx_dur_ms)?;
        let mut audio_checks: Vec<FrozenAudioCheck> =
            frozen_lines.iter().map(|l| l.check.clone()).collect();
        let ambience = match amb_node_id {
            Some(aid) => {
                let track = freeze_single_audio(self, aid, "环境声")?;
                audio_checks.push(track.check.clone());
                Some((track, amb_gain))
            }
            None => None,
        };
        let original_bytes = read_clip_bytes(&self.root, &original)?;
        let original_sha256 = sha256_hex(&original_bytes);
        let root = self.root.clone();
        let node_id = req.node_id;
        let id = uid();
        let stop = Arc::new(AtomicBool::new(false));
        let worker = stop.clone();
        self.jobs.note("正在进行 48 kHz 本地对白合轨…");
        self.jobs.start(
            id,
            stop,
            Destination::DialogueMix(node_id),
            self.wake.clone(),
            move || {
                assemble_mix(
                    root,
                    req,
                    original,
                    original_bytes,
                    original_sha256,
                    frozen_lines,
                    ambience,
                    audio_checks,
                    &worker,
                )
            },
        );
        Ok(id)
    }

    pub(crate) fn publish_dialogue_mix(
        &mut self,
        result: DialogueMixResult,
    ) -> Result<(Id, Option<Id>, &'static str)> {
        if self.storage.project.is_none() {
            return Err("请先打开可写项目".into());
        }
        let node = self.node(result.node_id)?;
        if node.kind != Kind::Video || node.roll.clip(result.original.id) != Some(&result.original)
        {
            return Err("原片候选已改变，未添加对白合轨候选".into());
        }
        if sha256_hex(&read_clip_bytes(&self.root, &result.original)?) != result.original_sha256 {
            return Err("原片文件在合轨期间发生改变，未添加候选".into());
        }
        for check in &result.audio_checks {
            check.verify(self, "合轨")?;
        }
        if sha256_hex(&read_clip_bytes(&self.root, &result.clip)?) != result.output_hash {
            return Err("合轨输出文件已改变，未添加候选".into());
        }
        let before = self.node(result.node_id)?.clone();
        let take = result.clip.id;
        let rel = result.clip.file.clone();
        let copied = result
            .clip
            .dialogue_mix
            .as_deref()
            .is_some_and(|m| m.copied_video);
        if !self.board.receive(result.node_id, result.clip) {
            return Err("未能将对白合轨加入原节点".into());
        }
        self.record(Change::Replace(Box::new(before)));
        result.pending.attached.store(true, Ordering::Release);
        self.jobs.ready_posters.push(rel);
        Ok((
            result.node_id,
            Some(take),
            if copied {
                "已添加对白合轨候选（画面逐包无损，主片不变）"
            } else {
                "已添加对白合轨候选（主片不变）"
            },
        ))
    }
}
