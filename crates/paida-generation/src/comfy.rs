//! ComfyUI API graphs are trusted device settings. Calls can supply values
//! for named inputs only; model names, node classes and links stay fixed.
use crate::{
    Capability, Input, Profile, Result,
    client::{GenError, Reply, Wire},
    custom,
    settings::nonce,
    template::{self, Bindings},
};
use reqwest::multipart::Form;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Workflow {
    pub graph: Value,
    #[serde(default)]
    pub bindings: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub output_node: Option<String>,
}
impl Workflow {
    pub fn import(value: Value) -> Result<Self> {
        let wf = if value.get("graph").is_some() {
            serde_json::from_value(value).map_err(|_| "工作流绑定格式不正确")?
        } else {
            let graph = if value.get("prompt").is_some_and(Value::is_object)
                && value.get("class_type").is_none()
            {
                value["prompt"].clone()
            } else {
                value
            };
            Self {
                graph,
                bindings: BTreeMap::new(),
                output_node: None,
            }
        };
        wf.check_graph()?;
        Ok(wf)
    }
    fn check_graph(&self) -> Result<()> {
        let nodes = self
            .graph
            .as_object()
            .ok_or("请导出 ComfyUI API 格式的工作流")?;
        if nodes.is_empty()
            || nodes.len() > 2500
            || nodes
                .values()
                .any(|n| !n["class_type"].is_string() || !n["inputs"].is_object())
        {
            return Err("请导入 ComfyUI 的 API 格式，普通画布文件不能直接提交".into());
        }
        if let Some(id) = &self.output_node
            && !nodes.contains_key(id)
        {
            return Err("找不到指定的输出节点".into());
        }
        Ok(())
    }
    pub fn validate(&self, profile: &Profile) -> Result<()> {
        self.check_graph()?;
        let picture_caps: Vec<Capability> = profile
            .capabilities
            .iter()
            .copied()
            .filter(|c| c.picture())
            .collect();
        if picture_caps.is_empty() {
            return Err("ComfyUI 工作流仅支持图片或视频能力".into());
        }
        for cap in picture_caps {
            self.prepare(cap, if cap.reference() { 1 } else { 0 }, false)?;
        }
        Ok(())
    }
    pub(crate) fn prepare(&self, cap: Capability, count: usize, strict: bool) -> Result<Value> {
        if !cap.picture() {
            return Err("ComfyUI 工作流仅支持图片或视频能力".into());
        }
        let mut graph = self.graph.clone();
        let mut assigned = BTreeSet::new();
        for (key, slots) in &self.bindings {
            for slot in slots {
                let (node, k) = slot.split_once('.').ok_or("绑定需要使用 节点编号.输入名")?;
                let current = graph
                    .get_mut(node)
                    .and_then(|s| s.get_mut("inputs"))
                    .and_then(|s| s.get_mut(k))
                    .ok_or("工作流不存在指定的节点输入")?;
                if current.is_array() || !assigned.insert(slot) {
                    return Err("不能覆盖连线或重复绑定同一个输入".into());
                }
                *current = Value::String(format!("{{{{{key}}}}}"));
            }
        }
        let before = keys(&graph);
        if !before.contains("prompt") {
            let nodes = graph.as_object().unwrap();
            let mut positive = BTreeSet::new();
            let mut text = BTreeSet::new();
            for (id, n) in nodes {
                if let Some(target) = n["inputs"]["positive"].get(0).and_then(Value::as_str)
                    && nodes
                        .get(target)
                        .is_some_and(|n| n["inputs"]["text"].is_string())
                {
                    positive.insert(target.to_string());
                }
                if n["class_type"] == "CLIPTextEncode" && n["inputs"]["text"].is_string() {
                    let label = title(n);
                    if !label.contains("negative") && !label.contains("负面") {
                        text.insert(id.to_string());
                        if label.contains("positive") || label.contains("正面") {
                            positive.insert(id.to_string());
                        }
                    }
                }
            }
            let candidates = if positive.is_empty() { text } else { positive };
            if candidates.len() != 1 {
                return Err("请在工作流中明确绑定正面提示词 {{prompt}}".into());
            }
            let idx = candidates.first().unwrap();
            graph[idx]["inputs"]["text"] = json!("{{prompt}}");
        }
        if cap.reference() {
            let mut sources = Vec::new();
            let mut masks = Vec::new();
            for (id, n) in graph.as_object().unwrap() {
                if !n["inputs"]["image"].is_string()
                    || template::token(&n["inputs"]["image"]).is_some()
                {
                    continue;
                }
                if n["class_type"] == "LoadImageMask"
                    || (n["class_type"] == "LoadImage"
                        && (title(n).contains("mask") || title(n).contains("蒙版")))
                {
                    masks.push(id.clone())
                } else if n["class_type"] == "LoadImage" {
                    sources.push(id.clone())
                }
            }
            if !before.contains("image")
                && !before.contains("image_0")
                && !before.contains("images")
            {
                if sources.len() != 1 {
                    return Err("请明确绑定工作流的参考图输入，例如 {{image_0}}".into());
                }
                graph[&sources[0]]["inputs"]["image"] = json!("{{image}}");
            }
            if cap.mask() && !before.contains("mask") {
                if masks.len() != 1 {
                    return Err("局部编辑和全景扩展需要单独的 {{mask}} 输入".into());
                }
                graph[&masks[0]]["inputs"]["image"] = json!("{{mask}}");
            }
        }
        let after = keys(&graph);
        if strict {
            if (0..count).any(|index| {
                !after.contains("images")
                    && !(index == 0 && after.contains("image"))
                    && !after.contains(&format!("image_{index}"))
            }) {
                return Err("工作流未绑定全部参考图，未上传".into());
            }
            if after
                .iter()
                .any(|k| matches!(k.as_str(), "image_base64" | "mask_base64"))
            {
                return Err("ComfyUI 输入应使用已上传的图片名".into());
            }
        }
        Ok(graph)
    }
}
fn title(v: &Value) -> String {
    v["_meta"]["title"].as_str().unwrap_or("").to_lowercase()
}
fn keys(graph: &Value) -> BTreeSet<String> {
    let mut k = Vec::new();
    for n in graph.as_object().unwrap().values() {
        template::variables(&n["inputs"], &mut k);
    }
    k.into_iter().map(str::to_owned).collect()
}

