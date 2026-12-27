//! Explicit user actions only. Import never performs a network request, starts
//! generation, or changes the provider's endpoint or authentication.
use super::{Draft, Editor, ModelModalState, Studio, Tab, form_mut, modal_mut};
use crate::studio::services::form::read_json_mapping;
use paida_generation::{Result, flow::WorkflowPreset};
use rune::Tx;
use serde_json::Value;
use std::path::Path;

impl Editor {
    fn add(&mut self, mut preset: WorkflowPreset, replacing: bool, bundle: bool) -> Result<()> {
        // The file may carry the publisher's default/enabled flag. Require a
        // deliberate review on this device before making it selectable.
        preset.enabled = false;
        preset.default = false;
        super::draft::fix_model_inputs(&mut preset);
        if replacing {
            if bundle
                && self
                    .drafts
                    .iter()
                    .enumerate()
                    .any(|(i, d)| i != self.index && d.preset.variant_id == preset.variant_id)
            {
                return Err("相同标识的方案已经存在，请在原方案中更新执行图".into());
            }
            let current = self.active_mut().ok_or("请先选择要更新的工作流")?;
            if preset.workflow.is_none() {
                return Err("这里需要 API 执行图或含执行图的方案，画布请用「导入工作流」".into());
            }
            if preset.capability != current.preset.capability {
                return Err("执行图的用途与当前方案不一致，请新建工作流".into());
            }
            if !bundle || current.persisted || current.preset.workflow.is_some() {
                preset.version = current.preset.version;
                preset.variant_id = current.preset.variant_id.clone();
            }
            let changed_name = current.fields.get("label") != current.preset.display_label();
            if changed_name {
                preset.label = current.fields.get("label").to_owned();
            } else if !bundle || current.persisted {
                preset.label.clone_from(&current.preset.label);
            }
            if current.preset.workflow.is_none() {
                // Preserve only the redacted analysis; the imported graph owns
                // the real output, input types and slot bindings.
                preset.analysis = current.preset.analysis.clone().or(preset.analysis);
            }
            let published = current.published;
            *current = Draft::from(preset, current.persisted);
            current.published = published;
        } else {
            if self
                .drafts
                .iter()
                .any(|d| d.preset.variant_id == preset.variant_id)
            {
                return Err("此方案已存在，请选中原方案后配对或更新执行图".into());
            }
            self.drafts.push(Draft::from(preset, false));
            self.select(self.drafts.len() - 1);
        }
        self.tab = Tab::Workflow;
        self.confirm_remove = false;
        Ok(())
    }

    pub(super) fn remove(&mut self) {
        if self.active().is_none() {
            return;
        }
        if !self.confirm_remove {
            self.confirm_remove = true;
            return;
        }
        self.drafts.remove(self.index);
        self.select(self.index);
    }

    pub(super) fn set_default(&mut self) {
        let Some(active) = self.active_mut() else {
            return;
        };
        if !active.preset.ready() {
            return;
        }
        let cap = active.preset.capability;
        let default = !active.preset.default;
        for (i, d) in self.drafts.iter_mut().enumerate() {
            if d.preset.capability == cap {
                d.preset.default = default && i == self.index;
            }
        }
    }

    pub(super) fn review(&mut self, id: &str, enabled: bool) -> Result<()> {
        let d = self.active_mut().ok_or("请先选择工作流")?;
        if enabled {
            let mut p = d.build(id)?;
            p.enabled = true;
            p.validate()?;
        }
        d.preset.enabled = enabled;
        if !enabled {
            d.preset.default = false;
        }
        Ok(())
    }
}

impl ModelModalState {
    pub(super) fn import_value(&mut self, value: Value, replacing: bool) -> Result<()> {
        let id = self.id_edit.text.trim();
        if id.is_empty() {
            return Err("请先在「基础信息」填写模型 ID".into());
        }
        let editor = self.flow.as_mut().ok_or("当前模型不支持 ComfyUI 工作流")?;
        if value.get("models").is_some_and(Value::is_array) {
            return Err("这是多模型包。请返回 ComfyUI 连接，选择「导入模型包」".into());
        }
        let bundle = value.get("variant_id").is_some();
        let preset = WorkflowPreset::import(value, id, editor.purpose)?;
        editor.add(preset, replacing, bundle)
    }
}

pub(super) struct Pending {
    session: u64,
    index: usize,
    replacing: bool,
    model: String,
    variant: Option<String>,
}

impl Pending {
    pub(super) fn start(s: &mut Studio, replacing: bool) -> Option<Self> {
        let modal = modal_mut(s)?;
        let editor = modal.flow.as_mut()?;
        if modal.id_edit.text.trim().is_empty() {
            editor.tab = Tab::Basic;
            modal.error = Some("请先填写模型 ID，再导入工作流".into());
            return None;
        }
        Some(Self {
            session: editor.session,
            index: editor.index,
            replacing,
            model: modal.id_edit.text.trim().to_owned(),
            variant: editor.active().map(|d| d.preset.variant_id.clone()),
        })
    }

    pub(super) fn finish(self, s: &mut Studio, reply: Result<&Path>) {
        let Some(modal) = modal_mut(s) else { return };
        if modal.id_edit.text.trim() != self.model
            || !modal.flow.as_ref().is_some_and(|e| {
                e.session == self.session
                    && e.index == self.index
                    && e.active().map(|d| d.preset.variant_id.as_str()) == self.variant.as_deref()
            })
        {
            return;
        }
        modal.error = reply
            .and_then(read_json_mapping)
            .and_then(|value| modal.import_value(value, self.replacing))
            .err();
    }
}

pub(super) fn import(s: &mut Studio, tx: &mut Tx, replacing: bool) {
    let Some(pending) = Pending::start(s, replacing) else {
        return;
    };
    tx.open_file(
        rune::FileDialogOptions {
            title: if replacing {
                "选择 API 执行图或模型工作流方案"
            } else {
                "导入 ComfyUI 工作流 JSON"
            }
            .into(),
            filters: vec![("ComfyUI JSON".into(), vec!["json".into()])],
            confirm_label: Some("导入".into()),
            ..Default::default()
        },
        move |s: &mut Studio, reply, tx| {
            match reply {
                Ok(Some(path)) => pending.finish(s, Ok(&path)),
                Err(_) => pending.finish(s, Err("无法打开文件选择器".into())),
                _ => return,
            }
            tx.instant();
        },
    );
}

pub(super) fn copy_shared(s: &mut Studio) {
    let Some(f) = form_mut(s) else { return };
    let Some(mut graph) = f.profile.workflow.clone() else {
        return;
    };
    f.edit_shared_bindings(&mut graph);
    let Some(m) = f.model_modal.as_mut() else {
        return;
    };
    let Some(editor) = &mut m.flow else { return };
    let id = m.id_edit.text.trim();
    if id.is_empty() {
        editor.tab = Tab::Basic;
        m.error = Some("请先填写模型 ID，再复制旧版绑定".into());
        return;
    }
    m.error = serde_json::to_value(graph)
        .map_err(|_| "无法读取旧版绑定".to_owned())
        .and_then(|value| WorkflowPreset::import(value, id, editor.purpose))
        .and_then(|mut p| {
            if p.dimensions.is_none() && p.formats.is_empty() {
                p.dimensions = f.profile.size;
            }
            p.label = "旧版工作流副本".into();
            editor.add(p, false, false)
        })
        .err();
}
