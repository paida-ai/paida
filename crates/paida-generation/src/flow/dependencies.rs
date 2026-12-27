//! Device operator action only. Reads a single fixed route. Project requests
//! cannot name hosts, upload data, submit graphs or trigger model downloads.
use super::*;
use crate::{
    Driver, Profile,
    client::{Wire, event_loop, json_echoes_secret},
};
use std::{collections::BTreeSet, time::Duration};

pub fn check_dependencies(profile: &Profile, preset: &WorkflowPreset) -> Result<Vec<String>> {
    if profile.driver != Driver::Comfyui {
        return Err("请选择 ComfyUI 连接".into());
    }
    crate::settings::validate_connection(profile)?;
    if preset.workflow.is_none() && preset.analysis.is_none() {
        return Err("请先导入工作流".into());
    }
    if tokio::runtime::Handle::try_current().is_ok() {
        return Err("请在独立的设置工作线程检查节点目录".into());
    }
    let runtime = event_loop().map_err(|e| e.message)?;
    runtime.block_on(async {
        let wire = Wire::new(
            profile,
            false,
            &|_| {},
            None,
            None,
            String::new(),
            None,
            None,
        )
        .map_err(|e| e.message)?;
        let get = wire.get("/object_info")?;
        let mut secs = profile.timeout_seconds;
        secs = secs.clamp(1, 30);
        let catalogue = tokio::time::timeout(Duration::from_secs(secs), wire.metadata(get))
            .await
            .map_err(|_| "读取节点目录超时")?
            .map_err(|_| "无法读取 ComfyUI 节点目录，请检查服务地址和访问权限")?;
        if json_echoes_secret(&catalogue, wire.secret()) {
            return Err("服务目录异常，已拦截疑似凭据回显".into());
        }
        check_dependency_catalogue(preset, &catalogue)
    })
}

fn weight_field(name: &str) -> bool {
    matches!(
        name,
        "unet_name"
            | "ckpt_name"
            | "clip_name"
            | "clip_name1"
            | "clip_name2"
            | "clip_name3"
            | "vae_name"
            | "lora_name"
            | "upscaler_model"
            | "control_net_name"
            | "upscale_model"
            | "model_name"
    )
}
fn options<'a>(descriptor: &'a Value, key: &str) -> Option<&'a [Value]> {
    let input = descriptor.get("input")?;
    let def = input["required"]
        .get(key)
        .or_else(|| input["optional"].get(key))?;
    let values = def[0].as_array().or_else(|| def[1]["options"].as_array())?;
    Some(values)
}

fn check_file(catalogue: &Value, hint: &WeightHint, issues: &mut BTreeSet<String>) {
    let Some(descriptor) = catalogue.get(&hint.class_type) else {
        return;
    };
    let message = match options(descriptor, &hint.input) {
        Some(names) => {
            if names
                .iter()
                .filter_map(Value::as_str)
                .any(|file| sha256_hex(file.as_bytes()) == hint.name_digest)
            {
                return;
            }
            "找不到与工作流完全匹配的模型文件"
        }
        None => "服务没有给出模型文件目录，需人工核对",
    };
    issues.insert(format!(
        "节点 {} 的 {} · {}",
        hint.node, hint.input, message
    ));
}

/// Offline reconciliation for cached object_info data. Diagnostics never
/// contain arbitrary response messages, selected model files or prompt text.
pub fn check_dependency_catalogue(
    preset: &WorkflowPreset,
    catalogue: &Value,
) -> Result<Vec<String>> {
    let info = catalogue
        .as_object()
        .filter(|obj| !obj.is_empty())
        .ok_or("服务没有返回可识别的节点目录")?;
    let mut classes = BTreeSet::new();
    let mut weights = Vec::new();
    let mut issues = BTreeSet::new();
    if let Some(wf) = &preset.workflow {
        let active = graph::active(wf, preset.capability)?;
        for (id, node) in active.as_object().ok_or("无效工作流图")? {
            let class = node["class_type"].as_str().ok_or("无效节点类型")?;
            if !analysis::known_class(class) {
                return Err("工作流含有未识别的自定义节点类型".into());
            }
            classes.insert(class.to_owned());
            let inputs = node["inputs"].as_object().ok_or("节点缺少输入")?;
            for (key, value) in inputs {
                if weight_field(key)
                    && let Some(filename) = value.as_str()
                    && !matches!(filename, "" | "none" | "None" | "default")
                {
                    weights.push(WeightHint {
                        node: id.clone(),
                        class_type: class.into(),
                        input: key.clone(),
                        name_digest: sha256_hex(filename.as_bytes()),
                    });
                }
            }
            if let Some(required) = catalogue[class]["input"]["required"].as_object() {
                let missing = required
                    .keys()
                    .filter(|key| {
                        !inputs.contains_key(*key)
                            && !inputs.keys().any(|name| {
                                name.split_once('.')
                                    .is_some_and(|(base, _)| base == key.as_str())
                            })
                    })
                    .count();
                if missing > 0 {
                    issues.insert(format!(
                        "节点 {id} 缺少 {missing} 个服务要求的输入，请核对节点版本"
                    ));
                }
            }
        }
    } else if let Some(report) = &preset.analysis {
        for class in &report.required_classes {
            if !analysis::known_class(class) {
                return Err("无法识别画布的依赖类型".into());
            }
            classes.insert(class.clone());
        }
        for weight in &report.weight_hints {
            if graph::node_id(&weight.node)
                && weight_field(&weight.input)
                && classes.contains(&weight.class_type)
            {
                weights.push(weight.clone());
            }
        }
        issues.insert("以上为画布候选依赖。配对 API 图后请重新检查。".into());
    } else {
        return Err("请先导入工作流".into());
    }
    if classes.is_empty() {
        return Err("未能确认连接到输出的节点，请配对 API 版本".into());
    }
    for class in classes {
        if !info.get(&class).is_some_and(Value::is_object) {
            issues.insert(format!("服务缺少节点类型 {class}"));
        }
    }
    for weight in weights {
        check_file(catalogue, &weight, &mut issues);
    }
    let mut messages = issues.into_iter().take(128).collect::<Vec<_>>();
    if messages.len() == 128 {
        messages.push("依赖异常较多，仅显示前 128 项。".into());
    }
    Ok(messages)
}
