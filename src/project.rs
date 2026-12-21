//! Single-writer, portable workspace. Credentials and task receipts never enter canvas JSON.
use crate::canvas::Board;
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const BOARD: &str = "episodes/ep01/canvases/main.canvas.json";
pub const MEDIA: &str = "episodes/ep01/assets";
pub struct Project {
    pub root: PathBuf,
    _guard: File,
}
pub fn uid() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros() as u64
}
fn contained(p: &Path) -> bool {
    !p.as_os_str().is_empty() && p.components().all(|c| matches!(c, Component::Normal(_)))
}
impl Project {
    pub fn open(root: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&root)?;
        let root = root.canonicalize()?;
        let guard = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join(".paida.lock"))?;
        guard
            .try_lock()
            .map_err(|_| io::Error::new(io::ErrorKind::WouldBlock, "此项目已打开"))?;
        fs::create_dir_all(root.join(BOARD).parent().unwrap())?;
        fs::create_dir_all(root.join(MEDIA))?;
        Ok(Self {
            root,
            _guard: guard,
        })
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
        for node in board.nodes.values() {
            for path in node.image.iter().chain(node.roll.iter().map(|c| &c.file)) {
                if !contained(path)
                    || self
                        .root
                        .join(path)
                        .canonicalize()
                        .is_ok_and(|p| !p.starts_with(&self.root))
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
