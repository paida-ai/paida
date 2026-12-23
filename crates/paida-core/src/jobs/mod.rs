//! Background work belongs to the session, never to the selected widget.
use crate::{
    Session,
    canvas::{Id, Kind, Point},
    project::uid,
    session::{Change, Wake},
    video::Clip,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Instant,
};

mod import;

pub(crate) enum Origin {
    Bytes(Vec<u8>),
    Stream(crate::transfer::Upload),
}
pub(crate) enum ResultMedia {
    Copy(PathBuf),
    Generated(Box<crate::render::Generated>),
    Video(Clip),
    Still(PathBuf, [f32; 2]),
    Derived(Box<crate::imagery::Output>, Option<crate::render::Origin>),
}
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Destination {
    Copy,
    New,
    NewAt(Point),
    Into(Id),
    ReferenceFor(Id),
    Generate(Id),
    Picture(Id),
}
impl Destination {
    pub(crate) fn node(self) -> Option<Id> {
        match self {
            Self::New | Self::NewAt(_) | Self::Copy => None,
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
    pub(crate) waiting: BTreeMap<Id, (Destination, Arc<AtomicBool>)>,
    pub(crate) receipts: VecDeque<Receipt>,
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
    pub(crate) fn start(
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
