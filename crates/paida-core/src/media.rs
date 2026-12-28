use crate::video::Clip;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

/// Hold new media until it commits to the originating canvas. Cancellation
/// or changed audio after the worker finished must not leave orphan assets.
#[derive(Debug)]
pub(crate) struct PendingVideo {
    pub(crate) root: PathBuf,
    pub(crate) rel: PathBuf,
    pub(crate) attached: AtomicBool,
}

impl Drop for PendingVideo {
    fn drop(&mut self) {
        if self.attached.load(Ordering::Acquire) {
            return;
        }
        for suffix in ["mp4", "poster.png", "preview.mp4", "display.mp4"] {
            let rel = self.rel.with_extension(suffix);
            if let Ok(Some(_)) = crate::stage::check_safe_existing_file(&self.root, &rel) {
                let _ = fs::remove_file(self.root.join(rel));
            }
        }
    }
}

pub fn capture(command: &mut Command) -> Result<Output, String> {
    command
        .env_remove("PAIDA_ACCESS_TOKEN")
        .env_remove("PAIDA_TOKEN_FILE");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let path = Path::new(command.get_program());
    let program = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let out = command.output().map_err(|e| {
        if TOOLS.get().is_some() {
            format!("内置 {program} 无法启动，请重新安装拍嗒（{e}）")
        } else {
            format!("无法打开 {program}，请检查 FFmpeg 配置（{e}）")
        }
    })?;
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

fn read_capped(mut stream: impl Read, limit: usize) -> (Vec<u8>, bool) {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    let mut overflow = false;
    while let Ok(n) = stream.read(&mut buf) {
        if n == 0 {
            break;
        }
        if out.len() < limit {
            let take = (limit - out.len()).min(n);
            out.extend_from_slice(&buf[..take]);
            if take < n {
                overflow = true;
            }
        } else {
            overflow = true;
        }
    }
    (out, overflow)
}

/// Runs a helper command with a wall-clock timeout, optional cancellation flag,
/// and bounded stdout/stderr capture so untrusted inputs cannot hang or OOM.
pub fn capture_bounded(
    command: &mut Command,
    timeout: Duration,
    stop: Option<&AtomicBool>,
) -> Result<Output, String> {
    capture_with_limit(command, timeout, stop, 1024 * 1024)
}

/// A local PNG up to 2048² can be larger than the 1 MiB text/probe budget.
/// The caller supplies a fixed ceiling, never a limit taken from a request.
pub(crate) fn capture_with_limit(
    command: &mut Command,
    timeout: Duration,
    stop: Option<&AtomicBool>,
    stdout_limit: usize,
) -> Result<Output, String> {
    command
        .env_remove("PAIDA_ACCESS_TOKEN")
        .env_remove("PAIDA_TOKEN_FILE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let path = Path::new(command.get_program());
    let program = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut child = command.spawn().map_err(|e| {
        if TOOLS.get().is_some() {
            format!("内置 {program} 无法启动，请重新安装拍嗒（{e}）")
        } else {
            format!("无法打开 {program}，请检查 FFmpeg 配置（{e}）")
        }
    })?;
    let stdout = child.stdout.take().ok_or("无法读取媒体输出")?;
    let stderr = child.stderr.take().ok_or("无法读取媒体诊断")?;
    let out_reader = thread::spawn(move || read_capped(stdout, stdout_limit));
    let err_reader = thread::spawn(move || read_capped(stderr, 256 * 1024));
    let started = Instant::now();
    let status = loop {
        if stop.is_some_and(|flag| flag.load(Ordering::Acquire)) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = out_reader.join();
            let _ = err_reader.join();
            return Err("已取消音频处理".into());
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            let _ = out_reader.join();
            let _ = err_reader.join();
            return Err(format!("{program} 处理超时"));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = out_reader.join();
                let _ = err_reader.join();
                return Err(format!("{program} 运行异常：{e}"));
            }
        }
    };
    let (stdout, stdout_overflow) = out_reader.join().unwrap_or_default();
    let (stderr, _) = err_reader.join().unwrap_or_default();
    if stdout_overflow {
        return Err(format!("{program} 输出超出限制"));
    }
    if status.success() {
        Ok(Output {
            status,
            stdout,
            stderr,
        })
    } else {
        Err(format!(
            "{program} 处理失败：{}",
            String::from_utf8_lossy(&stderr)
                .lines()
                .next()
                .unwrap_or("请检查文件与编码")
                .chars()
                .take(160)
                .collect::<String>()
        ))
    }
}
/// The application sets this once, before constructing any windows or workers.
/// Only unpackaged development builds search the developer's PATH.
static TOOLS: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

