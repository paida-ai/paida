//! Make a portable snapshot. Referenced files are independent copies. Never
//! recursively copy a project, its lock, or any unregistered sibling file.
use super::*;
use crate::Session;
use std::{
    collections::BTreeSet,
    io::Read,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(crate) struct Snapshot {
    source: Arc<Project>,
    bytes: Vec<u8>,
    destination: PathBuf,
    title: String,
}
impl Snapshot {
    pub fn prepare(s: &Session, title: Option<String>) -> Result<Self, String> {
        let destination = s
            .copy_library
            .clone()
            .filter(|p| p.is_absolute())
            .ok_or("未指定本机副本目录")?;
        let source = s.storage.project.clone().ok_or("请先打开项目")?;
        let title = match title {
            Some(name) => validate_title(&name)?.to_string(),
            None => {
                let name = s
                    .board
                    .project_title
                    .as_deref()
                    .or_else(|| s.root.file_name()?.to_str())
                    .filter(|v| validate_title(v).is_ok())
                    .unwrap_or("项目");
                format!(
                    "{} 副本",
                    name.chars()
                        .take(TITLE_LIMIT - 3)
                        .collect::<String>()
                        .trim_end()
                )
            }
        };
        let bytes = s.board.to_json().map_err(|_| "无法读取当前画布")?;
        Ok(Self {
            source,
            bytes,
            destination,
            title,
        })
    }
    pub fn write(self, stop: &AtomicBool) -> Result<PathBuf, String> {
        let mut board = Board::from_json(&self.bytes).map_err(|_| "画布数据无法复制")?;
        board.project_title = Some(self.title);
        let mut files = BTreeSet::new();
        let mut stages = crate::stage::StageCopy::default();
        for node in board.stored_nodes() {
            files.extend(node.asset_paths().cloned());
            if let Some(stage) = &node.stage {
                cancelled(stop)?;
                stages.collect(&self.source.root, stage, &mut files)?;
            }
            for clip in node.roll.iter() {
                for suffix in ["poster.png", "preview.mp4", "display.mp4"] {
                    let path = clip.file.with_extension(suffix);
                    if self.source.root.join(&path).symlink_metadata().is_ok() {
                        files.insert(path);
                    }
                }
            }
        }
        let documents = stages.finish(&self.source.root, &mut files)?;
        let mut inputs = Vec::with_capacity(files.len());
        for file in files {
            cancelled(stop)?;
            if !file.starts_with(MEDIA)
                && !file.starts_with("samples")
                && !file.starts_with(crate::stage::STAGES_DIR)
                && !file.starts_with(crate::stage::MODELS_DIR)
            {
                return Err("工程引用了素材目录以外的文件".into());
            }
            let ext = file
                .extension()
                .and_then(|v| v.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !matches!(
                ext.as_str(),
                "jpg"
                    | "jpeg"
                    | "png"
                    | "webp"
                    | "mp4"
                    | "mov"
                    | "webm"
                    | "m4v"
                    | "mkv"
                    | "wav"
                    | "json"
                    | "glb"
            ) {
                return Err("工程包含不支持复制的文件类型".into());
            }
            let actual = overview::media_path(&self.source.root, &file)
                .map_err(|_| "缺少原片或引用了外部链接，未创建副本")?;
            inputs.push((file, actual));
        }
        let mut output =
            Reserved::create(&self.destination).map_err(|_| "无法在指定的目录创建副本")?;
        let project = Project::open(output.dir.clone()).map_err(|_| "无法初始化副本")?;
        let mut buf = vec![0; 512 * 1024];
        for (relative, path) in inputs {
            let fail = |_: io::Error| "复制素材失败，请检查文件和剩余空间";
            let mut input = File::open(path).map_err(fail)?;
            checked_subdir(&project.root, relative.parent().unwrap()).map_err(fail)?;
            let path = project.root.join(relative);
            let mut stream = File::create_new(&path).map_err(fail)?;
            output.written.push(path);
            loop {
                cancelled(stop)?;
                let len = input.read(&mut buf).map_err(fail)?;
                if len == 0 {
                    break;
                }
                stream.write_all(&buf[..len]).map_err(fail)?;
            }
            stream.sync_all().map_err(fail)?;
        }
        for (path, bytes) in documents {
            cancelled(stop)?;
            crate::stage::atomic_write_bytes(&project.root, &path, &bytes)?;
            output.written.push(project.root.join(path));
        }
        // The canvas file is our commit point. Interruptions before this line
        // never publish an incomplete project to the library.
        cancelled(stop)?;
        project.save(&board).map_err(|_| "无法保存项目副本")?;
        output.committed = true;
        Ok(project.root.clone())
    }
}
fn cancelled(stop: &AtomicBool) -> Result<(), String> {
    if stop.load(Ordering::Acquire) {
        Err("已取消复制".into())
    } else {
        Ok(())
    }
}
struct Reserved {
    dir: PathBuf,
    written: Vec<PathBuf>,
    committed: bool,
}
impl Reserved {
    fn create(parent: &Path) -> io::Result<Self> {
        fs::create_dir_all(parent)?;
        for i in 1..=10000 {
            let dir = parent.join(format!("项目副本 {i}"));
            match fs::create_dir(&dir) {
                Ok(()) => {
                    return Ok(Self {
                        dir,
                        written: vec![],
                        committed: false,
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::other("没有可用的副本目录"))
    }
}
impl Drop for Reserved {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        for path in &self.written {
            let _ = fs::remove_file(path);
        }
        let _ = fs::remove_file(self.dir.join(".paida.lock"));
        for key in [
            "samples",
            crate::stage::MODELS_DIR,
            "library",
            crate::stage::STAGES_DIR,
            MEDIA,
            "episodes/ep01/canvases",
            "episodes/ep01",
            "episodes",
        ] {
            let _ = fs::remove_dir(self.dir.join(key));
        }
        let _ = fs::remove_dir(&self.dir);
    }
}
