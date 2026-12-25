//! Bounded, offset-checked uploads for video. Resource names are assigned
//! by the project owner. An unfinished transfer never appears on the board.
use crate::{
    Session,
    canvas::Id,
    project::{MEDIA, uid},
    session::Result,
};
use std::{
    fs::{self, File},
    io::{Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub const PART_BYTES: usize = 512 * 1024;
pub(crate) struct Upload {
    pub canvas_id: Id,
    pub target: Option<Id>,
    pub path: PathBuf,
    pub total: u64,
    pub written: u64,
    pub last: Instant,
    stream: Option<File>,
}
impl Upload {
    pub fn publish(mut self, root: &Path, rel: &Path) -> Result<()> {
        if let Some(f) = self.stream.take() {
            f.sync_all().map_err(|_| "无法完成素材写入")?;
        }
        let dst = root.join(rel);
        if fs::hard_link(&self.path, &dst).is_err() {
            let mut src = File::open(&self.path).map_err(|_| "临时素材不可读")?;
            let mut file = File::create_new(&dst).map_err(|_| "素材目标不可用")?;
            if std::io::copy(&mut src, &mut file)
                .and_then(|_| file.sync_all())
                .is_err()
            {
                drop(file);
                let _ = fs::remove_file(dst);
                return Err("无法复制素材".into());
            }
        }
        Ok(())
    }
}
impl Drop for Upload {
    fn drop(&mut self) {
        self.stream.take();
        let _ = fs::remove_file(&self.path);
    }
}
pub fn extension_ok(value: &str) -> bool {
    matches!(
        value,
        "png" | "jpg" | "jpeg" | "webp" | "mp4" | "m4v" | "mov" | "webm" | "mkv"
    ) || crate::audio::is_audio_extension(value)
}
impl Session {
    pub fn start_upload(&mut self, target: Option<Id>, extension: &str, total: u64) -> Result<Id> {
        if self.storage.project.is_none() {
            return Err("没有可写项目".into());
        }
        let ext = extension.to_ascii_lowercase();
        let max_bytes = if crate::audio::is_audio_extension(&ext) {
            crate::audio::MAX_AUDIO_INPUT_BYTES
        } else {
            2_147_483_648
        };
        if !(1..=max_bytes).contains(&total) || !extension_ok(&ext) {
            return Err(if crate::audio::is_audio_extension(&ext) {
                "音频格式不支持或超过 128 MiB"
            } else {
                "格式不支持或素材大于 2 GiB"
            }
            .into());
        }
        if let Some(id) = target {
            self.node(id)?;
        }
        self.uploads
            .retain(|_, u| u.last.elapsed() < Duration::from_secs(1800));
        if self.uploads.len() >= 4 {
            return Err("请先完成或取消已有上传".into());
        }
        let id = uid();
        let path = self
            .root
            .join(MEDIA)
            .join(format!(".upload-{id}.partial.{ext}"));
        let stream = File::create_new(&path).map_err(|_| "无法准备上传")?;
        self.uploads.insert(
            id,
            Upload {
                canvas_id: self.board.active_canvas_id(),
                path,
                target,
                total,
                stream: Some(stream),
                written: 0,
                last: Instant::now(),
            },
        );
        Ok(id)
    }
    pub fn upload_part(&mut self, id: Id, offset: u64, bytes: &[u8]) -> Result<u64> {
        let u = self.uploads.get_mut(&id).ok_or("未找到上传记录")?;
        if u.written != offset {
            return Err(format!("下一段应从 {} 开始", u.written));
        }
        if bytes.is_empty() || bytes.len() > PART_BYTES || offset + bytes.len() as u64 > u.total {
            return Err("上传分段长度不符或大于 512 KiB".into());
        }
        let f = u.stream.as_mut().ok_or("上传已关闭")?;
        f.seek(SeekFrom::Start(offset))
            .and_then(|_| f.write_all(bytes))
            .map_err(|_| "写入失败，请检查磁盘空间")?;
        u.written += bytes.len() as u64;
        u.last = Instant::now();
        Ok(u.written)
    }
    pub fn upload_offset(&self, id: Id) -> Result<u64> {
        self.uploads
            .get(&id)
            .map(|u| u.written)
            .ok_or_else(|| "上传不存在".into())
    }
    pub fn discard_upload(&mut self, id: Id) -> bool {
        self.uploads.remove(&id).is_some()
    }
}
