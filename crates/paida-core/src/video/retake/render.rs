//! Normalize and retime the insert only. The soundtrack always comes from
//! the original candidate and is verified before a result can be attached.
use super::{
    files::{MAX_BYTES, Scratch, Temp},
    probe::Video,
    *,
};
use crate::stage::read_bounded;
use std::{env, path::PathBuf, process::Command, time::Duration};

const SPLICED_AUDIO_RATE: u32 = 48_000;
const SPLICED_CROSSFADE_FRAMES: usize = 240; // 5 ms at 48 kHz, strictly inside [start, end)

pub(super) fn run(cmd: &mut Command, out: &Temp, stop: &AtomicBool) -> Result<()> {
    check(stop)?;
    cmd.args([
        "-movflags",
        "+faststart",
        "-fs",
        &MAX_BYTES.to_string(),
        "-n",
    ])
    .arg(out.unused()?);
    let result = media::capture_bounded(cmd, Duration::from_secs(480), Some(stop))
        .map_err(|_| "合成补拍画面失败或已停止，原片未改动")?;
    check(stop)?;
    if !result.stderr.is_empty() {
        return Err("合成时出现媒体错误，未添加候选".into());
    }
    Ok(())
}

pub(super) fn command() -> Command {
    ffmpeg(media::binary("ffmpeg"))
}

fn ffmpeg(program: PathBuf) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(["-nostdin", "-v", "error", "-xerror"]);
    cmd
}

// Resolve the tool in the parent process before setting the child's
// working directory. Never search the media directory for an executable.
fn absolute_tool(program: PathBuf, paths: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    if program.is_absolute() {
        return Some(program);
    }
    if program.components().count() != 1 {
        return program.canonicalize().ok();
    }
    env::split_paths(paths?)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(&program))
        .find(|file| file.is_file())
}

pub(super) fn concat_command(directory: &Path) -> Result<Command> {
    let path = env::var_os("PATH");
    let program = absolute_tool(media::binary("ffmpeg"), path.as_deref())
        .filter(|file| file.is_absolute() && file.is_file())
        .ok_or("无法在补拍目录外定位媒体工具")?;
    let child = directory.canonicalize().map_err(|_| "补拍暂存目录不可用")?;
    if program
        .canonicalize()
        .map_err(|_| "无法确认媒体工具路径")?
        .starts_with(child)
    {
        return Err("媒体工具不能位于补拍暂存目录".into());
    }
    let mut cmd = ffmpeg(program);
    cmd.current_dir(directory);
    Ok(cmd)
}

fn encode(cmd: &mut Command, base: &Video, quality: &str) {
    cmd.args([
        "-c:v",
        "libx264",
        "-preset",
        "medium",
        "-threads",
        "4",
        "-crf",
        quality,
        "-bf",
        "0",
        "-g",
        &base.fps.to_string(),
        "-pix_fmt",
        "yuv420p",
        "-color_range",
        base.range(),
        "-color_primaries",
        base.primaries.as_deref().unwrap_or("unknown"),
        "-color_trc",
        base.transfer.as_deref().unwrap_or("unknown"),
        "-colorspace",
        base.matrix.as_deref().unwrap_or("unknown"),
        "-r",
        &base.fps.to_string(),
        "-fps_mode",
        "cfr",
        "-video_track_timescale",
        &base.clock.to_string(),
    ]);
}

pub(super) fn map_audio(cmd: &mut Command, base: &Video) {
    cmd.args([
        "-map_metadata",
        "-1",
        "-map_metadata:s",
        "-1",
        "-map_chapters",
        "-1",
    ]);
    if let Some(rate) = base.audio_rate {
        cmd.args([
            "-map",
            "1:a:0",
            "-c:a",
            "copy",
            "-movie_timescale",
            &rate.to_string(),
        ]);
    } else {
        cmd.arg("-an");
    }
}

pub(super) fn add_spliced_audio_input(cmd: &mut Command, pcm: &Temp) -> Result<()> {
    cmd.args([
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        "s16le",
        "-f",
        "s16le",
        "-ar",
        "48000",
        "-ac",
        "2",
        "-i",
    ])
    .arg(pcm.path()?);
    Ok(())
}

pub(super) fn map_spliced_audio(cmd: &mut Command, input_index: usize) {
    cmd.args([
        "-map_metadata",
        "-1",
        "-map_metadata:s",
        "-1",
        "-map_chapters",
        "-1",
        "-map",
        &format!("{input_index}:a:0"),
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
    ]);
}

