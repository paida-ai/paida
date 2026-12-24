//! An inactive document owns its project and history, never a player, GPU
//! texture cache, remote inbox or a second desktop window.
use super::*;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

pub(super) struct Parked {
    pub session: Session,
    shelf: shell::Shelf,
    work: shell::Workspace,
    posters: posters::Posters,
    missing: HashSet<PathBuf>,
}

#[derive(Default)]
pub(in crate::studio) struct Documents {
    pub order: Vec<PathBuf>,
    pub active: Option<PathBuf>,
    pub closed: Vec<(PathBuf, usize)>,
    parked: HashMap<PathBuf, Parked>,
}
impl Documents {
    pub fn bind(&mut self, path: Option<PathBuf>) {
        self.active = path.clone();
        if let Some(path) = path {
            let old = self
                .closed
                .iter()
                .position(|(p, _)| p == &path)
                .map(|i| self.closed.remove(i).1);
            if !self.order.contains(&path) {
                let pos = old.unwrap_or(self.order.len()).min(self.order.len());
                self.order.insert(pos, path);
            }
        }
    }
    pub fn tick(&mut self, tx: &mut Tx, index: &mut Index, copies: &mut Copies) -> bool {
        let mut changed = false;
        for item in self.parked.values_mut() {
            if item.session.busy() {
                changed |= item.session.collect_media();
                copies.ready.append(&mut item.session.jobs.ready_projects);
                item.posters
                    .ready
                    .extend(item.session.jobs.ready_posters.drain(..));
            }
            changed |= item.posters.collect();
            changed |= item.session.director_tick();
            if item.session.is_saving() && item.session.storage_tick() {
                index.sync(&item.session);
                changed = true;
            }
            if item.session.busy() || item.session.is_saving() || item.session.director_busy() {
                tx.wake_after(Duration::from_millis(100));
            }
        }
        changed
    }
    pub(in crate::studio) fn parked_stage(&self, path: &Path) -> Option<shell::Stage> {
        self.parked.get(path).map(|doc| doc.work.stage)
    }
    pub fn get(&self, path: &Path) -> Option<&Session> {
        self.parked.get(path).map(|p| &p.session)
    }
    pub fn get_mut(&mut self, path: &Path) -> Option<&mut Session> {
        self.parked.get_mut(path).map(|p| &mut p.session)
    }
    pub fn remove(&mut self, paths: &[PathBuf]) {
        for path in paths.iter().rev() {
            if let Some(index) = self.order.iter().position(|p| p == path) {
                self.order.remove(index);
                self.closed.retain(|(p, _)| p != path);
                self.closed.push((path.clone(), index));
                if self.closed.len() > 30 {
                    self.closed.remove(0);
                }
                self.parked.remove(path);
            }
        }
    }
    pub(super) fn resume(&mut self, path: &Path) -> Option<Studio> {
        let tab = self.parked.remove(path)?;
        let mut studio = Studio::from_session(tab.session);
        studio.posters = tab.posters;
        studio.missing = tab.missing;
        studio.shell.shelf = tab.shelf;
        studio.shell.work = tab.work;
        studio
            .draft
            .input
            .set_return_inserts_newline(studio.shell.work.stage == shell::Stage::Script);
        Some(studio)
    }
}
impl Studio {
    pub(in crate::studio) fn opened(&self, path: &Path) -> Option<&Session> {
        if self.session.root == path {
            Some(&self.session)
        } else {
            self.shell.desk.get(path)
        }
    }

    /// Commit tab removals only after the destination is usable. Strip all
    /// connection grants and release the old decoder on a document change.
    pub(super) fn install(&mut self, mut next: Self, close: &[PathBuf]) {
        let services = self.session.services.clone();
        self.stop_audio_playback();
        self.close_audio_draft();
        if self.shell.enabled {
            self.shell.desk.remove(close);
            self.shell.index.sync(&self.session);
            let mut work = std::mem::take(&mut self.shell.work);
            self.shell.work = std::mem::take(&mut next.shell.work);
            work.suspend();
            let mut shelf = std::mem::take(&mut self.shell.shelf);
            self.shell.shelf = std::mem::take(&mut next.shell.shelf);
            if self.session.storage.project.is_some() && !close.contains(&self.session.root) {
                shelf.suspend();
                self.shell.desk.parked.insert(
                    self.session.root.clone(),
                    Parked {
                        session: std::mem::take(&mut self.session),
                        shelf,
                        work,
                        posters: self.posters.park(),
                        missing: std::mem::take(&mut self.missing),
                    },
                );
            }
            next.shell = std::mem::take(&mut self.shell);
        }
        self.gen_ui.handoff_on_switch(&mut next.gen_ui);
        next.session.services = services;
        next.shell.index.sync(&next.session);
        next.shell.bind(
            next.session
                .storage
                .project
                .as_ref()
                .map(|p| p.root.clone()),
        );
        next.session.copy_library = Some(next.shell.library.clone());
        next.covered = self.covered;
        // These resources belong to the window. Keep the existing wake source
        // and image cache, but never carry the previous document's access grants.
        std::mem::swap(&mut next.pictures, &mut self.pictures);
        next.waker = self.waker.take();
        next.session.wake = next.waker.clone();
        next.probe = self.probe.take();
        #[cfg(feature = "software-preview")]
        {
            next.software = self.software.take();
        }
        next.start_remote();
        *self = next;
    }
}
