use super::*;
use crate::project::Project;
use std::io;
mod documents;
mod duplicate;
pub(super) use duplicate::Copies;
mod rename;
pub(super) use rename::PendingRename;
mod index;
pub(super) use documents::Documents;
pub(super) use index::Index;
mod transition;
pub(super) use transition::Transition;

// Only the explicit sample runner and its regression tests install this media.
const DEMO: &[(&str, &[u8])] = &[
    (
        "portrait.jpg",
        include_bytes!("../../../../samples/portrait.jpg"),
    ),
    ("tram.jpg", include_bytes!("../../../../samples/tram.jpg")),
    (
        "window.mp4",
        include_bytes!("../../../../samples/window.mp4"),
    ),
    (
        "window.jpg",
        include_bytes!("../../../../samples/window.jpg"),
    ),
    ("turn.mp4", include_bytes!("../../../../samples/turn.mp4")),
    ("turn.jpg", include_bytes!("../../../../samples/turn.jpg")),
    (
        "window.preview.mp4",
        include_bytes!("../../../../samples/window.preview.mp4"),
    ),
    (
        "turn.preview.mp4",
        include_bytes!("../../../../samples/turn.preview.mp4"),
    ),
];

fn library() -> PathBuf {
    if let Some(path) = std::env::var_os("PAIDA_LIBRARY_DIR").map(PathBuf::from)
        && path.is_absolute()
    {
        return path;
    }
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .filter(|base| base.is_absolute())
        .map(|base| base.join("Documents").join("Paida"))
        .unwrap_or_default()
}

