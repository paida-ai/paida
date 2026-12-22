//! The optional local diffusion worker only needs a prompt, weights and a private
//! scratch directory. Final media are imported by the desktop client, not Python.
use crate::video::Clip;
use crate::{media::inspect_video, project::MEDIA};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::{Read, Write},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
/// Keep machine-specific settings out of the signed application bundle.
pub fn model_paths() -> Result<(OsString, OsString), String> {
    let python = std::env::var_os("PAIDA_VIDEO_PYTHON");
    let models = std::env::var_os("PAIDA_VIDEO_MODELS");
    #[cfg(target_os = "macos")]
    if python.is_none()
        && models.is_none()
        && let Some(home) = std::env::var_os("HOME")
    {
        let base = PathBuf::from(home).join("Library/Application Support/Paida/LocalVideo-v1");
        let interpreter = base.join("venv/bin/python");
        let weights = base.join("models");
        if interpreter.is_file() && weights.join("base/model_index.json").is_file() {
            return Ok((interpreter.into_os_string(), weights.into_os_string()));
        }
    }
    Ok((
        python.ok_or("尚未配置本地模型 · 可先导入视频")?,
        models.ok_or("请指定离线模型目录")?,
    ))
}

pub struct Request {
    pub root: PathBuf,
    pub python: OsString,
    pub models: OsString,
    pub take: u64,
    pub prompt: String,
    pub stop: Arc<AtomicBool>,
}
impl Request {
    pub fn run(self) -> Result<Clip, String> {
        crate::media::check_helpers()?;
        let dir =
            std::env::temp_dir().join(format!("paida-clip-{}-{}", std::process::id(), self.take));
        let mut create = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            create.mode(0o700);
        }
        create.create(&dir).map_err(|e| e.to_string())?;
        let _guard = Scratch(dir.clone());
        let marker = dir.join("ready");
        let err = dir.join("worker.log");
        let name = format!("render-{}.mp4", self.take);
        let mut cmd = Command::new(&self.python);
        cmd.env_remove("PAIDA_ACCESS_TOKEN")
            .env_remove("PAIDA_TOKEN_FILE")
            .current_dir(&dir)
            .arg("-I")
            .arg("-X")
            .arg("utf8")
            .arg("-c")
            .arg(include_str!("../../../tools/animate.py"))
            .arg("--ffmpeg")
            .arg(crate::media::binary("ffmpeg"))
            .arg("--models")
            .arg(&self.models)
            .arg("--seed")
            .arg((self.take % 2_147_483_647).to_string())
            .arg("--out")
            .arg(&name)
            .env("PAIDA_RUN_MARKER", &marker)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::from(
                File::create_new(&err).map_err(|e| e.to_string())?,
            ));
        if std::env::var_os("PAIDA_SMALL_SAMPLE").is_some() {
            cmd.args(["--frames", "8", "--width", "256", "--height", "144"]);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        if self.stop.load(Ordering::Relaxed) {
            return Err("已停止本地生成".into());
        }
        let mut child = cmd.spawn().map_err(|e| format!("无法启动本地模型 · {e}"))?;
        let prompt = self.prompt.clone();
        let mut input = child.stdin.take().unwrap();
        thread::spawn(move || {
            let _ = input.write_all(prompt.as_bytes());
        });
        let start = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                break status;
            }
            let cancelled = self.stop.load(Ordering::Relaxed);
            let initializing = start.elapsed() > Duration::from_secs(20) && !marker.exists();
            if cancelled || initializing || start.elapsed() > Duration::from_secs(1200) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(if cancelled {
                    "已停止本地生成"
                } else if initializing {
                    "模型环境启动超时，请检查本机运行目录"
                } else {
                    "模型执行超时，已有版本保留"
                }
                .into());
            }
            thread::sleep(Duration::from_millis(120));
        };
        if !status.success() {
            let mut data = String::new();
            let _ = File::open(&err).and_then(|f| f.take(16384).read_to_string(&mut data));
            return Err(format!(
                "生成失败 · {}",
                data.lines()
                    .last()
                    .unwrap_or("请检查本地推理环境")
                    .chars()
                    .take(92)
                    .collect::<String>()
            ));
        }
        let mut clip = inspect_video(&dir, name.clone().into(), self.take)?;
        let rel = PathBuf::from(MEDIA).join(&name);
        let mut files = vec![dir.join(&name), dir.join(clip.poster())];
        let playback = crate::media::playback_path(&dir, &clip);
        if playback != files[0] {
            files.push(playback);
        }
        for src in files {
            let dest = self.root.join(MEDIA).join(src.file_name().unwrap());
            let mut source = File::open(&src).map_err(|e| e.to_string())?;
            let mut output = File::create_new(&dest).map_err(|e| e.to_string())?;
            std::io::copy(&mut source, &mut output)
                .and_then(|_| output.sync_all())
                .map_err(|e| e.to_string())?;
        }
        clip.file = rel;
        clip.prompt = Some(self.prompt);
        Ok(clip)
    }
}
