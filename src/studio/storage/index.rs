//! Saved summaries are read in the background. Selection, history and open
//! project titles always come from the session that owns the document.
use super::*;
use crate::project::Summary;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::Path,
    sync::mpsc,
};
type Report = (PathBuf, Result<Summary, io::ErrorKind>);

#[derive(Default)]
pub(in crate::studio) struct Index {
    revisions: HashMap<PathBuf, u64>,
    queued: HashSet<PathBuf>,
    entries: HashMap<PathBuf, Result<Summary, io::ErrorKind>>,
    pending: VecDeque<PathBuf>,
    reading: Option<mpsc::Receiver<Report>>,
}
impl Index {
    pub fn reading(&self) -> bool {
        self.reading.is_some() || !self.pending.is_empty()
    }
    pub fn renamed(&mut self, path: &Path, title: String) {
        if let Some(Ok(brief)) = self.entries.get_mut(path) {
            brief.title = Some(title);
            brief.modified = std::time::SystemTime::now();
        }
    }
    pub fn get(&self, path: &Path) -> Option<&Summary> {
        self.entries.get(path)?.as_ref().ok()
    }
    pub fn issue(&self, path: &Path) -> Option<&'static str> {
        let reason = self.entries.get(path)?.as_ref().err()?;
        Some(match reason {
            io::ErrorKind::NotFound => "找不到项目",
            io::ErrorKind::PermissionDenied => "文件夹无权限",
            _ => "项目暂不可读",
        })
    }
    pub fn sync(&mut self, session: &Session) {
        if session.storage.project.is_none()
            || session.is_saving()
            || session.storage.error.is_some()
        {
            return;
        }
        if self.revisions.get(&session.root) != Some(&session.revision) {
            self.revisions
                .insert(session.root.clone(), session.revision);
            self.request(session.root.clone());
        }
    }
    pub fn ensure(&mut self, path: &Path) {
        if !self.entries.contains_key(path) && !self.revisions.contains_key(path) {
            self.request(path.to_owned());
        }
    }
    pub fn request(&mut self, path: PathBuf) {
        if self.queued.insert(path.clone()) {
            self.pending.push_back(path);
        }
    }
    pub fn forget(&mut self, path: &Path) {
        self.entries.remove(path);
        self.revisions.remove(path);
        self.queued.remove(path);
        self.pending.retain(|p| p != path);
    }
    pub fn tick(&mut self, tx: &mut Tx) -> bool {
        let mut changed = false;
        while let Some(rx) = &self.reading {
            match rx.try_recv() {
                Ok((path, result)) => {
                    self.entries.insert(path, result);
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.reading = None;
                    changed = true;
                }
            }
        }
        if self.reading.is_none() && !self.pending.is_empty() {
            let batch = self
                .pending
                .drain(..self.pending.len().min(16))
                .collect::<Vec<_>>();
            for path in &batch {
                self.queued.remove(path);
            }
            let (writer, reader) = mpsc::channel();
            if std::thread::Builder::new()
                .name("paida-overviews".to_owned())
                .spawn(move || {
                    for path in batch {
                        let info = Project::summary(&path).map_err(|e| e.kind());
                        if writer.send((path, info)).is_err() {
                            break;
                        }
                    }
                })
                .is_ok()
            {
                self.reading = Some(reader);
            }
        }
        if self.reading.is_some() || !self.pending.is_empty() {
            tx.wake_after(Duration::from_millis(35));
        }
        changed
    }
}
impl Studio {
    pub(in crate::studio) fn title_for(&self, path: &Path) -> String {
        let explicit = match self.opened(path) {
            Some(session) => session.board.project_title.as_deref(),
            None => self.shell.index.get(path).and_then(|v| v.title.as_deref()),
        };
        explicit.map(str::to_owned).unwrap_or_else(|| {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        })
    }
    pub(in crate::studio) fn note_result(&mut self, result: Result<(), String>) {
        if let Err(e) = result {
            self.session.jobs.note(e);
        }
    }
    pub(in crate::studio) fn visit_project(&mut self, path: PathBuf) {
        let result = self.begin_open(path);
        self.note_result(result);
    }
}
