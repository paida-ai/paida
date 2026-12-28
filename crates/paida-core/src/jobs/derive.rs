//! Derived picture jobs (retouch, panorama, photo capture) and panorama camera edits.
use super::{
    Destination, JournalEntry, OriginalRef, ResultMedia, TaskScope, current_epoch_s, project_key,
    update_journal_entry,
};
use crate::{
    Session,
    canvas::Id,
    project::uid,
    session::Change,
};
use std::sync::{Arc, atomic::AtomicBool};

impl Session {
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
