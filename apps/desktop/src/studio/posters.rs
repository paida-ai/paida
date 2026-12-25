//! Lazily migrate only visible takes. An older JPEG may have used the wrong
//! matrix, so display one consistent still, never JPEG → blank → PNG → movie.
use super::*;
use crate::project::Project;
use std::{
    cell::{OnceCell, RefCell},
    collections::{HashSet, VecDeque},
    sync::mpsc::{self, Receiver, Sender},
};

#[derive(Default)]
pub(super) struct Posters {
    pub ready: HashSet<PathBuf>,
    requested: RefCell<HashSet<PathBuf>>,
    fallback: HashSet<PathBuf>,
    // Rune caches weak handles. Preserve only the two visible comparison
    // covers across fullscreen, so returning never restarts their decodes.
    pinned: RefCell<VecDeque<(PathBuf, rune::Image)>>,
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
    /// Keep the migration queue and requested set together across tab changes.
    /// Do not retain decoded image handles for a parked project.
    pub fn park(&mut self) -> Self {
        self.pinned.get_mut().clear();
        std::mem::take(self)
    }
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
    /// Keep the source pixels attached on error as well. Dropping the last
    /// handle here would make a broken file get requested on every frame.
    pub(super) fn flat_image(
        &self,
        id: crate::canvas::Id,
        path: &std::path::Path,
        [w, h]: [f32; 2],
        full: bool,
    ) -> El {
        let photo = self.source_picture(path, (w.max(h) * 2.).clamp(360., 4096.));
        let fit = if full {
            SurfaceFit::Fit
        } else {
            SurfaceFit::Fill
        };
        let mut layer = el().size(w, h).pixels_fit(photo.pixels(), fit);
        if full {
            layer = layer.key("preview-bitmap");
        }
        if photo.error().is_none() || w.min(h) < tone::space::MD {
            return layer;
        }
        let mut status = rune::col()
            .key(format!("image-unavailable-{id}"))
            .role("status")
            .label("图片无法读取，可在节点工具栏替换图片")
            .size(w, h)
            .center()
            .gap(tone::space::XS)
            .child(paida_ui::glyph::scaled(
                "warning",
                tone::space::LG.min(w.min(h)),
                tone::MEDIA_WARNING,
            ));
        if w >= 112. && h >= 70. {
            status = status.child(label("图片无法读取", tone::font::BODY, tone::ON_MEDIA));
        }
        if w >= 220. && h >= 102. {
            let hint = if full {
                "返回节点后可替换图片"
            } else {
                "选中节点后可替换图片"
            };
            status = status.child(label(hint, tone::font::CAPTION, tone::MEDIA_DIM));
        }
        layer.child(status.absolute(0., 0.))
    }

    pub(super) fn preparing_preview(&self, clip: &Clip) -> bool {
        let posters = &self.posters;
        if !posters.ready.contains(&clip.file)
            && !self.snapshot
            && !self.missing.contains(&clip.file)
            && !posters.fallback.contains(&clip.file)
            && let (Some(project), Some(wake)) = (&self.session.storage.project, &self.waker)
        {
            let mut requested = posters.requested.borrow_mut();
            if requested.contains(&clip.file) {
                return true;
            }
            let worker = posters
                .worker
                .get_or_init(|| Upgrade::start(project, wake.clone()));
            if worker.request.send(clip.clone()).is_ok() {
                requested.insert(clip.file.clone());
                return true;
            }
        }
        false
    }

    pub(super) fn video_poster(&self, clip: &Clip) -> Option<rune::Pixels> {
        let image = self.cover_image(clip, false)?;
        if self.snapshot {
            let _ = image.wait();
        }
        Some(image.pixels().clone())
    }

    pub(super) fn warm_candidate(&self, clip: &Clip) {
        if !self.missing.contains(&clip.file) {
            let _ = self.cover_image(clip, true);
        }
    }

    fn cover_image(&self, clip: &Clip, warm: bool) -> Option<rune::Image> {
        let file = if self.posters.ready.contains(&clip.file) {
            clip.poster()
        } else if self.preparing_preview(clip) {
            return None;
        } else {
            // Missing FFmpeg or a read-only volume must leave old projects usable.
            clip.file.with_extension("jpg")
        };
        let mut cache = self.posters.pinned.borrow_mut();
        let image = if let Some(index) = cache.iter().position(|(name, _)| *name == file) {
            cache.remove(index).unwrap().1
        } else {
            let image = self.pictures.file(self.session.root.join(&file), 768., 1.);
            if warm {
                image.warm();
            }
            image
        };
        cache.push_front((file, image.clone()));
        cache.truncate(2);
        Some(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaving_a_legacy_take_before_its_preview_is_ready_cancels_the_hover() {
        let root = std::env::temp_dir().join(format!("paida-legacy-{}", crate::project::uid()));
        let mut studio = Studio::open_sample(root.clone()).unwrap();
        let source = PathBuf::from("samples/window.mp4");
        let poster = root.join(source.with_extension("poster.png"));
        std::fs::remove_file(&poster).unwrap();
        studio.posters.ready.remove(&source);
        studio.waker = Some(Arc::new(|| {}));

        let t = Target { node: 3, take: 1 };
        studio.deck.hover(t, 0);
        studio.deck.clock(200);
        studio.reconcile();
        assert_eq!(studio.deck.mode(), Mode::Preview);
        assert!(studio.player.is_none());
        studio.deck.leave(t);
        studio.reconcile();

        let start = Instant::now();
        while !studio.posters.collect() {
            assert!(start.elapsed() < Duration::from_secs(15));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(studio.deck.active(), None);
        assert!(studio.player.is_none());
        assert!(poster.is_file());
        assert!(root.join("samples/window.jpg").is_file());
        drop(studio);
        std::fs::remove_dir_all(root).unwrap();
    }
}