fn safe_path(name: &str, subfolder: &str) -> Result<()> {
    if name.is_empty()
        || name.contains(['/', '\\', '\0'])
        || matches!(name, "." | "..")
        || subfolder.starts_with('/')
        || subfolder.contains(['\\', '\0'])
        || subfolder.split('/').any(|v| matches!(v, ".." | "."))
    {
        return Err("服务返回无效的素材名称".into());
    }
    Ok(())
}
async fn upload(w: &Wire<'_>, raw: &[u8]) -> Result<String> {
    let file = format!("paida-{}.png", nonce()?);
    let form = Form::new()
        .part("image", custom::part(raw, &file)?)
        .text("type", "input")
        .text("overwrite", "false");
    let val = w.metadata(w.post("/upload/image")?.multipart(form)).await?;
    let name = val["name"].as_str().ok_or("上传图片后没有返回名称")?;
    let folder = val["subfolder"].as_str().unwrap_or("");
    safe_path(name, folder)?;
    Ok(if folder.is_empty() {
        name.into()
    } else {
        format!("{folder}/{name}")
    })
}
pub(crate) fn fill(mut graph: Value, values: &Bindings<'_>) -> Result<Value> {
    for node in graph.as_object_mut().unwrap().values_mut() {
        node["inputs"] = values.fill(&node["inputs"])?;
    }
    Ok(graph)
}
pub async fn execute(w: &Wire<'_>, input: &Input) -> std::result::Result<Vec<u8>, GenError> {
    if !input.capability.picture() {
        return Err(GenError::rejected(
            "unsupported_capability",
            "ComfyUI 工作流仅支持图片或视频能力",
        ));
    }
    let wf =
        w.p.workflow
            .as_ref()
            .ok_or_else(|| GenError::rejected("missing_workflow", "没有指定工作流"))?;
    let graph = wf
        .prepare(input.capability, input.images.len(), true)
        .map_err(|m| GenError::rejected("workflow_error", m))?;
    let mut images = Vec::new();
    for bytes in &input.images {
        w.note("上传参考图", None);
        images.push(
            upload(w, bytes)
                .await
                .map_err(|m| GenError::rejected("upload_failed", m))?,
        );
    }
    let mask = if let Some(bytes) = &input.mask {
        w.note("上传蒙版", None);
        Some(
            upload(w, bytes)
                .await
                .map_err(|m| GenError::rejected("upload_failed", m))?,
        )
    } else {
        None
    };
    let prompt = fill(
        graph,
        &Bindings {
            profile: w.p,
            input,
            extras: w.extras,
            images: &images,
            mask: mask.as_deref(),
        },
    )
    .map_err(|m| GenError::rejected("workflow_error", m))?;
    let cid = nonce().map_err(|m| GenError::rejected("nonce_error", m))?;
    let post = w
        .post("/prompt")
        .map_err(|m| GenError::rejected("invalid_path", m))?;
    let val = w
        .metadata_checked(post.json(&json!({"prompt":prompt,"client_id":format!("paida-{cid}")})))
        .await?;
    let id = w
        .accepted(
            val["prompt_id"]
                .as_str()
                .ok_or_else(|| {
                    GenError::unknown("missing_prompt_id", "ComfyUI 未返回 prompt_id，未自动重发")
                })?
                .into(),
        )
        .map_err(|m| GenError::unknown("invalid_job_id", m))?;
    loop {
        w.pause().await;
        let value = match w.poll_get(&format!("/history/{id}")).await? {
            Reply::Json(v) => v,
            Reply::Bytes(_) => {
                return Err(GenError::unknown(
                    "invalid_json",
                    "ComfyUI 历史记录格式异常",
                ));
            }
        };
        let Some(job) = value.get(&id) else {
            w.note("ComfyUI 排队或执行中", None);
            continue;
        };
        let state = job["status"]["status_str"].as_str().unwrap_or("");
        if matches!(
            state,
            "error" | "failed" | "interrupted" | "cancelled" | "canceled"
        ) {
            w.mark_failed();
            return Err(GenError::unknown(
                "remote_failed",
                "ComfyUI 工作流执行失败或已停止",
            ));
        }
        if job["status"]["completed"] == false {
            continue;
        }
        let outputs = job["outputs"]
            .as_object()
            .ok_or_else(|| GenError::unknown("no_output", "ComfyUI 任务没有输出"))?;
        let wanted: &[&str] = if input.capability.video() {
            &["videos", "gifs", "images"]
        } else {
            &["images"]
        };
        let mut files = Vec::new();
        for (node, out) in outputs {
            if wf.output_node.as_ref().is_some_and(|v| v != node) {
                continue;
            }
            for field in wanted {
                for asset in out[*field].as_array().into_iter().flatten() {
                    let Some(name) = asset["filename"].as_str() else {
                        continue;
                    };
                    let kind = asset["type"].as_str().unwrap_or("output");
                    if kind != "output" && !(kind == "temp" && wf.output_node.is_some()) {
                        continue;
                    }
                    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
                    let media = if input.capability.video() {
                        matches!(ext.as_str(), "mp4" | "mov" | "webm" | "m4v" | "mkv")
                    } else {
                        matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp")
                    };
                    if media {
                        files.push((node, name, asset["subfolder"].as_str().unwrap_or(""), kind));
                    }
                }
            }
        }
        let &(node, name, folder, kind) = files.first().ok_or_else(|| {
            GenError::unknown(
                "no_matching_output",
                "没有匹配的 ComfyUI 输出，请检查保存节点或输出编号",
            )
        })?;
        if files.iter().any(|(other, _, _, _)| *other != node) {
            return Err(GenError::unknown(
                "multiple_outputs",
                "工作流有多个结果节点，请在配置指定 output_node",
            ));
        }
        safe_path(name, folder).map_err(|m| GenError::unknown("invalid_output_name", m))?;
        w.mark_succeeded();
        let req = w
            .get("/view")
            .map_err(|m| GenError::unknown("invalid_path", m))?
            .query(&[("filename", name), ("subfolder", folder), ("type", kind)]);
        return w
            .fetch(req)
            .await
            .map_err(|m| GenError::unknown("download_failed", m));
    }
}

