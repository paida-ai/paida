//! Background worker for standalone generation. Stores results only in the
//! controlled temporary cache outside any project folder; never auto-resends.
use super::super::CreateMode;
use super::{ActiveJob, HistoryEntry, HistoryStatus, RefKind, StandaloneRecoverable, shot_ui};
use crate::studio::{Studio, tasks::sanitize_text};
use paida_core::jobs::{JournalEntry, TaskJournal, TaskScope, task_journal_path};
use paida_generation::{
    ErrorKind, ReceiptStatus, ReceiptStore, generate_with, idempotency_key_with_extras,
    receipts_path, recover_receipt_for_capability as recover_task, workflow_idempotency_key,
};
use rune::Tx;
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, TryRecvError},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub(in crate::studio) enum RecoverEvent {
    Ready {
        temp_path: PathBuf,
        poster_path: Option<PathBuf>,
        playback: Option<super::preview::VideoSource>,
        ext: &'static str,
        byte_len: usize,
    },
    StillRunning,
    Error {
        terminal: bool,
        message: String,
    },
}

fn now_epoch_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn mutate_journal(f: impl FnOnce(&mut TaskJournal) -> bool) {
    let Ok(path) = task_journal_path() else {
        return;
    };
    let _ = TaskJournal::update(&path, |journal| Ok(f(journal)));
}

fn lookup_account_hash(service_id: &str, ext_id: &str) -> Option<String> {
    receipts_path().ok().and_then(|p| {
        ReceiptStore::load(&p)
            .get(service_id, ext_id)
            .map(|r| r.account_hash.clone())
    })
}

fn is_remote_failed(service_id: &str, ext_id: &str) -> bool {
    receipts_path().ok().is_some_and(|p| {
        ReceiptStore::load(&p)
            .get(service_id, ext_id)
            .is_some_and(|r| r.status == ReceiptStatus::Failed)
    })
}

pub(super) enum JobEvent {
    Progress(paida_generation::Progress),
    Done {
        temp_path: std::path::PathBuf,
        poster_path: Option<std::path::PathBuf>,
        playback: Option<super::preview::VideoSource>,
        ext: &'static str,
        byte_len: usize,
    },
    Failed {
        kind: ErrorKind,
        message: String,
    },
}

pub(super) fn detect_extension(bytes: &[u8], video: bool) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "jpg"
    } else if bytes.get(..4) == Some(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "webp"
    } else if bytes.get(..4) == Some(&[0x1a, 0x45, 0xdf, 0xa3]) {
        "webm"
    } else if bytes.get(4..8) == Some(b"ftyp")
        || bytes.get(4..8) == Some(b"moov")
        || bytes.get(4..8) == Some(b"mdat")
    {
        "mp4"
    } else if video {
        "mp4"
    } else {
        "png"
    }
}

