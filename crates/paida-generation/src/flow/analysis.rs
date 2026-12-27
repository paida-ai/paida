//! Analysis only. A ComfyUI editing document is not an execution graph.
//! Resolve in-memory links (including editor Set/Get relays) before looking
//! for candidates. No untrusted widget text is persisted or evaluated.
use super::*;
use crate::template::text_id;
use std::collections::{BTreeMap, BTreeSet};

const H3_REFERENCE_NOTICE: &str =
    "此 H3 工作流使用全能参考节点，未检测到首尾帧锚点。使用首尾帧需另配工作流。";

impl WorkflowAnalysis {
    /// Keep saved reports and their fingerprints intact when showing older imports.
    pub fn display_warnings(&self) -> impl Iterator<Item = &str> {
        self.warnings.iter().map(|warning| match warning.as_str() {
            "这是 H3 参考图，没有首尾帧锚点。需另行配对首尾帧工作流。" => {
                H3_REFERENCE_NOTICE
            }
            other => other,
        })
    }
}

type Nodes<'a> = BTreeMap<String, &'a Value>;
type Edges = BTreeMap<String, BTreeMap<String, String>>;

fn identifier(v: &Value) -> Option<String> {
    text_id(v).filter(|s| graph::node_id(s))
}
fn class(node: &Value) -> &str {
    node["type"].as_str().unwrap_or_default()
}
fn relay(node: &Value) -> Option<&str> {
    node["widgets_values"]
        .get(0)?
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 256)
}
pub(super) fn known_class(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.chars()
            .all(|c| c.is_alphanumeric() || "_.: -+()".contains(c))
}
fn ports<'a>(edges: &'a Edges, id: &str) -> impl Iterator<Item = (&'a String, &'a String)> {
    edges.get(id).into_iter().flatten()
}
fn source<'a>(edges: &'a Edges, id: &str, key: &str) -> Option<&'a String> {
    edges.get(id)?.get(key)
}
fn connect(nodes: &Nodes<'_>, links: &[Value], report: &mut WorkflowAnalysis) -> Edges {
    let mut edges = Edges::new();
    let mut bad = 0;
    // Dynamic editor inputs may move. Resolve a link by its ID without
    // repeatedly scanning the port list of a large imported document.
    let mut named_ports = BTreeMap::new();
    for (id, node) in nodes {
        for port in node["inputs"].as_array().into_iter().flatten() {
            if let Some(key) = identifier(&port["link"]) {
                named_ports.insert((id.as_str(), key), port);
            }
        }
    }
    for link in links {
        let (id, origin, destination, index) = if link.is_array() {
            (&link[0], &link[1], &link[3], &link[4])
        } else {
            (
                &link["id"],
                &link["origin_id"],
                &link["target_id"],
                &link["target_slot"],
            )
        };
        let (Some(src), Some(dest), Some(i)) =
            (identifier(origin), identifier(destination), index.as_u64())
        else {
            bad += 1;
            continue;
        };
        let Some(node) = nodes.get(&dest).filter(|_| nodes.contains_key(&src)) else {
            bad += 1;
            continue;
        };
        let inputs = node
            .get("inputs")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let port = inputs
            .get(i as usize)
            .filter(|v| v["link"].is_null() || v["link"] == *id)
            .or_else(|| named_ports.get(&(dest.as_str(), identifier(id)?)).copied());
        let Some(name) = port
            .and_then(|v| v["name"].as_str())
            .filter(|v| known_class(v))
        else {
            bad += 1;
            continue;
        };
        if edges
            .entry(dest)
            .or_default()
            .insert(name.into(), src)
            .is_some()
        {
            bad += 1;
        }
    }
    let mut setters = BTreeMap::new();
    for (id, n) in nodes {
        if class(n) != "SetNode" {
            continue;
        }
        let Some(key) = relay(n) else { continue };
        let upstream = edges
            .get(id)
            .filter(|links| links.len() == 1)
            .and_then(|links| links.values().next())
            .cloned();
        if setters.insert(key, upstream).is_some() {
            setters.insert(key, None);
            bad += 1;
        }
    }
    let mut resolved = 0;
    for map in edges.values_mut() {
        for parent in map.values_mut() {
            let mut depth = 0;
            while let Some(n) = nodes.get(parent).filter(|n| class(n) == "GetNode") {
                let source = relay(n)
                    .and_then(|name| setters.get(name))
                    .and_then(Option::as_ref);
                let Some(upstream) = source.filter(|_| depth < 32) else {
                    bad += 1;
                    break;
                };
                parent.clone_from(upstream);
                depth += 1;
                resolved += 1;
            }
        }
    }
    if resolved > 0 {
        report.hints.push(format!(
            "已追踪 {resolved} 条 Set/Get 中继，绑定候选指向上游加载节点。"
        ));
    }
    if bad > 0 {
        report.warnings.push(format!(
            "{bad} 处连线或中继无法可靠还原，请用 API 版本确认。"
        ));
    }
    edges
}

