//! Freeze bounded project sources under private, generated names before
//! invoking a helper. A failed, cancelled or stale job owns all its outputs.
use super::*;
use crate::{
    audio::open_normalized_wav,
    project::{MEDIA, checked_subdir},
    stage::check_safe_existing_file,
};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

const MAX_FILE: u64 = 256 * 1024 * 1024;

#[derive(PartialEq)]
pub(super) struct Source {
    rel: PathBuf,
    pub length: u64,
    modified: SystemTime,
}

fn checked(root: &Path, rel: &Path) -> Result<PathBuf> {
    check_safe_existing_file(root, rel)?.ok_or_else(|| "剪辑素材缺失，请检查项目文件".into())
}
pub(super) fn check(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::Acquire) {
        Err("已停止本地导出".into())
    } else {
        Ok(())
    }
}
impl Source {
    pub fn project(root: &Path, rel: &Path) -> Result<Self> {
        if rel.parent() != Some(Path::new(MEDIA)) {
            return Err("导出只接受项目素材目录中的文件，请先导入原片或声音".into());
        }
        let path = checked(root, rel)?;
        let meta = path.metadata().map_err(|_| "无法核对文件信息")?;
        if meta.len() == 0 || meta.len() > MAX_FILE {
            return Err("源文件为空或大于 256 MiB".into());
        }
        Ok(Self {
            rel: rel.to_owned(),
            length: meta.len(),
            modified: meta.modified().map_err(|_| "无法核对文件修改日期")?,
        })
    }
    pub fn extension(&self) -> String {
        self.rel
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
    }
    fn verify(&self, root: &Path) -> Result<()> {
        if Self::project(root, &self.rel)? != *self {
            return Err("剪辑素材已更换，请重新导出".into());
        }
        Ok(())
    }
    pub fn freeze(&self, root: &Path, stop: &AtomicBool) -> Result<Temp> {
        check(stop)?;
        self.verify(root)?;
        let mut src = File::open(checked(root, &self.rel)?).map_err(|_| "无法读取剪辑原片")?;
        let (temp, mut dest) = Temp::create(root, "source")?;
        let mut buffer = vec![0; 256 * 1024];
        let mut remaining = self.length;
        while remaining > 0 {
            check(stop)?;
            let len = buffer.len().min(remaining as usize);
            src.read_exact(&mut buffer[..len])
                .map_err(|_| "读取剪辑原片失败")?;
            dest.write_all(&buffer[..len])
                .map_err(|_| "临时素材写入失败，请检查可用空间")?;
            remaining -= len as u64;
        }
        self.verify(root)?;
        Ok(temp)
    }

    pub fn audio(&self, root: &Path, asset: &AudioAsset, stop: &AtomicBool) -> Result<(Temp, u8)> {
        check(stop)?;
        self.verify(root)?;
        let wav = open_normalized_wav(&checked(root, &self.rel)?, stop)
            .map_err(|_| "音轨不是项目标准 WAV，请重新导入")?;
        let (frames, channels) = (wav.frames, wav.channels);
        if wav.duration_ms != asset.duration_ms || asset.channels.is_some_and(|n| n != channels) {
            return Err("声音轨时长或声道已变化，请重新导入".into());
        }
        let pcm = wav.prefix(frames, Some(&asset.peaks))?;
        check(stop)?;
        let (temp, mut writer) = Temp::create(root, "pcm")?;
        writer.write_all(&pcm).map_err(|_| "无法准备声音轨")?;
        self.verify(root)?;
        Ok((temp, channels))
    }
}

pub(super) struct Temp {
    root: PathBuf,
    rel: PathBuf,
}
impl Temp {
    fn create(root: &Path, suffix: &str) -> Result<(Self, File)> {
        checked_subdir(root, Path::new(MEDIA)).map_err(|_| "项目素材目录不可用")?;
        let rel = Path::new(MEDIA).join(format!(".timeline-{}.part.{suffix}", uid()));
        let f = File::create_new(root.join(&rel)).map_err(|_| "无法创建临时剪辑文件")?;
        Ok((
            Self {
                root: root.to_owned(),
                rel,
            },
            f,
        ))
    }
    pub fn output(root: &Path) -> Result<Self> {
        let (temp, _) = Self::create(root, "mp4")?;
        Ok(temp)
    }
    pub fn path(&self) -> Result<PathBuf> {
        checked(&self.root, &self.rel)
    }
    pub fn commit(&self, stop: &AtomicBool) -> Result<PendingVideo> {
        check(stop)?;
        checked_subdir(&self.root, Path::new(MEDIA)).map_err(|_| "素材目录不可用")?;
        let mut source = File::open(self.path()?).map_err(|_| "无法读取导出成片")?;
        let length = source.metadata().map_err(|_| "无法核对导出成片")?.len();
        if length == 0 || length > MAX_INPUT_BYTES {
            return Err("成片为空或超过 1 GiB".into());
        }
        let rel = Path::new(MEDIA).join(format!("timeline-{}.mp4", uid()));
        let mut writer = File::create_new(self.root.join(&rel)).map_err(|_| "无法保存剪辑结果")?;
        let pending = PendingVideo {
            root: self.root.clone(),
            rel,
            attached: AtomicBool::new(false),
        };
        let written = std::io::copy(&mut Read::by_ref(&mut source).take(length + 1), &mut writer)
            .map_err(|_| "无法写入导出成片")?;
        if written != length {
            return Err("导出文件发生变化".into());
        }
        writer.sync_all().map_err(|_| "无法保存导出成片")?;
        check(stop)?;
        Ok(pending)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        if let Ok(path) = self.path() {
            let _ = fs::remove_file(path);
        }
    }
}
