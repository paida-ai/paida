//! Background work belongs to the session, never to the selected widget.
use crate::{
    Session,
    canvas::Kind,
    session::{Change, Wake},
    video::Clip,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
    time::Instant,
};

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

enum Origin {
    Bytes(Vec<u8>),
    Stream(crate::transfer::Upload),
}
enum ResultMedia {
    Copy(PathBuf),
    Generated(Box<crate::render::Generated>),
    Video(Clip),
    Still(PathBuf, [f32; 2]),
    Derived(Box<crate::imagery::Output>, Option<crate::render::Origin>),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Destination {
    Copy,
    New,
    Into(Id),
    ReferenceFor(Id),
    Generate(Id),
    Picture(Id),
}
impl Destination {
    fn node(self) -> Option<Id> {
        match self {
            Self::New | Self::Copy => None,
            Self::Into(n) | Self::ReferenceFor(n) | Self::Generate(n) | Self::Picture(n) => Some(n),
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Receipt {
    pub task_id: Id,
    pub status: &'static str,
    pub node_id: Option<Id>,
    pub take_id: Option<Id>,
    pub message: String,
    pub service_id: Option<String>,
    pub external_id: Option<String>,
    pub percent: Option<u8>,
}
struct Done {
    id: Id,
    target: Destination,
    response: Result<ResultMedia, String>,
}
type Milestone = (Id, crate::generation::Progress);
pub struct Jobs {
    sender: Sender<Done>,
    receiver: Receiver<Done>,
    milestones: (Sender<Milestone>, Receiver<Milestone>),
    waiting: BTreeMap<Id, (Destination, Arc<AtomicBool>)>,
    receipts: VecDeque<Receipt>,
    pub ready_projects: Vec<PathBuf>,
    pub ready_posters: Vec<PathBuf>,
    workers: BTreeMap<Id, thread::JoinHandle<()>>,
    pub message: String,
    pub changed: Instant,
}
impl Jobs {
    pub fn generating(&self, id: Id) -> Option<Id> {
        self.waiting.iter().find_map(|(&task, (dest, _))| {
            matches!(dest,Destination::Generate(target)if *target==id).then_some(task)
        })
    }
    fn admission(&self, id: Id) -> Result<(), String> {
        if self.waiting(id) {
            return Err("此节点已有任务，未重复提交".into());
        }
        if self.waiting.len() >= 8 {
            return Err("已有 8 个任务在执行，请稍后再试".into());
        }
        Ok(())
    }
    pub fn picture_task(&self) -> Option<(Id, Id)> {
        self.waiting
            .iter()
            .find_map(|(&key, (target, _))| match target {
                Destination::Picture(id) => Some((key, *id)),
                _ => None,
            })
    }
    pub(crate) fn new() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            sender,
            receiver,
            milestones: mpsc::channel(),
            waiting: BTreeMap::new(),
            receipts: VecDeque::new(),
            ready_projects: Vec::new(),
            ready_posters: vec![],
            workers: BTreeMap::new(),
            message: String::new(),
            changed: Instant::now(),
        }
    }
    pub fn waiting(&self, id: Id) -> bool {
        self.waiting.values().any(|(d, _)| d.node() == Some(id))
    }
    pub fn note(&mut self, msg: impl Into<String>) {
        self.message = msg.into();
        self.changed = Instant::now();
    }
    pub fn receipt(&self, id: Id) -> Option<&Receipt> {
        self.receipts.iter().find(|r| r.task_id == id)
    }
    pub fn receipts(&self) -> impl Iterator<Item = &Receipt> {
        self.receipts.iter().rev()
    }
    pub fn cancel(&mut self, id: Id) -> bool {
        if let Some((_, flag)) = self.waiting.get(&id) {
            flag.store(true, Ordering::Release);
            if let Some(r) = self.receipts.iter_mut().find(|r| r.task_id == id) {
                r.status = "stopping";
            }
            true
        } else {
            false
        }
    }
    fn start(
        &mut self,
        id: Id,
        stop: Arc<AtomicBool>,
        target: Destination,
        wake: Option<Wake>,
        f: impl FnOnce() -> Result<ResultMedia, String> + Send + 'static,
    ) {
        let send = self.sender.clone();
        self.waiting.insert(id, (target, stop));
        while self.receipts.len() >= 64 {
            let Some(pos) = self
                .receipts
                .iter()
                .position(|r| !self.waiting.contains_key(&r.task_id))
            else {
                break;
            };
            self.receipts.remove(pos);
        }
        self.receipts.push_back(Receipt {
            task_id: id,
            status: "running",
            node_id: target.node(),
            take_id: None,
            message: String::new(),
            service_id: None,
            external_id: None,
            percent: None,
        });
        let worker = thread::spawn(move || {
            let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
                .unwrap_or_else(|_| Err("本地任务意外中止，原片已保留".into()));
            let _ = send.send(Done {
                id,
                target,
                response,
            });
            if let Some(w) = wake {
                w();
            }
        });
        self.workers.insert(id, worker);
    }
    pub(crate) fn stop_worker(&mut self) {
        for (target, stop) in self.waiting.values() {
            if matches!(target, Destination::Generate(_) | Destination::Picture(_)) {
                stop.store(true, Ordering::Release);
            }
        }
        for (_, worker) in std::mem::take(&mut self.workers) {
            let _ = worker.join();
        }
    }
}
impl Session {
    pub fn duplicate_project(&mut self, title: Option<String>) -> Result<Id, String> {
        if self
            .jobs
            .waiting
            .values()
            .any(|(dest, _)| *dest == Destination::Copy)
        {
            return Err("当前项目正在复制".into());
        }
        let snapshot = crate::project::Snapshot::prepare(self, title)?;
        let flag = Arc::new(AtomicBool::new(false));
        let task = uid();
        self.jobs.start(
            task,
            flag.clone(),
            Destination::Copy,
            self.wake.clone(),
            move || snapshot.write(&flag).map(ResultMedia::Copy),
        );
        self.jobs.note("正在复制项目…");
        Ok(task)
    }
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
            .is_some_and(|n| matches!(n.kind, Kind::Video | Kind::Image))
        {
            return Err("请先选择目标图片或视频节点".into());
        }
        self.import_to(Destination::ReferenceFor(input_for), path, None)
            .map(drop)
    }
    pub fn import_media(&mut self, target: Option<Id>, file: PathBuf) -> Result<(), String> {
        self.queue_import(target, file).map(drop)
    }
    pub fn queue_import(&mut self, target: Option<Id>, file: PathBuf) -> Result<Id, String> {
        self.import_to(
            target.map_or(Destination::New, Destination::Into),
            file,
            None,
        )
    }
    /// Transport callers supply media bytes, never a path on the service host.
    pub fn upload(
        &mut self,
        target: Option<Id>,
        extension: &str,
        bytes: Vec<u8>,
    ) -> Result<Id, String> {
        let ext = extension.to_ascii_lowercase();
        if !matches!(
            ext.as_str(),
            "png" | "jpg" | "jpeg" | "webp" | "mp4" | "m4v" | "mov" | "webm" | "mkv"
        ) || bytes.is_empty()
            || bytes.len() > 16 * 1024 * 1024
        {
            return Err("请选择 16 MiB 以内的常用图片或视频".into());
        }
        let rel = PathBuf::from(crate::project::MEDIA).join(format!("{}.{ext}", uid()));
        self.import_to(
            target.map_or(Destination::New, Destination::Into),
            rel,
            Some(Origin::Bytes(bytes)),
        )
    }
    pub fn finish_upload(&mut self, id: Id) -> Result<Id, String> {
        let part = self.uploads.get(&id).ok_or("未找到上传记录")?;
        if part.total != part.written {
            return Err("上传尚未完成".into());
        }
        if self.jobs.waiting.len() >= 8 {
            return Err("请稍后再提交".into());
        }
        let item = self.uploads.remove(&id).unwrap();
        let ext = item
            .path
            .extension()
            .and_then(|s| s.to_str())
            .ok_or("没有文件格式")?;
        let rel = PathBuf::from(crate::project::MEDIA).join(format!("{}.{ext}", uid()));
        self.import_to(
            item.target.map_or(Destination::New, Destination::Into),
            rel,
            Some(Origin::Stream(item)),
        )
    }
    fn import_to(
        &mut self,
        target: Destination,
        file: PathBuf,
        upload: Option<Origin>,
    ) -> Result<Id, String> {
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
            if img && self.jobs.waiting(id) {
                return Err("此图片已有处理任务".into());
            }
            if kind != if img { Kind::Image } else { Kind::Video } {
                return Err("素材类型不匹配".into());
            }
        }
        self.jobs.note("正在导入素材");
        let task = uid();
        self.jobs.start(
            task,
            Arc::new(AtomicBool::new(false)),
            target,
            self.wake.clone(),
            move || {
                if !img {
                    crate::media::check_helpers()?;
                }
                let rel = if let Some(Origin::Stream(part)) = upload {
                    part.publish(&root, &file)?;
                    file
                } else if let Some(Origin::Bytes(bytes)) = upload {
                    use std::io::Write;
                    let path = root.join(&file);
                    let mut out =
                        std::fs::File::create_new(&path).map_err(|_| "无法在项目中创建素材")?;
                    if out.write_all(&bytes).and_then(|_| out.sync_all()).is_err() {
                        drop(out);
                        let _ = std::fs::remove_file(&path);
                        return Err("素材写入失败".into());
                    }
                    file
                } else {
                    import_file(&root, &file).map_err(|e| e.to_string())?
                };
                if img {
                    let src = crate::imagery::load(&root.join(&rel))?;
                    Ok(ResultMedia::Still(
                        rel,
                        crate::imagery::display_size(src.width(), src.height(), 288.),
                    ))
                } else {
                    inspect_video(&root, rel, uid()).map(ResultMedia::Video)
                }
            },
        );
        Ok(task)
    }
    pub fn generate(
        &mut self,
        id: Id,
        kind: Kind,
        prompt: &str,
        options: crate::render::Options,
    ) -> Result<Id, String> {
        self.jobs.admission(id)?;
        let plan = self.plan(id, kind, prompt, options)?;
        let service_id = plan.profile.id.clone();
        let task = uid();
        let root = self.root.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let progress = self.jobs.milestones.0.clone();
        self.jobs.note(format!("已送往 {}", plan.profile.name));
        let wake = self.wake.clone();
        self.jobs.start(
            task,
            stop.clone(),
            Destination::Generate(id),
            wake.clone(),
            move || {
                let update = |item| {
                    let _ = progress.send((task, item));
                    if let Some(w) = &wake {
                        w();
                    }
                };
                plan.run(&root, task, &stop, &update)
                    .map(|out| ResultMedia::Generated(Box::new(out)))
            },
        );
        self.jobs.receipts.back_mut().unwrap().service_id = Some(service_id);
        Ok(task)
    }
    pub fn stop_generation(&mut self, node: Id) -> bool {
        if let Some(task) = self.jobs.generating(node) {
            self.jobs.cancel(task)
        } else {
            false
        }
    }

