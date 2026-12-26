//! Single-writer, portable workspace. Credentials and task receipts never enter canvas JSON.
use crate::canvas::Board;
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

mod duplicate;
pub(crate) use duplicate::Snapshot;
mod overview;
pub use overview::Summary;
const BOARD: &str = "episodes/ep01/canvases/main.canvas.json";
pub const TITLE_LIMIT: usize = 50;

/// Titles are display metadata. No part of a title becomes a file name or path.
pub fn validate_title(raw: &str) -> Result<&str, String> {
    let title = raw.trim();
    if title.is_empty() {
        return Err("请输入项目名称".into());
    }
    if raw
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err("项目名称不能包含换行或控制字符".into());
    }
    if title.chars().count() > TITLE_LIMIT {
        return Err(format!("最多输入 {TITLE_LIMIT} 个字"));
    }
    Ok(title)
}

pub const MEDIA: &str = "episodes/ep01/assets";
// Canvas JSON always uses slash-separated relative media names. Accept
// backslashes from older Windows saves as well.
pub(crate) mod paths {
    use serde::{Deserialize, Deserializer, Serializer, ser::Error};
    use std::path::{Path, PathBuf};
    fn plain(s: &str) -> String {
        s.replace('\\', "/")
    }
    pub fn serialize<S: Serializer>(p: &Path, serializer: S) -> Result<S::Ok, S::Error> {
        let path = p
            .to_str()
            .ok_or_else(|| S::Error::custom("invalid relative path"))?;
        serializer.serialize_str(&plain(path))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(de: D) -> Result<PathBuf, D::Error> {
        Ok(plain(&String::deserialize(de)?).into())
    }
    pub mod optional {
        use super::*;
        pub fn serialize<S: Serializer>(
            p: &Option<PathBuf>,
            serializer: S,
        ) -> Result<S::Ok, S::Error> {
            match p {
                None => serializer.serialize_none(),
                Some(p) => super::serialize(p, serializer),
            }
        }
        pub fn deserialize<'de, D: Deserializer<'de>>(de: D) -> Result<Option<PathBuf>, D::Error> {
            Ok(Option::<String>::deserialize(de)?.map(|s| plain(&s).into()))
        }
    }
}

#[cfg(windows)]
fn local_disk(root: PathBuf) -> io::Result<PathBuf> {
    use std::path::Prefix;
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "请选择本机磁盘上的项目目录");
    match root.components().next() {
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)) => Ok(root),
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::VerbatimDisk(_)) => {
            // std::fs::canonicalize emits an extended-length path. Rune
            // Media Foundation accepts ordinary local drive paths only.
            let plain = PathBuf::from(
                root.to_str()
                    .and_then(|s| s.strip_prefix(r"\\?\"))
                    .ok_or_else(invalid)?,
            );
            if plain.canonicalize()? != root {
                return Err(invalid());
            }
            Ok(plain)
        }
        _ => Err(invalid()),
    }
}
pub struct Project {
    pub root: PathBuf,
    guard: File,
}
impl Drop for Project {
    fn drop(&mut self) {
        // A concurrent FFmpeg launch can briefly inherit the same open file
        // description. Unlock while the last project owner still has it.
        let _ = self.guard.unlock();
    }
}

