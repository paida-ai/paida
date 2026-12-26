//! Generation proposals open a separate review. Chat decisions alone never enqueue work.
use super::{
    Studio,
    chat::{self, DIRECTOR_EXTRAS, DIRECTOR_RT},
    outcome::{project_scope_matches, resolve_proposal_outcome},
    timeline::{preceding_user_refs, refresh_preview_cache},
};
use crate::{
    canvas::{Id, Kind},
    studio::services::{generation_destination, generation_sources},
};
use paida_core::{
    conversations::{Proposal, Reference},
    director::GenerationPreview,
    jobs::Receipt,
};
use paida_feature_timeline_extras::{ProposalKey, ToolOutcomeStatus, TrustedToolOutcome};
use session_view::GenerationCardVm;

impl Studio {
    pub(super) fn track_director_generation(
        &mut self,
        thread_id: u64,
        message_id: u64,
        call_id: &str,
    ) {
        let Some(thread) = self
            .session
            .director_current()
            .filter(|t| t.id == thread_id)
        else {
            return;
        };
        let Some(index) = thread.messages.iter().position(|m| m.id == message_id) else {
            return;
        };
        let Some(proposal) = thread.messages[index]
            .proposals
            .iter()
            .find(|p| p.call_id == call_id)
        else {
            return;
        };
        let Some((trusted, _)) = resolve_proposal_outcome(
            project_scope_matches(self),
            thread.id,
            thread,
            index,
            proposal,
        ) else {
            return;
        };
        let Some(node) = task_receipt(self, proposal, &trusted).and_then(|r| r.node_id) else {
            return;
        };
        self.bridge.menu = false;
        self.tasks_menu = true;
        self.tasks_filter_node = Some(node);
    }

    pub(in crate::studio) fn stage_draft_guidance(&self) -> &'static str {
        if !chat::has_chat_models(self) {
            return "尚未配置文本模型。仅加入本地草稿，使用助手前请先配置支持修改建议的文本模型。";
        }
        let composer = self.shell.work.slots.get(&chat::DIRECTOR_COMPOSER);
        if composer
            .and_then(|c| c.active_model())
            .is_some_and(|m| !m.supports_tools)
        {
            "当前文本模型不支持修改建议。加入草稿后，请切换到支持该能力的文本模型。"
        } else if composer.is_some_and(|c| c.tools_enabled()) {
            "只加入导演助手草稿。发送前可在「对话偏好」中检查是否附带图片。"
        } else {
            "仅加入草稿，不会发送。请在「对话偏好」开启「修改建议」，需要时勾选「附带图片」。"
        }
    }

    pub(in crate::studio) fn add_stage_generation_to_draft(
        &mut self,
        selected: &[Id],
        instruction: &str,
        tx: &mut rune::Tx,
    ) {
        self.show_director(None);
        let work = &mut self.shell.work;
        let mut refs = selected.to_vec();
        refs.extend(
            work.refs
                .iter()
                .copied()
                .filter(|old| !selected.contains(old)),
        );
        work.refs = refs;
        let prior = &work.message.text;
        let body = if prior.trim().is_empty() {
            instruction.to_string()
        } else if prior.ends_with(instruction) {
            prior.clone()
        } else {
            format!("{prior}\n{instruction}")
        };
        work.message = rune::TextEdit::new(body).with_return_inserts_newline(true);
        work.message.set_caret(work.message.text.len());
        work.slots
            .get_or_default(&chat::DIRECTOR_COMPOSER)
            .clear_consent();
        chat::sync_director_state(self);
        tx.focus("director-input", false);
        tx.instant();
    }

    pub(super) fn open_generation_if_proposed(&mut self, key: &ProposalKey) -> bool {
        let Some(thread) = self
            .session
            .director_current()
            .filter(|t| t.id == key.thread_id)
        else {
            return true;
        };
        let Some(index) = thread.messages.iter().position(|m| m.id == key.message_id) else {
            return true;
        };
        let message = &thread.messages[index];
        let Some(proposal) = message.proposals.iter().find(|p| p.call_id == key.call_id) else {
            return true;
        };
        if proposal.name != "propose_generation" {
            return false;
        }
        let refs = preceding_user_refs(&thread.messages, index);
        let checked = self.cached_preview(thread.id, thread.version, message, refs, proposal);
        if project_scope_matches(self)
            && checked.valid
            && let Some(preview) = checked.generation
        {
            self.open_director_generation(key.clone(), preview);
        } else {
            let rt = self.shell.work.slots.get_or_default(&DIRECTOR_RT);
            rt.notice = Some(
                checked
                    .issue
                    .unwrap_or_else(|| "请回到提案所在的项目和画布重新核对。".into()),
            );
        }
        true
    }

    pub(in crate::studio) fn director_generation_sent(&mut self, key: ProposalKey, task_id: u64) {
        self.shell
            .work
            .slots
            .get_or_default(&DIRECTOR_EXTRAS)
            .mark_handled(key);
        let rt = self.shell.work.slots.get_or_default(&DIRECTOR_RT);
        rt.history_dirty = true;
        rt.notice = None;
        self.after_edit();
        chat::sync_director_state(self);
        refresh_preview_cache(self);
        self.session
            .jobs
            .note(format!("已提交生成任务 #{task_id}，可在任务中心跟踪"));
    }
}

