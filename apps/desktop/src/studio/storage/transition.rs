//! Resolve the incoming project before any outgoing tab is closed.
//! A worker prepares data only. No media player or Rune view crosses threads.
use super::*;
use crate::canvas::ProjectKind;
use std::{
    collections::HashSet,
    sync::mpsc::{self, Receiver, TryRecvError},
};

pub(in crate::studio) struct Transition {
    target: Destination,
    closing: Vec<PathBuf>,
    relocate: Option<PathBuf>,
    reading: Option<Receiver<Result<Prepared, String>>>,
}

enum Destination {
    New(PathBuf, ProjectKind),
    Existing(PathBuf),
    Home,
    Keep,
}

enum Prepared {
    Live(PathBuf),
    Project {
        session: Box<Session>,
        posters: HashSet<PathBuf>,
        missing: HashSet<PathBuf>,
    },
}

pub(super) fn media_index(session: &Session) -> (HashSet<PathBuf>, HashSet<PathBuf>) {
    let mut posters = HashSet::new();
    let mut missing = HashSet::new();
    for node in session.board.stored_nodes() {
        for clip in node.roll.iter() {
            if session
                .root
                .join(clip.poster())
                .symlink_metadata()
                .is_ok_and(|m| m.is_file())
            {
                posters.insert(clip.file.clone());
            }
            if !session.root.join(&clip.file).is_file() {
                missing.insert(clip.file.clone());
            }
        }
    }
    (posters, missing)
}

fn load(path: PathBuf, new: Option<ProjectKind>, known: Vec<PathBuf>) -> Result<Prepared, String> {
    let session = if let Some(kind) = new {
        Session::create_project(&path, kind).map_err(|e| format!("无法创建项目 · {e}"))?
    } else {
        if !Project::exists_at(&path) {
            return Err("找不到画布，请重新选择项目文件夹".into());
        }
        if let Ok(actual) = path.canonicalize()
            && let Some(existing) = known
                .into_iter()
                .find(|p| p.canonicalize().is_ok_and(|v| v == actual))
        {
            return Ok(Prepared::Live(existing));
        }
        Session::open(path).map_err(|e| format!("项目未打开 · {e}"))?
    };
    let (posters, missing) = media_index(&session);
    Ok(Prepared::Project {
        session: Box::new(session),
        posters,
        missing,
    })
}
fn settled(session: &mut Session) -> Result<bool, String> {
    if session.is_saving() {
        session.storage_tick();
    }
    if session.is_saving() {
        return Ok(false);
    }
    if session.storage.error.is_some() {
        return Err("项目保存失败，已保留原画布。请检查目录并重新保存".into());
    }
    Ok(true)
}
impl Studio {
    fn start_change(&mut self, target: Destination, closing: Vec<PathBuf>) -> Result<(), String> {
        self.ready_to_replace()?;
        for path in &closing {
            if self.opened(path).is_some_and(Session::busy) {
                return Err("有项目正在处理任务，完成后才能关闭".into());
            }
        }
        // Project loading is asynchronous. A held camera key must not edit
        // the outgoing scene again after ready_to_replace saved it.
        self.stage3d.ui.roam.clear();
        self.session.save_soon();
        for path in &closing {
            if let Some(other) = self.shell.desk.get_mut(path) {
                other.save_soon();
            }
        }
        self.shell.reset_hover();
        self.transition = Some(Transition {
            target,
            closing,
            relocate: None,
            reading: None,
        });
        Ok(())
    }
    pub(in crate::studio) fn new_canvas(&mut self) -> Result<(), String> {
        self.new_document(ProjectKind::Canvas)
    }
    pub(in crate::studio) fn new_document(&mut self, kind: ProjectKind) -> Result<(), String> {
        if !self.shell.library.is_absolute() {
            return Err("找不到本机文稿目录，请先选择项目目录".into());
        }
        self.start_change(Destination::New(self.shell.library.clone(), kind), vec![])
    }
    pub(in crate::studio) fn close_project(&mut self) -> Result<(), String> {
        let path = self.session.root.clone();
        self.close_tabs(vec![path], None)
    }
    pub(in crate::studio) fn close_tabs(
        &mut self,
        paths: Vec<PathBuf>,
        preferred: Option<PathBuf>,
    ) -> Result<(), String> {
        if paths.is_empty() {
            return Ok(());
        }
        let order = &self.shell.desk.order;
        let target = if !paths.contains(&self.session.root) {
            Destination::Keep
        } else if self.shell.home_visible {
            Destination::Home
        } else {
            let pos = order
                .iter()
                .position(|p| p == &self.session.root)
                .unwrap_or_default();
            let next = preferred
                .filter(|p| order.contains(p) && !paths.contains(p))
                .or_else(|| {
                    order
                        .iter()
                        .skip(pos)
                        .chain(order[..pos].iter().rev())
                        .find(|p| !paths.contains(*p))
                        .cloned()
                });
            next.map_or(Destination::Home, Destination::Existing)
        };
        self.start_change(target, paths)
    }
    /// Repoint a missing bookmark only after the new project has opened.
    /// Neither directory is renamed, merged or deleted.
    pub fn begin_relocate(&mut self, old: PathBuf, new: PathBuf) -> Result<(), String> {
        if self.opened(&old).is_some() {
            return Err("请先关闭原位置的项目".into());
        }
        self.start_change(Destination::Existing(new), vec![])?;
        self.transition.as_mut().unwrap().relocate = Some(old);
        Ok(())
    }
    pub fn begin_open(&mut self, path: PathBuf) -> Result<(), String> {
        if self.project_transition_pending() {
            return Err("正在切换项目".into());
        }
        if self
            .storage
            .project
            .as_ref()
            .is_some_and(|p| p.root == path)
        {
            self.shell.reveal(path);
            return Ok(());
        }
        self.start_change(Destination::Existing(path), vec![])
    }
    pub fn project_transition_pending(&self) -> bool {
        self.transition.is_some()
    }

