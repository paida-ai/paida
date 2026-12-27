//! Device preferences and a small list of explicit opens. No project data,
//! provider settings, authorization flags, credentials or job payloads.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::Path,
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Device {
    appearance: String,
    reduce_motion: bool,
    recent: Vec<PathBuf>,
    favorites: Vec<PathBuf>,
    tabs: Vec<PathBuf>,
    active: Option<PathBuf>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    production_views: Vec<(PathBuf, bool)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    drama_choices: Vec<(PathBuf, production::Local)>,
    // None on a pre-07 device.
    restore_tabs: Option<bool>,
}

fn unique(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    paths
        .into_iter()
        .filter(|p| p.is_absolute() && seen.insert(p.clone()))
        .collect()
}

fn file() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PAIDA_DESKTOP_STATE").map(PathBuf::from) {
        return path.is_absolute().then_some(path);
    }
    if cfg!(any(test, feature = "verify")) {
        return None;
    }
    #[cfg(target_os = "macos")]
    let dir = PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support");
    #[cfg(target_os = "windows")]
    let dir = PathBuf::from(std::env::var_os("APPDATA")?);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|v| PathBuf::from(v).join(".config")))?;
    dir.is_absolute()
        .then(|| dir.join("Paida").join("desktop.json"))
}

fn write(path: &Path, state: &Device) -> io::Result<()> {
    let temp = path.with_extension(format!("tmp-{}", crate::project::uid()));
    fs::create_dir_all(
        path.parent()
            .ok_or_else(|| io::Error::other("无效的偏好目录"))?,
    )?;
    let data = serde_json::to_vec_pretty(state)?;
    let mut stream = fs::File::create_new(&temp)?;
    let result = stream.write_all(&data).and_then(|_| stream.sync_all());
    drop(stream);
    if let Err(e) = result.and_then(|_| fs::rename(&temp, path)) {
        let _ = fs::remove_file(temp);
        return Err(e);
    }
    Ok(())
}

