//! Read-only GET reconciliation and dismissal for persisted generation tasks.
//! Never sends a POST request, never auto-retries on startup, and always
//! enforces `account_hash` verification against `receipts.json`.
use super::{
    Destination, Receipt, ResultMedia,
    journal::{
        TaskJournal, TaskScope, current_epoch_s, kind_str, project_key, sanitize_message,
        task_journal_path, update_journal_entry,
    },
};
use crate::{
    Session,
    canvas::Id,
    generation::{
        Capability, Driver, ReceiptStore, receipts_path,
        recover_receipt_for_capability as recover_task,
    },
    project::uid,
    render::{Generated, Origin, cleanup_returned, materialize_media},
};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RecoveryMeta {
    pub node_id: Option<Id>,
    pub capability: Capability,
    pub kind: Option<&'static str>,
    pub service_id: String,
    pub model_id: Option<String>,
    pub external_id: String,
    pub prompt: String,
    pub seed: Option<u32>,
    pub originals: Vec<(Id, PathBuf)>,
    pub text_sources: Vec<Id>,
    pub workflow: Option<crate::render::WorkflowTrace>,
    pub continuity: Option<Box<crate::continuity::ContinuityTrace>>,
    pub prior: Option<PathBuf>,
    pub previous_prompt: String,
}

pub(crate) enum RecoveryOutcome {
    Ready(Box<Generated>),
    ReadyAudio(Box<(crate::audio::AudioAsset, crate::audio::AudioBinding)>),
    StillRunning,
    Error { code: String, message: String },
}

fn infer_capability(kind: Option<&str>, has_originals: bool) -> Result<Capability, String> {
    match kind {
        Some("image") => Ok(if has_originals {
            Capability::Edit
        } else {
            Capability::Image
        }),
        Some("video") => Ok(if has_originals {
            Capability::ImageToVideo
        } else {
            Capability::Video
        }),
        Some("speech") => Ok(Capability::Speech),
        Some("music") => Ok(Capability::Music),
        Some("sound_effect") => Ok(Capability::SoundEffect),
        Some("edit") => Ok(Capability::Edit),
        Some("inpaint") => Ok(Capability::Inpaint),
        Some("panorama") => Ok(Capability::Panorama),
        Some("image_to_video") => Ok(Capability::ImageToVideo),
        Some("first_last_frame") => Ok(Capability::FirstLastFrame),
        Some("reference_to_video") => Ok(Capability::ReferenceToVideo),
        _ => Err("任务缺少有效的生成能力标记，无法恢复".into()),
    }
}

impl Session {
    pub(crate) fn load_journal_for_project(&mut self) {
        if self.storage.project.is_none() {
            return;
        }
        let Ok(path) = task_journal_path() else {
            return;
        };
        let key = project_key(&self.root);
        let journal = match TaskJournal::load_after_restart(&path, Some(&key)) {
            Ok(journal) => journal,
            Err(error) => {
                self.jobs.note(error);
                return;
            }
        };
        let mut entries = journal.for_project(&key);
        entries.sort_by_key(|entry| (entry.created_epoch_s, entry.task_id));
        for entry in entries {
            if entry.capability.is_some_and(|c| c.audio())
                && entry.is_pending()
                && let Some(key) = entry.idempotency_key.clone()
            {
                self.jobs.audio_ambiguous_keys.insert(key);
            } else if entry.capability.is_some_and(|c| c.audio())
                && entry.external_id.is_none()
                && entry.status == "failed"
                && entry.message.contains("切勿盲目重发")
                && let Some(key) = entry.idempotency_key.clone()
            {
                self.jobs.audio_ambiguous_keys.insert(key);
            }
            self.jobs.receipts.push_back(entry.to_receipt());
        }
    }

    pub(crate) fn should_persist_journal(&self) -> bool {
        self.storage.project.is_some() || std::env::var_os("PAIDA_TASK_JOURNAL_PATH").is_some()
    }

