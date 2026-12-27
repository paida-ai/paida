//! An operator may import a model pack into one connection. This is deliberately
//! narrower than Settings: neither the device catalogue nor a Profile is ever
//! deserialized from the file. The preview holds only a validated, additive diff.
mod dialog;
#[cfg(test)]
mod tests;

use super::super::state::CatalogModalState;
use super::{Editor, Form, Studio, form_mut};
use crate::studio::services::{ToastKind, form::read_json_mapping};
use paida_generation::{
    Capability, ModelEntry, ModelSource, Result, flow::WorkflowPreset, validate_profile,
};
use rune::Tx;
use serde::Deserialize;
use serde_json::Value;
use std::{collections::BTreeSet, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    models: Vec<ModelEntry>,
    workflows: Vec<Value>,
}

pub(in crate::studio::services::settings) struct Package {
    fingerprint: u64,
    models: Vec<ModelEntry>,
    workflows: Vec<WorkflowPreset>,
    unchanged: usize,
    staged_only: usize,
    kept_defaults: usize,
    error: Option<String>,
}

fn forbidden_name(key: &str) -> bool {
    let name = key
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|v| v.to_ascii_lowercase())
        .collect::<String>();
    matches!(
        name.as_str(),
        "auth"
            | "authorization"
            | "authheader"
            | "credential"
            | "credentials"
            | "password"
            | "apikey"
            | "accesskey"
            | "secret"
            | "secretkey"
            | "privatekey"
            | "clientsecret"
            | "token"
            | "authtoken"
            | "apitoken"
            | "accesstoken"
            | "refreshtoken"
            | "bearertoken"
            | "cookie"
            | "headers"
            | "proxy"
            | "webhook"
            | "downloadorigins"
            | "origin"
            | "url"
            | "baseurl"
            | "address"
            | "endpoint"
            | "host"
            | "server"
    ) || name.ends_with("url")
        || name.ends_with("apikey")
        || name.ends_with("credential")
        || name.ends_with("secret")
        || name.ends_with("accesstoken")
        || name.ends_with("authorization")
        || name.ends_with("password")
}

fn unsafe_text(text: &str) -> bool {
    let value = text.trim().to_ascii_lowercase();
    value.contains("://")
        || value.contains("bearer ")
        || value.contains("authorization:")
        || value.contains("api_key=")
        || value.contains("password=")
        || value.contains("-----begin private key")
        || value.starts_with("data:")
        || value.starts_with("//")
        || value.starts_with("www.")
        || value.starts_with("sk-")
        || value.starts_with("localhost:")
        || value.parse::<std::net::SocketAddr>().is_ok()
}

fn unsafe_value(value: &Value) -> bool {
    match value {
        Value::String(text) => unsafe_text(text),
        Value::Object(map) => map
            .iter()
            .any(|(key, v)| forbidden_name(key) || unsafe_text(key) || unsafe_value(v)),
        Value::Array(items) => items.iter().any(unsafe_value),
        _ => false,
    }
}

fn decode(mut value: Value) -> Result<Payload> {
    if unsafe_value(&value) {
        return Err("模型包含有地址或凭据字段，已拒绝整个文件。请移除这些字段后重试".into());
    }
    // Normalise only ownership. Never interpret connection data from this
    // file. A model cannot define versions at both levels.
    let root = value.as_object_mut().ok_or("请选择模型包 JSON")?;
    let mut workflows = match root.remove("workflows") {
        None => Vec::new(),
        Some(Value::Array(items)) => items,
        _ => return Err("模型包 workflows 必须是数组".into()),
    };
    let entries = root
        .get_mut("models")
        .and_then(Value::as_array_mut)
        .ok_or("请选择包含 models 的模型包。单个工作流请在模型编辑器中导入")?;
    for model in entries {
        let Some(nested) = model.as_object_mut().and_then(|m| m.remove("workflows")) else {
            continue;
        };
        let Value::Array(owned) = nested else {
            return Err("模型的 workflows 必须是数组".into());
        };
        let id = model["id"].as_str().ok_or("模型 ID 无效")?;
        if workflows.iter().any(|wf| wf["model_id"] == id) {
            return Err("同一模型的工作流不能同时写在模型内和文件顶层".into());
        }
        for mut raw in owned {
            let wf = raw.as_object_mut().ok_or("模型包中的工作流必须是对象")?;
            if wf.get("model_id").is_some_and(|source| source != id) {
                return Err("工作流的 model_id 与所属模型不同，已拒绝整个模型包".into());
            }
            wf.insert("model_id".into(), Value::String(id.to_owned()));
            workflows.push(raw);
        }
    }
    root.insert("workflows".into(), Value::Array(workflows));
    let payload: Payload = serde_json::from_value(value)
        .map_err(|_| "模型包只能包含 models 和 workflows。单个工作流请在模型编辑器中导入")?;
    if payload.models.is_empty()
        || payload.workflows.is_empty()
        || payload.models.len() > 256
        || payload.workflows.len() > 256
    {
        return Err("模型包需包含 1 至 256 个模型和 1 至 256 个方案".into());
    }
    let mut ids = BTreeSet::new();
    for model in &payload.models {
        if !ids.insert(&model.id)
            || !model.modality.is_picture()
            || model.capabilities.iter().any(|cap| !cap.picture())
        {
            return Err("请检查模型包中重复的模型 ID 或不支持的模型类型".into());
        }
        model.validate()?;
    }
    Ok(payload)
}

