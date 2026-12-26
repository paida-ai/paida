use crate::{Session, project::Project};
use std::{
    io,
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
#[derive(Default)]
pub struct Storage {
    pub project: Option<Arc<Project>>,
    pending: Option<Instant>,
    write: Option<JoinHandle<io::Result<()>>>,
    pub error: Option<String>,
    pub(crate) stage_posters: std::collections::BTreeSet<std::path::PathBuf>,
}
impl Session {
    fn finish_save(&mut self) -> io::Result<()> {
        if let Some(write) = self.storage.write.take() {
            write
                .join()
                .map_err(|_| io::Error::other("写入线程意外中止"))??;
        }
        Ok(())
    }
    pub fn flush(&mut self) -> io::Result<()> {
        self.finish_save()?;
        if let Some(project) = &self.storage.project {
            project.save(&self.board)?;
        }
        self.dirty = false;
        self.storage.pending = None;
        self.storage.error = None;
        Ok(())
    }
    /// Bypass the typing debounce at document boundaries. The write itself
    /// still runs off the application thread.
    pub fn save_soon(&mut self) {
        self.advance_write(true);
    }
    pub fn storage_tick(&mut self) -> bool {
        self.advance_write(false)
    }
    fn advance_write(&mut self, force: bool) -> bool {
        if self.storage.project.is_none() {
            return false;
        }
        let mut changed = false;
        if self.storage.write.as_ref().is_some_and(|w| w.is_finished()) {
            self.storage.error = self.finish_save().err().map(|e| e.to_string());
            changed = true;
        }
        if self.dirty {
            self.dirty = false;
            self.storage.pending = Some(Instant::now());
        }
        if self.storage.write.is_none()
            && self
                .storage
                .pending
                .is_some_and(|t| force || t.elapsed() > Duration::from_millis(280))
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
        changed
    }
    pub fn is_saving(&self) -> bool {
        self.dirty || self.storage.write.is_some() || self.storage.pending.is_some()
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.jobs.stop_worker();
        if self.storage.project.is_some() {
            self.collect_media();
        }
        if self.storage.project.is_some()
            && (self.is_saving() || self.storage.error.is_some())
            && let Err(err) = self.flush()
        {
            eprintln!("保存画布失败: {err}");
            return;
        }
        // Only a closed, successfully saved project can forget its undo and redo
        // assets. Keep parked and recoverable canvases as well as visible ones.
        if !self.storage.stage_posters.is_empty()
            && self.storage.project.as_ref().is_some_and(|p| Arc::strong_count(p) == 1)
        {
            for node in self.board.stored_nodes() {
                for file in node.asset_paths() {
                    self.storage.stage_posters.remove(file);
                }
            }
            for file in &self.storage.stage_posters {
                if let Ok(Some(path)) = crate::stage::check_safe_existing_file(&self.root, file) {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }
}
