//! Serialize navigation with saves and MCP revocation. A worker prepares only
//! data, never a Rune model. Wait for the old session's pending save before
//! opening another directory. A failed open leaves the live session untouched.
use super::*;
use std::{
    collections::HashSet,
    sync::mpsc::{self, Receiver, TryRecvError},
};

pub(in crate::studio) enum Transition {
    Saving(Destination),
    Reading(Receiver<Result<Prepared, String>>),
}

pub(in crate::studio) enum Destination {
    New(PathBuf),
    Existing(PathBuf),
    Home,
}

pub(in crate::studio) enum Prepared {
    ExistingTab,
    Project {
        session: Box<Session>,
        posters: HashSet<PathBuf>,
        missing: HashSet<PathBuf>,
    },
}

pub(super) fn media_index(session: &Session) -> (HashSet<PathBuf>, HashSet<PathBuf>) {
    let mut posters = HashSet::new();
    let mut missing = HashSet::new();
    for node in session.board.nodes.values() {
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

fn load(destination: Destination, current: Option<PathBuf>) -> Result<Prepared, String> {
    let session = match destination {
        Destination::New(parent) => {
            Session::create_in(&parent).map_err(|e| format!("无法创建项目 · {e}"))?
        }
        Destination::Existing(dir) => {
            if !Project::exists_at(&dir) {
                return Err("找不到画布，请选择包含 episodes 的拍嗒项目文件夹".into());
            }
            if let Some(existing) = current
                && let Ok(canonical) = dir.canonicalize()
                && Some(canonical) == existing.canonicalize().ok()
            {
                return Ok(Prepared::ExistingTab);
            }
            Session::open(dir).map_err(|e| format!("项目未打开 · {e}"))?
        }
        Destination::Home => unreachable!("closing requires no disk read"),
    };
    let (posters, missing) = media_index(&session);
    Ok(Prepared::Project {
        session: Box::new(session),
        posters,
        missing,
    })
}

impl Studio {
    fn start_change(&mut self, target: Destination) -> Result<(), String> {
        self.ready_to_replace()?;
        self.shell.reset_hover();
        self.transition = Some(Transition::Saving(target));
        Ok(())
    }

    pub(in crate::studio) fn new_canvas(&mut self) -> Result<(), String> {
        if !self.shell.library.is_absolute() {
            return Err("找不到本机文稿目录，请先选择项目目录".into());
        }
        self.start_change(Destination::New(self.shell.library.clone()))
    }

    pub(in crate::studio) fn close_project(&mut self) -> Result<(), String> {
        self.start_change(Destination::Home)
    }

    pub fn begin_open(&mut self, path: PathBuf) -> Result<(), String> {
        if !self.project_transition_pending()
            && self
                .storage
                .project
                .as_ref()
                .is_some_and(|p| p.root == path)
        {
            self.shell.home_visible = false;
            return Ok(());
        }
        self.start_change(Destination::Existing(path))
    }

    pub fn project_transition_pending(&self) -> bool {
        self.transition.is_some()
    }

    pub fn poll_project_transition(&mut self) -> bool {
        let Some(step) = self.transition.take() else {
            return false;
        };
        match step {
            Transition::Saving(target) => {
                self.session.storage_tick();
                if self.session.is_saving() {
                    self.transition = Some(Transition::Saving(target));
                    return false;
                }
                if self.session.storage.error.is_some() {
                    self.session.jobs.note("当前项目保存失败，已保留原画布");
                    return true;
                }
                if matches!(target, Destination::Home) {
                    self.replace(Self::home(self.shell.library.clone()));
                    return true;
                }
                let (sender, receiver) = mpsc::channel();
                let wake = self.session.wake.clone();
                let current = self.storage.project.as_ref().map(|p| p.root.clone());
                let worker =
                    std::thread::Builder::new()
                        .name("paida-open".into())
                        .spawn(move || {
                            let _ = sender.send(load(target, current));
                            if let Some(wake) = wake {
                                wake()
                            }
                        });
                match worker {
                    Ok(_) => self.transition = Some(Transition::Reading(receiver)),
                    Err(e) => self.session.jobs.note(format!("无法开始加载 · {e}")),
                }
            }
            Transition::Reading(receiver) => match receiver.try_recv() {
                Ok(Ok(Prepared::ExistingTab)) => self.shell.home_visible = false,
                Ok(Ok(Prepared::Project {
                    session,
                    posters,
                    missing,
                })) => {
                    let mut studio = Self::from_session(*session);
                    studio.posters.ready = posters;
                    studio.missing = missing;
                    self.replace(studio);
                }
                Ok(Err(error)) => self.session.jobs.note(error),
                Err(TryRecvError::Empty) => {
                    self.transition = Some(Transition::Reading(receiver));
                    return false;
                }
                Err(TryRecvError::Disconnected) => {
                    self.session.jobs.note("项目加载中断，已保留原画布")
                }
            },
        }
        true
    }
}