/// Only the newest not-yet-started preference snapshot matters. A capacity-one
/// signal bounds memory even while a network home directory stalls. The writer
/// drains the last submission on drop, and never touches a Rune object.
pub(super) struct DeviceWriter {
    pending: Arc<Mutex<Option<(u64, Device)>>>,
    signal: Option<mpsc::SyncSender<()>>,
    done: mpsc::Receiver<(u64, bool)>,
    thread: Option<JoinHandle<()>>,
    sequence: u64,
    saved: u64,
}
impl DeviceWriter {
    fn start(path: PathBuf) -> io::Result<Self> {
        let (signal, commands) = mpsc::sync_channel(1);
        let (reply, done) = mpsc::channel();
        let pending = Arc::new(Mutex::new(None::<(u64, Device)>));
        let inbox = pending.clone();
        let thread = thread::Builder::new()
            .name("paida-preferences".into())
            .spawn(move || {
                while commands.recv().is_ok() {
                    let plan = inbox.lock().expect("preference queue").take();
                    if let Some((seq, device)) = plan {
                        let failed = write(&path, &device).is_err();
                        let _ = reply.send((seq, failed));
                    }
                }
            })?;
        Ok(Self {
            pending,
            signal: Some(signal),
            done,
            thread: Some(thread),
            sequence: 0,
            saved: 0,
        })
    }
    fn send(&mut self, value: Device) {
        self.sequence += 1;
        *self.pending.lock().expect("preference queue") = Some((self.sequence, value));
        // Full means that the reader has already been notified.
        let _ = self.signal.as_ref().unwrap().try_send(());
    }
}
impl Drop for DeviceWriter {
    fn drop(&mut self) {
        self.signal.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Shell {
    pub(super) fn poll_preferences(&mut self, tx: &mut Tx) -> bool {
        let Some(writer) = &mut self.writer else {
            return false;
        };
        let previous = self.save_error;
        if let Some((seq, failed)) = writer.done.try_iter().last() {
            writer.saved = seq;
            self.save_error = failed;
        }
        if writer.thread.as_ref().is_some_and(|h| h.is_finished()) {
            self.writer = None;
            self.save_error = true;
        } else if writer.saved != writer.sequence {
            tx.wake_after(std::time::Duration::from_millis(85));
        }
        self.save_error != previous
    }
    pub(crate) fn load_device(&mut self) -> Option<PathBuf> {
        self.device = file();
        if let Some(device) = self.device.as_deref()
            && let Ok(raw) = fs::read(device)
            && let Ok(state) = serde_json::from_slice::<Device>(&raw)
        {
            self.appearance = Appearance::parse(&state.appearance);
            self.reduce = state.reduce_motion;
            self.skip_restore = !state.restore_tabs.unwrap_or(true);
            self.recent = unique(state.recent);
            self.production_views = state
                .production_views
                .into_iter()
                .filter(|(p, _)| self.recent.contains(p))
                .collect();
            self.drama_choices = state
                .drama_choices
                .into_iter()
                .filter(|(path, _)| self.recent.contains(path))
                .map(|(p, choice)| (p, choice.validated()))
                .collect();
            self.favorites = unique(state.favorites)
                .into_iter()
                .filter(|p| self.recent.contains(p))
                .collect();
            for path in &self.recent {
                self.index.request(path.clone());
            }
            if !self.skip_restore {
                self.desk.order = unique(state.tabs);
                for path in &self.desk.order {
                    self.index.request(path.clone());
                }
                return state.active.filter(|p| self.desk.order.contains(p));
            }
        }
        None
    }
    pub(in crate::studio) fn relocated(&mut self, old: PathBuf, new: PathBuf) {
        if old == new {
            return;
        }
        self.recent.retain(|p| p != &old);
        if let Some(list) = self.production_views.remove(&old) {
            self.production_views.insert(new.clone(), list);
        }
        if let Some(local) = self.drama_choices.remove(&old) {
            self.drama_choices.insert(new.clone(), local);
        }
        if self.favorites.remove(&old) {
            self.favorites.insert(new.clone());
        }
        if self.desk.order.contains(&old) {
            self.desk.order.retain(|p| p != &new);
            if let Some(slot) = self.desk.order.iter_mut().find(|p| **p == old) {
                *slot = new;
            }
        }
        self.desk.closed.retain(|(p, _)| p != &old);
        self.index.forget(&old);
        self.save_device();
    }

    pub(in crate::studio) fn save_device(&mut self) {
        let Some(path) = self.device.as_deref() else {
            return;
        };
        let state = Device {
            appearance: self.appearance.key().into(),
            reduce_motion: self.reduce,
            recent: self.recent.clone(),
            production_views: self
                .production_views
                .iter()
                .filter(|(p, _)| self.recent.contains(p))
                .map(|(p, v)| (p.clone(), *v))
                .collect(),
            drama_choices: self
                .drama_choices
                .iter()
                .filter(|(path, _)| self.recent.contains(path))
                .map(|(p, v)| (p.clone(), v.clone()))
                .collect(),
            favorites: self.favorites.iter().cloned().collect(),
            tabs: if self.skip_restore {
                vec![]
            } else {
                self.desk.order.clone()
            },
            active: if self.skip_restore || self.home_visible {
                None
            } else {
                self.desk.active.clone()
            },
            restore_tabs: Some(!self.skip_restore),
        };
        if self.writer.is_none() {
            self.writer = DeviceWriter::start(path.to_path_buf()).ok();
        }
        match &mut self.writer {
            Some(writer) => writer.send(state),
            None => self.save_error = write(path, &state).is_err(),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quick_reorders_drain_the_last_preference_snapshot_on_quit() {
        let dir = std::env::temp_dir().join(format!("paida-pref-{}", crate::project::uid()));
        let prefs = dir.join("desktop.json");
        {
            let mut shell = Shell::home(dir.clone());
            shell.device = Some(prefs.clone());
            for i in 0..98 {
                shell.bind(Some(dir.join(format!("project-{}", i % 3))));
            }
        }
        let device: Device = serde_json::from_slice(&fs::read(&prefs).unwrap()).unwrap();
        assert_eq!(device.active, Some(dir.join("project-1")));
        assert_eq!(device.recent[0], dir.join("project-1"));
        assert_eq!(device.recent.len(), 3);
        assert_eq!(device.tabs.len(), 3);
        assert_eq!(
            fs::read_dir(&dir).unwrap().count(),
            1,
            "no temporary device file should survive"
        );
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn locating_a_moved_project_is_an_atomic_bookmark_change() {
        let dir = std::env::temp_dir().join(format!("paida-relink-{}", crate::project::uid()));
        fs::create_dir_all(&dir).unwrap();
        let new = Studio::open_project(dir.join("新位置"))
            .unwrap()
            .root
            .clone();
        let dir = new.parent().unwrap().to_owned();
        let mut app = Studio::home(dir.clone());
        let old = dir.join("旧位置");
        let other = dir.join("另一个");
        app.shell.device = Some(dir.join("prefs.json"));
        app.shell.recent = vec![old.clone(), other.clone()];
        app.shell.favorites.insert(old.clone());
        app.shell.desk.order = vec![old.clone(), other.clone()];
        let settle = |s: &mut Studio| {
            let start = std::time::Instant::now();
            while s.project_transition_pending() {
                s.poll_project_transition();
                assert!(start.elapsed().as_secs() < 10);
                std::thread::yield_now();
            }
        };
        app.begin_relocate(old.clone(), dir.join("不存在")).unwrap();
        settle(&mut app);
        assert_eq!(app.shell.desk.order[0], old);
        assert!(app.shell.favorites.contains(&old));
        app.begin_relocate(old.clone(), new.clone()).unwrap();
        settle(&mut app);
        drop(app.shell.writer.take());
        let data: Device =
            serde_json::from_slice(&fs::read(dir.join("prefs.json")).unwrap()).unwrap();
        assert_eq!(data.tabs, vec![new.clone(), other]);
        assert_eq!(data.active.as_ref(), Some(&new));
        assert_eq!(data.favorites, vec![new.clone()]);
        assert_eq!(app.session.root, new);
        assert!(!data.recent.contains(&old));
        assert!(!old.exists());
        drop(app);
        fs::remove_dir_all(dir).unwrap();
    }
}