pub async fn recover(
    w: &Wire<'_>,
    id: &str,
    history: &Value,
) -> std::result::Result<Option<Vec<u8>>, GenError> {
    let wf =
        w.p.workflow
            .as_ref()
            .ok_or_else(|| GenError::rejected("missing_workflow", "没有指定工作流"))?;
    let Some(job) = history.get(id) else {
        return Ok(None);
    };
    let state = job["status"]["status_str"].as_str().unwrap_or("");
    if matches!(
        state,
        "error" | "failed" | "interrupted" | "cancelled" | "canceled"
    ) {
        w.mark_failed();
        return Err(GenError::unknown(
            "remote_failed",
            "ComfyUI 工作流执行失败或已停止",
        ));
    }
    if job["status"]["completed"] == false {
        return Ok(None);
    }
    let outputs = job["outputs"]
        .as_object()
        .ok_or_else(|| GenError::unknown("no_output", "ComfyUI 任务没有输出"))?;
    let mut files = Vec::new();
    for (node, out) in outputs {
        if wf.output_node.as_ref().is_some_and(|v| v != node) {
            continue;
        }
        for field in ["videos", "gifs", "images"] {
            for asset in out[field].as_array().into_iter().flatten() {
                let Some(name) = asset["filename"].as_str() else {
                    continue;
                };
                let kind = asset["type"].as_str().unwrap_or("output");
                if kind != "output" && !(kind == "temp" && wf.output_node.is_some()) {
                    continue;
                }
                let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
                if matches!(
                    ext.as_str(),
                    "mp4" | "mov" | "webm" | "m4v" | "mkv" | "jpg" | "jpeg" | "png" | "webp"
                ) {
                    files.push((node, name, asset["subfolder"].as_str().unwrap_or(""), kind));
                }
            }
        }
    }
    let &(node, name, folder, kind) = files.first().ok_or_else(|| {
        GenError::unknown(
            "no_matching_output",
            "没有匹配的 ComfyUI 输出，请检查保存节点或输出编号",
        )
    })?;
    if files.iter().any(|(other, _, _, _)| *other != node) {
        return Err(GenError::unknown(
            "multiple_outputs",
            "工作流有多个结果节点，请在配置指定 output_node",
        ));
    }
    safe_path(name, folder).map_err(|m| GenError::unknown("invalid_output_name", m))?;
    w.mark_succeeded();
    let req = w
        .get("/view")
        .map_err(|m| GenError::unknown("invalid_path", m))?
        .query(&[("filename", name), ("subfolder", folder), ("type", kind)]);
    let bytes = w
        .fetch(req)
        .await
        .map_err(|m| GenError::unknown("download_failed", m))?;
    Ok(Some(bytes))
}
