//! Stage the whole model edit before replacing anything in the provider form.
//! A published graph is immutable. Historical versions remain available for
//! confirmed jobs even after a new default has been published.
use super::{Editor, Form};
use paida_generation::{
    AudioControl, ModelEntry, ModelModality, Result,
    flow::{SlotKind, WorkflowPreset},
};
use std::collections::BTreeSet;

fn add<T: PartialEq>(items: &mut Vec<T>, value: T) {
    if !items.contains(&value) {
        items.push(value);
    }
}

impl Editor {
    pub(in crate::studio::services::settings) fn model_entry(
        &self,
        id: &str,
        label: &str,
    ) -> Result<ModelEntry> {
        if self.original_id.as_deref().is_some_and(|old| old != id)
            || self.drafts.iter().any(|d| d.preset.model_id != id)
        {
            return Err("已有工作流引用此模型 ID。请通过「添加模型」使用另一个 ID".into());
        }
        let mut entry = ModelEntry::new(id.into(), ModelModality::Image);
        entry.label = label.to_owned();
        entry.capabilities.clear();
        for draft in &self.drafts {
            add(&mut entry.capabilities, draft.preset.capability);
            if draft.preset.capability.video() {
                entry.modality = ModelModality::Video;
            }
        }
        entry.validate()?;
        Ok(entry)
    }

    // Include previous published versions. A pinned job must still be able
    // to request its original duration/format after a new default is saved.
    pub(super) fn advertised(entry: &mut ModelEntry, workflows: &[WorkflowPreset]) -> Result<()> {
        let mut audio = None;
        let mut images = entry.max_input_images.unwrap_or_default();
        let mut videos = entry.max_input_videos.unwrap_or_default();
        for p in workflows
            .iter()
            .filter(|p| p.model_id == entry.id && p.ready())
        {
            add(&mut entry.capabilities, p.capability);
            if p.capability.video() {
                entry.modality = ModelModality::Video;
                audio = match audio {
                    Some(current) if current != p.audio => Some(AudioControl::Unknown),
                    _ => Some(p.audio),
                };
            }
            let count = p.slot_limit(SlotKind::Image)
                + p.slot_limit(SlotKind::First)
                + p.slot_limit(SlotKind::Last);
            images = images.max(count);
            videos = videos.max(p.slot_limit(SlotKind::Video));
            for format in &p.formats {
                add(&mut entry.resolutions, format.resolution.clone());
                add(&mut entry.aspect_ratios, format.ratio.clone());
            }
            for &seconds in &p.durations {
                add(&mut entry.durations, seconds);
            }
        }
        entry.max_input_images = (images > 0).then_some(images);
        entry.max_input_videos = (videos > 0).then_some(videos);
        entry.audio_control = audio.unwrap_or_default();
        entry.validate()
    }

    fn stage(&self, id: &str, old: &[WorkflowPreset]) -> Result<Vec<WorkflowPreset>> {
        let mut next = old
            .iter()
            .filter(|p| {
                p.model_id != id
                    || self
                        .drafts
                        .iter()
                        .any(|d| d.persisted && d.preset.variant_id == p.variant_id)
            })
            .cloned()
            .collect::<Vec<_>>();
        let mut defaults = BTreeSet::new();
        for d in &self.drafts {
            let mut p = d.build(id)?;
            p.validate()
                .map_err(|err| format!("{} · {err}", p.display_label()))?;
            if p.default && (!p.ready() || !defaults.insert(p.capability as u8)) {
                return Err("每个用途只能有一个已启用的默认方案".into());
            }
            if p.ready() {
                for prev in &mut next {
                    if prev.model_id == p.model_id
                        && (prev.variant_id == p.variant_id
                            || (p.default && prev.capability == p.capability))
                    {
                        prev.default = false;
                    }
                }
            }
            if d.persisted {
                let prev = next
                    .iter_mut()
                    .find(|x| {
                        x.model_id == p.model_id
                            && x.variant_id == p.variant_id
                            && x.version == p.version
                    })
                    .ok_or("模型工作流已变更，请重新打开编辑器")?;
                // Switching a default doesn't alter the frozen execution.
                if prev.enabled && p.enabled {
                    prev.default = p.default;
                }
                if *prev == p {
                    continue;
                }
                if !prev.enabled {
                    *prev = p;
                    continue;
                }
                if p.enabled {
                    prev.default = false;
                }
                p.version = p.version.checked_add(1).ok_or("工作流版本已达上限")?;
            }
            if next.iter().any(|o| {
                o.model_id == p.model_id && o.variant_id == p.variant_id && o.version == p.version
            }) {
                return Err("该方案与版本已经存在，请在原方案中更新执行图".into());
            }
            next.push(p);
        }
        Ok(next)
    }
}

impl Form {
    pub(in crate::studio::services::settings) fn stage_workflows(
        &self,
        entry: &mut ModelEntry,
    ) -> Result<Option<Vec<WorkflowPreset>>> {
        let Some(flow) = self.model_modal.as_ref().and_then(|m| m.flow.as_ref()) else {
            return Ok(None);
        };
        let new_model = self
            .model_modal
            .as_ref()
            .is_some_and(|m| m.editing_index.is_none());
        if !flow.has_variants() && (new_model || self.profile.workflow.is_none()) {
            return Err(
                "请在「工作流」导入 API 执行图、方案或画布。未配对的画布可以保存为草稿".into(),
            );
        }
        if !flow.has_variants() && !flow.has_persisted() {
            return Ok(None);
        }
        if flow.has_variants() && flow.legacy_route && !flow.replace_legacy {
            return Err("请在「工作流」确认切换此模型，或取消并另建模型保留旧版路径".into());
        }
        let mut candidate =
            paida_generation::Profile::new(self.profile.driver, self.profile.id.clone());
        candidate.workflows = flow.stage(&entry.id, &self.profile.workflows)?;
        if let Some(issue) = candidate.model_route_issues(&entry.id).into_iter().next() {
            return Err(issue);
        }
        let next = candidate.workflows;
        if next.len() > 256 {
            return Err("每个连接最多保存 256 个工作流版本".into());
        }
        if next == self.profile.workflows
            && let Some(previous) = self.profile.models.iter().find(|m| m.id == entry.id)
        {
            let label = std::mem::take(&mut entry.label);
            *entry = previous.clone();
            entry.label = label;
        } else if flow.has_variants() {
            Editor::advertised(entry, &next)?;
        }
        Ok(Some(next))
    }
}