fn decode_pcm_48k_stereo(
    dir: &Scratch,
    media_file: &Temp,
    max_frames: usize,
    stop: &AtomicBool,
) -> Result<Vec<i16>> {
    check(stop)?;
    let out = dir.file("pcm")?;
    let max_bytes = max_frames.saturating_add(16_384).saturating_mul(4);
    let mut cmd = command();
    probe::mov(&mut cmd, &media_file.path()?);
    cmd.args([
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
        &max_bytes.to_string(),
        "-n",
    ])
    .arg(out.unused()?);
    let res = media::capture_bounded(&mut cmd, Duration::from_secs(120), Some(stop))
        .map_err(|_| "无法解码补拍音轨，请检查素材音轨完整性")?;
    check(stop)?;
    if !res.stderr.is_empty() {
        return Err("解码补拍音轨时出现媒体错误".into());
    }
    let bytes = read_bounded(&out.path()?, max_bytes)?;
    let samples = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| i16::from_le_bytes(*c))
        .collect::<Vec<_>>();
    Ok(samples)
}

fn resample_stereo_linear(src: &[i16], src_frames: usize, dst_frames: usize) -> Vec<i16> {
    if src_frames == dst_frames {
        return src[..dst_frames * 2].to_vec();
    }
    let mut dst = vec![0i16; dst_frames * 2];
    if src_frames == 0 || dst_frames == 0 {
        return dst;
    }
    if src_frames == 1 || dst_frames == 1 {
        for i in 0..dst_frames {
            dst[i * 2] = src[0];
            dst[i * 2 + 1] = src[1];
        }
        return dst;
    }
    let scale = (src_frames - 1) as f64 / (dst_frames - 1) as f64;
    for i in 0..dst_frames {
        let pos = i as f64 * scale;
        let idx = (pos.floor() as usize).min(src_frames - 1);
        let next = (idx + 1).min(src_frames - 1);
        let frac = pos - idx as f64;
        for ch in 0..2 {
            let a = f64::from(src[idx * 2 + ch]);
            let b = f64::from(src[next * 2 + ch]);
            dst[i * 2 + ch] = (a + (b - a) * frac).round().clamp(-32768.0, 32767.0) as i16;
        }
    }
    dst
}

