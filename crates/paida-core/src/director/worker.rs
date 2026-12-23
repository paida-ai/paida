//! Background streaming worker running `director_step::Step` strictly on its
//! own thread and bridging `generation::chat::stream` via a scoped channel.
use super::{context::MAX_ASSISTANT_TEXT_BYTES, proposals::validate_call_against_refs};
use crate::{
    conversations::{Delivery, Proposal, Store, Thread},
    director_step::Step,
    generation::{
        Profile,
        chat::{self, ChatEvent, ChatProtocol, ChatReply, ChatRequest, FinishReason},
    },
    session::Wake,
};
use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

const RECV_POLL_INTERVAL: Duration = Duration::from_millis(25);
const MAX_REFUSAL_CAPTURE_BYTES: usize = 8 * 1024;

pub(crate) enum TurnEvent {
    Delta(String),
    Finished {
        thread: Thread,
        error: Option<String>,
        save_error: Option<String>,
    },
}

pub(crate) struct PendingTurn {
    pub thread_id: u64,
    pub assistant_msg_id: u64,
    pub stop: Arc<AtomicBool>,
    pub rx: Receiver<TurnEvent>,
    pub worker: Option<thread::JoinHandle<()>>,
}

pub(crate) struct TurnSpec {
    pub store: Store,
    pub thread: Thread,
    pub assistant_msg_id: u64,
    pub profile: Profile,
    pub protocol: ChatProtocol,
    pub request: ChatRequest,
    pub explicit_ref_ids: BTreeSet<u64>,
    pub tools_enabled: bool,
    pub wake: Option<Wake>,
}

struct TurnResult {
    text: String,
    state: Delivery,
    proposals: Vec<Proposal>,
    error: Option<String>,
}

pub(crate) fn spawn_turn(spec: TurnSpec) -> Result<PendingTurn, String> {
    let thread_id = spec.thread.id;
    let assistant_msg_id = spec.assistant_msg_id;
    let stop = Arc::new(AtomicBool::new(false));
    let worker_stop = Arc::clone(&stop);
    let (tx, rx) = mpsc::channel();
    let handle = thread::Builder::new()
        .name("paida-director".into())
        .spawn(move || run_worker(spec, worker_stop, tx))
        .map_err(|_| "无法启动导演对话线程".to_owned())?;

    Ok(PendingTurn {
        thread_id,
        assistant_msg_id,
        stop,
        rx,
        worker: Some(handle),
    })
}

fn run_worker(spec: TurnSpec, stop: Arc<AtomicBool>, tx: Sender<TurnEvent>) {
    let wake = spec.wake.clone();
    let result = execute_turn(&spec, &stop, &tx, wake.as_ref());
    let mut thread = spec.thread;
    let mut save_error = None;

    if let Some(msg) = thread
        .messages
        .iter_mut()
        .find(|m| m.id == spec.assistant_msg_id)
    {
        msg.text = result.text;
        msg.state = result.state;
        msg.proposals = result.proposals;
    }

    if let Err(err) = spec.store.save(&mut thread) {
        if is_content_rejection(&err) {
            if let Some(msg) = thread
                .messages
                .iter_mut()
                .find(|m| m.id == spec.assistant_msg_id)
            {
                msg.text = "[回复内容包含受限字段，未保存原文]".into();
                msg.state = Delivery::Failed;
                msg.proposals.clear();
            }
            if let Err(err2) = spec.store.save(&mut thread) {
                save_error = Some(err2);
            }
        } else {
            save_error = Some(err);
        }
    }

    if save_error.is_some()
        && let Some(msg) = thread
            .messages
            .iter_mut()
            .find(|m| m.id == spec.assistant_msg_id)
    {
        msg.proposals.clear();
    }

    let _ = tx.send(TurnEvent::Finished {
        thread,
        error: result.error,
        save_error,
    });
    if let Some(w) = wake {
        w();
    }
}

