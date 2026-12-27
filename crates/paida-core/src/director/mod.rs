//! Headless Director service orchestration shared by desktop UI and MCP.
//! Streams responses on a dedicated worker thread using `director_step::Step`,
//! persists device-only conversation records via `conversations::Store`, and
//! gates all canvas edits behind explicit human decisions.
pub(crate) mod budget;
pub(crate) mod context;
mod generation;
mod placement;
mod proposals;
mod worker;

pub use generation::{
    GenerationChoice, GenerationParameters, GenerationPreview, GenerationReview, GenerationSource,
    GenerationSubmission,
};
pub use proposals::{
    DraftPreview, ProposalPreview, StagePreview, TargetPreview, preview_on_canvas, preview_proposal,
};

use crate::{
    Session,
    conversations::{self, Delivery, Message, Role, Store, Summary, Thread},
    generation::{Capability, ModelModality},
    session::Result,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::sync::mpsc::TryRecvError;

/// Explicit request payload to send one turn to the specialist Director model.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SendTurn {
    pub thread_id: Option<u64>,
    pub service: Option<String>,
    pub model: Option<String>,
    pub prompt: String,
    pub references: Vec<u64>,
    pub include_images: bool,
    pub tools: bool,
    /// A declared level, never caller-supplied request parameters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_level: Option<String>,
    /// Optional for authorized callers. False cancels this turn.
    #[serde(default = "crate::render::submit_by_default")]
    pub confirm: bool,
}

#[derive(Default)]
pub(crate) struct Director {
    pub(crate) current: Option<Thread>,
    pub(crate) error: Option<String>,
    pending: Option<worker::PendingTurn>,
    generation_reviews: generation::Reviews,
}

impl Drop for Director {
    fn drop(&mut self) {
        if let Some(mut pending) = self.pending.take() {
            pending.stop.store(true, Ordering::Release);
            drop(pending.rx);
            if let Some(handle) = pending.worker.take() {
                let _ = handle.join();
            }
        }
    }
}