fn task_receipt<'a>(
    s: &'a Studio,
    proposal: &Proposal,
    out: &TrustedToolOutcome,
) -> Option<&'a Receipt> {
    let r = s.session.jobs.receipt(out.task_id?)?;
    let id = r.node_id?;
    let kind = match proposal.arguments["kind"].as_str()? {
        "video" => Kind::Video,
        "image" => Kind::Image,
        _ => return None,
    };
    (out.affected_nodes == [id] && s.board.get(id)?.kind == kind).then_some(r)
}

fn task_text(receipt: Option<&Receipt>, task_id: Id) -> String {
    let status: String = match receipt {
        Some(r) if r.recoverable => "待核对，可在任务中心查询".into(),
        Some(r) => match r.status {
            "running" => r
                .percent
                .map_or_else(|| "生成中".into(), |p| format!("生成中 {p}%")),
            "completed" if r.take_id.is_some() => "已收到视频候选，选用版本由你决定".into(),
            "completed" => "结果已回到画布".into(),
            "cancelled" | "canceled" => "已停止接收，服务商仍可能计费".into(),
            "failed" => "生成失败，可在任务中心查看详情".into(),
            _ => "请在任务中心核对进度".into(),
        },
        None => "已提交，当前没有进度记录".into(),
    };
    format!("任务 #{task_id} · {status}")
}

pub(super) fn generation_card(
    s: &Studio,
    proposal: &Proposal,
    preview: Option<&GenerationPreview>,
    refs: &[Reference],
    outcome: Option<&TrustedToolOutcome>,
) -> GenerationCardVm {
    let submitted = outcome.filter(|out| {
        out.name == "propose_generation"
            && out.status == ToolOutcomeStatus::Executed
            && out.task_id.is_some()
    });
    let receipt = submitted.and_then(|out| task_receipt(s, proposal, out));
    let can_track = receipt.is_some();
    let completed = receipt.is_some_and(|r| r.status == "completed" && !r.recoverable);
    let task = submitted.map(|out| {
        let status = task_text(receipt, out.task_id.unwrap());
        let summary = crate::studio::tasks::sanitize_text(&out.note);
        if summary.is_empty() {
            status
        } else {
            format!("{status}\n{summary}")
        }
    });
    if let Some(plan) = preview {
        return GenerationCardVm {
            destination: generation_destination(plan),
            sources: generation_sources(plan),
            prompt: plan.prompt.clone(),
            task,
            can_track,
            completed,
        };
    }
    // Historical cards outlive the source canvas, nodes and service catalogue.
    // Render the message's original words without looking up reused live IDs.
    let args = &proposal.arguments;
    let title = args["title"].as_str().unwrap_or("生成结果");
    let destination = args["target_node_id"].as_u64().map_or_else(
        || format!("新建「{title}」"),
        |id| format!("原目标 · 节点 {id}"),
    );
    let first_last = args["video_mode"].as_str() == Some("first_last_frame");
    let mut sources = Vec::new();
    for (field, label) in [("reference_ids", "参考"), ("text_reference_ids", "文字")] {
        if let Some(values) = args[field].as_array() {
            for (idx, id) in values.iter().filter_map(|n| n.as_u64()).enumerate() {
                let order = match (field, first_last, idx) {
                    ("reference_ids", true, 0) => "首帧".into(),
                    ("reference_ids", true, 1) => "尾帧".into(),
                    _ => format!("{label} {}", idx + 1),
                };
                let name = match refs.iter().find(|r| r.node_id == id) {
                    Some(r) if r.kind == "video" => format!("视频主候选封面 · {}", r.title),
                    Some(r) if r.kind == "stage3d" => format!("片场封面 · {}", r.title),
                    Some(r) => r.title.clone(),
                    None => format!("节点 {id}"),
                };
                sources.push(format!("{order} · {name}"));
            }
        }
    }
    GenerationCardVm {
        destination,
        sources,
        prompt: args["prompt"].as_str().unwrap_or_default().into(),
        task,
        can_track,
        completed,
    }
}