pub(super) fn start(s: &mut Studio, plan: super::CreationPlan, tx: &mut Tx) {
    if s.gen_ui.creation.active_job.is_some() || s.gen_ui.creation.wire_open {
        return;
    }
    let cs = &mut s.gen_ui.creation;
    if !plan.unchanged(cs) {
        cs.error = Some("素材、提示词或参数已变更，请重新生成".into());
        cs.error_kind = Some(ErrorKind::Rejected);
        return;
    }
    let Some(profile) = s
        .session
        .services
        .profiles()
        .iter()
        .find(|p| p.id == plan.service_id && p.enabled)
        .cloned()
    else {
        cs.error = Some("所选服务已变更或停用，请重新选择".into());
        cs.error_kind = Some(ErrorKind::Rejected);
        return;
    };
    if let Err(error) = plan.validate_profile(&profile) {
        cs.error = Some(error);
        cs.error_kind = Some(ErrorKind::Rejected);
        return;
    }
    let mut extras = plan.prepared.extras;
    let actual = plan.prepared.request;
    let workflow = plan.prepared.workflow;
    let cap = actual.capability;
    let prompt = actual.prompt.clone();
    let params = plan.params;
    let seed = actual.seed;
    let mode = plan.mode;
    let model_id = plan.model_id;
    let journal_id = paida_core::project::uid();
    let mut images = plan.shot.bytes(RefKind::Image);
    // Include the distinct tail in the key, then return it to its own slot.
    let tail = extras.last_frame.take();
    let has_tail = tail.is_some();
    images.extend(tail);
    let base = idempotency_key_with_extras(
        &profile.id,
        &model_id,
        cap,
        &prompt,
        actual.size.or(profile.size),
        if cap.video() {
            actual.seconds.or(profile.seconds)
        } else {
            None
        },
        seed,
        &images,
        actual.aspect_ratio.as_deref(),
        actual.resolution.as_deref(),
        actual.generate_audio,
    );
    if has_tail {
        extras.last_frame = images.pop();
    }
    extras.idempotency_key = Some(workflow_idempotency_key(
        &base,
        workflow.as_ref(),
        &extras.videos,
        &extras.audios,
    ));
    let id = cs.next_id;
    cs.next_id += 1;
    cs.selected_history = Some(id);
    cs.error = None;
    cs.error_kind = None;
    cs.status = "正在提交到外部服务…".into();
    let now = now_epoch_s();
    let kind_str = if mode == CreateMode::Video {
        "video"
    } else {
        "image"
    };
    mutate_journal(|j| {
        j.upsert(JournalEntry {
            task_id: journal_id,
            project_key: Some(String::new()),
            scope: TaskScope::StandaloneCreation,
            node_id: None,
            kind: Some(kind_str.into()),
            capability: Some(cap),
            workflow: workflow
                .clone()
                .map(|resolved| paida_core::render::WorkflowTrace {
                    source_fingerprints: Default::default(),
                    requested: Some(plan.shot.requested(&params)),
                    plan: resolved,
                    video_reference_ids: Vec::new(),
                    audio_reference_ids: Vec::new(),
                }),
            service_id: profile.id.clone(),
            model_id: Some(model_id.clone()),
            external_id: None,
            account_hash: None,
            idempotency_key: extras.idempotency_key.clone(),
            prompt: prompt.clone(),
            seed,
            originals: Vec::new(),
            text_sources: Vec::new(),
            prior: None,
            previous_prompt: String::new(),
            status: "running".into(),
            result_node_id: None,
            result_take_id: None,
            message: String::new(),
            created_epoch_s: now,
            updated_epoch_s: now,
        });
        true
    });

    let stop = Arc::new(AtomicBool::new(false));
    let stop_worker = stop.clone();
    let (send, rx) = mpsc::channel();
    let wake = s.waker.clone();
    let input = actual.into_input(images);
    let service_id = profile.id.clone();
    let temp_dir = cs.temp_dir.clone();
    std::thread::spawn(move || {
        let obs = |p: paida_generation::Progress| {
            let _ = send.send(JobEvent::Progress(p));
            if let Some(w) = &wake {
                w();
            }
        };
        let event = match generate_with(&profile, input, Some(&extras), &stop_worker, &obs) {
            Ok(bytes) => {
                let is_video = mode == super::super::CreateMode::Video;
                let ext = detect_extension(&bytes, is_video);
                let byte_len = bytes.len();
                match store_temp(&temp_dir, id, ext, &bytes) {
                    Ok(temp_path) => {
                        let (poster_path, playback) = if is_video {
                            super::preview::inspect(&temp_dir, &temp_path, id)
                        } else {
                            (None, None)
                        };
                        JobEvent::Done {
                            temp_path,
                            poster_path,
                            playback,
                            ext,
                            byte_len,
                        }
                    }
                    Err(message) => JobEvent::Failed {
                        kind: ErrorKind::Unknown,
                        message,
                    },
                }
            }
            Err(err) => JobEvent::Failed {
                kind: err.kind,
                message: err.message,
            },
        };
        let _ = send.send(event);
        if let Some(w) = &wake {
            w();
        }
    });

    cs.active_job = Some(ActiveJob {
        id,
        journal_id,
        mode,
        prompt,
        service_id,
        model_id,
        params,
        shot: plan.shot,
        workflow,
        stop,
        rx,
        stage: "准备提交".into(),
        percent: None,
        external_id: None,
    });
    tx.wake_after(Duration::from_millis(80));
    tx.instant();
}

