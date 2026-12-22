use super::*;
use crate::{
    canvas::Id,
    media::inspect_video,
    project::{import_file, uid},
};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

enum ResultMedia {
    Video(Clip),
    Still(PathBuf),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Destination {
    New,
    Into(Id),
    ReferenceFor(Id),
    Generate(Id),
}
impl Destination {
    fn node(self) -> Option<Id> {
        match self {
            Self::New => None,
            Self::Into(n) | Self::ReferenceFor(n) | Self::Generate(n) => Some(n),
        }
    }
}
struct Done {
    target: Destination,
    response: Result<ResultMedia, String>,
}
pub(super) struct Jobs {
    sender: Sender<Done>,
    receiver: Receiver<Done>,
    waiting: Vec<Destination>,
    pub generation: Option<(Id, Arc<AtomicBool>)>,
    worker: Option<thread::JoinHandle<()>>,
    pub message: String,
    pub changed: Instant,
}
impl Jobs {
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            sender,
            receiver,
            waiting: Vec::new(),
            generation: None,
            worker: None,
            message: String::new(),
            changed: Instant::now(),
        }
    }
    pub fn waiting(&self, id: Id) -> bool {
        self.waiting.iter().any(|d| d.node() == Some(id))
    }
    pub fn note(&mut self, msg: impl Into<String>) {
        self.message = msg.into();
        self.changed = Instant::now();
    }
    fn start(
        &mut self,
        target: Destination,
        wake: Option<Waker>,
        f: impl FnOnce() -> Result<ResultMedia, String> + Send + 'static,
    ) {
        let send = self.sender.clone();
        self.waiting.push(target);
        let worker = thread::spawn(move || {
            let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
                .unwrap_or_else(|_| Err("本地任务意外中止，原片已保留".into()));
            let _ = send.send(Done { target, response });
            if let Some(w) = wake {
                w();
            }
        });
        if matches!(target, Destination::Generate(_)) {
            self.worker = Some(worker);
        }
    }
    pub(super) fn stop_worker(&mut self) {
        if let Some((_, stop)) = &self.generation {
            stop.store(true, Ordering::Relaxed);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
impl Studio {
    pub fn busy(&self) -> bool {
        !self.jobs.waiting.is_empty()
    }
    pub fn media_message(&self) -> &str {
        &self.jobs.message
    }
    pub fn import_reference(&mut self, input_for: Id, path: PathBuf) -> Result<(), String> {
        if !self
            .board
            .get(input_for)
            .is_some_and(|n| n.kind == Kind::Video)
        {
            return Err("请先选择目标视频节点".into());
        }
        self.import_to(Destination::ReferenceFor(input_for), path)
    }
    pub fn import_media(&mut self, target: Option<Id>, file: PathBuf) -> Result<(), String> {
        self.import_to(target.map_or(Destination::New, Destination::Into), file)
    }
    fn import_to(&mut self, target: Destination, file: PathBuf) -> Result<(), String> {
        if self.storage.project.is_none() {
            return Err("示例项目只读".into());
        }
        if self.jobs.waiting.len() >= 8 {
            return Err("请等本批素材导入完成".into());
        }
        let root = self.root.clone();
        let img = file
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|x| matches!(x.to_lowercase().as_str(), "jpg" | "jpeg" | "png" | "webp"));
        if let Destination::Into(id) = target {
            let kind = self.board.get(id).ok_or("找不到导入目标")?.kind;
            if kind != if img { Kind::Image } else { Kind::Video } {
                return Err("素材类型不匹配".into());
            }
        }
        self.jobs.note("正在导入素材");
        self.jobs.start(target, self.waker.clone(), move || {
            let rel = import_file(&root, &file).map_err(|e| e.to_string())?;
            if img {
                Ok(ResultMedia::Still(rel))
            } else {
                inspect_video(&root, rel, uid()).map(ResultMedia::Video)
            }
        });
        Ok(())
    }
    pub fn generate(&mut self, id: Id, prompt: &str) -> Result<Id, String> {
        if self.storage.project.is_none() {
            return Err("示例项目只读".into());
        }
        if !self.board.get(id).is_some_and(|n| n.kind == Kind::Video) {
            return Err("先选择视频节点".into());
        }
        if self.busy() {
            return Err("本地任务正在执行".into());
        }
        if prompt.trim().is_empty() {
            return Err("请先描述想拍的画面".into());
        }
        let python =
            std::env::var_os("PAIDA_VIDEO_PYTHON").ok_or("尚未配置本地模型 · 可先导入视频")?;
        let models = std::env::var_os("PAIDA_VIDEO_MODELS").ok_or("请指定离线模型目录")?;
        let prompt = prompt.to_owned();
        let take = uid();
        let root = self.root.clone();
        self.jobs.note("本机生成中 · 完成后自动加入该节点");
        let stop = Arc::new(AtomicBool::new(false));
        self.jobs.generation = Some((id, stop.clone()));
        let req = super::local::Request {
            root,
            python,
            models,
            take,
            prompt,
            stop,
        };
        self.jobs
            .start(Destination::Generate(id), self.waker.clone(), move || {
                req.run().map(ResultMedia::Video)
            });
        Ok(take)
    }
    pub fn stop_generation(&mut self) -> bool {
        if let Some((_, cancel)) = &self.jobs.generation {
            cancel.store(true, Ordering::Relaxed);
            self.jobs.note("正在停止本机生成");
            true
        } else {
            false
        }
    }
    pub fn collect_media(&mut self) -> bool {
        let mut changed = false;
        while let Ok(done) = self.jobs.receiver.try_recv() {
            changed = true;
            if let Some(i) = self
                .jobs
                .waiting
                .iter()
                .position(|item| *item == done.target)
            {
                self.jobs.waiting.swap_remove(i);
            }
            if matches!(done.target, Destination::Generate(_)) {
                self.jobs.generation = None;
            }
            match done.response {
                Err(e) => self.jobs.note(e),
                Ok(media) => {
                    let kind = match &media {
                        ResultMedia::Still(_) => Kind::Image,
                        ResultMedia::Video(_) => Kind::Video,
                    };
                    let id = if let Some(id) = done.target.node() {
                        if self.board.get(id).is_none() {
                            self.jobs.note("目标已移除，素材已保存在项目目录");
                            continue;
                        }
                        if let Destination::ReferenceFor(owner) = done.target {
                            self.link_import(owner, &media)
                        } else {
                            id
                        }
                    } else {
                        self.add_node(kind);
                        *self.editor.selected.last().unwrap()
                    };
                    match media {
                        ResultMedia::Still(path) => {
                            let old = self.board.nodes.get_mut(&id).unwrap().image.replace(path);
                            if matches!(done.target, Destination::Into(_)) {
                                self.editor.record(super::surface::Change::Image(id, old));
                            }
                            self.jobs.note("图片已导入");
                        }
                        ResultMedia::Video(clip) => {
                            let count = self.board.get(id).unwrap().roll.len();
                            if count == 0 {
                                let mut n = self.board.get(id).unwrap().clone();
                                let aspect = clip.width as f32 / clip.height as f32;
                                let w = 426_f32.min(430. * aspect);
                                n.size = [w, w / aspect];
                                self.board.put(n);
                            }
                            self.current_posters.insert(clip.file.clone());
                            self.board.receive(id, clip);
                            self.jobs.note(if count == 0 {
                                "回片已就绪"
                            } else {
                                "新候选已加入 · 点击右上角比较"
                            });
                        }
                    }
                    self.editor.dirty = true;
                }
            }
        }
        changed
    }

    fn link_import(&mut self, owner: Id, media: &ResultMedia) -> Id {
        let source = &self.board.nodes[&owner];
        let (kind, size, title) = match media {
            ResultMedia::Still(_) => (Kind::Image, [240., 164.], "参考图"),
            ResultMedia::Video(v) => {
                let ratio = v.width as f32 / v.height as f32;
                let width = 426_f32.min(430. * ratio);
                (Kind::Video, [width, width / ratio], "参考视频")
            }
        };
        let x = source.pos[0] - size[0] - 110.;
        let y = source.pos[1] + (source.size[1] - size[1]) * 0.5;
        let pos = (0..=self.board.nodes.len() + 1)
            .flat_map(|i| [i as f32, -(i as f32)])
            .map(|i| [x, y + i * (size[1] + 68.)])
            .find(|[x, y]| {
                self.board
                    .in_rect([x - 22., y - 40.], [x + size[0] + 22., y + size[1] + 20.])
                    .is_empty()
            })
            .unwrap_or([x, y]);
        let new_id = self.board.add(kind, pos, title);
        self.board.connect(new_id, owner);
        self.editor
            .record(super::surface::Change::Remove(vec![new_id]));
        new_id
    }
}