    pub fn reconcile_task(&mut self, task_id: Id, attach_as_new: bool) -> Result<Id, String> {
        if self.storage.project.is_none() {
            return Err("请先打开项目".into());
        }
        if self.jobs.waiting.len() >= 8 {
            return Err("已有 8 个任务在执行，请稍后再试".into());
        }
        if self.jobs.waiting.contains_key(&task_id)
            || self.jobs.waiting.values().any(|(d, _)| {
                matches!(d, Destination::Recover { source_task_id, .. } if *source_task_id == task_id)
            })
        {
            return Err("此任务正在执行或核对中，请稍候".into());
        }
        let jpath = task_journal_path()?;
        let journal = TaskJournal::load(&jpath);
        let key = project_key(&self.root);
        let entry = journal
            .get(task_id)
            .filter(|e| e.scope == TaskScope::CanvasNode && e.project_key.as_deref() == Some(&key))
            .ok_or("找不到当前项目的任务记录")?
            .clone();
        if !entry.is_recoverable() {
            return Err("此任务不可恢复或缺少外部任务号".into());
        }
        let ext_id = entry
            .external_id
            .clone()
            .ok_or("任务缺少外部任务号，无法恢复")?;
        let node_id = entry.node_id.ok_or("任务缺少原节点记录，无法恢复到画布")?;
        if !attach_as_new
            && self
                .board
                .canvas_for_node(node_id)
                .is_some_and(|id| id != self.board.active_canvas_id())
        {
            return Err("请切回原节点所在的画布再核对任务".into());
        }
        let cap = match entry.capability {
            Some(c) => c,
            None => infer_capability(entry.kind.as_deref(), !entry.originals.is_empty())?,
        };
        if !entry.has_relative_paths() {
            return Err("任务记录包含非法路径，已拒绝恢复".into());
        }
        let profile = if let Some(binding) = &entry.workflow {
            // A retired route may still own an accepted task. Never choose a
            // replacement service or infer a driver from the workflow label.
            // The saved receipt and the adapter below verify the original
            // driver, account, model and route before issuing any GET.
            if self.services.issue.is_some()
                || binding.plan.capability != cap
                || Some(binding.plan.model_id.as_str()) != entry.model_id.as_deref()
            {
                return Err("原任务缺少可核对的模型或工作流，请先恢复原配置".into());
            }
            self.services
                .profiles()
                .iter()
                .find(|p| {
                    p.enabled
                        && p.id == entry.service_id
                        && (p.driver == Driver::Comfyui
                            || (p.driver == Driver::Tela && cap.video()))
                })
                .ok_or("原任务的生成服务连接不可用，请先恢复原配置")?
        } else {
            self.services
                .resolve(cap, Some(&entry.service_id))
                .map_err(|_| {
                    format!(
                        "找不到可用服务 {} 或该服务已停用/不支持{}",
                        entry.service_id,
                        cap.label()
                    )
                })?
        }
        .clone();
        if cap.audio() && profile.driver != Driver::Plugin {
            return Err("该音频服务不支持只读任务恢复查询，请勿重复提交".into());
        }
        let rpath = receipts_path()?;
        let rstore = ReceiptStore::load(&rpath);
        let gen_receipt = rstore
            .get(&entry.service_id, &ext_id)
            .cloned()
            .ok_or("缺少本地任务凭据记录，无法校验账号归属，已拒绝恢复")?;
        if entry.workflow.is_some()
            && (entry.model_id.as_deref() != Some(gen_receipt.model.as_str())
                || entry.idempotency_key.as_deref() != Some(gen_receipt.idempotency_key.as_str())
                || gen_receipt.idempotency_key.is_empty()
                || gen_receipt.driver != profile.driver
                || entry.service_id != gen_receipt.service_id
                || gen_receipt.external_id != ext_id)
        {
            return Err("工作流任务与原回执不一致，已拒绝恢复".into());
        }
        if let Some(ref expected) = entry.account_hash
            && expected != &gen_receipt.account_hash
        {
            return Err("任务日志与本地凭据账号归属不一致，已拒绝恢复".into());
        }
        let originals: Vec<(Id, PathBuf)> = entry
            .originals
            .iter()
            .map(|o| (o.node_id, o.path.clone()))
            .collect();
        let meta = RecoveryMeta {
            node_id: Some(node_id),
            capability: cap,
            kind: entry.kind.as_deref().and_then(kind_str),
            service_id: entry.service_id.clone(),
            model_id: entry.model_id.clone(),
            external_id: ext_id,
            prompt: entry.prompt.clone(),
            seed: entry.seed,
            originals: originals.clone(),
            text_sources: entry.text_sources.clone(),
            workflow: entry.workflow.clone(),
            continuity: entry.continuity.clone(),
            prior: entry.prior.clone(),
            previous_prompt: entry.previous_prompt.clone(),
        };
        let reconcile_task_id = uid();
        let root = self.root.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let dest = Destination::Recover {
            source_task_id: task_id,
            attach_as_new,
            data_meta: Box::new(meta.clone()),
        };
        let svc_id = entry.service_id.clone();
        let ext_copy = meta.external_id.clone();
        let model_copy = meta.model_id.clone();
        let kind_copy = meta.kind;
        let stop_flag = stop.clone();
        let audio_binding = if cap.audio() {
            let audio_cap = crate::audio::AudioCapability::from_generation(cap)
                .ok_or("音频能力标记无效，无法恢复")?;
            if !attach_as_new {
                let current = self
                    .board
                    .get(node_id)
                    .ok_or("原节点已删除，请使用「作为新节点导入」挂接结果")?;
                if current.kind != crate::canvas::Kind::Audio {
                    return Err("原节点类型已变更，请使用「作为新节点导入」挂接结果".into());
                }
                if current.audio.is_some() || current.prompt != entry.previous_prompt {
                    return Err("原节点内容或音频已变更，请使用「作为新节点导入」挂接结果".into());
                }
            }
            Some(crate::audio::AudioBinding {
                node_id,
                service_id: entry.service_id.clone(),
                model_id: entry
                    .model_id
                    .clone()
                    .unwrap_or_else(|| profile.model.trim().to_owned()),
                capability: audio_cap,
                prompt: entry.prompt.clone(),
                references: vec![],
                prior_audio_id: None,
                previous_prompt: entry.previous_prompt.clone(),
                idem_key: entry.idempotency_key.clone().unwrap_or_default(),
            })
        } else {
            None
        };
        let wake = self.wake.clone();
        self.jobs.note("正在只读核对外部任务…");
        self.jobs
            .start(reconcile_task_id, stop, dest, wake, move || {
                match if let Some(trace) = &meta.workflow {
                    crate::generation::recover_receipt_for_workflow(
                        &profile,
                        &gen_receipt,
                        cap,
                        &trace.plan,
                        &stop_flag,
                    )
                } else {
                    recover_task(&profile, &gen_receipt, cap, &stop_flag)
                } {
                    Ok(Some(bytes)) => {
                        if let Some(binding) = audio_binding {
                            let origin = crate::audio::AudioOrigin {
                                service_id: binding.service_id.clone(),
                                model: Some(binding.model_id.clone()),
                                capability: binding.capability,
                                references: vec![],
                                seed: None,
                            };
                            let asset = crate::audio::finalize_audio_bytes(
                                &root,
                                &bytes,
                                reconcile_task_id,
                                binding.capability,
                                binding.prompt.clone(),
                                origin,
                                &stop_flag,
                            )?;
                            return Ok(ResultMedia::Recovery(Box::new(
                                RecoveryOutcome::ReadyAudio(Box::new((asset, binding))),
                            )));
                        }
                        let media =
                            materialize_media(&root, cap, &bytes, reconcile_task_id, &stop_flag)?;
                        let origin = Origin {
                            service_id: meta.service_id,
                            model: meta.model_id.filter(|m| !m.trim().is_empty()),
                            capability: cap,
                            references: meta
                                .originals
                                .iter()
                                .filter(|(id, _)| {
                                    meta.workflow
                                        .as_ref()
                                        .is_none_or(|w| !w.is_motion_or_sound(*id))
                                })
                                .map(|(id, _)| *id)
                                .collect(),
                            workflow: meta.workflow,
                            text_reference_ids: meta.text_sources,
                            seed: meta.seed,
                            continuity: meta.continuity,
                        };
                        let generated = Generated {
                            node: node_id,
                            originals: meta.originals,
                            prior: meta.prior,
                            previous_prompt: meta.previous_prompt,
                            origin,
                            prompt: meta.prompt,
                            media,
                        };
                        Ok(ResultMedia::Recovery(Box::new(RecoveryOutcome::Ready(
                            Box::new(generated),
                        ))))
                    }
                    Ok(None) => Ok(ResultMedia::Recovery(Box::new(
                        RecoveryOutcome::StillRunning,
                    ))),
                    Err(err) => Ok(ResultMedia::Recovery(Box::new(RecoveryOutcome::Error {
                        code: err.code,
                        message: err.message,
                    }))),
                }
            });
        if let Some(r) = self.jobs.receipts.back_mut() {
            r.service_id = Some(svc_id);
            r.external_id = Some(ext_copy);
            r.model_id = model_copy;
            r.kind = kind_copy;
            r.message = "正在只读核对外部任务…".into();
        }
        Ok(reconcile_task_id)
    }