fn store_temp(dir: &Path, id: u64, ext: &str, bytes: &[u8]) -> Result<std::path::PathBuf, String> {
    fs::create_dir_all(dir).map_err(|_| "无法创建临时预览目录")?;
    let path = dir.join(format!("gen-{id}.{ext}"));
    let mut f = File::create(&path).map_err(|_| "无法写入临时预览文件")?;
    f.write_all(bytes).map_err(|_| "临时预览文件写入失败")?;
    Ok(path)
}

pub(super) fn tick(s: &mut Studio, tx: &mut Tx) -> bool {
    let changed = poll_now(s);
    if s.gen_ui.creation.active_job.is_some() || !s.gen_ui.creation.recovering.is_empty() {
        tx.wake_after(Duration::from_millis(100));
    }
    changed
}

pub(super) fn load_standalone_journal(s: &mut Studio) {
    let Ok(path) = task_journal_path() else {
        return;
    };
    let journal = match TaskJournal::load_after_restart(&path, None) {
        Ok(journal) => journal,
        Err(error) => {
            s.session.jobs.note(error);
            return;
        }
    };
    let mut recovered = Vec::new();
    for entry in journal.standalone() {
        if entry.is_recoverable()
            && let Some(ext) = entry.external_id.clone()
        {
            let mode = match entry.kind.as_deref() {
                Some("video" | "image_to_video" | "first_last_frame" | "reference_to_video") => {
                    CreateMode::Video
                }
                _ => CreateMode::Image,
            };
            let capability = entry.capability.unwrap_or(if mode == CreateMode::Video {
                paida_generation::Capability::Video
            } else {
                paida_generation::Capability::Image
            });
            recovered.push(StandaloneRecoverable {
                task_id: entry.task_id,
                workflow: entry.workflow.as_ref().map(|w| w.plan.clone()),
                requested: entry.workflow.as_ref().and_then(|w| w.requested.clone()),
                shot: None,
                mode,
                capability,
                prompt: entry.prompt.clone(),
                service_id: entry.service_id.clone(),
                model_id: entry.model_id.clone().unwrap_or_default(),
                external_id: ext,
                message: sanitize_text(&entry.message),
            });
        }
    }
    s.gen_ui.creation.recoverable = recovered;
}