pub use paida_storage::uid;
pub(crate) fn contained(p: &Path) -> bool {
    !p.as_os_str().is_empty() && p.components().all(|c| matches!(c, Component::Normal(_)))
}
pub(crate) fn checked_subdir(root: &Path, subdir: &Path) -> io::Result<()> {
    let mut current = root.to_path_buf();
    for part in subdir {
        current.push(part);
        match fs::create_dir(&current) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        if !current.symlink_metadata()?.is_dir()
            || !current.canonicalize()?.starts_with(root.canonicalize()?)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "项目目录包含外部链接",
            ));
        }
    }
    Ok(())
}
impl Project {
    pub fn exists_at(root: &Path) -> bool {
        root.join(BOARD).is_file()
    }
    pub fn open(root: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&root)?;
        let root = root.canonicalize()?;
        #[cfg(windows)]
        let root = local_disk(root)?;
        for relative in [".paida.lock", BOARD] {
            if let Ok(meta) = root.join(relative).symlink_metadata()
                && !meta.is_file()
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "无效的项目文件类型",
                ));
            }
        }
        let guard = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join(".paida.lock"))?;
        guard
            .try_lock()
            .map_err(|_| io::Error::new(io::ErrorKind::WouldBlock, "此项目已打开"))?;
        checked_subdir(&root, Path::new(BOARD).parent().unwrap())?;
        checked_subdir(&root, Path::new(MEDIA))?;
        if root
            .join("samples")
            .symlink_metadata()
            .is_ok_and(|m| !m.is_dir())
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "无效的项目样片目录",
            ));
        }
        Ok(Self { root, guard })
    }
    pub fn import(&self, path: &Path) -> io::Result<PathBuf> {
        import_file(&self.root, path)
    }
    pub fn load(&self) -> io::Result<Option<Board>> {
        let raw = match fs::read(self.root.join(BOARD)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            bytes => bytes?,
        };
        let board = Board::from_json(&raw)?;
        let canonical_root = self.root.canonicalize()?;
        for node in board.stored_nodes() {
            if let Some(audio) = &node.audio {
                let mut current = self.root.clone();
                for part in &audio.file {
                    current.push(part);
                    if let Ok(meta) = current.symlink_metadata()
                        && meta.is_symlink()
                    {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "音频素材路径包含外部链接",
                        ));
                    }
                }
                if let Ok(meta) = current.symlink_metadata()
                    && !meta.is_file()
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "无效的音频素材类型",
                    ));
                }
            }
            for path in node.asset_paths() {
                if !contained(path)
                    || self
                        .root
                        .join(path)
                        .canonicalize()
                        .is_ok_and(|p| !p.starts_with(&canonical_root))
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "素材路径超出项目目录",
                    ));
                }
            }
        }
        Ok(Some(board))
    }
    pub fn save(&self, board: &Board) -> io::Result<()> {
        self.write(&board.to_json()?)
    }
    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        let path = self.root.join(BOARD);
        let temp = path.with_extension(format!("tmp-{}", uid()));
        let mut f = File::create_new(&temp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        if let Err(e) = fs::rename(&temp, &path) {
            let _ = fs::remove_file(&temp);
            return Err(e);
        }
        Ok(())
    }
}
pub fn import_file(root: &Path, path: &Path) -> io::Result<PathBuf> {
    let ext = path
        .extension()
        .and_then(|p| p.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(
        ext.as_str(),
        "mp4" | "mov" | "webm" | "m4v" | "mkv" | "jpg" | "jpeg" | "png" | "webp"
    ) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "仅支持常用图片和视频文件",
        ));
    }
    if !path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "请选择本地媒体文件",
        ));
    }
    fs::create_dir_all(root.join(MEDIA))?;
    let rel = Path::new(MEDIA).join(format!("{}.{ext}", uid()));
    let mut from = File::open(path)?;
    let mut dest = File::create_new(root.join(&rel))?;
    io::copy(&mut from, &mut dest)?;
    dest.sync_all()?;
    Ok(rel)
}

#[cfg(all(test, unix))]
#[test]
fn closing_a_project_releases_the_lock_even_if_a_child_inherited_the_descriptor() {
    let dir = std::env::temp_dir().join(format!("paida-descriptor-{}", uid()));
    let book = Project::open(dir.clone()).unwrap();
    // A duplicate models the interval between a media worker's fork and exec.
    let inherited = book.guard.try_clone().unwrap();
    assert!(Project::open(dir.clone()).is_err());
    drop(book);
    let next = Project::open(dir.clone());
    drop(inherited);
    let opened = next.is_ok();
    drop(next);
    fs::remove_dir_all(dir).unwrap();
    assert!(opened, "a closed project remained locked");
}
