//! Normalize each shot to explicit frame boundaries and its sound to the
//! corresponding 48 kHz sample boundaries. Concatenate picture and sound
//! separately, then mix the parallel project lanes at the common origin.
use super::*;
use files::{Temp, check};
use serde_json::Value;
use std::{path::Path, process::Command, time::Duration};

fn decoded_input(cmd: &mut Command, matroska: bool, path: &Path) {
    cmd.args([
        "-protocol_whitelist",
        "file",
        "-max_pixels",
        "16777216",
        "-threads",
        "1",
    ]);
    if matroska {
        cmd.args(["-f", "matroska"]);
    } else {
        cmd.args(["-f", "mov", "-enable_drefs", "0"]);
    }
    cmd.arg("-i").arg(path);
}

fn probe(path: &Path, matroska: bool, stop: &AtomicBool) -> Result<Value> {
    check(stop)?;
    let mut cmd = Command::new(media::binary("ffprobe"));
    cmd.args(["-v","error","-show_entries",
        "stream=codec_type,codec_name,width,height,channels,sample_rate,duration,start_time,nb_frames,avg_frame_rate:stream_side_data=rotation:format=duration",
        "-of","json"]);
    decoded_input(&mut cmd, matroska, path);
    let output = media::capture_bounded(&mut cmd, Duration::from_secs(25), Some(stop))
        .map_err(|_| "无法核对视频轨道，请检查媒体格式")?;
    serde_json::from_slice(&output.stdout).map_err(|_| "视频轨道信息不可用".into())
}

fn seconds(value: &Value) -> Option<f64> {
    value
        .as_str()?
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}
fn streams(doc: &Value) -> Result<(&Value, Option<&Value>)> {
    let tracks = doc["streams"].as_array().ok_or("缺少视频轨道")?;
    let mut picture = tracks.iter().filter(|s| s["codec_type"] == "video");
    let mut sound = tracks.iter().filter(|s| s["codec_type"] == "audio");
    let first = picture.next().ok_or("原片缺少画面")?;
    let audio = sound.next();
    if picture.next().is_some() || sound.next().is_some() {
        return Err("导出需要每段素材有一条画面，至多一条原声音轨".into());
    }
    Ok((first, audio))
}
fn inspect(video: &Video, path: &Path, stop: &AtomicBool) -> Result<bool> {
    let data = probe(path, video.matroska, stop)?;
    let (v, a) = streams(&data)?;
    let mut size = [
        v["width"].as_u64().unwrap_or_default() as u32,
        v["height"].as_u64().unwrap_or_default() as u32,
    ];
    let angle = v["side_data_list"][0]["rotation"]
        .as_i64()
        .unwrap_or_default();
    if angle.rem_euclid(180) == 90 {
        size.swap(0, 1);
    }
    let duration = seconds(&data["format"]["duration"]).ok_or("原片缺少可核对的时长")?;
    if size != video.size || (duration - video.seconds).abs() > 0.15 {
        return Err("原片与项目记录的画幅或时长不一致，请重新导入".into());
    }
    if a.is_some_and(|s| !(1..=8).contains(&s["channels"].as_u64().unwrap_or(0))) {
        return Err("不支持当前原片的声道布局".into());
    }
    Ok(a.is_some())
}

fn samples(frames: u32) -> u32 {
    frames * (SAMPLE_RATE / FPS)
}

fn audio_chain(input: Option<usize>, frames: u32, label: &str) -> String {
    let n = samples(frames);
    let source = if let Some(index) = input {
        format!(
            "[{index}:a:0]aresample={SAMPLE_RATE}:async=1:first_pts=0,aformat=sample_fmts=fltp:channel_layouts=stereo"
        )
    } else {
        format!("anullsrc=r={SAMPLE_RATE}:cl=stereo")
    };
    format!("{source},apad=whole_len={n},atrim=end_sample={n},asetpts=N/SR/TB[{label}]")
}

fn graph(plan: &Plan, embedded: &[bool]) -> (String, bool) {
    let [w, h] = plan.size;
    let mut filters = Vec::new();
    let mut images = String::new();
    let mut sound = String::new();
    let mut mix = Vec::new();
    let count = plan.videos.len();
    let keep_original = !plan.request.mute_original_audio && embedded.contains(&true);
    for (i, clip) in plan.videos.iter().enumerate() {
        let frames = clip.frames;
        filters.push(format!(
            "[{i}:v:0]setpts=PTS-STARTPTS,fps={FPS},scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1,format=yuv420p,tpad=stop_mode=clone:stop=6,trim=end_frame={frames},setpts=N/({FPS}*TB)[v{i}]"
        ));
        images.push_str(&format!("[v{i}]"));
        if keep_original {
            filters.push(audio_chain(
                embedded[i].then_some(i),
                frames,
                &format!("a{i}"),
            ));
            sound.push_str(&format!("[a{i}]"));
        }
    }
    // Continue on black if the final seconds consist solely of audio.
    let tail = plan.frames - plan.pictures;
    filters.push(format!("{images}concat=n={count}:v=1:a=0,fps={FPS},tpad=stop_mode=add:stop={tail}:color=black,trim=end_frame={},setpts=N/({FPS}*TB)[video]",plan.frames));
    let length = samples(plan.frames);
    if keep_original {
        filters.push(format!("{sound}concat=n={count}:v=0:a=1,apad=whole_len={length},atrim=end_sample={length},asetpts=N/SR/TB[original]"));
        mix.push("[original]".to_owned());
    }
    for (i, _) in plan.lanes.iter().enumerate() {
        filters.push(audio_chain(
            Some(count + i),
            plan.frames,
            &format!("lane{i}"),
        ));
        mix.push(format!("[lane{i}]"));
    }
    if !mix.is_empty() {
        let inputs = mix.len();
        let prefix = mix.concat();
        let method = if inputs > 1 {
            format!("amix=inputs={inputs}:duration=longest:dropout_transition=0:normalize=1")
        } else {
            "anull".into()
        };
        filters.push(format!(
            "{prefix}{method},atrim=end_sample={length},asetpts=N/SR/TB[sound]"
        ));
    }
    (filters.join(";"), !mix.is_empty())
}