pub(super) fn start_standalone_reconcile(s: &mut Studio, task_id: u64) {
    if s.gen_ui.creation.recovering.contains_key(&task_id) {
        return;
    }
    let Some(item) = s
        .gen_ui
        .creation
        .recoverable
        .iter()
        .find(|r| r.task_id == task_id)
        .cloned()
    else {
        return;
    };
    let Ok(jpath) = task_journal_path() else {
        s.session.jobs.note("无法访问任务日志");
        return;
    };
    let journal = TaskJournal::load(&jpath);
    let Some(entry) = journal
        .get(task_id)
        .filter(|e| e.scope == TaskScope::StandaloneCreation)
        .cloned()
    else {
        s.session.jobs.note("找不到独立生成任务记录");
        return;
    };
    let Some(profile) = s
        .session
        .services
        .profiles()
        .iter()
        .find(|profile| profile.id == entry.service_id && profile.enabled)
        .cloned()
    else {
        s.session
            .jobs
            .note("找不到原生成服务或该服务已停用，无法只读核对");
        return;
    };
    let Ok(rpath) = receipts_path() else {
        s.session.jobs.note("无法访问本地任务凭据");
        return;
    };
    let Some(receipt) = ReceiptStore::load(&rpath)
        .get(&entry.service_id, &item.external_id)
        .cloned()
    else {
        s.session
            .jobs
            .note("缺少本地任务凭据记录，无法校验账号归属，已拒绝恢复");
        return;
    };
    if let Some(ref expected) = entry.account_hash
        && expected != &receipt.account_hash
    {
        s.session
            .jobs
            .note("任务日志与本地凭据账号归属不一致，已拒绝恢复");
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let stop_worker = stop.clone();
    let (send, rx) = mpsc::channel();
    let temp_dir = s.gen_ui.creation.temp_dir.clone();
    let wake = s.waker.clone();
    let is_video = item.mode == CreateMode::Video;
    s.session.jobs.note("正在只读核对独立生成任务…");
    std::thread::spawn(move || {
        let result = if let Some(trace) = &entry.workflow {
            paida_generation::recover_receipt_for_workflow(
                &profile,
                &receipt,
                item.capability,
                &trace.plan,
                &stop_worker,
            )
        } else {
            recover_task(&profile, &receipt, item.capability, &stop_worker)
        };
        let ev = match result {
            Ok(Some(bytes)) => {
                let ext = detect_extension(&bytes, is_video);
                let byte_len = bytes.len();
                match store_temp(&temp_dir, task_id, ext, &bytes) {
                    Ok(temp_path) => {
                        let (poster_path, playback) = if is_video {
                            super::preview::inspect(&temp_dir, &temp_path, task_id)
                        } else {
                            (None, None)
                        };
                        RecoverEvent::Ready {
                            temp_path,
                            poster_path,
                            playback,
                            ext,
                            byte_len,
                        }
                    }
                    Err(msg) => RecoverEvent::Error {
                        terminal: false,
                        message: msg,
                    },
                }
            }
            Ok(None) => RecoverEvent::StillRunning,
            Err(err) => RecoverEvent::Error {
                terminal: err.code == "remote_failed",
                message: err.message,
            },
        };
        let _ = send.send(ev);
        if let Some(w) = wake {
            w();
        }
    });
    s.gen_ui.creation.recovering.insert(task_id, (stop, rx));
}

pub(super) fn dismiss_standalone(s: &mut Studio, task_id: u64) {
    if s.gen_ui.creation.recovering.contains_key(&task_id) {
        s.session.jobs.note("正在核对中，无法移除");
        return;
    }
    let mut svc_ext = None;
    let removed = task_journal_path().and_then(|path| {
        TaskJournal::update(&path, |journal| {
            let Some(e) = journal
                .get(task_id)
                .filter(|e| e.scope == TaskScope::StandaloneCreation)
            else {
                return Ok(false);
            };
            if let Some(ext) = e.external_id.clone() {
                svc_ext = Some((e.service_id.clone(), ext));
            }
            journal.remove(task_id);
            Ok(true)
        })
    });
    if let Err(error) = removed {
        s.session.jobs.note(error);
        return;
    }
    if let Some((svc, ext)) = svc_ext
        && let Ok(rpath) = receipts_path()
    {
        let _ = ReceiptStore::remove_saved(&rpath, &svc, &ext);
    }
    s.gen_ui
        .creation
        .recoverable
        .retain(|r| r.task_id != task_id);
}

pub(super) fn poll_now(s: &mut Studio) -> bool {
    let mut changed = false;
    let mut finished = None;
    let mut ext_to_persist: Option<(u64, String, String)> = None;
    if let Some(job) = s.gen_ui.creation.active_job.as_mut() {
        loop {
            match job.rx.try_recv() {
                Ok(JobEvent::Progress(p)) => {
                    if let Some(ext) = p.external_id {
                        match &job.external_id {
                            Some(bound) if bound != &ext => continue,
                            None => {
                                job.external_id = Some(ext.clone());
                                ext_to_persist =
                                    Some((job.journal_id, job.service_id.clone(), ext));
                                changed = true;
                            }
                            _ => {}
                        }
                    }
                    if !job.stop.load(Ordering::Acquire)
                        && (job.stage != p.stage || job.percent != p.percent)
                    {
                        job.stage = p.stage;
                        job.percent = p.percent;
                        changed = true;
                    }
                }
                Ok(JobEvent::Done {
                    temp_path,
                    poster_path,
                    playback,
                    ext,
                    byte_len,
                }) => {
                    finished = Some(Ok((temp_path, poster_path, playback, ext, byte_len)));
                    break;
                }
                Ok(JobEvent::Failed { kind, message }) => {
                    finished = Some(Err((kind, message)));
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    finished = Some(Err((
                        ErrorKind::Unknown,
                        "生成线程意外中断，请核对外部任务".into(),
                    )));
                    break;
                }
            }
        }
    }
    if let Some((jid, svc, ext)) = ext_to_persist {
        let acct = lookup_account_hash(&svc, &ext);
        let now = now_epoch_s();
        mutate_journal(|j| {
            if let Some(e) = j.get_mut(jid) {
                e.external_id = Some(ext);
                if acct.is_some() {
                    e.account_hash = acct;
                }
                e.updated_epoch_s = now;
                true
            } else {
                false
            }
        });
    }
    if let Some(outcome) = finished {
        let job = s.gen_ui.creation.active_job.take().unwrap();
        let stopped = job.stop.load(Ordering::Acquire);
        let now = now_epoch_s();
        let entry = match outcome {
            Ok((temp_path, poster_path, playback, ext, byte_len)) => {
                s.gen_ui.creation.status = "生成完成，已暂存临时目录（未写入项目）".into();
                s.gen_ui.creation.error = None;
                s.gen_ui.creation.error_kind = None;
                mutate_journal(|j| {
                    if let Some(e) = j.get_mut(job.journal_id) {
                        e.status = "completed".into();
                        e.message = "生成完成，已暂存临时目录".into();
                        e.updated_epoch_s = now;
                        true
                    } else {
                        false
                    }
                });
                HistoryEntry {
                    id: job.id,
                    mode: job.mode,
                    prompt: job.prompt,
                    service_id: job.service_id,
                    model_id: job.model_id,
                    params: job.params,
                    planned_output: job.workflow.as_ref().and_then(shot_ui::planned_output),
                    shot: Some(job.shot),
                    temp_path: Some(temp_path),
                    poster_path,
                    playback,
                    extension: ext,
                    byte_len,
                    status: HistoryStatus::Succeeded,
                    error: None,
                    error_kind: None,
                    handed_off_node: None,
                }
            }
            Err((kind, message)) => {
                let clean = sanitize_text(&message);
                let remote_failed = job
                    .external_id
                    .as_deref()
                    .is_some_and(|ext| is_remote_failed(&job.service_id, ext));
                let recoverable =
                    job.external_id.is_some() && !remote_failed && kind != ErrorKind::Rejected;
                let jstatus = if recoverable {
                    if stopped {
                        "cancelled"
                    } else {
                        "needs_reconciliation"
                    }
                } else if stopped {
                    "cancelled"
                } else {
                    "failed"
                };
                let acct = job
                    .external_id
                    .as_deref()
                    .and_then(|ext| lookup_account_hash(&job.service_id, ext));
                mutate_journal(|j| {
                    if let Some(e) = j.get_mut(job.journal_id) {
                        e.status = jstatus.into();
                        e.message = clean.clone();
                        e.updated_epoch_s = now;
                        if e.external_id.is_none() && job.external_id.is_some() {
                            e.external_id = job.external_id.clone();
                        }
                        if acct.is_some() {
                            e.account_hash = acct;
                        }
                        true
                    } else {
                        false
                    }
                });
                if recoverable && let Some(ext_id) = job.external_id.clone() {
                    s.gen_ui.creation.recoverable.insert(
                        0,
                        StandaloneRecoverable {
                            task_id: job.journal_id,
                            workflow: job.workflow.clone(),
                            requested: Some(job.shot.requested(&job.params)),
                            shot: Some(job.shot.clone()),
                            mode: job.mode,
                            capability: job.params.capability,
                            prompt: job.prompt.clone(),
                            service_id: job.service_id.clone(),
                            model_id: job.model_id.clone(),
                            external_id: ext_id,
                            message: clean.clone(),
                        },
                    );
                }
                s.gen_ui.creation.error = Some(clean.clone());
                s.gen_ui.creation.error_kind = Some(kind);
                s.gen_ui.creation.status = if stopped {
                    "已停止等待，不会自动重发".into()
                } else if remote_failed {
                    "服务已报告任务失败，不会自动重发".into()
                } else if kind == ErrorKind::Rejected {
                    "请求被拒绝，可修正参数后重试".into()
                } else {
                    "提交状态不明，请先在任务中心只读核对，切勿重复发送".into()
                };
                HistoryEntry {
                    id: job.id,
                    mode: job.mode,
                    prompt: job.prompt,
                    service_id: job.service_id,
                    model_id: job.model_id,
                    params: job.params,
                    planned_output: job.workflow.as_ref().and_then(shot_ui::planned_output),
                    shot: Some(job.shot),
                    temp_path: None,
                    poster_path: None,
                    playback: None,
                    extension: if job.mode == CreateMode::Video {
                        "mp4"
                    } else {
                        "png"
                    },
                    byte_len: 0,
                    status: if stopped {
                        HistoryStatus::Cancelled
                    } else if remote_failed {
                        HistoryStatus::RemoteFailed
                    } else {
                        HistoryStatus::Failed
                    },
                    error: Some(clean),
                    error_kind: Some(kind),
                    handed_off_node: None,
                }
            }
        };
        s.gen_ui.creation.history.insert(0, entry);
        if s.gen_ui.creation.history.len() > 60 {
            if let Some(old) = s.gen_ui.creation.history.pop() {
                if let Some(p) = old.temp_path {
                    let _ = fs::remove_file(p);
                }
                if let Some(video) = old.playback {
                    let _ = fs::remove_file(video.path);
                }
                if let Some(p) = old.poster_path {
                    let _ = fs::remove_file(p);
                }
            }
        }
        changed = true;
    }

    // Poll any active standalone read-only recovery GET workers.
    let done_ids: Vec<(u64, RecoverEvent)> = s
        .gen_ui
        .creation
        .recovering
        .iter()
        .filter_map(|(&id, (_, rx))| match rx.try_recv() {
            Ok(ev) => Some((id, ev)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some((
                id,
                RecoverEvent::Error {
                    terminal: false,
                    message: "核对线程中断，稍后可重试".into(),
                },
            )),
        })
        .collect();
    for (tid, ev) in done_ids {
        s.gen_ui.creation.recovering.remove(&tid);
        changed = true;
        let now = now_epoch_s();
        match ev {
            RecoverEvent::Ready {
                temp_path,
                poster_path,
                playback,
                ext,
                byte_len,
            } => {
                if let Some(pos) = s
                    .gen_ui
                    .creation
                    .recoverable
                    .iter()
                    .position(|r| r.task_id == tid)
                {
                    let item = s.gen_ui.creation.recoverable.remove(pos);
                    let (params, shot) = item.recovered_draft();
                    s.gen_ui.creation.history.insert(
                        0,
                        HistoryEntry {
                            id: tid,
                            mode: item.mode,
                            prompt: item.prompt,
                            service_id: item.service_id,
                            model_id: item.model_id,
                            params,
                            planned_output: item
                                .workflow
                                .as_ref()
                                .and_then(shot_ui::planned_output),
                            shot,
                            temp_path: Some(temp_path),
                            poster_path,
                            playback,
                            extension: ext,
                            byte_len,
                            status: HistoryStatus::Succeeded,
                            error: None,
                            error_kind: None,
                            handed_off_node: None,
                        },
                    );
                    if s.gen_ui.creation.mode == item.mode {
                        s.gen_ui.creation.selected_history = Some(tid);
                    }
                }
                mutate_journal(|j| {
                    if let Some(e) = j.get_mut(tid) {
                        e.status = "completed".into();
                        e.message = "已只读恢复到临时目录".into();
                        e.updated_epoch_s = now;
                        true
                    } else {
                        false
                    }
                });
                s.session.jobs.note("已恢复独立生成结果到临时目录");
            }
            RecoverEvent::StillRunning => {
                let msg = "外部任务仍在生成，未重复提交，稍后可再次核对";
                if let Some(r) = s
                    .gen_ui
                    .creation
                    .recoverable
                    .iter_mut()
                    .find(|r| r.task_id == tid)
                {
                    r.message = msg.into();
                }
                mutate_journal(|j| {
                    if let Some(e) = j.get_mut(tid) {
                        e.status = "needs_reconciliation".into();
                        e.message = msg.into();
                        e.updated_epoch_s = now;
                        true
                    } else {
                        false
                    }
                });
                s.session.jobs.note(msg);
            }
            RecoverEvent::Error { terminal, message } => {
                let clean = sanitize_text(&message);
                if terminal {
                    s.gen_ui.creation.recoverable.retain(|r| r.task_id != tid);
                } else if let Some(r) = s
                    .gen_ui
                    .creation
                    .recoverable
                    .iter_mut()
                    .find(|r| r.task_id == tid)
                {
                    r.message = clean.clone();
                }
                mutate_journal(|j| {
                    if let Some(e) = j.get_mut(tid) {
                        if terminal {
                            e.status = "failed".into();
                        }
                        e.message = clean.clone();
                        e.updated_epoch_s = now;
                        true
                    } else {
                        false
                    }
                });
                s.session.jobs.note(clean);
            }
        }
    }
    changed
}
