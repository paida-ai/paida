//! Decode from a frozen, project-owned copy of one MP4. The decoder's only
//! output is a bounded pipe, never a filesystem location from the client.
use crate::{
    generation::sha256_hex,
    media,
    project::{MEDIA, checked_subdir, uid},
    session::Result,
    stage::{check_safe_existing_file, read_bounded},
    video::Clip,
};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
    time::Duration,
};
const PICTURE_LIMIT: usize = 16 * 1024 * 1024;

pub(super) fn read_asset(root: &Path, clip: &Clip) -> Result<Vec<u8>> {
    if !clip.file.starts_with(MEDIA)
        || !clip
            .file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
    {
        return Err("补拍只能使用当前项目中的 MP4 片段".into());
    }
    let path = check_safe_existing_file(root, &clip.file)?.ok_or("找不到补拍原片")?;
    read_bounded(&path, 128 * 1024 * 1024)
}

pub(super) struct FileGuard {
    root: PathBuf,
    pub(super) rel: PathBuf,
    pub(super) keep: bool,
}
impl FileGuard {
    pub(super) fn write(root: &Path, bytes: &[u8], ext: &str) -> Result<Self> {
        checked_subdir(root, Path::new(MEDIA)).map_err(|_| "无法创建项目素材目录")?;
        let stem = if ext == "mp4" {
            ".retake-source"
        } else {
            "retake-frame"
        };
        let rel = Path::new(MEDIA).join(format!("{stem}-{}.{ext}", uid()));
        let file = File::create_new(root.join(&rel)).map_err(|_| "无法写入项目素材")?;
        let pending = Self {
            root: root.to_owned(),
            rel,
            keep: false,
        };
        let mut out = file;
        out.write_all(bytes)
            .and_then(|_| out.sync_all())
            .map_err(|_| "不能完整写入项目素材")?;
        Ok(pending)
    }
    fn safe(&self) -> Result<PathBuf> {
        check_safe_existing_file(&self.root, &self.rel)?.ok_or_else(|| "补拍参考已移动".to_string())
    }
}
impl Drop for FileGuard {
    fn drop(&mut self) {
        if !self.keep
            && let Ok(p) = self.safe()
        {
            let _ = fs::remove_file(p);
        }
    }
}

pub(super) struct Frame {
    pub(super) index: u32,
    pub(super) file: FileGuard,
    digest: String,
}
impl Frame {
    pub(super) fn check(&self, root: &Path) -> Result<()> {
        if root != self.file.root
            || sha256_hex(&read_bounded(&self.file.safe()?, PICTURE_LIMIT)?) != self.digest
        {
            return Err("提取的补拍参考已被修改".into());
        }
        Ok(())
    }
}

pub(super) fn extract(
    root: &Path,
    input: &FileGuard,
    index: u32,
    stop: &AtomicBool,
) -> Result<Frame> {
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
        "-max_pixels",
        "4194304",
        "-threads",
        "6",
        "-i",
    ])
    .arg(input.safe()?)
    .args([
        "-map",
        "0:v:0",
        "-map_metadata",
        "-1",
        "-an",
        "-sn",
        "-dn",
        "-vf",
    ])
    .arg(format!("select=eq(n\\,{index})"))
    .args([
        "-frames:v",
        "1",
        "-threads",
        "1",
        "-c:v",
        "png",
        "-pix_fmt",
        "rgb24",
        "-f",
        "image2pipe",
        "pipe:1",
    ]);
    let output =
        media::capture_with_limit(&mut cmd, Duration::from_secs(60), Some(stop), PICTURE_LIMIT)?;
    if !output.status.success() || !output.stdout.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("无法从原片提取指定帧，请核对入出点和媒体工具".into());
    }
    let digest = sha256_hex(&output.stdout);
    let file = FileGuard::write(root, &output.stdout, "png")?;
    Ok(Frame {
        index,
        file,
        digest,
    })
}
