//! Background worker for standalone generation. Stores results only in the
//! controlled temporary cache outside any project folder; never auto-resends.
use super::super::CreateMode;
use super::{ActiveJob, HistoryEntry, HistoryStatus, StandaloneRecoverable, resolve_selection};
use crate::studio::{Studio, tasks::sanitize_text};
use paida_core::jobs::{JournalEntry, TaskJournal, TaskScope, task_journal_path};
use paida_generation::{
    AudioControl, ErrorKind, GenParams, Input, ReceiptStatus, ReceiptStore, RequestExtras,
    generate_with, idempotency_key_with_extras, receipts_path, recover_receipt,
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
    let mut journal = TaskJournal::load(&path);
    if f(&mut journal) {
        let _ = journal.save(&path);
    }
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
    Progress {
        stage: &'static str,
        percent: Option<u8>,
        external_id: Option<String>,
    },
    Done {
        temp_path: std::path::PathBuf,
        poster_path: Option<std::path::PathBuf>,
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

pub(super) fn start(s: &mut Studio, tx: &mut Tx) {
    if s.gen_ui.creation.active_job.is_some() {
        return;
    }
    let frozen = s.gen_ui.creation.frozen_review.take();
    let (profile, model, prompt, cap, params, frozen_seed) = if let Some(fr) = frozen {
        let Some(profile) = s
            .session
            .services
            .profiles()
            .iter()
            .find(|p| p.id == fr.service_id && p.enabled)
            .cloned()
        else {
            s.gen_ui.creation.confirm_open = false;
            s.gen_ui.creation.error = Some("所选服务已变更或停用，请重新确认".into());
            return;
        };
        let Ok(model) = profile.select_model(fr.capability, Some(&fr.model_id)) else {
            s.gen_ui.creation.confirm_open = false;
            s.gen_ui.creation.error = Some("所选模型已变更或不可用，请重新确认".into());
            return;
        };
        (profile, model, fr.prompt, fr.capability, fr.params, fr.seed)
    } else {
        let Some((profile, model)) = resolve_selection(s) else {
            s.gen_ui.creation.confirm_open = false;
            s.gen_ui.creation.error = Some("没有可用的生成服务".into());
            return;
        };
        let cs = &s.gen_ui.creation;
        (
            profile.clone(),
            model,
            cs.prompt.text.trim().to_owned(),
            cs.params.capability,
            cs.params.clone(),
            None,
        )
    };
    let cs = &mut s.gen_ui.creation;
    let mode = cs.mode;
    let images: Vec<Vec<u8>> = cs.refs.iter().map(|r| r.bytes.clone()).collect();
    let last_frame = cs.last_frame.as_ref().map(|r| r.bytes.clone());
    let generate_audio = if cap.video() && model.audio_control == AudioControl::Toggle {
        params.generate_audio
    } else {
        None
    };
    let model_id = model.id.clone();
    let journal_id = paida_core::project::uid();
    // Match canvas submissions. Bind the seed once at confirmation and reuse it
    // across the request, idempotency key, and recovery journal.
    let seed = frozen_seed.or_else(|| {
        (profile.driver != paida_generation::Driver::Openai)
            .then_some((journal_id % 2_147_483_647) as u32)
    });
    let effective_seconds = if cap.video() {
        params.seconds.or(profile.seconds)
    } else {
        None
    };
    let idem = idempotency_key_with_extras(
        &profile.id,
        &model_id,
        cap,
        &prompt,
        params.dimensions.or(profile.size),
        effective_seconds,
        seed,
        &images,
        params.aspect_ratio.as_deref(),
        params.resolution.as_deref(),
        generate_audio,
    );
    let model_override = super::super::submit::explicit_model_id(&profile, &model_id);
    let extras = RequestExtras {
        model_override,
        aspect_ratio: params.aspect_ratio.clone(),
        resolution: params.resolution.clone(),
        generate_audio,
        last_frame,
        idempotency_key: Some(idem),
    };
    let id = cs.next_id;
    cs.next_id += 1;
    cs.confirm_open = false;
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
    let input = Input {
        capability: cap,
        prompt: prompt.clone(),
        dimensions: params.dimensions,
        seconds: params.seconds,
        seed,
        images,
        mask: None,
    };
    let service_id = profile.id.clone();
    let temp_dir = cs.temp_dir.clone();
    std::thread::spawn(move || {
        let obs = |p: paida_generation::Progress| {
            let _ = send.send(JobEvent::Progress {
                stage: p.stage,
                percent: p.percent,
                external_id: p.external_id,
            });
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
                        let poster_path = if is_video {
                            let rel = std::path::PathBuf::from(format!("gen-{id}.{ext}"));
                            crate::media::inspect_video(&temp_dir, rel, id)
                                .ok()
                                .map(|clip| temp_dir.join(clip.poster()))
                                .filter(|p| p.is_file())
                        } else {
                            None
                        };
                        JobEvent::Done {
                            temp_path,
                            poster_path,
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
    let mut journal = TaskJournal::load(&path);
    let now = now_epoch_s();
    let mut dirty = false;
    let mut recovered = Vec::new();
    let ids: Vec<u64> = journal
        .standalone()
        .into_iter()
        .map(|e| e.task_id)
        .collect();
    for id in ids {
        let Some(entry) = journal.get_mut(id) else {
            continue;
        };
        if entry.status == "running" {
            if entry.external_id.is_some() {
                entry.status = "interrupted".into();
                entry.message = "上次退出前独立生成未完成，可只读核对外部结果".into();
            } else {
                entry.status = "failed".into();
                entry.message = "上次退出前未取得外部任务号，请勿盲目重发".into();
            }
            entry.updated_epoch_s = now;
            dirty = true;
        }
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
    if dirty {
        let _ = journal.save(&path);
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
    let Ok(profile) = s
        .session
        .services
        .resolve(item.capability, Some(&entry.service_id))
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
        let ev = match recover_receipt(&profile, &receipt, &stop_worker) {
            Ok(Some(bytes)) => {
                let ext = detect_extension(&bytes, is_video);
                let byte_len = bytes.len();
                match store_temp(&temp_dir, task_id, ext, &bytes) {
                    Ok(temp_path) => {
                        let poster_path = if is_video {
                            let rel = PathBuf::from(format!("gen-{task_id}.{ext}"));
                            crate::media::inspect_video(&temp_dir, rel, task_id)
                                .ok()
                                .map(|clip| temp_dir.join(clip.poster()))
                                .filter(|p| p.is_file())
                        } else {
                            None
                        };
                        RecoverEvent::Ready {
                            temp_path,
                            poster_path,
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
    if let Ok(jpath) = task_journal_path() {
        let mut journal = TaskJournal::load(&jpath);
        if let Some(e) = journal
            .get(task_id)
            .filter(|e| e.scope == TaskScope::StandaloneCreation)
        {
            if let Some(ext) = e.external_id.clone() {
                svc_ext = Some((e.service_id.clone(), ext));
            }
            journal.remove(task_id);
            let _ = journal.save(&jpath);
        }
    }
    if let Some((svc, ext)) = svc_ext
        && let Ok(rpath) = receipts_path()
    {
        let mut rstore = ReceiptStore::load(&rpath);
        if rstore.get(&svc, &ext).is_some() {
            rstore.remove(&svc, &ext);
            let _ = rstore.save(&rpath);
        }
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
                Ok(JobEvent::Progress {
                    stage,
                    percent,
                    external_id,
                }) => {
                    job.stage = stage.to_owned();
                    job.percent = percent;
                    if let Some(ext) = external_id {
                        let newly = job.external_id.as_deref() != Some(ext.as_str());
                        job.external_id = Some(ext.clone());
                        if newly {
                            ext_to_persist = Some((job.journal_id, job.service_id.clone(), ext));
                        }
                    }
                    changed = true;
                }
                Ok(JobEvent::Done {
                    temp_path,
                    poster_path,
                    ext,
                    byte_len,
                }) => {
                    finished = Some(Ok((temp_path, poster_path, ext, byte_len)));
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
            Ok((temp_path, poster_path, ext, byte_len)) => {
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
                    temp_path: Some(temp_path),
                    poster_path,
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
                    temp_path: None,
                    poster_path: None,
                    extension: if job.mode == CreateMode::Video {
                        "mp4"
                    } else {
                        "png"
                    },
                    byte_len: 0,
                    status: if stopped {
                        HistoryStatus::Cancelled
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
                    let params = if item.mode == CreateMode::Video {
                        GenParams::video_default()
                    } else {
                        GenParams::image_default()
                    };
                    s.gen_ui.creation.history.insert(
                        0,
                        HistoryEntry {
                            id: tid,
                            mode: item.mode,
                            prompt: item.prompt,
                            service_id: item.service_id,
                            model_id: item.model_id,
                            params,
                            temp_path: Some(temp_path),
                            poster_path,
                            extension: ext,
                            byte_len,
                            status: HistoryStatus::Succeeded,
                            error: None,
                            error_kind: None,
                            handed_off_node: None,
                        },
                    );
                    s.gen_ui.creation.selected_history = Some(tid);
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