impl Session {
    /// Start a requested turn after checking capabilities, snapshotting
    /// references and persisting the pending message.
    pub fn director_send(&mut self, args: SendTurn) -> Result<u64> {
        self.ensure_project_open()?;
        if self.director_busy() {
            return Err("当前已有正在进行的导演对话，请等待完成或先停止".into());
        }
        if !args.confirm {
            return Err("未发送导演对话，调用方设置了 confirm=false".into());
        }
        context::validate_prompt(&args.prompt)?;

        let store = Store::for_project(&self.root)?;
        let mut thread = match args.thread_id {
            Some(id) => self.load_thread_cached_or_db(&store, id)?,
            None => Thread::new(
                context::derive_thread_title(&args.prompt),
                String::new(),
                String::new(),
            ),
        };

        let svc_override = non_empty(args.service.as_deref());
        let model_override = non_empty(args.model.as_deref());
        let effective_svc = svc_override.or_else(|| non_empty(Some(&thread.service)));
        let keep_thread_model = svc_override.is_none()
            || (!thread.service.is_empty() && svc_override == Some(thread.service.as_str()));
        let effective_model = model_override.or_else(|| {
            keep_thread_model
                .then(|| non_empty(Some(&thread.model)))
                .flatten()
        });

        let (profile_ref, model_entry) =
            self.services
                .resolve_model(Capability::Chat, effective_svc, effective_model)?;
        if model_entry.modality != ModelModality::Text {
            return Err("所选模型不是文本对话模型".into());
        }
        let text_meta = model_entry
            .text_model
            .clone()
            .ok_or("所选模型缺少文本对话协议配置")?;
        if model_entry.id.trim().is_empty() {
            return Err("所选文本模型标识无效".into());
        }
        if args.tools && !text_meta.supports_tools {
            return Err("当前模型未声明工具调用能力（supports_tools）".into());
        }
        if args.include_images && !text_meta.supports_vision {
            return Err("当前模型未声明视觉理解能力（supports_vision）".into());
        }

        let reasoning = if args.reasoning_level.is_some() {
            text_meta
                .effective_advanced(model_entry.source, &profile_ref.base_url, &model_entry.id)
                .resolve(text_meta.protocol, args.reasoning_level.as_deref())?
        } else {
            None
        };
        let prepared_refs = context::prepare_references(
            &self.board,
            &self.root,
            &args.references,
            args.include_images,
        )?;
        let profile = profile_ref.clone();

        thread.service = profile.id.clone();
        thread.model = model_entry.id.clone();

        let mut user_msg = Message::new(Role::User, args.prompt.clone());
        user_msg.refs = prepared_refs.refs.clone();
        user_msg.state = Delivery::Complete;

        let mut assistant_msg = Message::new(Role::Assistant, String::new());
        let origin = self.board.active_canvas_id();
        assistant_msg.canvas_id = (origin != 0).then_some(origin);
        assistant_msg.state = Delivery::Streaming;
        let assistant_msg_id = assistant_msg.id;

        thread.messages.push(user_msg);
        thread.messages.push(assistant_msg);

        let mut request = context::build_chat_request(
            &model_entry.id,
            text_meta.max_output_tokens,
            text_meta.protocol,
            &thread,
            &args.prompt,
            &prepared_refs,
            args.tools,
        )?;

        request.reasoning = reasoning;
        budget::fit(&mut request, text_meta.context_window)?;

        // Persist user turn and streaming assistant placeholder BEFORE transport.
        store.save(&mut thread)?;

        let thread_id = thread.id;
        let worker_spec = worker::TurnSpec {
            store: store.clone(),
            thread: thread.clone(),
            assistant_msg_id,
            profile,
            protocol: text_meta.protocol,
            request,
            explicit_ref_ids: prepared_refs.ref_ids,
            tools_enabled: args.tools,
            wake: self.wake.clone(),
        };
        let pending = match worker::spawn_turn(worker_spec) {
            Ok(p) => p,
            Err(err) => {
                if let Some(msg) = thread
                    .messages
                    .iter_mut()
                    .find(|m| m.id == assistant_msg_id)
                {
                    msg.state = Delivery::Failed;
                    msg.proposals.clear();
                }
                let _ = store.save(&mut thread);
                return Err(err);
            }
        };

        self.director.current = Some(thread);
        self.director.error = None;
        self.director.generation_reviews.clear();
        self.director.pending = Some(pending);
        Ok(thread_id)
    }

    /// Cached in-memory thread currently focused in the session. Never hits DB.
    pub fn director_current(&self) -> Option<&conversations::Thread> {
        self.director.current.as_ref()
    }

    /// Whether a Director streaming turn is currently active on this session.
    pub fn director_busy(&self) -> bool {
        self.director.pending.is_some()
    }

    /// Most recent Director error, if any. Never includes credentials or paths.
    pub fn director_error(&self) -> Option<&str> {
        self.director.error.as_deref()
    }

    /// Poll incremental stream deltas and worker completion without blocking.
    /// Returns `true` when cached thread or error state changed.
    pub fn director_tick(&mut self) -> bool {
        let Some(pending) = self.director.pending.as_mut() else {
            return false;
        };

        let mut changed = false;
        let mut finished = None;
        let mut disconnected = false;

        loop {
            match pending.rx.try_recv() {
                Ok(worker::TurnEvent::Delta(chunk)) => {
                    if let Some(current) = self.director.current.as_mut()
                        && current.id == pending.thread_id
                        && let Some(msg) = current
                            .messages
                            .iter_mut()
                            .find(|m| m.id == pending.assistant_msg_id)
                        && msg.text.len().saturating_add(chunk.len())
                            <= context::MAX_ASSISTANT_TEXT_BYTES
                    {
                        msg.text.push_str(&chunk);
                    }
                    changed = true;
                }
                Ok(worker::TurnEvent::Finished {
                    thread,
                    error,
                    save_error,
                }) => {
                    finished = Some((thread, error, save_error));
                    changed = true;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    disconnected = true;
                    changed = true;
                    break;
                }
            }
        }

        if let Some((thread, error, save_error)) = finished {
            if let Some(mut done) = self.director.pending.take()
                && let Some(handle) = done.worker.take()
            {
                let _ = handle.join();
            }
            if self
                .director
                .current
                .as_ref()
                .is_some_and(|c| c.id == thread.id)
            {
                self.director.current = Some(thread);
            }
            self.director.error = save_error.or(error);
        } else if disconnected {
            if let Some(mut done) = self.director.pending.take() {
                if let Some(handle) = done.worker.take() {
                    let _ = handle.join();
                }
                if let Some(current) = self.director.current.as_mut()
                    && current.id == done.thread_id
                    && let Some(msg) = current
                        .messages
                        .iter_mut()
                        .find(|m| m.id == done.assistant_msg_id)
                {
                    msg.state = Delivery::Failed;
                    msg.proposals.clear();
                }
            }
            self.director.error = Some("导演对话工作线程意外中止".into());
        }

        changed
    }