fn execute_turn(
    spec: &TurnSpec,
    stop: &Arc<AtomicBool>,
    tx: &Sender<TurnEvent>,
    wake: Option<&Wake>,
) -> TurnResult {
    let mut step = match Step::new() {
        Ok(s) => s,
        Err(_) => {
            return TurnResult {
                text: String::new(),
                state: Delivery::Failed,
                proposals: Vec::new(),
                error: Some("无法初始化导演执行引擎".into()),
            };
        }
    };

    if stop.load(Ordering::Acquire) {
        let _ = step.interrupt();
        return TurnResult {
            text: String::new(),
            state: Delivery::Stopped,
            proposals: Vec::new(),
            error: None,
        };
    }

    let deadline = Duration::from_secs(spec.profile.timeout_seconds.clamp(1, 3600));
    let started = Instant::now();
    let internal_stop = Arc::new(AtomicBool::new(false));
    let stream_stop = Arc::clone(&internal_stop);

    let mut streamed_text = String::new();
    let mut refusal_text = String::new();
    let mut step_error: Option<String> = None;
    let mut step_interrupted = false;
    let mut accepted_calls = 0usize;
    let mut seen_call_ids = BTreeSet::new();

    let (ev_tx, ev_rx) = mpsc::channel::<ChatEvent>();
    let stream_result: Result<ChatReply, String> = thread::scope(|scope| {
        let profile = &spec.profile;
        let protocol = spec.protocol;
        let request = &spec.request;
        let transport_stop = Arc::clone(&stream_stop);
        let handle = scope.spawn(move || {
            let on = |ev: ChatEvent| {
                let _ = ev_tx.send(ev);
            };
            chat::stream(profile, protocol, request, &transport_stop, &on)
        });

        loop {
            if stop.load(Ordering::Acquire) {
                stream_stop.store(true, Ordering::Release);
                if !step_interrupted {
                    let _ = step.interrupt();
                    step_interrupted = true;
                }
                break;
            }
            if started.elapsed() >= deadline {
                stream_stop.store(true, Ordering::Release);
                step_error = Some("连接或响应超时，不会自动重复提交".into());
                if !step_interrupted {
                    let _ = step.interrupt();
                    step_interrupted = true;
                }
                break;
            }

            let ev = match ev_rx.recv_timeout(RECV_POLL_INTERVAL) {
                Ok(ev) => ev,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            };

            match ev {
                ChatEvent::TextDelta { text } => {
                    if text.is_empty() {
                        continue;
                    }
                    if streamed_text.len().saturating_add(text.len()) > MAX_ASSISTANT_TEXT_BYTES {
                        step_error = Some("回复文本超过 64 KiB 上限，已停止接收".into());
                        stream_stop.store(true, Ordering::Release);
                        let _ = step.interrupt();
                        step_interrupted = true;
                        break;
                    }
                    if step.push_text(&text).is_err() {
                        step_error = Some("导演执行引擎拒绝了异常文本片段".into());
                        stream_stop.store(true, Ordering::Release);
                        let _ = step.interrupt();
                        step_interrupted = true;
                        break;
                    }
                    streamed_text.push_str(&text);
                    let _ = tx.send(TurnEvent::Delta(text));
                    if let Some(w) = wake {
                        w();
                    }
                }
                ChatEvent::RefusalDelta { text } => {
                    if refusal_text.len() < MAX_REFUSAL_CAPTURE_BYTES {
                        let remain = MAX_REFUSAL_CAPTURE_BYTES - refusal_text.len();
                        let end = floor_char_boundary(&text, remain);
                        refusal_text.push_str(&text[..end]);
                    }
                }
                ChatEvent::ToolCall { call } => {
                    if !spec.tools_enabled {
                        step_error = Some("模型在未启用工具时返回了工具调用，已拦截".into());
                        stream_stop.store(true, Ordering::Release);
                        let _ = step.interrupt();
                        step_interrupted = true;
                        break;
                    }
                    if !seen_call_ids.insert(call.id.clone()) {
                        step_error = Some("模型返回了重复的工具调用编号，已拒绝".into());
                        stream_stop.store(true, Ordering::Release);
                        let _ = step.interrupt();
                        step_interrupted = true;
                        break;
                    }
                    if let Err(err) = validate_call_against_refs(
                        &call.id,
                        &call.name,
                        &call.arguments,
                        &spec.explicit_ref_ids,
                    ) {
                        step_error = Some(err);
                        stream_stop.store(true, Ordering::Release);
                        let _ = step.interrupt();
                        step_interrupted = true;
                        break;
                    }
                    if step.call(&call.id, &call.name, &call.arguments).is_err() {
                        step_error = Some("模型生成的工具提案未通过安全校验".into());
                        stream_stop.store(true, Ordering::Release);
                        let _ = step.interrupt();
                        step_interrupted = true;
                        break;
                    }
                    accepted_calls += 1;
                }
                ChatEvent::Usage { .. } | ChatEvent::Done { .. } => {}
            }
        }

        // Wait for the scoped transport thread to exit after cancellation or EOF.
        handle
            .join()
            .unwrap_or_else(|_| Err("服务请求线程意外中止".into()))
    });

    if stop.load(Ordering::Acquire) {
        if !step_interrupted {
            let _ = step.interrupt();
        }
        return TurnResult {
            text: streamed_text,
            state: Delivery::Stopped,
            proposals: Vec::new(),
            error: None,
        };
    }

    if let Some(err) = step_error {
        if !step_interrupted {
            let _ = step.interrupt();
        }
        return TurnResult {
            text: streamed_text,
            state: Delivery::Failed,
            proposals: Vec::new(),
            error: Some(err),
        };
    }

    let reply = match stream_result {
        Ok(r) => r,
        Err(err) => {
            if !step_interrupted {
                let _ = step.interrupt();
            }
            return TurnResult {
                text: streamed_text,
                state: Delivery::Failed,
                proposals: Vec::new(),
                error: Some(err),
            };
        }
    };

    finalize_reply(
        step,
        reply,
        streamed_text,
        refusal_text,
        spec.tools_enabled,
        &spec.explicit_ref_ids,
        accepted_calls,
    )
}