fn weight(id: &str, n: &Value) -> Option<WeightHint> {
    let field = match class(n) {
        "UNETLoader" => "unet_name",
        "CLIPLoader" => "clip_name",
        "LoraLoader" | "LoraLoaderModelOnly" => "lora_name",
        "VAELoader" => "vae_name",
        "CheckpointLoaderSimple" => "ckpt_name",
        "SelfLiftAvatarH3Sampler" => "upscaler_model",
        _ => return None,
    };
    // A candidate for comparison only. Do not infer widget indexes, take
    // action on a filename or bind this value into any execution graph.
    let values = &n["widgets_values"];
    let name = if let Some(d) = values.as_object() {
        d.get(field)?.as_str()?
    } else {
        let mut candidates = values
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| {
                s.ends_with(".safetensors")
                    || s.ends_with(".ckpt")
                    || s.ends_with(".gguf")
                    || s.ends_with(".pth")
            });
        let first = candidates.next()?;
        if candidates.next().is_some() {
            return None;
        }
        first
    };
    Some(WeightHint {
        node: id.to_owned(),
        class_type: class(n).to_owned(),
        input: field.to_owned(),
        name_digest: sha256_hex(name.as_bytes()),
    })
}

fn source_slot(
    nodes: &Nodes<'_>,
    src: &str,
    kind: SlotKind,
    optional: Option<String>,
) -> Option<WorkflowSlot> {
    let (t, k) = graph::loader(class(nodes.get(src)?))?;
    if t != kind && !(matches!(kind, SlotKind::First | SlotKind::Last) && t == SlotKind::Image) {
        return None;
    }
    Some(WorkflowSlot {
        kind,
        target: format!("{src}.{k}"),
        required: optional.is_none(),
        optional_inputs: optional.into_iter().collect(),
    })
}

fn h3_hints(id: &str, nodes: &Nodes<'_>, edges: &Edges, report: &mut WorkflowAnalysis) {
    if let Some(src) = source(edges, id, "prompt")
        && class(nodes[src]) == "PrimitiveStringMultiline"
    {
        report
            .hints
            .push(format!("提示词来自 {src}.value，经连线接入 {id}.prompt。"));
    }
    if let Some(src) = source(edges, id, "width")
        && source(edges, id, "height") == Some(src)
        && class(nodes[src]) == "ResolutionSelector"
    {
        report.hints.push(format!(
            "宽高由节点 {src} 的比例和像素档位控制，忽略节点 {id} 的缓存尺寸。"
        ));
    }
    if let Some(calc) = source(edges, id, "length")
        && class(nodes[calc]) == "ComfyMathExpression"
    {
        if let Some(duration) = source(edges, calc, "values.a")
            && class(nodes[duration]) == "PrimitiveFloat"
        {
            report.hints.push(format!(
                "时长候选 {duration}.value → {calc} → {id}.length。需在 API 图核实帧数换算。"
            ));
        }
        report
            .warnings
            .push("原图包含表达式，拍嗒不会解析执行其中的脚本。".into());
    }
    if class(nodes[id]) == "MiniMaxH3ImageToVideo" {
        for (name, kind) in [
            ("first_frame", SlotKind::First),
            ("last_frame", SlotKind::Last),
        ] {
            if let Some(src) = source(edges, id, name)
                && let Some(slot) = source_slot(nodes, src, kind, None)
            {
                report.sources.push(slot);
            }
        }
    } else {
        for (kind, key, max) in [
            (SlotKind::Image, "image", 9),
            (SlotKind::Video, "video", 3),
            (SlotKind::Audio, "audio", 3),
        ] {
            for i in 0..max {
                let input = format!("ref_{key}s.ref_{key}_{i}");
                if let Some(src) = source(edges, id, &input)
                    && let Some(slot) = source_slot(nodes, src, kind, Some(format!("{id}.{input}")))
                {
                    report.sources.push(slot);
                }
            }
        }
        if !ports(edges, id).any(|(k, _)| k.starts_with("ref_video_audios.")) {
            report
                .hints
                .push("参考视频原声未接入。环境声音频走独立输入。".into());
        }
    }
}

