//! One generation pathway for canvas jobs and bound director proposals.
//! Preparation has no side effects. A paid proposal must also reserve its
//! journal record before the worker can send the first external request.
use super::{
    Destination, JournalEntry, OriginalRef, ResultMedia, TaskScope, current_epoch_s, journal,
    journal_upsert, project_key,
};
use crate::{
    Session,
    canvas::{Id, Kind},
    generation::{Driver, Progress, ReceiptStore, receipts_path},
    project::uid,
    render::{Options, Plan},
    session::Result,
};
use std::sync::{Arc, Once, atomic::AtomicBool};

pub(crate) struct GenerationJob {
    pub(crate) task: Id,
    plan: Plan,
    key: String,
    seed: Option<u32>,
    kind: &'static str,
}

impl Session {
    pub fn generate(&mut self, id: Id, kind: Kind, prompt: &str, options: Options) -> Result<Id> {
        self.generate_reviewed(id, kind, prompt, options, None)
    }

    pub fn generate_reviewed(
        &mut self,
        id: Id,
        kind: Kind,
        prompt: &str,
        options: Options,
        expected: Option<&str>,
    ) -> Result<Id> {
        self.jobs
            .admission_generate(id, kind == Kind::Video, None)?;
        let plan = self.plan(id, kind, prompt, options)?;
        if plan.workflow.is_some() && expected.is_none() {
            return Err(
                "请先调用 generation_plan 预检，并在提交时传入 if_input_fingerprint".into(),
            );
        }
        if let Some(expected) = expected
            && (expected.is_empty() || plan.input_fingerprint()? != expected)
        {
            return Err("工作流、参数或参考素材已改变，请重新预检".into());
        }
        let job = self.prepare_generation_job(plan)?;
        if self.should_persist_journal() {
            journal_upsert(job.entry(self));
        }
        Ok(job.launch(self))
    }

    pub(crate) fn prepare_generation_job(&self, plan: Plan) -> Result<GenerationJob> {
        let task = uid();
        let seed = plan.seed_for(task);
        let key = plan.request_key(&self.root, seed)?;
        let video = plan.capability.video();
        self.jobs.admission_generate(plan.node, video, Some(&key))?;
        Ok(GenerationJob {
            task,
            plan,
            seed,
            key,
            kind: if video { "video" } else { "image" },
        })
    }
}

impl GenerationJob {
    fn entry(&self, session: &Session) -> JournalEntry {
        let now = current_epoch_s();
        let plan = &self.plan;
        JournalEntry {
            task_id: self.task,
            project_key: Some(project_key(&session.root)),
            scope: TaskScope::CanvasNode,
            node_id: Some(plan.node),
            kind: Some(self.kind.into()),
            capability: Some(plan.capability),
            service_id: plan.profile.id.clone(),
            model_id: (!plan.active_model.is_empty()).then(|| plan.active_model.clone()),
            external_id: None,
            account_hash: None,
            idempotency_key: Some(self.key.clone()),
            prompt: plan.prompt.clone(),
            seed: self.seed,
            workflow: plan.trace(),
            continuity: plan.continuity.clone(),
            originals: plan
                .sources()
                .map(|(id, file)| OriginalRef {
                    node_id: *id,
                    path: file.clone(),
                })
                .collect(),
            text_sources: plan.options.text_reference_ids.clone(),
            prior: plan.prior.clone(),
            previous_prompt: plan.previous_prompt.clone(),
            status: "running".into(),
            result_node_id: None,
            result_take_id: None,
            message: String::new(),
            created_epoch_s: now,
            updated_epoch_s: now,
        }
    }

    pub(crate) fn reserve(&self, session: &Session) -> Result<()> {
        journal::reserve(self.entry(session))
    }

    pub(crate) fn launch(self, session: &mut Session) -> Id {
        let Self {
            task,
            plan,
            key,
            seed,
            kind,
        } = self;
        let id = plan.node;
        let service_id = plan.profile.id.clone();
        let model_id = (!plan.active_model.is_empty()).then(|| plan.active_model.clone());
        let root = session.root.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let progress = session.jobs.milestones_sender();
        let worker_key = key.clone();
        let project = session.should_persist_journal().then(|| project_key(&root));
        let driver = plan.profile.driver;
        let wake = session.wake.clone();
        session.jobs.start(
            task,
            stop.clone(),
            Destination::Generate(id),
            wake.clone(),
            move || {
                let accepted = Once::new();
                let update = |item: Progress| {
                    // Persist the explicit owner before returning control to the
                    // provider poller. The UI may not get another tick before exit.
                    if let (Some(project), Some(external)) = (&project, &item.external_id) {
                        accepted.call_once(|| {
                            bind_receipt(task, project, &worker_key, driver, external)
                        });
                    }
                    let _ = progress.send((task, item));
                    if let Some(w) = &wake {
                        w();
                    }
                };
                plan.run(&root, task, seed, worker_key.clone(), &stop, &update)
                    .map(|out| ResultMedia::Generated(Box::new(out)))
            },
        );
        session.jobs.active_keys.insert(task, (id, key));
        if let Some(r) = session.jobs.receipts.back_mut() {
            r.service_id = Some(service_id);
            r.model_id = model_id;
            r.kind = Some(kind);
            r.message = "准备提交".into();
        }
        task
    }
}

/// Only the running worker knows which local task received this external ID.
/// Never infer ownership from similar prompts or matching keys at startup.
fn bind_receipt(task: Id, project: &str, key: &str, driver: Driver, external: &str) {
    let Ok(path) = receipts_path() else {
        return;
    };
    let receipts = ReceiptStore::load(&path);
    let Ok(tasks_path) = journal::task_journal_path() else {
        return;
    };
    let updated = journal::TaskJournal::update(&tasks_path, |journal| {
        let Some(entry) = journal.get_mut(task) else {
            return Ok(false);
        };
        if entry.scope != TaskScope::CanvasNode
            || entry.project_key.as_deref() != Some(project)
            || entry.idempotency_key.as_deref() != Some(key)
            || entry.status != "running"
            || entry.external_id.is_some()
        {
            return Ok(false);
        }
        let Some(receipt) = receipts.get(&entry.service_id, external) else {
            return Ok(false);
        };
        if receipt.driver != driver
            || receipt.model != entry.model_id.as_deref().unwrap_or_default()
            || receipt.idempotency_key != key
            || receipt.account_hash.is_empty()
        {
            return Ok(false);
        }
        entry.external_id = Some(external.to_owned());
        entry.account_hash = Some(receipt.account_hash.clone());
        entry.updated_epoch_s = current_epoch_s();
        Ok(true)
    });
    if updated.is_ok_and(|j| {
        j.get(task).is_some_and(|entry| {
            entry.project_key.as_deref() == Some(project)
                && entry.external_id.as_deref() == Some(external)
        })
    }) {
        journal::ownership::clear(&tasks_path, project, task);
    }
}

#[cfg(test)]
mod restart_tests;
