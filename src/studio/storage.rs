use super::*;
use crate::project::Project;
use std::{
    io,
    thread::{self, JoinHandle},
};

// Built-in, authored demo media is only installed on first open of a new project.
const DEMO: &[(&str, &[u8])] = &[
    ("portrait.jpg", include_bytes!("../../samples/portrait.jpg")),
    ("tram.jpg", include_bytes!("../../samples/tram.jpg")),
    ("window.mp4", include_bytes!("../../samples/window.mp4")),
    ("window.jpg", include_bytes!("../../samples/window.jpg")),
    ("turn.mp4", include_bytes!("../../samples/turn.mp4")),
    ("turn.jpg", include_bytes!("../../samples/turn.jpg")),
    (
        "window.preview.mp4",
        include_bytes!("../../samples/window.preview.mp4"),
    ),
    (
        "turn.preview.mp4",
        include_bytes!("../../samples/turn.preview.mp4"),
    ),
];

#[derive(Default)]
pub(super) struct Storage {
    pub project: Option<Arc<Project>>,
    pending: Option<Instant>,
    write: Option<JoinHandle<io::Result<()>>>,
    pub error: Option<String>,
}
fn path() -> PathBuf {
    if let Some(p) = std::env::var_os("PAIDA_PROJECT_DIR") {
        return p.into();
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    home.join("Documents").join("Paida").join("雨夜来电")
}
impl Studio {
    pub(super) fn startup() -> Self {
        if let Some(report) = std::env::var_os("PAIDA_SMOKE_REPORT") {
            return Self::open_project(PathBuf::from(report).with_extension("project"))
                .expect("open isolated validation project");
        }
        if std::env::args_os().any(|a| a == "--snap") {
            return Self::demo();
        }
        Self::open_project(path()).unwrap_or_else(|e| {
            let mut state = Self::demo();
            state.storage.error = Some(format!("项目无法打开 · 仅预览示例 · {e}"));
            state
        })
    }
    pub fn open_project(dir: PathBuf) -> io::Result<Self> {
        let project = Project::open(dir)?;
        let mut s = Self::demo();
        if let Some(board) = project.load()? {
            s.board = board;
            s.editor
                .selected
                .retain(|id| s.board.nodes.contains_key(id));
        } else {
            let media = project.root.join("samples");
            std::fs::create_dir_all(&media)?;
            for (stem, poster) in [
                (
                    "window",
                    include_bytes!("../../samples/window.poster.png").as_slice(),
                ),
                (
                    "turn",
                    include_bytes!("../../samples/turn.poster.png").as_slice(),
                ),
            ] {
                let path = media.join(format!("{stem}.poster.png"));
                if !media.join(format!("{stem}.mp4")).exists()
                    && !media.join(format!("{stem}.preview.mp4")).exists()
                    && !path.exists()
                {
                    std::fs::write(path, poster)?;
                }
            }
            for (name, blob) in DEMO {
                let out = media.join(name);
                if !out.exists() {
                    std::fs::write(&out, blob)?;
                }
            }
            project.save(&s.board)?;
        }
        for node in s.board.nodes.values() {
            for clip in node.roll.iter() {
                if project
                    .root
                    .join(clip.poster())
                    .symlink_metadata()
                    .is_ok_and(|m| m.is_file())
                {
                    s.posters.ready.insert(clip.file.clone());
                }
                if !project.root.join(&clip.file).is_file() {
                    s.missing.insert(clip.file.clone());
                }
            }
        }
        s.draft = panel::Draft::new(&s.board, s.editor.selected.first().copied());
        s.root = project.root.clone();
        s.storage.project = Some(Arc::new(project));
        Ok(s)
    }

    pub fn choose(&mut self, id: u64, take: u64) -> bool {
        if !self
            .board
            .get(id)
            .is_some_and(|n| n.roll.clip(take).is_some())
        {
            return false;
        }
        if let Some(clip) = self.board.get(id).and_then(|n| n.roll.clip(take)) {
            if !self.root.join(&clip.file).is_file() {
                self.missing.insert(clip.file.clone());
            } else {
                self.missing.remove(&clip.file);
            }
        }
        let undo = self.apply(surface::Change::Main(id, take));
        self.editor.record(undo);
        self.compare = None;
        true
    }
    fn finish_save(&mut self) -> io::Result<()> {
        if let Some(write) = self.storage.write.take() {
            write
                .join()
                .map_err(|_| io::Error::other("写入线程意外中止"))??;
        }
        Ok(())
    }
    pub fn flush(&mut self) -> io::Result<()> {
        self.sync_text();
        self.finish_save()?;
        if let Some(project) = &self.storage.project {
            project.save(&self.board)?;
        }
        self.editor.dirty = false;
        self.storage.pending = None;
        self.storage.error = None;
        Ok(())
    }
    pub(super) fn storage_tick(&mut self, tx: &mut Tx) -> bool {
        if self.storage.project.is_none() {
            return false;
        }
        let mut changed = false;
        if self.storage.write.as_ref().is_some_and(|w| w.is_finished()) {
            self.storage.error = self.finish_save().err().map(|e| e.to_string());
            changed = true;
        }
        if self.editor.dirty {
            self.editor.dirty = false;
            self.storage.pending = Some(Instant::now());
        }
        if self.storage.write.is_none()
            && self
                .storage
                .pending
                .is_some_and(|t| t.elapsed() > Duration::from_millis(280))
        {
            self.storage.pending = None;
            let project = self.storage.project.as_ref().unwrap().clone();
            match self.board.to_json() {
                Ok(bytes) => {
                    self.storage.write = Some(thread::spawn(move || project.write(&bytes)))
                }
                Err(e) => self.storage.error = Some(e.to_string()),
            }
            changed = true;
        }
        if self.storage.write.is_some() || self.storage.pending.is_some() {
            tx.wake_after(Duration::from_millis(100));
        }
        changed
    }
    pub(super) fn is_saving(&self) -> bool {
        self.editor.dirty || self.storage.write.is_some() || self.storage.pending.is_some()
    }
}
impl Drop for Studio {
    fn drop(&mut self) {
        self.sync_text();
        self.jobs.stop_worker();
        if self.storage.project.is_some() {
            self.collect_media();
        }
        if self.storage.project.is_some()
            && (self.is_saving() || self.storage.error.is_some())
            && let Err(err) = self.flush()
        {
            eprintln!("保存画布失败: {err}");
        }
    }
}