    pub(super) fn finish_recovery(
        &mut self,
        reconcile_id: Id,
        source_task_id: Id,
        attach_as_new: bool,
        outcome: RecoveryOutcome,
    ) {
        let now = current_epoch_s();
        match outcome {
            RecoveryOutcome::Ready(data) => {
                let media_probe = match &data.media {
                    crate::render::Returned::Video(c) => Ok(c.file.clone()),
                    crate::render::Returned::Image(p, _) => Err(p.clone()),
                };
                match self.publish_recovered(*data, attach_as_new) {
                    Ok((node_id, take_id, msg)) => {
                        if let Some(r) = self
                            .jobs
                            .receipts
                            .iter_mut()
                            .find(|r| r.task_id == reconcile_id)
                        {
                            r.status = "completed";
                            r.percent = Some(100);
                            r.node_id = Some(node_id);
                            r.take_id = take_id;
                            r.recoverable = false;
                            r.message = msg.into();
                            r.updated_epoch_s = now;
                        }
                        if let Some(src) = self
                            .jobs
                            .receipts
                            .iter_mut()
                            .find(|r| r.task_id == source_task_id)
                        {
                            src.status = "completed";
                            src.percent = Some(100);
                            src.node_id = Some(node_id);
                            src.take_id = take_id;
                            src.recoverable = false;
                            src.message = msg.into();
                            src.updated_epoch_s = now;
                        }
                        update_journal_entry(|j| {
                            if let Some(e) = j.get_mut(source_task_id) {
                                e.status = "completed".into();
                                e.result_node_id = Some(node_id);
                                e.result_take_id = take_id;
                                e.message = msg.into();
                                e.updated_epoch_s = now;
                                true
                            } else {
                                false
                            }
                        });
                        self.jobs.note(msg);
                    }
                    Err(err) => {
                        cleanup_returned(&self.root, media_probe);
                        let safe = sanitize_message(&err);
                        if let Some(r) = self
                            .jobs
                            .receipts
                            .iter_mut()
                            .find(|r| r.task_id == reconcile_id)
                        {
                            r.status = "failed";
                            r.recoverable = false;
                            r.message = safe.clone();
                            r.updated_epoch_s = now;
                        }
                        if let Some(src) = self
                            .jobs
                            .receipts
                            .iter_mut()
                            .find(|r| r.task_id == source_task_id)
                        {
                            src.recoverable = true;
                            src.message = safe.clone();
                            src.updated_epoch_s = now;
                        }
                        update_journal_entry(|j| {
                            if let Some(e) = j.get_mut(source_task_id) {
                                e.message = safe.clone();
                                e.updated_epoch_s = now;
                                true
                            } else {
                                false
                            }
                        });
                        self.jobs.note(safe);
                    }
                }
            }
            RecoveryOutcome::ReadyAudio(payload) => {
                let (asset, binding) = *payload;
                let outcome = if attach_as_new {
                    let res = self.publish_audio_asset(None, asset.clone(), &[], true);
                    if res.is_err() {
                        crate::audio::cleanup_audio_asset(&self.root, &asset);
                    }
                    res.map(|r| (r.node_id, Some(r.asset_id), "已作为新节点导入恢复音频"))
                } else {
                    self.attach_generated_audio(asset, binding)
                };
                match outcome {
                    Ok((node_id, take_id, msg)) => {
                        for id in [reconcile_id, source_task_id] {
                            if let Some(r) = self.jobs.receipts.iter_mut().find(|r| r.task_id == id)
                            {
                                r.status = "completed";
                                r.percent = Some(100);
                                r.node_id = Some(node_id);
                                r.take_id = take_id;
                                r.recoverable = false;
                                r.message = msg.into();
                                r.updated_epoch_s = now;
                            }
                        }
                        update_journal_entry(|j| {
                            if let Some(e) = j.get_mut(source_task_id) {
                                e.status = "completed".into();
                                e.result_node_id = Some(node_id);
                                e.result_take_id = take_id;
                                e.message = msg.into();
                                e.updated_epoch_s = now;
                                true
                            } else {
                                false
                            }
                        });
                        self.jobs.note(msg);
                    }
                    Err(err) => {
                        let safe = sanitize_message(&err);
                        if let Some(r) = self
                            .jobs
                            .receipts
                            .iter_mut()
                            .find(|r| r.task_id == reconcile_id)
                        {
                            r.status = "failed";
                            r.recoverable = false;
                            r.message = safe.clone();
                            r.updated_epoch_s = now;
                        }
                        if let Some(src) = self
                            .jobs
                            .receipts
                            .iter_mut()
                            .find(|r| r.task_id == source_task_id)
                        {
                            src.recoverable = true;
                            src.message = safe.clone();
                            src.updated_epoch_s = now;
                        }
                        update_journal_entry(|j| {
                            if let Some(e) = j.get_mut(source_task_id) {
                                e.message = safe.clone();
                                e.updated_epoch_s = now;
                                true
                            } else {
                                false
                            }
                        });
                        self.jobs.note(safe);
                    }
                }
            }
            RecoveryOutcome::StillRunning => {
                let msg = "外部任务仍在生成，未重复提交，稍后可再次核对";
                if let Some(r) = self
                    .jobs
                    .receipts
                    .iter_mut()
                    .find(|r| r.task_id == reconcile_id)
                {
                    r.status = "pending";
                    r.node_id = None;
                    r.take_id = None;
                    r.recoverable = true;
                    r.message = msg.into();
                    r.updated_epoch_s = now;
                }
                if let Some(src) = self
                    .jobs
                    .receipts
                    .iter_mut()
                    .find(|r| r.task_id == source_task_id)
                {
                    src.status = "needs_reconciliation";
                    src.recoverable = true;
                    src.message = msg.into();
                    src.updated_epoch_s = now;
                }
                update_journal_entry(|j| {
                    if let Some(e) = j.get_mut(source_task_id) {
                        e.status = "needs_reconciliation".into();
                        e.message = msg.into();
                        e.updated_epoch_s = now;
                        true
                    } else {
                        false
                    }
                });
                self.jobs.note(msg);
            }
            RecoveryOutcome::Error { code, message } => {
                let safe = sanitize_message(&message);
                let terminal = code == "remote_failed";
                if let Some(r) = self
                    .jobs
                    .receipts
                    .iter_mut()
                    .find(|r| r.task_id == reconcile_id)
                {
                    r.status = "failed";
                    r.recoverable = false;
                    r.message = safe.clone();
                    r.updated_epoch_s = now;
                }
                if let Some(src) = self
                    .jobs
                    .receipts
                    .iter_mut()
                    .find(|r| r.task_id == source_task_id)
                {
                    if terminal {
                        src.status = "failed";
                        src.recoverable = false;
                    } else {
                        src.recoverable = true;
                    }
                    src.message = safe.clone();
                    src.updated_epoch_s = now;
                }
                update_journal_entry(|j| {
                    if let Some(e) = j.get_mut(source_task_id) {
                        if terminal {
                            e.status = "failed".into();
                        }
                        e.message = safe.clone();
                        e.updated_epoch_s = now;
                        true
                    } else {
                        false
                    }
                });
                self.jobs.note(safe);
            }
        }
    }

