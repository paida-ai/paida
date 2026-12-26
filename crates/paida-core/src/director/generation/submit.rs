//! The irreversible boundary. Only the session owner can consume a matching
//! review. Local failures before dispatch release the claim without posting.
use super::{GenerationReview, GenerationSubmission, TOOL, review::Prepared};
use crate::{
    Session,
    canvas::Id,
    conversations::{Message, Role, Store, Thread},
    jobs::journal::update_journal_entry,
    session::Result,
};
use serde_json::json;

impl Session {
    /// Accept one specific review. No caller may override its parameters at
    /// submit time. Approval of the chat turn or a canvas draft is unrelated.
    pub fn director_generation_submit(
        &mut self,
        thread_id: Id,
        message_id: Id,
        call_id: &str,
        plan_id: &str,
        confirm: bool,
        accept_unknown_cost: bool,
    ) -> Result<GenerationSubmission> {
        if !confirm {
            return Err("请明确确认本次生成和可能产生的费用".into());
        }
        let ticket = self
            .director
            .generation_reviews
            .get(thread_id, message_id, call_id, plan_id)?;
        if ticket.binding.review.estimate.estimate.is_none() && !accept_unknown_cost {
            return Err("服务未提供报价，请先确认仍愿意按实际用量付费".into());
        }

        let checked = self
            .prepare_director_generation(
                thread_id,
                message_id,
                call_id,
                &ticket.choice,
                plan_id.to_owned(),
            )
            .and_then(|prepared| {
                if prepared.binding != ticket.binding {
                    Err("画布、提案、素材、生成模型或费用已变化，请重新查看费用".into())
                } else {
                    Ok(prepared)
                }
            });
        self.director_generation_discard(plan_id);
        self.commit_generation(checked?)
    }

    fn commit_generation(&mut self, prepared: Prepared) -> Result<GenerationSubmission> {
        let receipt = approval_note(
            &prepared.binding.review,
            prepared.context.proposal.arguments["prompt"].as_str(),
        );
        let Prepared {
            mut thread,
            context,
            intent,
            position,
            plan,
            ..
        } = prepared;
        let node_id = plan.node;
        let job = self.prepare_generation_job(plan)?;
        let task_id = job.task;
        let store = Store::for_project(&self.root)?;
        let message = context.assistant_idx;
        let index = context.prop_idx;
        let call_id = &context.proposal.call_id;
        // CAS the original thread. Even a crash before the request leaves a
        // locked decision and a task ID, never an automatically replayable job.
        thread.messages[message].proposals[index].status = "approved".to_owned();
        thread
            .messages
            .push(outcome(call_id, task_id, None, &receipt));
        store.save(&mut thread)?;
        self.sync_current_if_matching(thread.clone());

        if let Err(err) = job.reserve(self) {
            return Err(self.release_generation_claim(&store, thread, message, index, err));
        }

        let local = self.transaction(|s| {
            if let Some(pos) = position {
                let created = s.create(intent.media_kind(), pos, &intent.title, &intent.prompt)?;
                if created != node_id {
                    return Err("回填目标发生变化，请重新预检".into());
                }
            }
            for source in intent.inputs() {
                if !s.board.has_link(source, node_id) {
                    s.link(source, node_id, true)?;
                }
            }
            // The original canvas and its links must be durable before the
            // provider can accept a paid job, including on an existing target.
            s.flush()
                .map_err(|_| "无法保存回填画布，未向外部服务发送请求".to_owned())
        });
        if let Err(err) = local {
            update_journal_entry(|journal| journal.remove(task_id).is_some());
            return Err(self.release_generation_claim(&store, thread, message, index, err));
        }

        job.launch(self);
        thread.messages[message].proposals[index].status = "executed".to_owned();
        thread.messages.pop();
        thread
            .messages
            .push(outcome(call_id, task_id, Some(node_id), &receipt));
        if store.save(&mut thread).is_ok() {
            self.sync_current_if_matching(thread);
            self.director.error = None;
        } else {
            // Never report a retryable failure once the worker can have sent a POST.
            self.director.error = Some(format!(
                "任务 {task_id} 已交给任务中心，对话记录未能更新，请先核对，勿重复提交"
            ));
        }
        Ok(GenerationSubmission {
            task_id,
            node_id,
            status: "queued".into(),
        })
    }

    /// No worker was launched. Restore the pending state only if the exact
    /// durable claim can be released. An intervening edit wins the CAS.
    fn release_generation_claim(
        &mut self,
        store: &Store,
        mut thread: Thread,
        message: usize,
        index: usize,
        err: String,
    ) -> String {
        thread.messages.pop();
        thread.messages[message].proposals[index].status = "pending".into();
        let issue = if store.save(&mut thread).is_ok() {
            self.sync_current_if_matching(thread);
            err
        } else {
            "本次未发送生成请求，审批状态未能还原，请重新打开对话核对".into()
        };
        self.director.error = Some(issue.clone());
        issue
    }
}

// The original assistant call remains untouched. Preserve what the user
// actually accepted, even after the model's catalogue or unit prices change.
fn approval_note(review: &GenerationReview, proposed_prompt: Option<&str>) -> String {
    let estimate = &review.estimate;
    let mut parts = vec![match &estimate.estimate {
        Some(quote) => format!("确认时预估 {} {}", quote.amount, quote.unit),
        None => "已接受未知费用".into(),
    }];
    parts.extend(estimate.aspect_ratio.iter().cloned());
    parts.extend(estimate.resolution.iter().cloned());
    if let Some(seconds) = estimate.seconds {
        parts.push(format!("{seconds} 秒"));
    }
    if let Some(audio) = estimate.generate_audio {
        parts.push(if audio { "有声" } else { "静音" }.into());
    }
    if proposed_prompt != Some(review.preview.prompt.as_str()) {
        parts.push("已调整提示词".into());
    }
    parts.join(" · ")
}

fn outcome(call_id: &str, task_id: Id, target: Option<Id>, receipt: &str) -> Message {
    let (status, note) = if target.is_some() {
        ("executed", receipt.to_owned())
    } else {
        (
            "approved",
            format!("{receipt} · 尚未记录提交结果，请先在任务中心核对"),
        )
    };
    Message::new(
        Role::Tool,
        json!({
            "call_id": call_id, "name": TOOL, "status": status,
            "task_id": task_id, "affected_nodes": target.into_iter().collect::<Vec<_>>(),
            "note": note,
        })
        .to_string(),
    )
}