// Called by the worker, before copying source footage or starting inference.
// Still images, existing previews and the rest of the editor remain usable.
pub fn check_helpers() -> Result<(), String> {
    if let Some(dir) = TOOLS.get() {
        check_folder(dir)?;
    }
    Ok(())
}

fn check_folder(dir: &Path) -> Result<(), String> {
    for name in ["ffmpeg", "ffprobe"] {
        let path = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        let ready = path.symlink_metadata().is_ok_and(|m| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if m.permissions().mode() & 0o111 == 0 {
                    return false;
                }
            }
            m.is_file() && m.len() > 0
        });
        if !ready {
            return Err(format!("内置 {name} 缺失或损坏，请重新安装拍嗒"));
        }
    }
    Ok(())
}

#[cfg(any(test, feature = "bundled-media"))]
fn tools_for(executable: &Path, macos: bool) -> Option<PathBuf> {
    let parent = executable.parent()?;
    Some(if macos {
        parent.parent()?.join("Helpers")
    } else {
        parent.join("media").join("bin")
    })
}

#[cfg(feature = "bundled-media")]
pub fn use_packaged_tools() -> Result<(), String> {
    let app = std::env::current_exe().map_err(|e| e.to_string())?;
    let tools = tools_for(&app, cfg!(target_os = "macos")).ok_or("无法定位应用目录")?;
    TOOLS.set(tools).map_err(|_| "媒体工具已初始化".to_owned())
}