    pub fn poll_project_transition(&mut self) -> bool {
        let Some(mut step) = self.transition.take() else {
            return false;
        };
        match self.advance(&mut step) {
            Ok(true) => {
                self.complete_intent();
                if let Some(old) = step.relocate {
                    self.shell.relocated(old, self.session.root.clone());
                }
                true
            }
            Ok(false) => {
                self.transition = Some(step);
                false
            }
            Err(error) => {
                self.abort_intent();
                self.session.jobs.note(error);
                true
            }
        }
    }

    fn resume_tab(&mut self, path: &std::path::Path, closing: &[PathBuf]) -> Result<bool, String> {
        if path == self.session.root {
            self.shell.reveal(path.to_owned());
        } else {
            let mut next = self.shell.desk.resume(path).ok_or("项目已关闭")?;
            next.session.services = self.session.services.clone();
            self.install(next, closing);
        }
        Ok(true)
    }
    fn advance(&mut self, step: &mut Transition) -> Result<bool, String> {
        if let Some(rx) = &step.reading {
            return match rx.try_recv() {
                Ok(Ok(Prepared::Live(path))) => self.resume_tab(&path, &step.closing),
                Ok(Ok(Prepared::Project {
                    session,
                    posters,
                    missing,
                })) => {
                    let mut next = Self::from_session(*session);
                    next.posters.ready = posters;
                    next.missing = missing;
                    self.install(next, &step.closing);
                    Ok(true)
                }
                Ok(Err(message)) => Err(message),
                Err(TryRecvError::Empty) => Ok(false),
                Err(TryRecvError::Disconnected) => Err("项目加载中断，已保留原画布".into()),
            };
        }
        if !settled(&mut self.session)? {
            return Ok(false);
        }
        for path in &step.closing {
            if let Some(other) = self.shell.desk.get_mut(path)
                && !settled(other)?
            {
                return Ok(false);
            }
        }
        let (path, new) = match &step.target {
            Destination::Keep => {
                self.shell.desk.remove(&step.closing);
                self.shell.save_device();
                return Ok(true);
            }
            Destination::Home => {
                self.install(Self::home(self.shell.library.clone()), &step.closing);
                return Ok(true);
            }
            Destination::Existing(path) if self.shell.desk.get(path).is_some() => {
                return self.resume_tab(path, &step.closing);
            }
            Destination::Existing(path) => (path.clone(), None),
            Destination::New(parent, kind) => (parent.clone(), Some(*kind)),
        };
        let (sender, rx) = mpsc::channel();
        let wake = self.session.wake.clone();
        let known = self
            .shell
            .desk
            .order
            .iter()
            .filter(|p| self.opened(p).is_some())
            .cloned()
            .collect();
        std::thread::Builder::new()
            .name("paida-open".into())
            .spawn(move || {
                let _ = sender.send(load(path, new, known));
                if let Some(wake) = wake {
                    wake()
                }
            })
            .map_err(|e| format!("无法开始加载 · {e}"))?;
        step.reading = Some(rx);
        Ok(false)
    }
}
