//! ComfyUI API graphs are trusted device settings. Calls can supply values
//! for named inputs only; model names, node classes and links stay fixed.
mod live;
mod progress;
#[cfg(test)]
mod progress_tests;

use crate::{
    Capability, Input, Profile, Result,
    client::{GenError, MediaKind, Reply, Wire},
    custom,
    settings::nonce,
    template::{self, Bindings},
};
use reqwest::multipart::Form;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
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
    pub(crate) fn check_graph(&self) -> Result<()> {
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

pub(crate) fn safe_path(name: &str, subfolder: &str) -> Result<()> {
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
async fn legacy_prompt(w: &Wire<'_>, input: &Input) -> std::result::Result<Value, GenError> {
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
    fill(
        graph,
        &Bindings {
            profile: w.p,
            input,
            extras: w.extras,
            images: &images,
            mask: mask.as_deref(),
        },
    )
    .map_err(|m| GenError::rejected("workflow_error", m))
}
pub async fn execute(
    w: &Wire<'_>,
    input: &Input,
    plan: Option<&crate::WorkflowPlan>,
) -> std::result::Result<Vec<u8>, GenError> {
    let (prompt, output) = if let Some(plan) = plan {
        let (graph, node) = crate::flow::build_prompt(w, input, plan).await?;
        (graph, Some(node))
    } else {
        (legacy_prompt(w, input).await?, None)
    };
    let cid = nonce().map_err(|m| GenError::rejected("nonce_error", m))?;
    let feed = live::Feed::open(w, format!("paida-{cid}"), &prompt).await;
    let post = w
        .post("/prompt")
        .map_err(|m| GenError::rejected("invalid_path", m))?;
    let val = w
        .metadata_checked(post.json(&json!({"prompt":prompt,"client_id":feed.client_id()})))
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
    // Drive events and history in the same cancellable future. A WS
    // terminal message wakes the next GET but never replaces it. Keep an
    // in-flight GET (including its transient-error backoff) across events.
    let path = format!("/history/{id}");
    let updates = feed.listen(w, &id);
    tokio::pin!(updates);
    let mut streaming = true;
    let mut settling = 0;
    // A very long configured interval should not leave older HTTP-only
    // installations without a single history check before their deadline.
    let poll_interval = w.p.poll_ms.min(w.p.timeout_seconds * 500);
    loop {
        if settling > 0 {
            // execution_success can be sent just before ComfyUI commits
            // history. Recheck promptly even with a long regular poll interval.
            tokio::time::sleep(std::time::Duration::from_millis(w.p.poll_ms.min(450))).await;
            settling -= 1;
        } else {
            tokio::select! {
                _ = tokio::time::sleep(std::time::Duration::from_millis(poll_interval)) => (),
                _ = &mut updates, if streaming => {
                    streaming = false;
                    settling = 2;
                }
            }
        }
        let poll = w.poll_get(&path);
        tokio::pin!(poll);
        let reply = tokio::select! {
            result = &mut poll => result,
            _ = &mut updates, if streaming => {
                streaming = false;
                settling = 2;
                poll.await
            }
        }?;
        let value = match reply {
            Reply::Json(v) => v,
            Reply::Bytes(_) => {
                return Err(GenError::unknown(
                    "invalid_json",
                    "ComfyUI 历史记录格式异常",
                ));
            }
        };
        let kind = if input.capability.video() {
            MediaKind::Video
        } else {
            MediaKind::Image
        };
        if let Some(bytes) =
            result_from_history(w, &id, &value, Some(kind), output.as_deref()).await?
        {
            return Ok(bytes);
        }
    }
}

/// Older receipt callers did not carry the original job capability. Only infer
/// a kind when the actual model (or uncatalogued workflow) is unambiguous.
pub(crate) fn recovery_kind(
    profile: &Profile,
    model: &str,
    capability: Option<Capability>,
) -> std::result::Result<Option<MediaKind>, GenError> {
    let model = profile.models.iter().find(|m| m.id == model);
    let mut image = false;
    let mut video = false;
    for &cap in &profile.capabilities {
        if capability.is_some_and(|expected| expected != cap)
            || model.is_some_and(|m| !m.capabilities.contains(&cap))
        {
            continue;
        }
        image |= cap.image();
        video |= cap.video();
    }
    match (image, video) {
        (true, false) => Ok(Some(MediaKind::Image)),
        (false, true) => Ok(Some(MediaKind::Video)),
        (true, true) => Ok(None),
        (false, false) => Err(GenError::rejected(
            "unsupported_capability",
            "当前工作流不支持原任务的媒体类型，未查询或下载",
        )),
    }
}

/// Both polling and a later GET-only reconciliation must choose the same asset.
pub(crate) async fn result_from_history(
    w: &Wire<'_>,
    id: &str,
    history: &Value,
    expected: Option<MediaKind>,
    output_node: Option<&str>,
) -> std::result::Result<Option<Vec<u8>>, GenError> {
    let typed = w.p.workflows.iter().any(|f| f.model_id == w.active_model());
    let allowed = if let Some(id) = output_node {
        BTreeSet::from([id.to_owned()])
    } else if typed {
        // Reconciliation is GET-only. Historical versions may be disabled.
        // Filter by the original model and media kind, then require exactly
        // one matching node in this job's outputs, never today's default.
        let ids =
            w.p.workflows
                .iter()
                .filter(|f| {
                    f.model_id == w.active_model()
                        && expected.is_none_or(|k| f.capability.video() == (k == MediaKind::Video))
                })
                .filter_map(|f| crate::flow::output_id(f).ok())
                .collect::<BTreeSet<_>>();
        if ids.is_empty() {
            return Err(GenError::rejected(
                "missing_workflow",
                "找不到原工作流输出，请保留历史版本后再恢复",
            ));
        }
        ids
    } else {
        let wf =
            w.p.workflow
                .as_ref()
                .ok_or_else(|| GenError::rejected("missing_workflow", "没有指定工作流"))?;
        wf.output_node.iter().cloned().collect()
    };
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
        if !allowed.is_empty() && !allowed.contains(node) {
            continue;
        }
        for field in ["videos", "gifs", "images"] {
            if expected == Some(MediaKind::Image) && field != "images" {
                continue;
            }
            for asset in out[field].as_array().into_iter().flatten() {
                let Some(name) = asset["filename"].as_str() else {
                    continue;
                };
                let kind = asset["type"].as_str().unwrap_or("output");
                if kind != "output" && !(kind == "temp" && !allowed.is_empty()) {
                    continue;
                }
                let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
                let media = match ext.as_str() {
                    "mp4" | "mov" | "webm" | "m4v" | "mkv" => MediaKind::Video,
                    "jpg" | "jpeg" | "png" | "webp" => MediaKind::Image,
                    _ => continue,
                };
                if expected.is_none_or(|wanted| media == wanted) {
                    files.push((
                        node,
                        name,
                        asset["subfolder"].as_str().unwrap_or(""),
                        kind,
                        media,
                    ));
                }
            }
        }
    }
    let &(node, name, folder, kind, media) = files.first().ok_or_else(|| {
        GenError::unknown(
            "no_matching_output",
            "没有匹配的 ComfyUI 输出，请检查保存节点或输出编号",
        )
    })?;
    if files
        .iter()
        .any(|(other, _, _, _, kind)| *other != node || *kind != media)
    {
        return Err(GenError::unknown(
            "multiple_outputs",
            "工作流有多个结果节点，请在配置指定 output_node",
        ));
    }
    safe_path(name, folder).map_err(|m| GenError::unknown("invalid_output_name", m))?;
    let req = w
        .get("/view")
        .map_err(|m| GenError::unknown("invalid_path", m))?
        .query(&[("filename", name), ("subfolder", folder), ("type", kind)]);
    let bytes = w
        .fetch(req)
        .await
        .map_err(|m| GenError::unknown("download_failed", m))?;
    // Keep the receipt pending through an interrupted asset transfer.
    w.mark_succeeded();
    Ok(Some(bytes))
}