pub(super) fn canvas(value: &Value) -> Result<WorkflowAnalysis> {
    let list = value["nodes"].as_array().ok_or("画布缺少节点列表")?;
    let links = value["links"].as_array().ok_or("画布缺少连线列表")?;
    let groups = value["groups"].as_array().map_or(0, Vec::len);
    if list.is_empty() || list.len() > 2500 || links.len() > 50_000 || groups > 2500 {
        return Err("画布为空或超过分析大小限制".into());
    }
    let mut a = WorkflowAnalysis {
        nodes: list.len(),
        links: links.len(),
        groups,
        source_fingerprint: sha256_hex(&serde_json::to_vec(value).map_err(|_| "无法读取画布")?),
        ..Default::default()
    };
    let mut nodes = Nodes::new();
    let mut outputs = Vec::new();
    let mut excluded = 0;
    for n in list {
        let Some(id) = identifier(&n["id"]) else {
            excluded += 1;
            continue;
        };
        if nodes.insert(id.clone(), n).is_some() {
            return Err("画布含有重复节点编号".into());
        }
        if graph::output_kind(class(n)).is_some() && n["mode"].as_i64().unwrap_or(0) == 0 {
            outputs.push(id);
        }
    }
    if excluded > 0
        || value["definitions"]["subgraphs"]
            .as_array()
            .is_some_and(|s| !s.is_empty())
    {
        a.warnings
            .push("有未知编号或子图，需导入已展开的 API 图后核实。".into());
    }
    if outputs.len() == 1 {
        a.output_node = outputs.first().cloned();
    } else {
        a.warnings
            .push("未识别唯一输出节点，请在 API 图中手动指定最终成片。".into());
    }
    let edges = connect(&nodes, links, &mut a);
    let mut seen = BTreeSet::new();
    let mut classes = BTreeSet::new();
    let mut unknown = 0;
    while let Some(id) = outputs.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        let n = nodes[&id];
        if n["mode"].as_i64().unwrap_or(0) != 0 || !known_class(class(n)) {
            unknown += 1;
            continue;
        }
        if !matches!(
            class(n),
            "GetNode" | "SetNode" | "Note" | "MarkdownNote" | "Reroute"
        ) {
            classes.insert(class(n).to_owned());
        }
        if let Some(w) = weight(&id, n) {
            a.weight_hints.push(w);
        }
        match class(n) {
            "MiniMaxH3ReferenceToVideo" | "MiniMaxH3ImageToVideo" => {
                h3_hints(&id, &nodes, &edges, &mut a)
            }
            "SelfLiftAvatarH3Sampler" => a.hints.push(format!(
                "SelfLift 双采的种子候选为 {id}.seed，请对照 API 图确认。"
            )),
            "BasicScheduler" => a.hints.push(format!("基础步数候选为 {id}.steps。")),
            "LoraLoaderModelOnly" => a
                .hints
                .push(format!("LoRA 强度候选为 {id}.strength_model。")),
            "VHS_VideoCombine" if source(&edges, &id, "audio").is_some() => {
                a.hints.push(format!("合成节点 {id} 接入独立声音轨道。"))
            }
            _ => {}
        }
        outputs.extend(ports(&edges, &id).map(|(_, parent)| parent.clone()));
    }
    if classes.contains("MiniMaxH3ReferenceToVideo") && !classes.contains("MiniMaxH3AddGuide") {
        a.warnings.push(H3_REFERENCE_NOTICE.into());
    }
    if unknown > 0 {
        a.warnings
            .push(format!("{unknown} 个旁路、静音或未知类型节点需人工核实。"));
    }
    for id in &seen {
        if let Some((kind, _)) = graph::loader(class(nodes[id]))
            && !a
                .sources
                .iter()
                .any(|s| s.target.starts_with(&format!("{id}.")))
            && let Some(slot) = source_slot(&nodes, id, kind, None)
        {
            a.sources.push(slot);
        }
    }
    a.required_classes = classes.into_iter().collect();
    a.hints.truncate(255);
    a.warnings.truncate(255);
    a.sources.truncate(128);
    a.hints
        .push("画布只提供分析线索，提交使用配对的 API 执行图。".into());
    Ok(a)
}
