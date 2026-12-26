//! The project library can inspect a saved snapshot without taking an edit
//! lock, creating directories, starting workers or reading provider settings.
use super::*;
#[derive(Clone, Debug)]
pub struct Summary {
    pub kind: Option<crate::canvas::ProjectKind>,
    pub title: Option<String>,
    pub cover: Option<PathBuf>,
    pub created: SystemTime,
    pub modified: SystemTime,
}

pub(super) fn media_path(root: &Path, relative: &Path) -> io::Result<PathBuf> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "找不到项目内的普通文件");
    if !contained(relative) {
        return Err(invalid());
    }
    let mut path = root.to_path_buf();
    for component in relative {
        path.push(component);
        if path.symlink_metadata()?.is_symlink() {
            return Err(invalid());
        }
    }
    if !path.is_file() || !path.canonicalize()?.starts_with(root.canonicalize()?) {
        return Err(invalid());
    }
    Ok(path)
}

fn cover(root: &Path, board: &Board) -> Option<PathBuf> {
    board.project_nodes().find_map(|node| {
        let relative = node
            .roll
            .main()
            .map(|clip| clip.poster())
            .or_else(|| node.image.clone())
            .or_else(|| node.stage.as_ref().and_then(|s| s.poster.clone()))?;
        let ext = relative.extension()?.to_str()?.to_ascii_lowercase();
        if !matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp") {
            return None;
        }
        media_path(root, &relative).ok()
    })
}
impl Project {
    pub fn summary(root: &Path) -> io::Result<Summary> {
        let path = media_path(root, Path::new(BOARD))?;
        let stream = File::open(path)?;
        let modified = stream.metadata()?.modified()?;
        let created = fs::metadata(root)?.created().unwrap_or(modified);
        let bytes = std::io::read_to_string(stream)?;
        let board = Board::from_json(bytes.as_bytes())?;
        Ok(Summary {
            kind: board.stored_kind(),
            created,
            modified,
            cover: cover(root, &board),
            title: board.project_title,
        })
    }
}