fn verify(plan: &Plan, path: &Path, has_audio: bool, stop: &AtomicBool) -> Result<()> {
    let output = probe(path, false, stop)?;
    let (v, a) = streams(&output)?;
    let duration = f64::from(plan.frames) / f64::from(FPS);
    let frames = v["nb_frames"].as_str().and_then(|x| x.parse::<u32>().ok());
    if frames != Some(plan.frames)
        || v["codec_name"] != "h264"
        || v["width"] != plan.size[0]
        || v["height"] != plan.size[1]
        || v["avg_frame_rate"] != format!("{FPS}/1")
        || seconds(&v["duration"]).is_none_or(|time| (time - duration).abs() > 0.002)
        || seconds(&v["start_time"]).is_none_or(|time| time.abs() > 0.002)
    {
        return Err("导出画幅、帧数或时间戳不符合剪辑顺序，未保存成片".into());
    }
    if has_audio != a.is_some()
        || a.is_some_and(|sound| {
            sound["codec_name"] != "aac"
                || sound["sample_rate"] != SAMPLE_RATE.to_string()
                || sound["channels"] != 2
                || seconds(&sound["start_time"]).is_none_or(|time| time.abs() > 0.025)
                || seconds(&sound["duration"]).is_none_or(|time| (time - duration).abs() > 0.025)
        })
    {
        return Err("剪辑声音轨不完整或未同步，未保存成片".into());
    }
    Ok(())
}

pub(super) fn run(root: &Path, plan: Plan, stop: &AtomicBool) -> Result<TimelineResult> {
    let mut inputs = Vec::new();
    let mut includes_audio = Vec::new();
    let mut cmd = Command::new(media::binary("ffmpeg"));
    cmd.args([
        "-nostdin",
        "-xerror",
        "-v",
        "error",
        "-filter_complex_threads",
        "2",
    ]);
    for video in &plan.videos {
        let frozen = video.input.freeze(root, stop)?;
        let path = frozen.path()?;
        includes_audio.push(inspect(video, &path, stop)?);
        decoded_input(&mut cmd, video.matroska, &path);
        inputs.push(frozen);
    }
    for lane in &plan.lanes {
        let (pcm, channels) = lane.input.audio(root, &lane.asset, stop)?;
        cmd.args([
            "-protocol_whitelist",
            "file",
            "-f",
            "s16le",
            "-ar",
            &NORMALIZED_SAMPLE_RATE.to_string(),
            "-ac",
            &channels.to_string(),
            "-i",
        ])
        .arg(pcm.path()?);
        inputs.push(pcm);
    }
    let (filters, has_audio) = graph(&plan, &includes_audio);
    let output = Temp::output(root)?;
    let path = output.path()?;
    cmd.args(["-filter_complex", &filters, "-map", "[video]"]);
    if has_audio {
        cmd.args([
            "-map", "[sound]", "-c:a", "aac", "-ar", "48000", "-ac", "2", "-b:a", "192k",
        ]);
    } else {
        cmd.arg("-an");
    }
    cmd.args([
        "-map_metadata",
        "-1",
        "-map_metadata:s",
        "-1",
        "-map_chapters",
        "-1",
        "-sn",
        "-dn",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-threads",
        "2",
        "-crf",
        "17",
        "-preset",
        "veryfast",
        "-g",
        "24",
        "-bf",
        "0",
        "-r",
        "24",
        "-fps_mode",
        "cfr",
        "-movflags",
        "+faststart",
        "-fs",
        &MAX_INPUT_BYTES.to_string(),
        "-y",
    ])
    .arg(&path);
    media::capture_bounded(&mut cmd, Duration::from_secs(1200), Some(stop))
        .map_err(|_| "本地合成失败或已取消，请检查媒体、可用空间和 FFmpeg 编码器")?;
    drop(inputs);
    verify(&plan, &path, has_audio, stop)?;
    let pending = output.commit(stop)?;
    let clip =
        media::inspect_video(root, pending.rel.clone(), uid()).map_err(|_| "无法读取导出成片")?;
    check(stop)?;
    Ok(TimelineResult {
        clip,
        pending,
        plan,
    })
}