fn build_spliced_audio(
    dir: &Scratch,
    original: &Temp,
    patch: &Temp,
    edit: &Retake,
    base: &Video,
    detail: &Video,
    stop: &AtomicBool,
) -> Result<Temp> {
    if !detail.has_audio {
        return Err("补拍素材缺少音轨，无法替换区间音频，请改用保留原片音轨".into());
    }
    let sr = u64::from(SPLICED_AUDIO_RATE);
    let total_frames = (u64::from(base.frames) * sr).div_ceil(u64::from(base.fps)) as usize;
    let start_frame = ((u64::from(edit.start) * sr) / u64::from(base.fps)) as usize;
    let end_frame = (((u64::from(edit.end) * sr) / u64::from(base.fps)) as usize).min(total_frames);
    let win_frames = end_frame.saturating_sub(start_frame);
    if win_frames == 0 {
        return Err("补拍区间时长不足，无法替换区间音频".into());
    }
    let mut out = if base.has_audio {
        let mut decoded = decode_pcm_48k_stereo(dir, original, total_frames, stop)?;
        decoded.resize(total_frames * 2, 0);
        decoded
    } else {
        vec![0i16; total_frames * 2]
    };

    let patch_total_frames = (u64::from(detail.frames) * sr).div_ceil(u64::from(detail.fps)) as usize;
    let patch_full = decode_pcm_48k_stereo(dir, patch, patch_total_frames, stop)?;
    let p_start = ((u64::from(edit.patch_start) * sr) / u64::from(detail.fps)) as usize;
    let p_end = ((u64::from(edit.patch_end) * sr) / u64::from(detail.fps)) as usize;
    let p_len = p_end.saturating_sub(p_start).max(1);
    let mut patch_slice = vec![0i16; p_len * 2];
    let avail_frames = patch_full.len() / 2;
    if p_start < avail_frames {
        let copy_frames = (avail_frames - p_start).min(p_len);
        patch_slice[..copy_frames * 2]
            .copy_from_slice(&patch_full[p_start * 2..(p_start + copy_frames) * 2]);
    }
    let inserted = resample_stereo_linear(&patch_slice, p_len, win_frames);

    // Strictly touch ONLY [start_frame, end_frame); samples outside remain bit-exact.
    let xf = SPLICED_CROSSFADE_FRAMES.min(win_frames / 4);
    for i in 0..win_frames {
        let w = if start_frame > 0 && xf > 0 && i < xf {
            (i + 1) as f64 / (xf + 1) as f64
        } else if end_frame < total_frames && xf > 0 && win_frames - 1 - i < xf {
            (win_frames - i) as f64 / (xf + 1) as f64
        } else {
            1.0
        };
        let dst_idx = (start_frame + i) * 2;
        for ch in 0..2 {
            let b = f64::from(out[dst_idx + ch]);
            let p = f64::from(inserted[i * 2 + ch]);
            out[dst_idx + ch] = (b * (1.0 - w) + p * w).round().clamp(-32768.0, 32767.0) as i16;
        }
    }

    let mut bytes = Vec::with_capacity(out.len() * 2);
    for sample in out {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    let temp = dir.file("pcm")?;
    temp.write(&bytes)?;
    Ok(temp)
}

/// Crop centrally to the destination aspect ratio before expanding. This
/// also bounds memory for unusually wide or tall source material.
fn canvas(base: &Video, src: &Video) -> String {
    let (w, h) = (base.width, base.height);
    let cw = (src.width.min(src.height * w / h) & !1).max(2);
    let ch = (src.height.min(src.width * h / w) & !1).max(2);
    let sar = u8::from(base.sar);
    format!(
        "crop={cw}:{ch},scale={w}:{h}:flags=lanczos:in_color_matrix={}:out_color_matrix={}:in_range={}:out_range={},setsar={sar},format=yuv420p,setparams=color_primaries={}:color_trc={}:colorspace={}:range={}",
        src.space(),
        base.space(),
        src.range(),
        base.range(),
        base.primaries.as_deref().unwrap_or("unknown"),
        base.transfer.as_deref().unwrap_or("unknown"),
        base.matrix.as_deref().unwrap_or("unknown"),
        base.range()
    )
}

/// At output frame j, choose round(j*(in-1)/(out-1)). A source frame i
/// begins at ceil((2*i-1)*(out-1)/(2*(in-1))). FFmpeg's fps filter rounds
/// those exact integer timestamps up, including when several frames coincide.
/// Pad only to keep the selected last picture available for the final sample.
fn patch_filter(base: &Video, src: &Video, edit: &Retake) -> String {
    let (a, b) = (edit.patch_start, edit.patch_end);
    let frames = edit.end - edit.start;
    let fps = base.fps;
    let clock = if b - a == frames {
        format!("settb=1/{fps},setpts=N")
    } else {
        let tick = fps * 2 * (b - a - 1);
        let last = frames - 1;
        format!(
            "settb=1/{tick},setpts='max(0,(2*N-1)*{last})',tpad=stop_mode=clone:stop=1,fps={fps}:round=up,trim=end_frame={frames},settb=1/{fps},setpts=N"
        )
    };
    format!(
        "trim=start_frame={a}:end_frame={b},{clock},{}",
        canvas(base, src)
    )
}

/// Only the selected insert is sampled. All other source frames are emitted
/// once in the same order, even when the source uses B-frames or an edit ends
/// between independent access points.
fn graph(base: &Video, edit: &Retake, patch: &str) -> String {
    let mut stages = Vec::new();
    let mut frames = String::new();
    let before = edit.start > 0;
    let after = edit.end < base.frames;
    let (left, right) = if before && after {
        stages.push("[1:v:0]split[leading][trailing]".into());
        ("[leading]", "[trailing]")
    } else {
        ("[1:v:0]", "[1:v:0]")
    };
    let fps = base.fps;
    if before {
        stages.push(format!(
            "{left}trim=end_frame={},settb=1/{fps},setpts=N[before]",
            edit.start
        ));
        frames.push_str("[before]");
    }
    stages.push(format!("[0:v:0]{patch}[insert]"));
    frames.push_str("[insert]");
    if after {
        stages.push(format!(
            "{right}trim=start_frame={},settb=1/{fps},setpts=N[after]",
            edit.end
        ));
        frames.push_str("[after]");
    }
    let count = 1 + u8::from(before) + u8::from(after);
    let sar = u8::from(base.sar);
    stages.push(format!(
        "{frames}concat=n={count}:v=1:a=0,settb=1/{fps},setpts=N,setsar={sar}[video]"
    ));
    stages.join(";")
}

pub(super) fn encode_insert(
    dir: &Scratch,
    patch: &Temp,
    base: &Video,
    filter: &str,
    stop: &AtomicBool,
) -> Result<Temp> {
    let mut cmd = command();
    probe::mov(&mut cmd, &patch.path()?);
    cmd.args([
        "-map",
        "0:v:0",
        "-vf",
        filter,
        "-an",
        "-map_metadata",
        "-1",
        "-map_metadata:s",
        "-1",
        "-map_chapters",
        "-1",
    ]);
    encode(&mut cmd, base, "16");
    let output = dir.file("mp4")?;
    run(&mut cmd, &output, stop)?;
    Ok(output)
}

fn verify(
    output: &Temp,
    base: &Video,
    audio_mode: RetakeAudioMode,
    original_sound: &Option<serde_json::Value>,
    stop: &AtomicBool,
) -> Result<()> {
    let path = output.path()?;
    let actual = probe::inspect(&path, stop)?;
    match audio_mode {
        RetakeAudioMode::KeepOriginal => {
            if !base.same_canvas(&actual) {
                return Err("合成结果与原片的尺寸、帧数、帧率或色彩不符".into());
            }
            if let Some(expected) = original_sound
                && &probe::sound(&path, stop)? != expected
            {
                return Err("合成结果的原声音轨有变化，未添加候选".into());
            }
        }
        RetakeAudioMode::ReplaceWindowFromPatch => {
            if !base.same_picture(&actual)
                || !actual.has_audio
                || actual.audio_rate != Some(SPLICED_AUDIO_RATE)
            {
                return Err("合成结果的画面或 48 kHz 区间替音频轨道不符合预期".into());
            }
            probe::sound(&path, stop)?;
        }
    }
    Ok(())
}

pub(super) fn replace(
    dir: &Scratch,
    original: &Temp,
    patch: &Temp,
    edit: &Retake,
    base: &Video,
    detail: &Video,
    stop: &AtomicBool,
) -> Result<(Temp, bool)> {
    if !base.accepts(detail) {
        return Err("原片和补拍素材的色域或传递曲线不一致，请统一为同一 SDR 标准".into());
    }
    let (audio, spliced_audio) = match edit.audio_mode {
        RetakeAudioMode::KeepOriginal => (
            if base.has_audio {
                Some(probe::sound(&original.path()?, stop)?)
            } else {
                None
            },
            None,
        ),
        RetakeAudioMode::ReplaceWindowFromPatch => (
            None,
            Some(build_spliced_audio(
                dir, original, patch, edit, base, detail, stop,
            )?),
        ),
    };
    let filter = patch_filter(base, detail, edit);
    if let Some(output) = splice::try_copy(
        dir,
        original,
        patch,
        edit,
        base,
        &filter,
        spliced_audio.as_ref(),
        stop,
    ) && verify(&output, base, edit.audio_mode, &audio, stop).is_ok()
    {
        return Ok((output, true));
    }
    check(stop)?;
    let mut cmd = command();
    probe::mov(&mut cmd, &patch.path()?);
    probe::mov(&mut cmd, &original.path()?);
    if let Some(pcm) = spliced_audio.as_ref() {
        add_spliced_audio_input(&mut cmd, pcm)?;
    }
    let filter = graph(base, edit, &filter);
    cmd.args(["-filter_complex", &filter, "-map", "[video]"]);
    if spliced_audio.is_some() {
        map_spliced_audio(&mut cmd, 2);
    } else {
        map_audio(&mut cmd, base);
    }
    // A compatible high-quality encode keeps arbitrary non-keyframe cuts
    // editable and playable on AVFoundation, Media Foundation and GStreamer.
    encode(&mut cmd, base, "12");
    let output = dir.file("mp4")?;
    run(&mut cmd, &output, stop)?;
    verify(&output, base, edit.audio_mode, &audio, stop)?;
    Ok((output, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_directory_cannot_supply_a_bare_executable_name() {
        let executable = env::current_exe().unwrap();
        let bare = PathBuf::from(executable.file_name().unwrap());
        let relative = env::join_paths([Path::new("."), Path::new("bin")]).unwrap();
        assert_eq!(absolute_tool(bare.clone(), Some(&relative)), None);
        assert_eq!(absolute_tool(bare.clone(), None), None);
        let paths = env::join_paths([Path::new("."), executable.parent().unwrap()]).unwrap();
        assert_eq!(
            absolute_tool(bare, Some(&paths)).as_ref(),
            Some(&executable)
        );
        assert_eq!(absolute_tool(executable.clone(), None), Some(executable));
    }
}
