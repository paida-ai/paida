//! Install-time smoke check. Run the shipped executable against its own
//! example, through the same asynchronous import and persistence paths as UI.
use super::*;
use crate::studio::Studio;
use serde_json::{Value, json};
use std::io::Write;
use std::time::{Duration, Instant};
use std::{fs, path::Path, process::Command};

pub fn check(report: &Path) -> Result<(), String> {
    let mut file = fs::File::create_new(report).map_err(|e| e.to_string())?;
    let project = report.with_extension("project");
    let result = exercise(&project);
    let data = match &result {
        Ok(v) => v.clone(),
        Err(message) => json!({"error":message}),
    };
    writeln!(file, "{data}").map_err(|e| e.to_string())?;
    result.map(|_| ())
}

fn version(name: &str) -> Result<String, String> {
    let program = binary(name);
    if !program.is_absolute() {
        return Err("无法定位应用目录".into());
    }
    let data = capture(Command::new(&program).arg("-version"))?;
    Ok(String::from_utf8_lossy(&data.stdout)
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned())
}

fn exercise(project: &Path) -> Result<Value, String> {
    check_helpers()?;
    let ffmpeg = version("ffmpeg")?;
    let ffprobe = version("ffprobe")?;
    // A new directory is mandatory. Never open or overwrite a real project.
    fs::create_dir(project).map_err(|e| e.to_string())?;
    let mut studio = Studio::open_project(project.into()).map_err(|e| e.to_string())?;
    let master = studio.root.join("samples/window.mp4");
    let bytes = fs::read(&master).map_err(|e| e.to_string())?;
    studio.import_media(Some(3), master)?;
    let start = Instant::now();
    while studio.busy() {
        studio.collect_media();
        if start.elapsed() > Duration::from_secs(90) {
            return Err("等待本地导入超时".into());
        }
        std::thread::sleep(Duration::from_millis(12));
    }
    let mut clip = studio.board.nodes[&3]
        .roll
        .iter()
        .nth(2)
        .cloned()
        .ok_or_else(|| studio.media_message().to_owned())?;
    let preview = playback_path(&studio.root, &clip);
    let png = fs::read(studio.root.join(clip.poster())).map_err(|e| e.to_string())?;
    if !png.starts_with(b"\x89PNG\r\n\x1a\n")
        || preview == studio.root.join(&clip.file)
        || fs::read(studio.root.join(&clip.file)).map_err(|e| e.to_string())? != bytes
    {
        return Err("导入后未保留原片或缺少预览和封面".into());
    }
    let out = capture(
        Command::new(binary("ffprobe"))
            .args([
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-show_entries",
                "stream=codec_name,has_b_frames,nb_frames,width,height:format=duration",
                "-of",
                "json",
            ])
            .arg(&preview),
    )?;
    let meta: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    let streams = meta["streams"].as_array().ok_or("没有媒体轨道")?;
    if !streams
        .iter()
        .any(|s| s["codec_name"] == "h264" && s["has_b_frames"] == 0 && s["nb_frames"] == "48")
        || !streams.iter().any(|s| s["codec_name"] == "aac")
    {
        return Err(format!("兼容预览格式有误 {meta}"));
    }
    // The window probe reopens take 1 by ID. Replace the built-in take
    // with this freshly imported copy, retaining the silent second take.
    let roll = &mut studio.board.nodes.get_mut(&3).unwrap().roll;
    let second = roll.clip(2).unwrap().clone();
    clip.id = 1;
    *roll = Default::default();
    roll.receive(clip.clone());
    roll.receive(second);
    studio.flush().map_err(|e| e.to_string())?;
    drop(studio);
    let reopened = Studio::open_project(project.into()).map_err(|e| e.to_string())?;
    if reopened.board.nodes[&3].roll.main() != Some(&clip) {
        return Err("重开后选用结果不一致".into());
    }
    let result = json!({
        "version": env!("CARGO_PKG_VERSION"), "platform":std::env::consts::OS,
        "arch":std::env::consts::ARCH, "ffmpeg":ffmpeg, "ffprobe":ffprobe,
        "original_bytes":bytes.len(), "poster_bytes":png.len(), "preview":meta,
        "reopened":true, "error":null
    });
    #[cfg(target_os = "macos")]
    let result = {
        let mut result = result;
        result["reader_pts"] = reader_check(&preview)?;
        result
    };
    Ok(result)
}

// Hosted macOS VMs may have no Metal device. Exercise the actual Apple
// media reader as well as the native window checks on real hardware.
#[cfg(target_os = "macos")]
fn reader_check(path: &Path) -> Result<Value, String> {
    use rune::{Cx, El, Env, Player, Runtime, SurfaceFit, el};
    fn view(p: &Player, _: &mut Cx<Player>) -> El {
        el().size(384., 216.).video(p, SurfaceFit::Fit)
    }
    let p = Player::file(path.to_owned());
    let mut rt = Runtime::new(p.clone(), view, (384., 216.), Env::new(true, 1.));
    rt.frame(0.);
    rt.frame(0.);
    let mut pts = vec![];
    for at in [0.0, 0.5, 1.25] {
        p.seek(at);
        rt.frame(0.);
        let position = p.presented_time().ok_or("未显示预览帧")?;
        if (at - position).abs() > 0.05 {
            return Err("定位超出一帧".into());
        }
        pts.push(position);
    }
    Ok(json!(pts))
}