    /// List device-persisted conversation summaries for the current project.
    pub fn director_history(&self) -> Result<Vec<Summary>> {
        self.ensure_project_open()?;
        Store::for_project(&self.root)?.list()
    }

    /// Fetch a thread from the in-memory cache or device store without changing
    /// the currently focused selection.
    pub fn director_thread(&self, id: u64) -> Result<Thread> {
        if id == 0 {
            return Err("对话编号无效".into());
        }
        if let Some(current) = &self.director.current
            && current.id == id
        {
            return Ok(current.clone());
        }
        self.ensure_project_open()?;
        Store::for_project(&self.root)?
            .get(id)?
            .ok_or_else(|| format!("找不到对话 {id}"))
    }

    /// Focus an existing persisted conversation for the current project.
    /// Rejects while a turn is still streaming. Never replays tools or network calls.
    pub fn director_open(&mut self, id: u64) -> Result<()> {
        self.ensure_project_open()?;
        if self.director_busy() {
            return Err("当前对话仍在回复中，请先停止后再切换对话".into());
        }
        if id == 0 {
            return Err("对话编号无效".into());
        }
        let thread = Store::for_project(&self.root)?
            .get(id)?
            .ok_or_else(|| format!("找不到对话 {id}"))?;
        self.director.current = Some(thread);
        self.director.generation_reviews.clear();
        self.director.error = None;
        Ok(())
    }

    /// Clear the current conversation selection without creating or deleting data.
    pub fn director_new(&mut self) -> Result<()> {
        if self.director_busy() {
            return Err("当前对话仍在回复中，请先停止后再新建对话".into());
        }
        self.director.current = None;
        self.director.generation_reviews.clear();
        self.director.error = None;
        Ok(())
    }

    /// Signal immediate cooperative cancellation for an active turn without
    /// blocking the UI thread.
    pub fn director_stop(&mut self, id: u64) -> Result<()> {
        if let Some(pending) = &self.director.pending {
            if pending.thread_id != id {
                return Err("当前正在回复的不是指定对话".into());
            }
            pending.stop.store(true, Ordering::Release);
            return Ok(());
        }
        if id == 0 {
            return Err("对话编号无效".into());
        }
        if self.director.current.as_ref().is_some_and(|t| t.id == id) {
            return Ok(());
        }
        self.ensure_project_open()?;
        if Store::for_project(&self.root)?.get(id)?.is_some() {
            Ok(())
        } else {
            Err(format!("找不到对话 {id}"))
        }
    }

