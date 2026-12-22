//! Probe files and create bounded-size posters off the render thread. The live
//! video surface uses Rune's native player on every platform.
use crate::video::Clip;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn capture(command: &mut Command) -> Result<Output, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let program = command.get_program().to_string_lossy().into_owned();
    let out = command
        .output()
        .map_err(|e| format!("无法打开 {program}，请检查 FFmpeg 配置（{e}）"))?;
    if out.status.success() {
        Ok(out)
    } else {
        Err(format!(
            "{program} 处理失败：{}",
            String::from_utf8_lossy(&out.stderr)
                .lines()
                .next()
                .unwrap_or("请检查文件与编码")
                .chars()
                .take(160)
                .collect::<String>()
        ))
    }
}
fn binary(name: &str) -> PathBuf {
    let exe = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let mut dirs = vec![];
    if let Some(dir) = std::env::var_os("PAIDA_FFMPEG_DIR") {
        dirs.push(PathBuf::from(dir));
    }
    if let Some(parent) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_owned))
    {
        dirs.push(parent);
    }
    if cfg!(target_os = "macos") {
        dirs.extend([
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
        ]);
    }
    dirs.into_iter()
        .map(|d| d.join(&exe))
        .find(|p| p.is_file())
        .unwrap_or_else(|| exe.into())
}

pub fn inspect_video(root: &Path, rel: PathBuf, id: u64) -> Result<Clip, String> {
    let video = root.join(&rel);
    let probe = capture(
        Command::new(binary("ffprobe"))
            .args([
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-show_entries",
                "stream=codec_type,codec_name,has_b_frames,pix_fmt,width,height:stream_side_data=rotation:format=duration",
                "-of",
                "json",
            ])
            .arg(&video),
    )?;
    let data: serde_json::Value =
        serde_json::from_slice(&probe.stdout).map_err(|e| e.to_string())?;
    let streams = data["streams"].as_array().ok_or("无法识别视频轨")?;
    let stream = streams
        .iter()
        .find(|s| s["codec_type"] == "video")
        .ok_or("没有可播放的视频轨")?;
    let mut w = stream["width"].as_u64().unwrap_or(0) as u32;
    let mut h = stream["height"].as_u64().unwrap_or(0) as u32;
    let duration = data["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or_default();
    if w == 0 || h == 0 || !duration.is_finite() || duration <= 0. {
        return Err("没有可播放的视频轨".into());
    }
    if stream["side_data_list"][0]["rotation"]
        .as_i64()
        .is_some_and(|r| r.rem_euclid(180) == 90)
    {
        std::mem::swap(&mut w, &mut h);
    }
    // Some GStreamer pipelines expose raw reordered PTS (up to several
    // frames away from the source time). Make a seekable preview without
    // modifying the imported master or waiting on the UI thread.
    if stream["has_b_frames"].as_i64().unwrap_or(0) > 0
        || stream["codec_name"] != "h264"
        || stream["pix_fmt"] != "yuv420p"
        || streams
            .iter()
            .any(|s| s["codec_type"] == "audio" && s["codec_name"] != "aac")
        || w.max(h) > 1920
        || !rel.extension().is_some_and(|e| e == "mp4")
    {
        let preview = video.with_extension("preview.mp4");
        let tmp = video.with_extension(format!("{id}.part.mp4"));
        let result=capture(Command::new(binary("ffmpeg")).args([
            "-nostdin","-v","error","-protocol_whitelist","file","-i"
        ]).arg(&video).args([
            "-map","0:v:0","-map","0:a:0?","-vf",
            "scale='min(1920,iw)':'min(1920,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2",
            "-c:v","libx264","-threads","2","-pix_fmt","yuv420p","-bf","0",
            "-g","12","-crf","16","-preset","fast","-c:a","aac","-movflags","+faststart","-y"
        ]).arg(&tmp));
        if let Err(err) = result {
            let _ = fs::remove_file(tmp);
            return Err(format!("无法制作兼容预览，原片保留 · {err}"));
        }
        fs::rename(tmp, preview).map_err(|e| e.to_string())?;
    }
    let clip = Clip::new(id, rel, [w, h], duration);
    make_poster(root, &clip)?;
    Ok(clip)
}

/// Both the still and the player must sample the same file. FFmpeg would
/// otherwise assume a JPEG/SD matrix even on untagged HD pictures.
pub(crate) fn make_poster(root: &Path, clip: &Clip) -> Result<(), String> {
    let input = playback_path(root, clip);
    let info = capture(
        Command::new(binary("ffprobe"))
            .args([
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=color_space,height",
                "-of",
                "json",
            ])
            .arg(&input),
    )?;
    let metadata: serde_json::Value =
        serde_json::from_slice(&info.stdout).map_err(|e| e.to_string())?;
    let stream = &metadata["streams"][0];
    let matrix = match stream["color_space"].as_str() {
        Some("bt709") => "bt709",
        Some("smpte170m" | "bt470bg") => "bt601",
        None | Some("unknown") => {
            if stream["height"].as_u64().unwrap_or(0) > 576 {
                "bt709"
            } else {
                "bt601"
            }
        }
        _ => "auto",
    };
    let poster = root.join(clip.poster());
    let tmp = poster.with_extension(format!("{}.part.png", crate::project::uid()));
    let filter = format!(
        "scale=768:768:force_original_aspect_ratio=decrease:in_color_matrix={matrix}:flags=bicubic+accurate_rnd+full_chroma_int,format=rgb24"
    );
    let result = capture(
        Command::new(binary("ffmpeg"))
            .args([
                "-nostdin",
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-i",
            ])
            .arg(&input)
            .args([
                "-map",
                "0:v:0",
                "-frames:v",
                "1",
                "-vf",
                &filter,
                "-update",
                "1",
                "-n",
            ])
            .arg(&tmp),
    )
    .and_then(|_| fs::rename(&tmp, &poster).map_err(|e| e.to_string()));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

/// A portable, disposable companion. Never follow a preview symlink out of
/// the project. Export always uses Clip::file and never this path.
pub fn playback_path(root: &Path, clip: &Clip) -> PathBuf {
    let source = root.join(&clip.file);
    let preview = source.with_extension("preview.mp4");
    if preview.symlink_metadata().is_ok_and(|m| m.is_file()) {
        preview
    } else {
        source
    }
}