fn read_preset(raw: Value, models: &[ModelEntry]) -> Result<WorkflowPreset> {
    let Some(model) = models.iter().find(|m| raw["model_id"] == m.id) else {
        return Err("工作流没有对应的模型，请核对模型包中的 model_id".into());
    };
    if !raw["variant_id"].is_string() || !raw["version"].is_u64() || !raw["workflow"].is_object() {
        return Err("每个方案必须包含工作流标识、版本号和 API 执行图".into());
    }
    let enabled = raw["enabled"].as_bool().unwrap_or(false);
    let default = raw["default"].as_bool().unwrap_or(false);
    let mut preset = WorkflowPreset::import(raw, &model.id, Capability::Image)?;
    super::draft::fix_model_inputs(&mut preset);
    if !model.capabilities.contains(&preset.capability) {
        return Err(format!(
            "{} 未声明「{}」用途",
            model.display_name(),
            super::purpose_name(preset.capability)
        ));
    }
    if !enabled && default {
        return Err("草稿不能设为默认工作流".into());
    }
    preset.enabled = enabled;
    preset.default = default;
    preset
        .validate()
        .map_err(|err| format!("{} · {err}", preset.display_label()))?;
    Ok(preset)
}

impl Package {
    fn parse(form: &Form, raw: Value) -> Result<Self> {
        let Payload { models, workflows } = decode(raw)?;
        let mut next = Self {
            fingerprint: form.current_fingerprint(),
            models: vec![],
            workflows: vec![],
            unchanged: 0,
            staged_only: 0,
            kept_defaults: 0,
            error: None,
        };
        let mut seen = BTreeSet::new();
        let mut defaults = BTreeSet::new();
        let mut referenced = BTreeSet::new();
        for raw in workflows {
            let preset = read_preset(raw, &models)?;
            if !seen.insert((
                preset.model_id.clone(),
                preset.variant_id.clone(),
                preset.version,
            )) {
                return Err("模型包中含重复的工作流版本".into());
            }
            if preset.default && !defaults.insert((preset.model_id.clone(), preset.capability)) {
                return Err("同一模型和用途只能包含一个默认方案".into());
            }
            referenced.insert(preset.model_id.clone());
            next.stage(form, preset)?;
        }
        if referenced.len() != models.len() {
            return Err("每个导入模型都需要至少一个对应的方案".into());
        }
        if next.workflows.is_empty() {
            return Err("模型包中的所有方案都已存在，未修改任何配置".into());
        }
        let mut candidate = form.draft_profile();
        candidate.workflows.extend(next.workflows.iter().cloned());
        if candidate.workflows.len() > 256 {
            return Err("此连接的工作流将超过 256 个版本".into());
        }
        for mut model in models {
            if !next.workflows.iter().any(|wf| wf.model_id == model.id) {
                continue;
            }
            if let Some(existing) = candidate.models.iter_mut().find(|m| m.id == model.id) {
                if candidate.workflow.is_some()
                    && !form
                        .profile
                        .workflows
                        .iter()
                        .any(|w| w.model_id == model.id)
                {
                    return Err(format!(
                        "{} 正在使用旧版共享图，请先在模型编辑器中确认切换",
                        existing.display_name()
                    ));
                }
                // Never replace an operator's choice of label, enabled flag,
                // source, default model, or existing execution metadata.
                let mut merged = existing.clone();
                Editor::advertised(&mut merged, &candidate.workflows)?;
                *existing = merged.clone();
                next.models.push(merged);
            } else {
                model.source = ModelSource::Manual;
                candidate.models.push(model.clone());
                next.models.push(model);
            }
        }
        candidate.sync_capabilities_from_models();
        for m in &next.models {
            candidate.check_workflow_options(&m.id)?;
            if let Some(issue) = candidate.model_route_issues(&m.id).into_iter().next() {
                return Err(format!("{} · {issue}", m.display_name()));
            }
        }
        if !candidate.base_url.is_empty() && !candidate.name.is_empty() {
            validate_profile(&candidate)?;
        }
        if serde_json::to_vec_pretty(&candidate)
            .map_err(|_| "无法读取模型包")?
            .len()
            > 8 * 1024 * 1024
        {
            return Err("导入后此连接将超过 8 MiB 的设备配置上限".into());
        }
        Ok(next)
    }