impl Studio {
    pub fn home(library: PathBuf) -> Self {
        let mut state = Self::from_session(Session::preview(Board::default(), PathBuf::new()));
        state.shell = shell::Shell::home(library);
        state
    }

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
            return Self::open_sample(PathBuf::from(report).with_extension("project"))
                .expect("open isolated validation project");
        }
        if let Some(path) = std::env::var_os("PAIDA_SAMPLE_DIR") {
            if std::env::args_os().any(|a| a == "--snap") {
                return Self::demo();
            }
            return Self::open_sample(path.into()).unwrap_or_else(|e| {
                let mut state = Self::demo();
                state.storage.error = Some(format!("示例打开失败 · {e}"));
                state
            });
        }
        let mut studio = Self::home(library());
        let restore = studio.shell.load_device();
        let mut args = std::env::args_os().skip(1);
        let dir = if args.next().as_deref() == Some(std::ffi::OsStr::new("--project")) {
            args.next()
        } else {
            std::env::var_os("PAIDA_PROJECT_DIR")
        };
        // An explicit directory always takes precedence, including a failed open.
        let launch = if let Some(path) = dir {
            studio.switch_project(path.into())
        } else if let Some(active) = restore {
            studio.begin_open(active)
        } else {
            Ok(())
        };
        if let Err(message) = launch {
            studio.session.jobs.note(message);
        }
        studio
    }
    /// Open a user project without touching fixtures or inferring a selection.
    pub fn open_project(dir: PathBuf) -> io::Result<Self> {
        let mut session = Session::open(dir)?;
        if !Project::exists_at(&session.root) {
            session.flush()?;
        }
        let mut studio = Self::from_session(session);
        studio.shell = shell::Shell::project(library());
        studio.shell.bind_document(&mut studio.session);
        studio.session.copy_library = Some(studio.shell.library.clone());
        studio.ensure_standalone_journal_loaded();
        studio.index_media();
        Ok(studio)
    }

    pub fn open_sample(dir: PathBuf) -> io::Result<Self> {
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
                    include_bytes!("../../../../samples/window.poster.png").as_slice(),
                ),
                (
                    "turn",
                    include_bytes!("../../../../samples/turn.poster.png").as_slice(),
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
        s.draft = panel::Draft::new(&s.session.board, s.session.selected.first().copied());
        s.session.root = project.root.clone();
        s.session.storage.project = Some(Arc::new(project));
        s.index_media();
        Ok(s)
    }

    fn index_media(&mut self) {
        (self.posters.ready, self.missing) = transition::media_index(&self.session);
    }

    fn ready_to_replace(&mut self) -> Result<(), String> {
        if self.transition.is_some() {
            return Err("正在切换项目".into());
        }
        if self.bridge.inbox.is_some() || self.bridge.from_cli {
            return Err("请断开当前项目的 MCP 连接后再切换".into());
        }
        if self.lab.expanded || self.gen_ui.visible() || self.recut.is_some() {
            return Err("请先完成当前编辑或任务".into());
        }
        self.save_open_stage()?;
        self.sync_text();
        Ok(())
    }

    pub fn switch_project(&mut self, dir: PathBuf) -> Result<(), String> {
        if !Project::exists_at(&dir) {
            return Err("请选择包含 episodes 的拍嗒项目文件夹".into());
        }
        if let Some(project) = self.session.storage.project.as_ref()
            && let Ok(canonical) = dir.canonicalize()
            && Some(canonical) == project.root.canonicalize().ok()
        {
            self.shell.home_visible = false;
            return Ok(());
        }
        self.ready_to_replace()?;
        if self.busy() {
            return Err("请先完成当前任务".into());
        }
        if self.session.is_saving() || self.session.storage.error.is_some() {
            self.flush().map_err(|_| "当前项目保存失败，已保留原画布")?;
        }
        let other = Self::open_project(dir).map_err(|e| format!("项目未打开 · {e}"))?;
        self.install(other, &[]);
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
                        if let Err(e) = s.begin_open(paths) {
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
        self.edit(paida_service::Operation::Choose(
            paida_service::operations::Choose {
                node_id: id,
                take_id: take,
            },
        ))
    }
    pub fn flush(&mut self) -> io::Result<()> {
        self.stage_flush_pending().map_err(io::Error::other)?;
        self.sync_text();
        self.session.flush().map_err(|error| {
            if !self.stage_is_open() {
                return error;
            }
            self.session.storage.error = Some(error.to_string());
            let message = format!("项目保存失败：{error}");
            self.stage3d.set_notice(message.clone());
            io::Error::new(error.kind(), message)
        })
    }
    // A stage gesture lives outside Session until it is committed. Persist its
    // updated canvas reference too, before releasing this editor or its tab.
    pub(super) fn save_open_stage(&mut self) -> Result<(), String> {
        if self.stage_is_open()
            && (self.stage3d.dirty_gesture
                || self.session.is_saving()
                || self.session.storage.error.is_some())
        {
            self.flush().map_err(|error| error.to_string())?;
        }
        Ok(())
    }
    pub(super) fn leave_stage_editor(&mut self) -> bool {
        if self.stage_is_open() {
            self.stage_close();
        }
        !self.stage_is_open()
    }
    pub(super) fn on_close_request(&mut self, tx: &mut Tx) -> rune::CloseResponse {
        if self.defer_settings_exit(false, tx)
            || self.defer_retake_exit(false, tx)
            || self.defer_recut_exit(false, tx)
            || self.save_open_stage().is_err()
        {
            tx.instant();
            return rune::CloseResponse::Defer;
        }
        rune::CloseResponse::Close
    }
    pub(super) fn on_quit_request(&mut self, tx: &mut Tx) -> rune::QuitResponse {
        if self.defer_settings_exit(true, tx)
            || self.defer_retake_exit(true, tx)
            || self.defer_recut_exit(true, tx)
            || self.save_open_stage().is_err()
        {
            tx.instant();
            rune::QuitResponse::Defer
        } else {
            rune::QuitResponse::Quit
        }
    }
    pub(super) fn storage_tick(&mut self, tx: &mut Tx) -> bool {
        let changed = self.session.storage_tick();
        if changed && self.shell.enabled && !self.session.is_saving() {
            self.shell.index.sync(&self.session);
        }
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