    pub fn collect_media(&mut self) -> bool {
        let mut changed = false;
        while let Ok((id, stage)) = self.jobs.milestones.1.try_recv() {
            if let Some(entry) = self
                .jobs
                .receipts
                .iter_mut()
                .find(|r| r.task_id == id && r.status == "running")
            {
                entry.message = stage.stage.into();
                if stage.external_id.is_some() {
                    entry.external_id = stage.external_id;
                }
                if let Some(p) = stage.percent {
                    entry.percent = Some(p);
                }
                self.jobs.note(stage.stage);
                changed = true;
            }
        }
        while let Ok(done) = self.jobs.receiver.try_recv() {
            changed = true;
            let Some((_, stop)) = self.jobs.waiting.remove(&done.id) else {
                continue;
            };
            self.jobs.workers.remove(&done.id);
            if let Ok(ResultMedia::Copy(path)) = done.response {
                self.jobs.ready_projects.push(path);
                if let Some(receipt) = self.jobs.receipts.iter_mut().find(|r| r.task_id == done.id)
                {
                    receipt.status = "completed";
                    receipt.percent = Some(100);
                    receipt.message = "已创建项目副本".into();
                }
                self.jobs.note("已创建项目副本");
                continue;
            }
            let cancelled = stop.load(Ordering::Acquire);
            let result = if cancelled {
                Err(if self
                    .jobs
                    .receipt(done.id)
                    .is_some_and(|r| r.service_id.is_some())
                {
                    "已停止接收，外部任务状态请向服务核对"
                } else {
                    "任务已停止，原节点保留"
                }
                .into())
            } else {
                done.response
                    .and_then(|media| self.attach(done.target, media))
            };
            let entry = self
                .jobs
                .receipts
                .iter_mut()
                .find(|r| r.task_id == done.id)
                .unwrap();
            match result {
                Ok((id, take, msg)) => {
                    entry.status = "completed";
                    entry.percent = Some(100);
                    entry.node_id = Some(id);
                    entry.take_id = take;
                    entry.message = msg.into();
                }
                Err(e) => {
                    entry.status = if cancelled { "cancelled" } else { "failed" };
                    entry.message = e;
                }
            }
            let message = entry.message.clone();
            self.jobs.note(message);
        }
        changed
    }
    fn attach(
        &mut self,
        target: Destination,
        media: ResultMedia,
    ) -> Result<(Id, Option<Id>, &'static str), String> {
        if let ResultMedia::Generated(data) = media {
            return self.publish_generation(*data);
        }
        let kind = match &media {
            ResultMedia::Copy(_) | ResultMedia::Generated(_) => unreachable!(),
            ResultMedia::Still(..) => Kind::Image,
            ResultMedia::Derived(..) => Kind::Image,
            ResultMedia::Video(_) => Kind::Video,
        };
        if let ResultMedia::Derived(data, origin) = media {
            let source = target.node().ok_or("缺少来源")?;
            let n = self
                .node(source)
                .map_err(|_| "来源节点已删除，文件保留在项目素材中")?;
            if n.image.as_ref() != Some(&data.recipe.source) {
                return Err("原图已更换，结果保存在项目素材中，未连接到新图".into());
            }
            let pos = self.beside(source, data.size)?;
            let id = self.board.add(Kind::Image, pos, data.title);
            let mut node = self.node(id)?.clone();
            node.image = Some(data.image);
            node.recipe = Some(data.recipe);
            node.generation = origin;
            node.size = data.size;
            node.prompt = data.prompt;
            self.board.put(node);
            self.board.connect(source, id);
            self.record(Change::Remove(vec![id]));
            if self.selected.as_slice() == [source] {
                self.selected = vec![id];
            }
            return Ok((id, None, "已生成独立节点，原图保留"));
        }
        let id = if let Some(id) = target.node() {
            self.node(id)
                .map_err(|_| "目标已移除，素材已保存在项目目录")?;
            if let Destination::ReferenceFor(owner) = target {
                self.link_import(owner, &media)
            } else {
                id
            }
        } else {
            self.create_centered(
                kind,
                self.board.view.world(self.viewport.center()),
                if kind == Kind::Image {
                    "参考图"
                } else {
                    "视频"
                },
            )?
        };
        let before = self.node(id)?.clone();
        let result = match media {
            ResultMedia::Copy(_) | ResultMedia::Derived(..) | ResultMedia::Generated(_) => {
                unreachable!()
            }
            ResultMedia::Still(path, size) => {
                let mut node = before.clone();
                node.image = Some(path);
                node.recipe = None;
                node.generation = None;
                node.size = size;
                self.board.put(node);
                (id, None, "图片已导入")
            }
            ResultMedia::Video(clip) => {
                let count = before.roll.len();
                if count == 0 {
                    let mut n = before.clone();
                    let aspect = clip.width as f32 / clip.height as f32;
                    let w = 426_f32.min(430. * aspect);
                    n.size = [w, w / aspect];
                    self.board.put(n);
                }
                self.jobs.ready_posters.push(clip.file.clone());
                let take = clip.id;
                if !self.board.receive(id, clip) {
                    return Err("候选未加入，原版本保留".into());
                }
                (
                    id,
                    Some(take),
                    if count == 0 {
                        "回片已就绪"
                    } else {
                        "新候选已加入 · 点击右上角比较"
                    },
                )
            }
        };
        if matches!(target, Destination::Into(_) | Destination::Generate(_)) {
            self.record(Change::Replace(Box::new(before)));
        }
        self.changed();
        Ok(result)
    }
    fn link_import(&mut self, owner: Id, media: &ResultMedia) -> Id {
        let source = &self.board.nodes[&owner];
        let (kind, size, title) = match media {
            ResultMedia::Still(_, size) => (Kind::Image, *size, "参考图"),
            ResultMedia::Copy(_) | ResultMedia::Derived(..) | ResultMedia::Generated(_) => {
                unreachable!()
            }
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
        self.record(Change::Remove(vec![new_id]));
        new_id
    }
}

impl Session {
    pub fn derive_image(
        &mut self,
        source_id: Id,
        work: crate::imagery::Work,
        prompt: String,
        seed: Option<u32>,
    ) -> Result<Id, String> {
        self.derive_with(source_id, work, prompt, seed, None)
    }
    pub fn derive_with(
        &mut self,
        source_id: Id,
        work: crate::imagery::Work,
        prompt: String,
        seed: Option<u32>,
        service_id: Option<&str>,
    ) -> Result<Id, String> {
        use crate::imagery::{Edit, Work, mask};
        if self.storage.project.is_none() {
            return Err("请先打开可写项目".into());
        }
        self.jobs.admission(source_id)?;
        if prompt.len() > 8192 {
            return Err("修改要求过长".into());
        }
        let node = self.node(source_id)?;
        let source = node.image.clone().ok_or("请先选择图片")?;
        match &work {
            Work::Photo { camera, .. } => {
                camera.checked()?;
                if node.camera().is_none() {
                    return Err("拍照需要一个全景场景".into());
                }
            }
            Work::Scene { placement, .. } => {
                placement.checked()?;
            }
            Work::Retouch {
                mode,
                base,
                strokes,
                amount,
                ..
            } => {
                if *mode == Edit::Inpaint && prompt.trim().is_empty() {
                    return Err("请输入局部修改要求".into());
                }
                if !(0.0..=1.).contains(amount) {
                    return Err("强度超出范围".into());
                }
                if base.is_none() && strokes.is_empty() {
                    return Err("请先画出选区".into());
                }
                if let Some(rel) = base
                    && !self.board.nodes.values().any(|n| {
                        n.image.as_ref() == Some(rel)
                            || n.recipe
                                .as_ref()
                                .is_some_and(|r| r.paths().any(|p| p == rel))
                    })
                {
                    return Err("蒙版必须来自当前项目".into());
                }
                mask::validate(strokes)?;
            }
        }
        let profile = work
            .service_capability()
            .map(|cap| {
                self.picture_plan(source_id, cap, &prompt, service_id)?;
                self.services.resolve(cap, service_id).cloned()
            })
            .transpose()?;
        if service_id.is_some() && profile.is_none() {
            return Err("离线操作不需要生成服务".into());
        }
        let service = profile.as_ref().map(|p| p.id.clone());
        let id = uid();
        let seed = seed.unwrap_or((id % 2_147_483_647) as u32);
        let origin = profile
            .as_ref()
            .zip(work.service_capability())
            .map(|(p, capability)| crate::render::Origin {
                service_id: p.id.clone(),
                capability,
                references: vec![source_id],
                seed: (p.driver != crate::generation::Driver::Openai).then_some(seed),
            });
        let req = crate::imagery::Request {
            profile,
            source,
            work,
            prompt,
            seed,
        };
        let root = self.root.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let progress = self.jobs.milestones.0.clone();
        self.jobs.note(format!("正在处理 · {}", req.work.title()));
        let wake = self.wake.clone();
        self.jobs.start(
            id,
            stop.clone(),
            Destination::Picture(source_id),
            wake.clone(),
            move || {
                let report = |label| {
                    let _ = progress.send((id, label));
                    if let Some(w) = &wake {
                        w()
                    }
                };
                req.run(&root, &stop, &report)
                    .map(|data| ResultMedia::Derived(Box::new(data), origin))
            },
        );
        self.jobs.receipts.back_mut().unwrap().service_id = service;
        Ok(id)
    }
    pub fn set_camera(&mut self, id: Id, view: crate::imagery::Lens) -> Result<(), String> {
        let before = self.node(id)?.clone();
        let lens = view.checked()?;
        let Some(crate::imagery::Operation::Scene { camera, .. }) = self
            .board
            .nodes
            .get_mut(&id)
            .unwrap()
            .recipe
            .as_mut()
            .map(|r| &mut r.operation)
        else {
            return Err("只有全景节点可以设置视角".into());
        };
        if *camera != lens {
            *camera = lens;
            self.record(Change::Replace(Box::new(before)));
        }
        Ok(())
    }
}