    fn stage(&mut self, form: &Form, mut preset: WorkflowPreset) -> Result<()> {
        let mut existing_default = false;
        let mut published = false;
        let mut newer = false;
        for prev in form
            .profile
            .workflows
            .iter()
            .filter(|p| p.model_id == preset.model_id)
        {
            existing_default |=
                prev.capability == preset.capability && prev.ready() && prev.default;
            if prev.variant_id != preset.variant_id {
                continue;
            }
            if prev.version == preset.version {
                let mut previous = prev.clone();
                super::draft::fix_model_inputs(&mut previous);
                if previous.fingerprint() == preset.fingerprint() {
                    self.unchanged += 1;
                    return Ok(());
                }
                return Err(format!(
                    "{} v{} 与已有版本内容不同，未覆盖任何方案",
                    preset.display_label(),
                    preset.version
                ));
            }
            if prev.capability != preset.capability {
                return Err("现有方案的用途不同，请使用独立的工作流标识".into());
            }
            published |= prev.ready();
            newer |= prev.version > preset.version;
        }
        if newer {
            return Err("已有较新的工作流版本，未导入旧版本".into());
        }
        if published && preset.enabled {
            // A latest enabled revision changes future automatic selections.
            // Leave it to the operator to publish such an upgrade separately.
            preset.enabled = false;
            preset.default = false;
            self.staged_only += 1;
        } else if existing_default && preset.default {
            preset.default = false;
            self.kept_defaults += 1;
        }
        self.workflows.push(preset);
        Ok(())
    }
}

impl Form {
    fn stage_package(&mut self, path: &Path) -> Result<()> {
        if self.catalog_modal.is_some() || self.model_modal.is_some() {
            return Err("请先完成当前编辑".into());
        }
        let package = Package::parse(self, read_json_mapping(path)?)?;
        self.clear_blur_tracking();
        self.driver_menu = false;
        self.overflow_menu = false;
        self.confirm_remove_model = None;
        let mut modal = CatalogModalState::from_catalog(&[], Vec::new());
        modal.package = Some(package);
        self.catalog_modal = Some(modal);
        Ok(())
    }

    fn confirm_package(&mut self) -> Result<usize> {
        let Some(preview) = self.catalog_modal.as_ref().and_then(|m| m.package.as_ref()) else {
            return Err("模型包预览已关闭".into());
        };
        if preview.fingerprint != self.current_fingerprint() {
            return Err("当前连接已变更，请取消并重新选择模型包".into());
        }
        self.capture_media_defaults()?;
        let Some(package) = self.catalog_modal.take().and_then(|m| m.package) else {
            return Err("模型包预览已关闭".into());
        };
        let total = package.workflows.len();
        for model in package.models {
            if let Some(previous) = self.profile.models.iter_mut().find(|m| m.id == model.id) {
                *previous = model;
            } else {
                self.profile.models.push(model);
            }
        }
        self.profile.workflows.extend(package.workflows);
        self.profile.sync_capabilities_from_models();
        Ok(total)
    }
}

fn show_error(s: &mut Studio, msg: String) {
    if let Some(f) = s.gen_ui.editor.as_mut() {
        f.status = msg.clone();
    }
    s.gen_ui.toasts.push_now(ToastKind::Error, msg, None);
}

pub(in crate::studio::services::settings) fn open(s: &mut Studio, tx: &mut Tx) {
    if s.gen_ui.saving.is_some() {
        show_error(s, "当前连接正在保存，请稍后再导入".into());
        return;
    }
    let Some(f) = form_mut(s) else {
        return;
    };
    let id = f.profile.id.clone();
    let fingerprint = f.current_fingerprint();
    tx.open_file(
        rune::FileDialogOptions {
            title: "导入 ComfyUI 模型包".into(),
            filters: vec![("模型与工作流 JSON".into(), vec!["json".into()])],
            confirm_label: Some("预览".into()),
            ..Default::default()
        },
        move |s: &mut Studio, reply, tx| {
            if s.gen_ui.saving.is_some() {
                return;
            }
            let Some(f) = form_mut(s) else { return };
            if f.profile.id != id || f.current_fingerprint() != fingerprint {
                return;
            }
            let result = match reply {
                Ok(Some(path)) => f.stage_package(&path),
                Ok(None) => return,
                Err(_) => Err("无法打开文件选择器".into()),
            };
            if let Err(err) = result {
                show_error(s, err);
            }
            tx.instant();
        },
    );
}

fn confirm(s: &mut Studio, tx: &mut Tx) {
    if s.gen_ui.saving.is_some() {
        return;
    }
    let Some(f) = form_mut(s) else {
        return;
    };
    match f.confirm_package() {
        Ok(n) => s.commit_models_feedback(format!("已导入 {n} 个模型工作流"), tx),
        Err(msg) => {
            if let Some(preview) = f.catalog_modal.as_mut().and_then(|m| m.package.as_mut()) {
                preview.error = Some(msg);
            }
        }
    }
}