    pub fn dismiss_task(&mut self, task_id: Id) -> Result<bool, String> {
        if self.jobs.waiting.contains_key(&task_id)
            || self.jobs.waiting.values().any(|(d, _)| {
                matches!(d, Destination::Recover { source_task_id, .. } if *source_task_id == task_id)
            })
        {
            return Err("任务仍在执行中，无法移除".into());
        }
        // The remote ID on a GET belongs to the original generation. A
        // dismissed lookup must never delete the original account binding.
        if let Some(pos) = self
            .jobs
            .finished_lookups
            .iter()
            .position(|(_, lookup)| lookup.task_id == task_id)
        {
            self.jobs.finished_lookups.remove(pos);
            return Ok(true);
        }
        let mut removed = false;
        let mut svc_ext: Option<(String, String)> = None;
        if self.should_persist_journal() {
            let jpath = task_journal_path()?;
            let key = project_key(&self.root);
            TaskJournal::update(&jpath, |journal| {
                let Some(existing) = journal.get(task_id) else {
                    return Ok(false);
                };
                if existing.scope != TaskScope::CanvasNode
                    || existing.project_key.as_deref() != Some(&key)
                {
                    return Err("只能移除当前项目的任务".into());
                }
                if let Some(ext) = existing.external_id.clone() {
                    svc_ext = Some((existing.service_id.clone(), ext));
                }
                journal.remove(task_id);
                removed = true;
                Ok(true)
            })?;
        }
        if let Some(pos) = self.jobs.receipts.iter().position(|r| r.task_id == task_id) {
            let entry = self.jobs.receipts.remove(pos).unwrap();
            self.jobs.writing.remove(&task_id);
            if svc_ext.is_none()
                && let (Some(s), Some(e)) = (entry.service_id, entry.external_id)
            {
                svc_ext = Some((s, e));
            }
            removed = true;
        }
        if removed {
            self.jobs
                .finished_lookups
                .retain(|(source, _)| *source != task_id);
        }
        if let Some((svc, ext)) = svc_ext
            && let Ok(rpath) = receipts_path()
        {
            let _ = ReceiptStore::remove_saved(&rpath, &svc, &ext);
        }
        Ok(removed)
    }

    pub fn list_tasks(&self, include_completed: bool, recoverable_only: bool) -> Vec<Receipt> {
        self.jobs
            .receipts()
            .filter(|r| {
                if recoverable_only {
                    r.recoverable
                } else if !include_completed {
                    r.status != "completed"
                } else {
                    true
                }
            })
            .cloned()
            .collect()
    }
}
