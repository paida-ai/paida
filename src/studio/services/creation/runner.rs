//! Background worker for standalone generation. Stores results only in the
//! controlled temporary cache outside any project folder; never auto-resends.
use super::{ActiveJob, HistoryEntry, HistoryStatus, resolve_selection};
use crate::studio::Studio;
use paida_generation::{AudioControl, ErrorKind, Input, RequestExtras, generate_with, idempotency_key};
use rune::Tx;
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, TryRecvError},
    },
    time::Duration,
};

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
    let Some((profile, model)) = resolve_selection(s) else {
        s.gen_ui.creation.confirm_open = false;
        s.gen_ui.creation.error = Some("没有可用的生成服务".into());
        return;
    };
    let profile = profile.clone();
    let cs = &mut s.gen_ui.creation;
    let prompt = cs.prompt.text.trim().to_owned();
    let cap = cs.params.capability;
    let params = cs.params.clone();
    let mode = cs.mode;
    let images: Vec<Vec<u8>> = cs.refs.iter().map(|r| r.bytes.clone()).collect();
    let last_frame = cs.last_frame.as_ref().map(|r| r.bytes.clone());
    let generate_audio = if model.audio_control == AudioControl::Toggle {
        params.generate_audio
    } else {
        None
    };
    let model_id = model.id.clone();
    let idem = idempotency_key(
        &profile.id,
        &model_id,
        cap,
        &prompt,
        params.dimensions.or(profile.size),
        params.seconds.or(profile.seconds),
        None,
        &images,
    );
    let extras = RequestExtras {
        model_override: (!profile.models.is_empty()).then(|| model_id.clone()),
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

    let stop = Arc::new(AtomicBool::new(false));
    let stop_worker = stop.clone();
    let (send, rx) = mpsc::channel();
    let wake = s.waker.clone();
    let input = Input {
        capability: cap,
        prompt: prompt.clone(),
        dimensions: params.dimensions,
        seconds: params.seconds,
        seed: None,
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
    if s.gen_ui.creation.active_job.is_some() {
        tx.wake_after(Duration::from_millis(100));
    }
    changed
}

pub(super) fn poll_now(s: &mut Studio) -> bool {
    let mut changed = false;
    let mut finished = None;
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
                    if external_id.is_some() {
                        job.external_id = external_id;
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
    if let Some(outcome) = finished {
        let job = s.gen_ui.creation.active_job.take().unwrap();
        let stopped = job.stop.load(Ordering::Acquire);
        let entry = match outcome {
            Ok((temp_path, poster_path, ext, byte_len)) => {
                s.gen_ui.creation.status = "生成完成，已暂存临时目录（未写入项目）".into();
                s.gen_ui.creation.error = None;
                s.gen_ui.creation.error_kind = None;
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
                s.gen_ui.creation.error = Some(message.clone());
                s.gen_ui.creation.error_kind = Some(kind);
                s.gen_ui.creation.status = if stopped {
                    "已停止等待，不会自动重发".into()
                } else if kind == ErrorKind::Rejected {
                    "请求被拒绝，可修正参数后重试".into()
                } else {
                    "提交状态不明，请先在服务商后台核对，切勿重复发送".into()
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
                    extension: if job.mode == super::super::CreateMode::Video {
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
                    error: Some(message),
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
    changed
}
