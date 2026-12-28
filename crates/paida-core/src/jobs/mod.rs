//! Background work belongs to the session, never to the selected widget.
use crate::{
    Session,
    canvas::{Id, Point},
    generation::{ReceiptStatus, ReceiptStore, receipts_path},
    project::uid,
    session::{Change, Wake},
    video::Clip,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Instant,
};

mod generate;
mod import;
pub use import::FrameRole;
pub mod journal;
mod recover;
pub use journal::{
    JournalEntry, OriginalRef, TaskJournal, TaskScope, project_key, task_journal_path,
};
use journal::{current_epoch_s, sanitize_message, update_journal_entry};
use recover::{RecoveryMeta, RecoveryOutcome};

pub(crate) enum Origin {
    Bytes(Vec<u8>),
    Stream(crate::transfer::Upload),
}
pub(crate) fn journal_now_epoch_s() -> u64 {
    current_epoch_s()
}
pub(crate) fn journal_upsert(entry: JournalEntry) {
    update_journal_entry(|j| {
        j.upsert(entry);
        true
    });
}
pub(crate) enum ResultMedia {
    Copy(PathBuf),
    Generated(Box<crate::render::Generated>),
    Video(Clip),
    Audio(crate::audio::AudioAsset),
    AudioOutcome(Box<crate::audio::AudioOutcome>),
    Written(Box<crate::writing::Written>),
    Still(PathBuf, [f32; 2]),
    Derived(Box<crate::imagery::Output>, Option<crate::render::Origin>),
    StageVideo(Box<crate::stage::StageVideoResult>),
    Recut(Box<crate::video::RecutResult>),
    Retake(Box<crate::video::RetakeResult>),
    RetakeDraft(Box<crate::retake_plan::Prepared>),
    Timeline(Box<crate::video::TimelineResult>),
    Recovery(Box<RecoveryOutcome>),
}
#[derive(Clone, PartialEq)]
pub(crate) enum Destination {
    Copy,
    New,
    NewAt(Point),
    Into(Id),
    ReferenceFor(Id, Option<Box<import::FrameBinding>>),
    Generate(Id),
    AudioGenerate(Id),
    TextGenerate(Id),
    Picture(Id),
    StageVideo(Id),
    Recut(Id),
    Retake(Id),
    Timeline(Id),
    Recover {
        source_task_id: Id,
        attach_as_new: bool,
        data_meta: Box<RecoveryMeta>,
    },
}
impl Destination {
    pub(crate) fn node(&self) -> Option<Id> {
        match self {
            Self::New | Self::NewAt(_) | Self::Copy => None,
            Self::Into(n)
            | Self::ReferenceFor(n, _)
            | Self::Generate(n)
            | Self::AudioGenerate(n)
            | Self::TextGenerate(n)
            | Self::StageVideo(n)
            | Self::Recut(n)
            | Self::Retake(n)
            | Self::Timeline(n)
            | Self::Picture(n) => Some(*n),
            Self::Recover {
                attach_as_new,
                data_meta,
                ..
            } => (!attach_as_new).then_some(data_meta.node_id).flatten(),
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
    pub kind: Option<&'static str>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    pub recoverable: bool,
    pub created_epoch_s: u64,
    pub updated_epoch_s: u64,
}
struct Done {
    canvas_id: Id,
    id: Id,
    target: Destination,
    response: Result<ResultMedia, String>,
}
type Milestone = (Id, crate::generation::Progress);
pub struct Jobs {
    pub(crate) canvas_id: Id,
    sender: Sender<Done>,
    receiver: Receiver<Done>,
    milestones: (Sender<Milestone>, Receiver<Milestone>),
    pub(crate) waiting: BTreeMap<Id, (Destination, Arc<AtomicBool>)>,
    task_pages: BTreeMap<Id, Id>,
    pub(crate) active_keys: BTreeMap<Id, (Id, String)>,
    pub(crate) audio_keys: BTreeMap<String, (Id, String)>,
    pub(crate) audio_ambiguous_keys: BTreeSet<String>,
    pub(crate) writing: BTreeMap<Id, crate::writing::Run>,
    pub(crate) receipts: VecDeque<Receipt>,
    // A lookup has an ID for task_get but never owns a second provider
    // receipt. Keep finished lookups out of the list of creative tasks.
    finished_lookups: VecDeque<(Id, Receipt)>,
    dismissed_failures: BTreeSet<Id>,
    pub ready_projects: Vec<PathBuf>,
    pub ready_posters: Vec<PathBuf>,
    workers: BTreeMap<Id, thread::JoinHandle<()>>,
    pub message: String,
    pub changed: Instant,
}
impl Jobs {
    pub fn generating(&self, id: Id) -> Option<Id> {
        self.waiting.iter().find_map(|(&task, (dest, _))| {
            matches!(dest, Destination::Generate(target) if *target == id).then_some(task)
        })
    }
    /// A sound job can be stopped from the node without cancelling an import.
    pub fn generating_audio(&self, id: Id) -> Option<Id> {
        self.waiting.iter().find_map(|(&task, (dest, _))| {
            matches!(dest, Destination::AudioGenerate(target) if *target == id).then_some(task)
        })
    }
    /// First generating task for `id` that is not already in `"stopping"` state.
    pub fn active_generating(&self, id: Id) -> Option<Id> {
        self.waiting.iter().find_map(|(&task, (dest, _))| {
            let matching = matches!(dest, Destination::Generate(target) if *target == id);
            let still_running = self.receipt(task).is_none_or(|r| r.status != "stopping");
            (matching && still_running).then_some(task)
        })
    }
    pub fn generating_all(&self, id: Id) -> Vec<Id> {
        self.waiting
            .iter()
            .filter_map(|(&task, (dest, _))| {
                matches!(dest, Destination::Generate(target) if *target == id).then_some(task)
            })
            .collect()
    }
    pub fn pending_count(&self, id: Id) -> usize {
        self.waiting
            .values()
            .filter(|(dest, _)| dest.node() == Some(id))
            .count()
    }
    pub fn recoverable_for(&self, id: Id) -> Vec<&Receipt> {
        self.receipts
            .iter()
            .filter(|r| r.node_id == Some(id) && r.recoverable)
            .collect()
    }
    /// Newest failed or cancelled media generation receipt for `id` when no
    /// newer generation on `id` is running, completed, or awaiting reconciliation,
    /// and it is not an ambiguous crashed-before-ID warning receipt.
    pub fn latest_failed_generation(&self, id: Id) -> Option<&Receipt> {
        for r in self.receipts.iter().rev() {
            if r.node_id != Some(id) || !matches!(r.kind, Some("image" | "video")) {
                continue;
            }
            if matches!(
                r.status,
                "running" | "stopping" | "completed" | "interrupted" | "needs_reconciliation"
            ) {
                return None;
            }
            if matches!(r.status, "failed" | "cancelled") {
                if r.recoverable || r.message.contains("切勿盲目重发") {
                    return None;
                }
                return (!self.dismissed_failures.contains(&r.task_id)).then_some(r);
            }
        }
        None
    }
    pub fn dismiss_node_failure(&mut self, id: Id) {
        if let Some(task_id) = self.latest_failed_generation(id).map(|r| r.task_id) {
            self.dismissed_failures.insert(task_id);
        }
    }
    pub(crate) fn milestones_sender(&self) -> Sender<Milestone> {
        self.milestones.0.clone()
    }
    pub(crate) fn admission(&self, id: Id) -> Result<(), String> {
        if self.waiting(id) {
            return Err("此节点已有任务，未重复提交".into());
        }
        if self.waiting.len() >= 8 {
            return Err("已有 8 个任务在执行，请稍后再试".into());
        }
        Ok(())
    }
    fn admission_generate(
        &self,
        id: Id,
        is_video: bool,
        idempotency_key: Option<&str>,
    ) -> Result<(), String> {
        if self.waiting.len() >= 8 {
            return Err("已有 8 个任务在执行，请稍后再试".into());
        }
        if !is_video {
            return self.admission(id);
        }
        let non_generate_busy = self
            .waiting
            .values()
            .any(|(dest, _)| dest.node() == Some(id) && !matches!(dest, Destination::Generate(_)));
        if non_generate_busy {
            return Err("此节点正在执行其他任务，请稍候".into());
        }
        if self.generating_all(id).len() >= 4 {
            return Err("此视频节点已有 4 个并发生成任务，请稍后再试".into());
        }
        if let Some(key) = idempotency_key
            && self
                .active_keys
                .values()
                .any(|(nid, k)| *nid == id && k == key)
        {
            return Err("相同参数的任务正在执行，未重复提交".into());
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
    pub(crate) fn new(canvas_id: Id) -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            canvas_id,
            sender,
            receiver,
            milestones: mpsc::channel(),
            waiting: BTreeMap::new(),
            task_pages: BTreeMap::new(),
            active_keys: BTreeMap::new(),
            audio_keys: BTreeMap::new(),
            audio_ambiguous_keys: BTreeSet::new(),
            writing: BTreeMap::new(),
            receipts: VecDeque::new(),
            finished_lookups: VecDeque::new(),
            dismissed_failures: BTreeSet::new(),
            ready_projects: Vec::new(),
            ready_posters: vec![],
            workers: BTreeMap::new(),
            message: String::new(),
            changed: Instant::now(),
        }
    }
    pub(crate) fn working_on(&self, canvas: Id) -> bool {
        self.task_pages.values().any(|&id| id == canvas)
    }
    pub fn waiting(&self, id: Id) -> bool {
        self.waiting.values().any(|(d, _)| d.node() == Some(id))
    }
    /// Canvas image/video jobs publish their own scoped status. Other work
    /// such as importing media or copying a project still uses a shared notice.
    pub fn has_work_outside_canvas_generation(&self) -> bool {
        self.waiting
            .values()
            .any(|(target, _)| !matches!(target, Destination::Generate(_)))
    }
    pub fn note(&mut self, msg: impl Into<String>) {
        self.message = msg.into();
        self.changed = Instant::now();
    }
    pub fn receipt(&self, id: Id) -> Option<&Receipt> {
        self.receipts
            .iter()
            .chain(self.finished_lookups.iter().map(|(_, lookup)| lookup))
            .find(|r| r.task_id == id)
    }
    fn finish_lookup(&mut self, source: Id, id: Id) {
        if let Some(pos) = self.receipts.iter().position(|r| r.task_id == id)
            && let Some(lookup) = self.receipts.remove(pos)
        {
            if self.finished_lookups.len() >= 64 {
                self.finished_lookups.pop_front();
            }
            self.finished_lookups.push_back((source, lookup));
        }
    }
    pub fn receipts(&self) -> impl Iterator<Item = &Receipt> {
        self.receipts.iter().rev()
    }
    pub fn cancel(&mut self, id: Id) -> bool {
        if let Some((_, flag)) = self.waiting.get(&id) {
            flag.store(true, Ordering::Release);
            if let Some(r) = self.receipts.iter_mut().find(|r| r.task_id == id) {
                r.status = "stopping";
                r.message = "正在停止接收".into();
                r.percent = None;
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
        let canvas_id = self.canvas_id;
        let send = self.sender.clone();
        let node_id = target.node();
        self.waiting.insert(id, (target.clone(), stop));
        self.task_pages.insert(id, canvas_id);
        while self.receipts.len() >= 64 && !matches!(&target, Destination::Recover { .. }) {
            let Some(pos) = self
                .receipts
                .iter()
                .position(|r| !self.waiting.contains_key(&r.task_id) && !r.recoverable)
            else {
                break;
            };
            if let Some(old) = self.receipts.remove(pos) {
                self.writing.remove(&old.task_id);
                self.dismissed_failures.remove(&old.task_id);
            }
        }
        let now = current_epoch_s();
        self.receipts.push_back(Receipt {
            task_id: id,
            status: "running",
            node_id,
            take_id: None,
            message: String::new(),
            service_id: None,
            external_id: None,
            percent: None,
            kind: None,
            model_id: None,
            recoverable: false,
            created_epoch_s: now,
            updated_epoch_s: now,
        });
        let worker = thread::spawn(move || {
            let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
                .unwrap_or_else(|_| Err("本地任务意外中止，原片已保留".into()));
            let _ = send.send(Done {
                canvas_id,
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
            if matches!(
                target,
                Destination::Generate(_)
                    | Destination::AudioGenerate(_)
                    | Destination::TextGenerate(_)
                    | Destination::Picture(_)
                    | Destination::StageVideo(_)
                    | Destination::Recut(_)
                    | Destination::Retake(_)
                    | Destination::Timeline(_)
                    | Destination::Recover { .. }
            ) {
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
    pub fn stop_generation(&mut self, node: Id) -> bool {
        if let Some(task) = self.jobs.generating(node) {
            self.jobs.cancel(task)
        } else {
            false
        }
    }
    pub fn collect_media(&mut self) -> bool {
        let mut changed = self.jobs.poll_writing();
        changed |= self.collect_milestones();
        while let Ok(done) = self.jobs.receiver.try_recv() {
            changed = true;
            self.on_origin_canvas(done.canvas_id, |session| session.finish_media(done));
        }
        changed
    }

    fn collect_milestones(&mut self) -> bool {
        let mut changed = false;
        while let Ok((id, stage)) = self.jobs.milestones.1.try_recv() {
            let mut ext_update: Option<(String, String)> = None;
            let now = current_epoch_s();
            if let Some(entry) = self
                .jobs
                .receipts
                .iter_mut()
                .find(|r| r.task_id == id && matches!(r.status, "running" | "stopping"))
            {
                // Cancellation can race the provider's acknowledgement. Keep
                // the ID for read-only recovery but never restart the badge.
                if let Some(ext) = stage.external_id {
                    match &entry.external_id {
                        Some(bound) if bound != &ext => continue,
                        None => {
                            ext_update = entry.service_id.clone().map(|svc| (svc, ext.clone()));
                            entry.external_id = Some(ext);
                            entry.updated_epoch_s = now;
                            changed = true;
                        }
                        _ => {}
                    }
                }
                // The percentage belongs to this stage, not the whole job.
                // Decoding, reconnecting or downloading can be indeterminate.
                if entry.status == "running"
                    && (entry.message != stage.stage || entry.percent != stage.percent)
                {
                    entry.message.clone_from(&stage.stage);
                    entry.percent = stage.percent;
                    entry.updated_epoch_s = now;
                    // Canvas generation has a task-scoped badge. Publishing
                    // each step as a project-wide notice obscures the prompt
                    // controls and can replace an unrelated failure message.
                    if !matches!(
                        self.jobs.waiting.get(&id),
                        Some((Destination::Generate(_), _))
                    ) {
                        self.jobs.note(stage.stage.as_str());
                    }
                    changed = true;
                }
            }
            if let Some((svc, ext)) = ext_update
                && self.should_persist_journal()
            {
                let acct = receipts_path().ok().and_then(|p| {
                    ReceiptStore::load(&p)
                        .get(&svc, &ext)
                        .map(|r| r.account_hash.clone())
                });
                update_journal_entry(|j| {
                    if let Some(e) = j.get_mut(id) {
                        e.external_id = Some(ext);
                        if acct.is_some() {
                            e.account_hash = acct;
                        }
                        e.message = sanitize_message(&stage.stage);
                        e.updated_epoch_s = now;
                        true
                    } else {
                        false
                    }
                });
            }
        }
        changed
    }

    fn finish_media(&mut self, done: Done) {
        // A worker sends progress before Done, but on a different channel.
        // Recheck after receiving Done, before terminal state hides the
        // provider's last receipt from subsequent progress passes.
        self.collect_milestones();
        self.jobs.task_pages.remove(&done.id);
        let Some((_, stop)) = self.jobs.waiting.remove(&done.id) else {
            return;
        };
        let removed_key = self.jobs.active_keys.remove(&done.id).map(|(_, k)| k);
        self.jobs.workers.remove(&done.id);
        if let Destination::TextGenerate(node) = done.target {
            self.finish_writing(done.id, node, stop.load(Ordering::Acquire), done.response);
            return;
        }
        if let Destination::Recover {
            source_task_id,
            attach_as_new,
            ..
        } = done.target
        {
            let cancelled = stop.load(Ordering::Acquire);
            if cancelled {
                if let Some(r) = self.jobs.receipts.iter_mut().find(|r| r.task_id == done.id) {
                    r.status = "cancelled";
                    r.message = "已停止核对，外部任务状态未变更".into();
                    r.updated_epoch_s = current_epoch_s();
                }
                self.jobs.note("已停止核对，外部任务状态未变更");
                self.jobs.finish_lookup(source_task_id, done.id);
                return;
            }
            match done.response {
                Ok(ResultMedia::Recovery(outcome)) => {
                    self.finish_recovery(done.id, source_task_id, attach_as_new, *outcome);
                }
                Ok(_) => unreachable!(),
                Err(e) => {
                    self.finish_recovery(
                        done.id,
                        source_task_id,
                        attach_as_new,
                        RecoveryOutcome::Error {
                            code: "recovery_failed".into(),
                            message: e,
                        },
                    );
                }
            }
            self.jobs.finish_lookup(source_task_id, done.id);
            return;
        }
        if let Ok(ResultMedia::Copy(path)) = done.response {
            self.jobs.ready_projects.push(path);
            if let Some(receipt) = self.jobs.receipts.iter_mut().find(|r| r.task_id == done.id) {
                receipt.status = "completed";
                receipt.percent = Some(100);
                receipt.message = "已创建项目副本".into();
                receipt.updated_epoch_s = current_epoch_s();
            }
            self.jobs.note("已创建项目副本");
            return;
        }
        let cancelled = stop.load(Ordering::Acquire);
        let is_audio_job = matches!(done.target, Destination::AudioGenerate(_));
        let mut audio_ambiguous = false;
        if cancelled && let Ok(ResultMedia::Audio(ref asset)) = done.response {
            crate::audio::cleanup_audio_asset(&self.root, asset);
        }
        let result = if let Ok(ResultMedia::AudioOutcome(outcome)) = done.response {
            match *outcome {
                crate::audio::AudioOutcome::Ready { asset, expected } => {
                    let idem_key = expected.idem_key.clone();
                    if cancelled {
                        crate::audio::cleanup_audio_asset(&self.root, &asset);
                        audio_ambiguous = true;
                        self.jobs.audio_ambiguous_keys.insert(idem_key);
                        Err("已停止接收，外部音频请求可能已计费，请核对，勿重复提交".into())
                    } else {
                        let attached = self.attach_generated_audio(asset, *expected);
                        if attached.is_err() {
                            audio_ambiguous = true;
                            self.jobs.audio_ambiguous_keys.insert(idem_key);
                        }
                        attached
                    }
                }
                crate::audio::AudioOutcome::Failed { message, ambiguous } => {
                    if ambiguous {
                        audio_ambiguous = true;
                        if let Some(key) = removed_key.as_ref() {
                            self.jobs.audio_ambiguous_keys.insert(key.clone());
                        }
                    }
                    Err(message)
                }
            }
        } else if cancelled {
            if is_audio_job && let Some(key) = removed_key.as_ref() {
                audio_ambiguous = true;
                self.jobs.audio_ambiguous_keys.insert(key.clone());
            }
            Err(if self
                .jobs
                .receipt(done.id)
                .is_some_and(|r| r.service_id.is_some())
            {
                "已停止接收，外部任务可能仍在执行，可稍后只读核对"
            } else {
                "任务已停止，原节点保留"
            }
            .into())
        } else {
            if is_audio_job && done.response.is_err() {
                audio_ambiguous = true;
                if let Some(key) = removed_key.as_ref() {
                    self.jobs.audio_ambiguous_keys.insert(key.clone());
                }
            }
            done.response
                .and_then(|media| self.attach(done.target, media))
        };
        let now = current_epoch_s();
        let (svc_opt, ext_opt) = self
            .jobs
            .receipt(done.id)
            .map(|r| (r.service_id.clone(), r.external_id.clone()))
            .unwrap_or((None, None));
        let receipt_record = svc_opt
            .as_deref()
            .zip(ext_opt.as_deref())
            .and_then(|(svc, ext)| {
                receipts_path()
                    .ok()
                    .and_then(|p| ReceiptStore::load(&p).get(svc, ext).cloned())
            });
        let (status, recoverable, msg, out_node, out_take) = match result {
            Ok((id, take, msg)) => ("completed", false, msg.to_owned(), Some(id), take),
            Err(e) => {
                if ext_opt.is_some() {
                    let remote_failed = !cancelled
                        && receipt_record
                            .as_ref()
                            .is_some_and(|r| r.status == ReceiptStatus::Failed);
                    if remote_failed {
                        ("failed", false, e, None, None)
                    } else {
                        ("needs_reconciliation", true, e, None, None)
                    }
                } else if audio_ambiguous {
                    ("needs_reconciliation", false, e, None, None)
                } else if cancelled {
                    ("cancelled", false, e, None, None)
                } else {
                    ("failed", false, e, None, None)
                }
            }
        };
        let entry = self
            .jobs
            .receipts
            .iter_mut()
            .find(|r| r.task_id == done.id)
            .unwrap();
        entry.status = status;
        entry.recoverable = recoverable;
        entry.percent = (status == "completed").then_some(100);
        if status == "completed" {
            entry.node_id = out_node;
            entry.take_id = out_take;
        }
        entry.message = msg.clone();
        entry.updated_epoch_s = now;
        if svc_opt.is_some() && self.should_persist_journal() {
            let acct = receipt_record.map(|r| r.account_hash);
            let msg_clean = sanitize_message(&msg);
            update_journal_entry(|j| {
                if let Some(je) = j.get_mut(done.id) {
                    je.status = status.into();
                    je.result_node_id = out_node;
                    je.result_take_id = out_take;
                    je.message = msg_clean;
                    je.updated_epoch_s = now;
                    if je.external_id.is_none() && ext_opt.is_some() {
                        je.external_id = ext_opt;
                    }
                    if acct.is_some() {
                        je.account_hash = acct;
                    }
                    true
                } else {
                    false
                }
            });
        }
        self.jobs.note(msg);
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
        self.derive_picture(
            source_id,
            work,
            prompt,
            crate::render::PictureOptions {
                service_id,
                seed,
                ..Default::default()
            },
        )
    }

    pub fn derive_picture(
        &mut self,
        source_id: Id,
        work: crate::imagery::Work,
        prompt: String,
        options: crate::render::PictureOptions<'_>,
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
        let cap_opt = work.service_capability();
        let id = uid();
        let remote = match cap_opt {
            Some(cap) => Some(self.approve_picture(source_id, cap, &prompt, options, id)?),
            None => {
                if options.service_id.is_some()
                    || options.model.is_some()
                    || options.if_input_fingerprint.is_some()
                {
                    return Err("离线操作不需要生成服务".into());
                }
                None
            }
        };
        let base_mask = if let Work::Retouch {
            base: Some(rel), ..
        } = &work
        {
            Some(crate::render::picture_bytes(&self.root, rel)?)
        } else {
            None
        };
        let origin = remote.as_ref().map(|r| r.origin.clone());
        let service = origin.as_ref().map(|o| o.service_id.clone());
        let model_id = origin.as_ref().and_then(|o| o.model.clone());
        let workflow = origin.as_ref().and_then(|o| o.workflow.clone());
        let actual_seed = origin.as_ref().and_then(|o| o.seed);
        // The old project recipe has a required u32 field. The optional
        // seed in the result origin is authoritative for remote requests.
        let seed = if remote.is_some() {
            actual_seed.unwrap_or_default()
        } else {
            options.seed.unwrap_or((id % 2_147_483_647) as u32)
        };
        let previous_prompt = node.prompt.clone();
        let prompt_for_journal = prompt.clone();
        let source_for_journal = source.clone();
        let req = crate::imagery::Request {
            remote,
            base_mask,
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
        let kind_label = cap_opt.map(|c| match c {
            crate::generation::Capability::Panorama => "panorama",
            _ => "inpaint",
        });
        let now = current_epoch_s();
        if let Some(r) = self.jobs.receipts.back_mut() {
            r.service_id = service.clone();
            r.model_id = model_id.clone();
            r.kind = kind_label;
            r.created_epoch_s = now;
            r.updated_epoch_s = now;
        }
        if let Some(svc_id) = service
            && self.should_persist_journal()
        {
            let pkey = project_key(&self.root);
            update_journal_entry(|j| {
                j.upsert(JournalEntry {
                    task_id: id,
                    project_key: Some(pkey),
                    scope: TaskScope::CanvasNode,
                    node_id: Some(source_id),
                    kind: kind_label.map(str::to_owned),
                    capability: cap_opt,
                    service_id: svc_id,
                    model_id,
                    external_id: None,
                    account_hash: None,
                    idempotency_key: None,
                    prompt: prompt_for_journal,
                    seed: actual_seed,
                    workflow,
                    continuity: None,
                    text_sources: Vec::new(),
                    originals: vec![OriginalRef {
                        node_id: source_id,
                        path: source_for_journal.clone(),
                    }],
                    prior: Some(source_for_journal),
                    previous_prompt,
                    status: "running".into(),
                    result_node_id: None,
                    result_take_id: None,
                    message: String::new(),
                    created_epoch_s: now,
                    updated_epoch_s: now,
                });
                true
            });
        }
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

#[cfg(test)]
mod completion_tests;