pub fn binary(name: &str) -> PathBuf {
    let exe = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    if let Some(tools) = TOOLS.get() {
        // Never replace a missing packaged helper with a same-named program
        // from the working directory, a user environment or a system install.
        return tools.join(exe);
    }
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
    let source = root.join(&rel);
    let video = existing_preview(&source).unwrap_or_else(|| source.clone());
    let probe = capture(
        Command::new(binary("ffprobe"))
            .args([
                "-v",
                "error",
                "-protocol_whitelist",
                "file",
                "-show_entries",
                "stream=codec_type,codec_name,has_b_frames,pix_fmt,width,height,color_range,color_space,color_transfer,color_primaries:stream_side_data=rotation:format=duration",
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
    let rotation = stream["side_data_list"][0]["rotation"]
        .as_i64()
        .unwrap_or(0);
    if rotation.rem_euclid(180) == 90 {
        std::mem::swap(&mut w, &mut h);
    }
    let clip = Clip::new(id, rel, [w, h], duration);
    let color = PictureColor::from_stream(stream);
    // Media Foundation may return no matrix even for a tagged video. The
    // Linux MP4 decoder can lose the full-range flag. Standardize just
    // incompatible previews to match the portable fallback on all hosts.
    let output_h = if w.max(h) <= 1920 {
        h
    } else {
        ((f64::from(h) * 1920. / f64::from(w.max(h))).round() as u32) & !1
    };
    let target = if output_h >= 720 { "bt709" } else { "bt601" };
    let convert = color.matrix != "auto" && (color.full || color.matrix != target);
    let rebuild = convert
        || stream["has_b_frames"].as_i64().unwrap_or(0) > 0
        || stream["codec_name"] != "h264"
        || stream["pix_fmt"] != "yuv420p"
        || streams
            .iter()
            .any(|s| s["codec_type"] == "audio" && s["codec_name"] != "aac")
        || w.max(h) > 1920
        || !video.extension().is_some_and(|e| e == "mp4");
    if rebuild {
        // Keep an older project's existing preview intact during migration.
        let suffix = if source == video {
            "preview.mp4"
        } else {
            "display.mp4"
        };
        let out = source.with_extension(suffix);
        if out.symlink_metadata().is_ok() {
            return Err("兼容预览路径被占用，已保留原文件".into());
        }
        write_preview(&video, &out, &color, target)?;
        let matrix = if color.matrix == "auto" {
            "auto"
        } else {
            target
        };
        write_poster(&out, &root.join(clip.poster()), matrix)?;
    } else {
        write_poster(&video, &root.join(clip.poster()), color.matrix)?;
    }
    Ok(clip)
}

struct PictureColor {
    matrix: &'static str,
    full: bool,
}

impl PictureColor {
    fn from_stream(stream: &serde_json::Value) -> Self {
        let wide = matches!(
            stream["color_transfer"].as_str(),
            Some("arib-std-b67" | "smpte2084")
        ) || matches!(
            stream["color_primaries"].as_str(),
            Some("bt2020" | "smpte431" | "smpte432")
        );
        let matrix = match stream["color_space"].as_str() {
            _ if wide => "auto",
            Some("bt709") => "bt709",
            Some("smpte170m" | "bt470bg") => "bt601",
            None | Some("unknown") if stream["height"].as_u64().unwrap_or(0) <= 576 => "bt601",
            None | Some("unknown") => "bt709",
            _ => "auto",
        };
        let full = stream["color_range"] == "pc" || stream["pix_fmt"] == "yuvj420p";
        Self { matrix, full }
    }
}

fn write_preview(
    input: &Path,
    out: &Path,
    color: &PictureColor,
    target: &str,
) -> Result<(), String> {
    let tmp = out.with_extension(format!("{}.part.mp4", crate::project::uid()));
    let mut filter = String::from(
        "scale='min(1920,iw)':'min(1920,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2:flags=bicubic+accurate_rnd+full_chroma_int",
    );
    let mut cmd = Command::new(binary("ffmpeg"));
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-i",
    ])
    .arg(input)
    .args(["-map", "0:v:0", "-map", "0:a:0?"]);
    if color.matrix != "auto" {
        let matrix = if target == "bt709" {
            "bt709"
        } else {
            "smpte170m"
        };
        let range = if color.full { "pc" } else { "tv" };
        // Convert the pixels as well as the tags. Never relabel unconverted YUV.
        filter.push_str(&format!(
            ":in_color_matrix={}:out_color_matrix={target}:in_range={range}:out_range=tv",
            color.matrix
        ));
        cmd.args(["-colorspace", matrix, "-color_range", "tv"]);
    }
    let result = capture(
        cmd.args([
            "-vf",
            &filter,
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-pix_fmt",
            "yuv420p",
            "-bf",
            "0",
            "-g",
            "12",
            "-crf",
            "16",
            "-preset",
            "fast",
            "-c:a",
            "aac",
            "-movflags",
            "+faststart",
            "-n",
        ])
        .arg(&tmp),
    )
    .and_then(|_| fs::rename(&tmp, out).map_err(|e| e.to_string()));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result.map_err(|e| format!("无法制作兼容预览，原片保留 · {e}"))
}

pub fn make_poster(root: &Path, clip: &Clip) -> Result<(), String> {
    inspect_video(root, clip.file.clone(), clip.id).map(|_| ())
}

/// Decode the very same file and YUV matrix the player will use.
fn write_poster(input: &Path, poster: &Path, matrix: &str) -> Result<(), String> {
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
            .arg(input)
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
    .and_then(|_| fs::rename(&tmp, poster).map_err(|e| e.to_string()));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

/// A portable, disposable companion. Never follow a preview symlink out of
/// the project. Export always uses Clip::file and never this path.
pub fn playback_path(root: &Path, clip: &Clip) -> PathBuf {
    let source = root.join(&clip.file);
    existing_preview(&source).unwrap_or(source)
}

fn existing_preview(source: &Path) -> Option<PathBuf> {
    ["display.mp4", "preview.mp4"]
        .into_iter()
        .map(|suffix| source.with_extension(suffix))
        .find(|path| path.symlink_metadata().is_ok_and(|m| m.is_file()))
}

#[test]
fn helper_paths_follow_the_moved_app_and_preserve_spaces() {
    let bundle = Path::new("/应用 程序/拍嗒.app/Contents");
    assert_eq!(
        tools_for(&bundle.join("MacOS/Paida"), true),
        Some(bundle.join("Helpers"))
    );
    let dir = Path::new("用户 目录/拍嗒");
    for app in ["Paida.exe", "paida"] {
        assert_eq!(
            tools_for(&dir.join(app), false),
            Some(dir.join("media/bin"))
        );
    }
}

#[test]
fn incomplete_package_points_to_repair_before_work_starts() {
    let temp = std::env::temp_dir().join(format!("paida helpers {}", crate::project::uid()));
    fs::create_dir(&temp).unwrap();
    for name in ["ffmpeg", "ffprobe"] {
        let path = temp.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        fs::write(&path, []).unwrap();
        let error = check_folder(&temp).unwrap_err();
        assert!(error.contains(name) && error.contains("重新安装拍嗒"));
        fs::write(&path, b"stub").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
            assert!(check_folder(&temp).unwrap_err().contains(name));
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        }
    }
    assert!(check_folder(&temp).is_ok());
    fs::remove_dir_all(temp).unwrap();
}
