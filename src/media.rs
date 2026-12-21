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
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height:stream_side_data=rotation:format=duration",
                "-of",
                "json",
            ])
            .arg(&video),
    )?;
    let data: serde_json::Value =
        serde_json::from_slice(&probe.stdout).map_err(|e| e.to_string())?;
    let stream = &data["streams"][0];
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
    let poster = video.with_extension("jpg");
    let temp = video.with_extension(format!("{id}.part.jpg"));
    capture(
        Command::new(binary("ffmpeg"))
            .args([
                "-nostdin",
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-i",
            ])
            .arg(&video)
            .args([
                "-frames:v",
                "1",
                "-vf",
                "scale=768:768:force_original_aspect_ratio=decrease",
                "-q:v",
                "2",
                "-y",
            ])
            .arg(&temp),
    )?;
    fs::rename(&temp, &poster).map_err(|e| e.to_string())?;
    Ok(Clip::new(id, rel, [w, h], duration))
}
