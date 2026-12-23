//! Inactive scenes keep the last camera framing instead of switching back to
//! a flattened 2:1 texture. A bounded queue decodes only visible thumbnails.
use super::*;
use std::{
    cell::{OnceCell, RefCell},
    sync::mpsc::{self, Receiver, SyncSender},
};

#[derive(Clone, PartialEq)]
struct Key {
    file: PathBuf,
    view: Lens,
}
struct Entry {
    key: Key,
    pixels: Option<Pixels>,
    used: Instant,
}
struct Worker {
    work: SyncSender<Key>,
    done: Receiver<(Key, Option<RgbaImage>)>,
}
impl Worker {
    fn new(wake: Option<Waker>) -> Self {
        let (work, pending) = mpsc::sync_channel::<Key>(5);
        let (finished, done) = mpsc::channel();
        std::thread::spawn(move || {
            for key in pending {
                let output = imagery::load(&key.file)
                    .ok()
                    .map(|img| panorama::project(&img, key.view, 416, 234));
                if finished.send((key, output)).is_err() {
                    break;
                }
                if let Some(w) = &wake {
                    w();
                }
            }
        });
        Self { work, done }
    }
}
#[derive(Default)]
pub(super) struct Covers {
    entries: RefCell<Vec<Entry>>,
    worker: OnceCell<Worker>,
}
impl Covers {
    pub fn poll(&mut self) -> bool {
        let Some(worker) = self.worker.get() else {
            return false;
        };
        let mut changed = false;
        for (key, out) in worker.done.try_iter() {
            if let Some(slot) = self.entries.get_mut().iter_mut().find(|t| t.key == key) {
                slot.pixels = out.map(rgba);
            }
            changed = true;
        }
        changed
    }
    pub fn get(&self, file: PathBuf, view: Lens, wake: Option<Waker>) -> Option<Pixels> {
        let mut entries = self.entries.borrow_mut();
        let key = Key { file, view };
        if let Some(slot) = entries.iter_mut().find(|s| s.key == key) {
            slot.used = Instant::now();
            return Some(slot.pixels.clone().unwrap_or_default());
        }
        let previous = entries
            .iter()
            .rev()
            .find(|s| s.key.file == key.file && s.pixels.is_some())
            .and_then(|s| s.pixels.clone());
        let oldest = if entries.len() >= 20 {
            let candidate = entries.iter().enumerate().min_by_key(|(_, s)| s.used);
            match candidate {
                Some((index, s)) if s.used.elapsed() > Duration::from_millis(650) => Some(index),
                _ => return previous,
            }
        } else {
            None
        };
        let worker = self.worker.get_or_init(|| Worker::new(wake));
        if worker.work.try_send(key.clone()).is_ok() {
            if let Some(index) = oldest {
                entries.remove(index);
            }
            entries.push(Entry {
                key,
                pixels: None,
                used: Instant::now(),
            });
        }
        Some(previous.unwrap_or_default())
    }
}