    /// Explicitly approve or reject a single pending proposal using CAS version
    /// guarding. Claims approval in SQLite BEFORE mutating the canvas so a
    /// persistence failure can never duplicate applied operations.
    pub fn director_decide(
        &mut self,
        id: u64,
        message_id: u64,
        call_id: &str,
        approve: bool,
    ) -> Result<Vec<u64>> {
        self.ensure_project_open()?;
        if self.director_busy() {
            return Err("当前对话仍在回复中，请先停止后再处理提案".into());
        }
        let store = Store::for_project(&self.root)?;
        let thread = self.load_thread_cached_or_db(&store, id)?;
        let ctx = proposals::find_proposal_context(&thread, message_id, call_id)?;

        if ctx.proposal.status != "pending" {
            return Err("该提案已处理或已失效，不能重复执行".into());
        }

        if !approve {
            let mut updated = thread;
            updated.messages[ctx.assistant_idx].proposals[ctx.prop_idx].status = "rejected".into();
            updated.messages.push(Message::new(
                Role::Tool,
                proposals::tool_outcome_text(
                    call_id,
                    &ctx.proposal.name,
                    "rejected",
                    &[],
                    "用户已拒绝此提案，未修改画布",
                ),
            ));
            store.save(&mut updated)?;
            self.sync_current_if_matching(updated);
            self.director.error = None;
            return Ok(Vec::new());
        }

        if ctx.proposal.name == generation::TOOL {
            return Err("生成提案请通过专用的预检和提交操作发起".into());
        }

        let preview = proposals::preview_on_canvas(
            &self.board,
            &self.root,
            &ctx.user_refs,
            &ctx.proposal,
            thread.messages[ctx.assistant_idx]
                .canvas_id
                .unwrap_or_default(),
        );
        if !preview.valid {
            return Err(preview
                .issue
                .unwrap_or_else(|| "提案校验失败，未执行".into()));
        }

        let ref_ids = ctx.user_refs.iter().map(|r| r.node_id).collect();
        let parsed = proposals::validate_call_against_refs(
            &ctx.proposal.call_id,
            &ctx.proposal.name,
            &ctx.proposal.arguments,
            &ref_ids,
        )?;

        // Phase 1: Durably claim the proposal as `approved` BEFORE touching the canvas.
        let mut claimed = thread;
        claimed.messages[ctx.assistant_idx].proposals[ctx.prop_idx].status = "approved".into();
        store.save(&mut claimed)?;
        self.sync_current_if_matching(claimed.clone());

        // Phase 2: Execute as a single undoable transaction using original explicit refs.
        let affected = match proposals::execute_proposal(self, parsed, &ctx.user_refs) {
            Ok(ids) => ids,
            Err(exec_err) => {
                let mut failed = claimed;
                failed.messages[ctx.assistant_idx].proposals[ctx.prop_idx].status = "failed".into();
                failed.messages.push(Message::new(
                    Role::Tool,
                    proposals::tool_outcome_text(
                        call_id,
                        &ctx.proposal.name,
                        "failed",
                        &[],
                        "画布变更执行失败，已全部回滚",
                    ),
                ));
                if store.save(&mut failed).is_ok() {
                    self.sync_current_if_matching(failed);
                }
                self.director.error = Some(exec_err.clone());
                return Err(exec_err);
            }
        };

        // Phase 3: Persist `executed` outcome and tool message. Even if this write fails,
        // Phase 1 already locked the proposal in SQLite as `approved`, preventing replay.
        let mut finalized = claimed;
        finalized.messages[ctx.assistant_idx].proposals[ctx.prop_idx].status = "executed".into();
        finalized.messages.push(Message::new(
            Role::Tool,
            proposals::tool_outcome_text(
                call_id,
                &ctx.proposal.name,
                "executed",
                &affected,
                "已按用户确认应用画布变更",
            ),
        ));
        if let Err(err) = store.save(&mut finalized) {
            let msg =
                format!("画布变更已应用，但记录执行结果失败；提案已锁定，不会重复执行（{err}）");
            self.director.error = Some(msg.clone());
            return Err(msg);
        }

        self.sync_current_if_matching(finalized);
        self.director.error = None;
        Ok(affected)
    }

    fn ensure_project_open(&self) -> Result<()> {
        if self.storage.project.is_none() {
            return Err("请先打开项目".into());
        }
        Ok(())
    }

    fn load_thread_cached_or_db(&self, store: &Store, id: u64) -> Result<Thread> {
        if id == 0 {
            return Err("对话编号无效".into());
        }
        if let Some(current) = &self.director.current
            && current.id == id
        {
            return Ok(current.clone());
        }
        store.get(id)?.ok_or_else(|| format!("找不到对话 {id}"))
    }

    fn sync_current_if_matching(&mut self, updated: Thread) {
        if self
            .director
            .current
            .as_ref()
            .is_some_and(|c| c.id == updated.id)
        {
            self.director.current = Some(updated);
        }
    }
}

fn non_empty(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|s| !s.is_empty())
}
