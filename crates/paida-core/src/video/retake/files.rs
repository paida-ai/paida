//! Freeze sources at admission and commit only files owned by this local job.
use super::*;
use crate::{
    project::checked_subdir,
    stage::{check_safe_existing_file, read_bounded},
};
use std::{
    fs::{self, File},
    io::Write,
    path::PathBuf,
};

pub(super) const MAX_BYTES: usize = 128 * 1024 * 1024;

pub(super) fn check(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::Acquire) {
        return Err("已停止局部重拍".into());
    }
    Ok(())
}

pub(super) fn asset_path(root: &Path, clip: &Clip) -> Result<PathBuf> {
    if clip.file.parent() != Some(Path::new(MEDIA))
        || !clip
            .file
            .extension()
            .is_some_and(|v| v.eq_ignore_ascii_case("mp4"))
    {
        return Err("局部重拍只能选择当前项目内的 MP4 候选".into());
    }
    let path = check_safe_existing_file(root, &clip.file)?.ok_or("所选候选缺少原始文件")?;
    check_size(&path)?;
    Ok(path)
}

fn check_size(path: &Path) -> Result<()> {
    let size = path.metadata().map_err(|_| "无法检查候选大小")?.len();
    if !(1..=MAX_BYTES as u64).contains(&size) {
        return Err("局部重拍的单个视频文件不能为空或超过 128 MiB".into());
    }
    Ok(())
}

pub(super) fn read_clip(root: &Path, clip: &Clip) -> Result<Vec<u8>> {
    read_bounded(&asset_path(root, clip)?, MAX_BYTES)
}

pub(super) struct Frozen {
    clip: Clip,
    bytes: Vec<u8>,
}

impl Frozen {
    pub fn new(root: &Path, clip: Clip, checked: Option<&RetakeSource>) -> Result<Self> {
        let bytes = read_clip(root, &clip)?;
        if let Some(source) = checked {
            source.check_bytes(&clip, &bytes)?;
        }
        Ok(Self { clip, bytes })
    }

    pub fn materialize(self, dir: &Scratch, stop: &AtomicBool) -> Result<(Clip, Temp, String)> {
        check(stop)?;
        let digest = sha256_hex(&self.bytes);
        let temp = dir.file("mp4")?;
        temp.write(&self.bytes)?;
        check(stop)?;
        Ok((self.clip, temp, digest))
    }
}

pub(super) struct Scratch {
    root: PathBuf,
    rel: PathBuf,
}

impl Scratch {
    pub fn new(root: &Path) -> Result<Self> {
        checked_subdir(root, Path::new(MEDIA)).map_err(|_| "项目素材目录不可用")?;
        let rel = Path::new(MEDIA).join(format!(".retake-{}", uid()));
        let mut dir = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            dir.mode(0o700);
        }
        dir.create(root.join(&rel))
            .map_err(|_| "无法创建补拍暂存目录")?;
        Ok(Self {
            root: root.to_owned(),
            rel,
        })
    }

    pub fn file(&self, ext: &str) -> Result<Temp> {
        let rel = self.rel.join(format!("asset-{}.{ext}", uid()));
        if check_safe_existing_file(&self.root, &rel)?.is_some() {
            return Err("暂存文件名已被占用".into());
        }
        Ok(Temp {
            root: self.root.clone(),
            rel,
        })
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let dir = self.root.join(&self.rel);
        if dir.symlink_metadata().is_ok_and(|m| m.is_dir())
            && dir.canonicalize().is_ok_and(|p| p.starts_with(&self.root))
        {
            let _ = fs::remove_dir(dir);
        }
    }
}

pub(super) struct Temp {
    root: PathBuf,
    rel: PathBuf,
}

impl Temp {
    pub fn name(&self) -> Result<&str> {
        let name = self
            .rel
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("暂存文件名无效")?;
        if !name.starts_with("asset-")
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
        {
            return Err("暂存文件名无效".into());
        }
        Ok(name)
    }

    pub fn write(&self, bytes: &[u8]) -> Result<()> {
        File::create_new(self.unused()?)
            .and_then(|mut f| f.write_all(bytes))
            .map_err(|_| "写入补拍暂存文件失败".into())
    }

    pub fn path(&self) -> Result<PathBuf> {
        check_safe_existing_file(&self.root, &self.rel)?.ok_or_else(|| "补拍临时文件不可用".into())
    }

    pub fn unused(&self) -> Result<PathBuf> {
        if check_safe_existing_file(&self.root, &self.rel)?.is_some() {
            return Err("补拍文件名冲突".into());
        }
        Ok(self.root.join(&self.rel))
    }

    pub fn check_hash(&self, expected: &str) -> Result<()> {
        if sha256_hex(&read_bounded(&self.path()?, MAX_BYTES)?) != expected {
            return Err("工作文件已被修改，未加入候选".into());
        }
        Ok(())
    }

    pub fn commit(&self, stop: &AtomicBool) -> Result<(PendingVideo, String)> {
        let path = self.path()?;
        check_size(&path)?;
        let bytes = read_bounded(&path, MAX_BYTES)?;
        let digest = sha256_hex(&bytes);
        check(stop)?;
        checked_subdir(&self.root, Path::new(MEDIA)).map_err(|_| "项目素材目录不可用")?;
        let rel = Path::new(MEDIA).join(format!("retake-{}.mp4", uid()));
        for suffix in ["preview.mp4", "display.mp4", "poster.png"] {
            if check_safe_existing_file(&self.root, &rel.with_extension(suffix))?.is_some() {
                return Err("补拍结果路径被占用".into());
            }
        }
        let mut file =
            File::create_new(self.root.join(&rel)).map_err(|_| "无法保存局部重拍结果")?;
        let pending = PendingVideo {
            root: self.root.clone(),
            rel,
            attached: AtomicBool::new(false),
        };
        let result = file.write_all(&bytes).and_then(|_| file.sync_all());
        drop(file);
        result.map_err(|_| "写入局部重拍结果失败")?;
        check(stop)?;
        Ok((pending, digest))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        if self.path().is_ok() {
            let _ = fs::remove_file(self.root.join(&self.rel));
        }
    }
}