fn finalize_reply(
    mut step: Step,
    reply: ChatReply,
    streamed_text: String,
    refusal_text: String,
    tools_enabled: bool,
    explicit_ref_ids: &BTreeSet<u64>,
    accepted_calls: usize,
) -> TurnResult {
    match reply.finish_reason {
        FinishReason::Stop => match step.finish("stop") {
            Ok(outcome) => {
                let text = if outcome.text.is_empty() && !refusal_text.is_empty() {
                    refusal_text
                } else {
                    outcome.text
                };
                TurnResult {
                    text,
                    state: Delivery::Complete,
                    proposals: Vec::new(),
                    error: None,
                }
            }
            Err(_) => TurnResult {
                text: streamed_text,
                state: Delivery::Failed,
                proposals: Vec::new(),
                error: Some("导演执行引擎收尾失败".into()),
            },
        },
        FinishReason::ToolCalls => {
            if !tools_enabled {
                let _ = step.interrupt();
                return TurnResult {
                    text: streamed_text,
                    state: Delivery::Failed,
                    proposals: Vec::new(),
                    error: Some("模型在未启用工具时返回了工具调用，已拦截".into()),
                };
            }
            if reply.dropped_tool_calls > 0 || accepted_calls == 0 {
                let _ = step.interrupt();
                return TurnResult {
                    text: streamed_text,
                    state: Delivery::Failed,
                    proposals: Vec::new(),
                    error: Some("模型返回了不完整或无效的工具提案，已拒绝".into()),
                };
            }
            match step.finish("tool_calls") {
                Ok(outcome) => {
                    let mut seen = BTreeSet::new();
                    let mut proposals = Vec::with_capacity(outcome.calls.len());
                    for call in outcome.calls {
                        if !seen.insert(call.id.clone()) {
                            return TurnResult {
                                text: outcome.text,
                                state: Delivery::Failed,
                                proposals: Vec::new(),
                                error: Some("工具提案存在重复调用编号，已拒绝".into()),
                            };
                        }
                        if let Err(err) = validate_call_against_refs(
                            &call.id,
                            &call.name,
                            &call.arguments,
                            explicit_ref_ids,
                        ) {
                            return TurnResult {
                                text: outcome.text,
                                state: Delivery::Failed,
                                proposals: Vec::new(),
                                error: Some(err),
                            };
                        }
                        proposals.push(Proposal {
                            call_id: call.id,
                            name: call.name,
                            arguments: call.arguments,
                            status: "pending".into(),
                        });
                    }
                    TurnResult {
                        text: outcome.text,
                        state: Delivery::Complete,
                        proposals,
                        error: None,
                    }
                }
                Err(_) => TurnResult {
                    text: streamed_text,
                    state: Delivery::Failed,
                    proposals: Vec::new(),
                    error: Some("工具提案未通过执行引擎校验".into()),
                },
            }
        }
        FinishReason::Length => {
            let text = step.finish("length").map_or(streamed_text, |o| o.text);
            TurnResult {
                text,
                state: Delivery::Interrupted,
                proposals: Vec::new(),
                error: Some("回复达到输出长度上限，已截断".into()),
            }
        }
        FinishReason::ContentFilter => {
            let _ = step.finish("error");
            let text = if streamed_text.is_empty() {
                refusal_text
            } else {
                streamed_text
            };
            TurnResult {
                text,
                state: Delivery::Failed,
                proposals: Vec::new(),
                error: Some("模型内容过滤中断了本次回复".into()),
            }
        }
        FinishReason::PauseTurn => {
            let text = step.finish("stop").map_or(streamed_text, |o| o.text);
            TurnResult {
                text,
                state: Delivery::Interrupted,
                proposals: Vec::new(),
                error: Some("模型暂停了本轮回复".into()),
            }
        }
    }
}

fn is_content_rejection(err: &str) -> bool {
    err.contains("受限")
        || err.contains("密钥")
        || err.contains("data URL")
        || err.contains("二进制")
        || err.contains("控制字符")
        || err.contains("超出长度限制")
        || err.contains("总大小超出限制")
}

fn floor_char_boundary(s: &str, max_bytes: usize) -> usize {
    if max_bytes >= s.len() {
        return s.len();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    end
}
