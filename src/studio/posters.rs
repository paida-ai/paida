//! Lazily migrate only visible takes. An older JPEG may have used the wrong
//! matrix, so display one consistent still, never JPEG → blank → PNG → movie.
use super::*;
use crate::project::Project;
use std::{
    cell::{OnceCell, RefCell},
    collections::HashSet,
    sync::mpsc::{self, Receiver, Sender},
};

#[derive(Default)]
pub(super) struct Posters {
    pub ready: HashSet<PathBuf>,
    requested: RefCell<HashSet<PathBuf>>,
    fallback: HashSet<PathBuf>,
    worker: OnceCell<Upgrade>,
}

struct Upgrade {
    request: Sender<Clip>,
    done: Receiver<(PathBuf, bool)>,
}

impl Upgrade {
    fn start(project: &Arc<Project>, wake: Waker) -> Self {
        let project = Arc::downgrade(project);
        let (request, pending) = mpsc::channel::<Clip>();
        let (completed, done) = mpsc::channel();
        // Bound CPU and disk use to a single active job. The project lock
        // stays live until that job ends. Closing the board drops the queue.
        let _ = std::thread::Builder::new()
            .name("paida-posters".into())
            .spawn(move || {
                for clip in pending {
                    let Some(project) = project.upgrade() else {
                        break;
                    };
                    let out = project.root.join(clip.poster());
                    let ready = out.symlink_metadata().is_err()
                        && crate::media::make_poster(&project.root, &clip).is_ok();
                    if completed.send((clip.file, ready)).is_err() {
                        break;
                    }
                    wake();
                }
            });
        Self { request, done }
    }
}

impl Posters {
    pub fn collect(&mut self) -> bool {
        let Some(worker) = self.worker.get() else {
            return false;
        };
        let mut changed = false;
        for (file, success) in worker.done.try_iter() {
            let index = if success {
                &mut self.ready
            } else {
                &mut self.fallback
            };
            index.insert(file);
            changed = true;
        }
        changed
    }
}

impl Studio {
    pub(super) fn video_poster(&self, clip: &Clip) -> Option<rune::Pixels> {
        let posters = &self.posters;
        if posters.ready.contains(&clip.file) {
            return Some(self.poster(&clip.poster(), 768.));
        }
        if !self.snapshot
            && !self.missing.contains(&clip.file)
            && !posters.fallback.contains(&clip.file)
            && let (Some(project), Some(wake)) = (&self.storage.project, &self.waker)
        {
            let mut requested = posters.requested.borrow_mut();
            if requested.contains(&clip.file) {
                return None;
            }
            let worker = posters
                .worker
                .get_or_init(|| Upgrade::start(project, wake.clone()));
            if worker.request.send(clip.clone()).is_ok() {
                requested.insert(clip.file.clone());
                return None;
            }
        }
        // Missing FFmpeg or a read-only volume must leave old projects usable.
        Some(self.poster(&clip.file.with_extension("jpg"), 768.))
    }
}
