use super::*;
use crate::project::Project;
use std::io;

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
        if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--mcp-window")) {
            let options = paida_service::Options::parse(std::env::args_os().skip(2), true)
                .unwrap_or_else(|e| {
                    eprintln!("{e}");
                    std::process::exit(2)
                });
            let mut s = Self::open_project(options.project.clone()).unwrap_or_else(|e| {
                eprintln!("项目无法打开 · {e}");
                std::process::exit(1)
            });
            s.bridge.startup = Some(options);
            return s;
        }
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
            s.session.board = board;
            s.session
                .selected
                .retain(|id| s.session.board.nodes.contains_key(id));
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
            project.save(&s.session.board)?;
        }
        for node in s.session.board.nodes.values() {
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
        s.draft = panel::Draft::new(&s.session.board, s.session.selected.first().copied());
        s.session.root = project.root.clone();
        s.session.storage.project = Some(Arc::new(project));
        Ok(s)
    }

    pub fn switch_project(&mut self, dir: PathBuf) -> Result<(), String> {
        if self.bridge.inbox.is_some() || self.bridge.from_cli {
            return Err("请断开当前项目的 MCP 连接后再切换".into());
        }
        if self.busy() || self.lab.expanded {
            return Err("请先完成当前编辑或任务".into());
        }
        if !Project::exists_at(&dir) {
            return Err("请选择包含 episodes 的拍嗒项目文件夹".into());
        }
        if dir.canonicalize().ok().as_ref() == Some(&self.session.root) {
            return Ok(());
        }
        if self.session.storage.project.is_some() {
            self.flush().map_err(|_| "当前项目保存失败，已保留原画布")?;
        }
        let mut other = Self::open_project(dir).map_err(|e| format!("项目未打开 · {e}"))?;
        if let Some(w) = self.waker.clone() {
            super::setup(&mut other, w);
        }
        *self = other;
        Ok(())
    }
    pub(super) fn choose_folder(&mut self, tx: &mut Tx) {
        tx.open_folder(
            rune::FileDialogOptions {
                title: "打开拍嗒项目文件夹".into(),
                ..Default::default()
            },
            |s: &mut Studio, answer, tx| {
                match answer {
                    Ok(Some(paths)) => {
                        if let Err(e) = s.switch_project(paths) {
                            s.session.jobs.note(e)
                        }
                    }
                    Err(e) => s.session.jobs.note(format!("无法打开目录 · {e}")),
                    _ => {}
                }
                tx.instant();
            },
        );
    }
    pub fn choose(&mut self, id: u64, take: u64) -> bool {
        if !self
            .session
            .board
            .get(id)
            .is_some_and(|n| n.roll.clip(take).is_some())
        {
            return false;
        }
        if let Some(clip) = self.session.board.get(id).and_then(|n| n.roll.clip(take)) {
            if !self.session.root.join(&clip.file).is_file() {
                self.missing.insert(clip.file.clone());
            } else {
                self.missing.remove(&clip.file);
            }
        }
        if !self.session.choose(id, take) {
            return false;
        }
        self.deck.stop();
        self.reconcile();
        self.compare = None;
        true
    }
    pub fn flush(&mut self) -> io::Result<()> {
        self.sync_text();
        self.session.flush()
    }
    pub(super) fn storage_tick(&mut self, tx: &mut Tx) -> bool {
        let changed = self.session.storage_tick();
        if self.session.is_saving() {
            tx.wake_after(Duration::from_millis(100));
        }
        changed
    }
}
impl Drop for Studio {
    fn drop(&mut self) {
        self.sync_text();
    }
}
