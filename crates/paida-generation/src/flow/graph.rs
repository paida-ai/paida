//! Local graph inspection. We follow ComfyUI links, never evaluate node code.
//! Dispatch a single output subtree. No developer comments or sample branches.
use super::*;
use serde_json::json;
use std::collections::BTreeSet;

pub(super) type Targets = BTreeMap<String, Vec<String>>;

pub(super) fn output_kind(class: &str) -> Option<bool> {
    match class {
        "SaveVideo" | "VHS_VideoCombine" | "SaveWEBM" | "SaveMP4" => Some(true),
        "SaveImage" | "PreviewImage" | "SaveImageWebsocket" | "SaveAnimatedWEBP"
        | "SaveAnimatedPNG" => Some(false),
        _ => None,
    }
}
pub(super) fn loader(class: &str) -> Option<(SlotKind, &'static str)> {
    match class {
        "LoadImage" | "LoadImageOutput" | "LoadImageUpload" => Some((SlotKind::Image, "image")),
        "LoadImageMask" => Some((SlotKind::Mask, "image")),
        "LoadVideo" | "VHS_LoadVideo" => Some((SlotKind::Video, "video")),
        "LoadAudio" | "VHS_LoadAudio" => Some((SlotKind::Audio, "audio")),
        _ => None,
    }
}
pub(super) fn node_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 96
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_:-".contains(&c))
}
pub(super) fn target(path: &str) -> Result<(&str, &str)> {
    let (node, field) = path
        .split_once('.')
        .ok_or("请按 节点编号.输入名 填写绑定")?;
    if !node_id(node)
        || field.is_empty()
        || field.len() > 160
        || field.chars().any(char::is_control)
        || field.contains(['/', '\\', '{', '}'])
    {
        return Err("无效的工作流输入位置".into());
    }
    Ok((node, field))
}

pub(super) fn scalar_target<'a>(graph: &'a Value, path: &str) -> Result<&'a Value> {
    let (node, field) = target(path)?;
    let v = &graph[node]["inputs"][field];
    if !(v.is_string() || v.is_boolean() || v.is_number()) {
        return Err("工作流绑定不能覆盖连线，目标必须是已存在的标量输入".into());
    }
    Ok(v)
}
pub(super) fn linked(value: &Value) -> Option<&str> {
    let pair = value.as_array()?;
    if pair.len() != 2 || !pair[1].is_u64() {
        return None;
    }
    pair[0].as_str()
}

pub(super) fn output_id(wf: &Workflow, cap: Capability) -> Result<String> {
    wf.check_graph()?;
    let nodes = wf.graph.as_object().ok_or("无效 API 图")?;
    if let Some(ref id) = wf.output_node {
        if output_kind(wf.graph[id]["class_type"].as_str().unwrap_or_default())
            .is_some_and(|v| v != cap.video())
        {
            return Err("输出节点与工作流声明的媒体类型不符".into());
        }
        return Ok(id.clone());
    }
    let mut candidates = nodes.iter().filter(|(_, n)| {
        output_kind(n["class_type"].as_str().unwrap_or_default()) == Some(cap.video())
    });
    let (id, _) = candidates.next().ok_or("未识别输出节点，请指定输出编号")?;
    if candidates.next().is_some() {
        return Err("有多个输出节点，请明确指定一个".into());
    }
    Ok(id.clone())
}

pub(super) fn active(wf: &Workflow, cap: Capability) -> Result<Value> {
    let root = output_id(wf, cap)?;
    let mut active = serde_json::Map::new();
    let mut stack = vec![(root.as_str(), false)];
    let mut visiting = BTreeSet::new();
    let mut fields = 0;
    while let Some((id, done)) = stack.pop() {
        if active.contains_key(id) {
            continue;
        }
        let n = wf.graph.get(id).ok_or("API 图中有指向不存在节点的连线")?;
        if done {
            visiting.remove(id);
            active.insert(
                id.to_owned(),
                json!({"class_type": n["class_type"], "inputs": n["inputs"]}),
            );
            continue;
        }
        if !visiting.insert(id) {
            return Err("工作流存在环形连线".into());
        }
        let class = n["class_type"].as_str().ok_or("节点缺少类型")?;
        if !node_id(id)
            || class.is_empty()
            || class.len() > 192
            || class.chars().any(char::is_control)
        {
            return Err("节点编号或类型格式无效".into());
        }
        stack.push((id, true));
        let inputs = n["inputs"].as_object().ok_or("工作流节点缺少输入")?;
        fields += inputs.len();
        if fields > 50_000 {
            return Err("工作流输入数量超过上限".into());
        }
        for value in inputs.values() {
            if let Some(parent) = linked(value) {
                stack.push((parent, false));
            } else if value.is_array() {
                return Err("API 图连线必须为节点编号和输出序号".into());
            } else if value.is_object() {
                let mut keys = vec![];
                crate::template::variables(value, &mut keys);
                if !keys.is_empty() {
                    return Err("仅允许绑定节点的直接输入".into());
                }
            }
        }
    }
    Ok(Value::Object(active))
}

pub(super) fn targets(graph: &Value, wf: &Workflow) -> Result<Targets> {
    let mut map = wf.bindings.clone();
    if map.len() > 128 || map.values().any(|refs| refs.is_empty() || refs.len() > 64) {
        return Err("每个参数应绑定 1 至 64 个节点输入".into());
    }
    let mut bound = BTreeSet::new();
    for (key, paths) in &map {
        for path in paths {
            let field = scalar_target(graph, path)?;
            if crate::template::token(field).is_some_and(|name| name != key) {
                return Err("节点原有占位符与新绑定冲突，请先核对输入角色".into());
            }
            if !bound.insert(path.clone()) {
                return Err("不能重复绑定同一个节点输入".into());
            }
        }
    }
    for (id, n) in graph.as_object().ok_or("无效图")? {
        for (k, v) in n["inputs"].as_object().ok_or("无效节点输入")? {
            if let Some(token) = crate::template::token(v) {
                let path = format!("{id}.{k}");
                if !bound.contains(&path) {
                    map.entry(token.to_owned()).or_default().push(path);
                }
            }
        }
    }
    if map.len() > 128 || map.values().any(|refs| refs.len() > 64) {
        return Err("工作流占位符数量超出上限".into());
    }
    Ok(map)
}

pub(super) fn media_key(key: &str) -> Option<(SlotKind, usize)> {
    let indexed = |kind: SlotKind, prefix: &str| {
        let index = key.strip_prefix(prefix)?.parse::<usize>().ok()?;
        Some((kind, index))
    };
    match key {
        "image" => Some((SlotKind::Image, 0)),
        "mask" => Some((SlotKind::Mask, 0)),
        "first_frame" => Some((SlotKind::First, 0)),
        "last_frame" => Some((SlotKind::Last, 0)),
        _ => indexed(SlotKind::Image, "image_")
            .or_else(|| indexed(SlotKind::Video, "video_"))
            .or_else(|| indexed(SlotKind::Audio, "audio_")),
    }
}
/// Older image_0 / image_1 placeholders represent explicit input order.
pub(super) fn legacy_slots(map: &mut Targets) -> Result<Vec<WorkflowSlot>> {
    let mut by_index = BTreeMap::new();
    for (key, paths) in &*map {
        let Some(index) = media_key(key) else {
            continue;
        };
        if paths.len() != 1 || by_index.insert(index, paths[0].clone()).is_some() {
            return Err("素材序号重复或绑定到多个加载节点，请确认槽位".into());
        }
    }
    map.retain(|key, _| media_key(key).is_none());
    let mut slots = vec![];
    for ((kind, index), target) in by_index {
        if index
            != slots
                .iter()
                .filter(|s: &&WorkflowSlot| s.kind == kind)
                .count()
        {
            return Err("素材槽位应从 0 开始连续编号".into());
        }
        slots.push(WorkflowSlot {
            kind,
            target,
            ..Default::default()
        });
    }
    Ok(slots)
}

pub(super) fn consumers(graph: &Value, source: &str) -> BTreeSet<String> {
    let mut uses = BTreeSet::new();
    for (id, n) in graph.as_object().into_iter().flatten() {
        for (k, value) in n["inputs"].as_object().into_iter().flatten() {
            if linked(value) == Some(source) {
                uses.insert(format!("{id}.{k}"));
            }
        }
    }
    uses
}

fn input_to(graph: &Value, source: &str, class: &str, field: &str) -> bool {
    graph.as_object().into_iter().flatten().any(|(_, node)| {
        node["class_type"] == class
            && linked(&node["inputs"][field]) == Some(source)
            && node["inputs"][field][1] == 0
    })
}

pub(super) fn check_anchors(
    wf: &WorkflowPreset,
    graph: &Value,
    slots: &[WorkflowSlot],
    map: &Targets,
) -> Result<()> {
    if !matches!(
        wf.capability,
        Capability::FirstLastFrame | Capability::ImageToVideo | Capability::ReferenceToVideo
    ) {
        return Ok(());
    }
    for slot in slots {
        if wf.capability == Capability::ReferenceToVideo
            && !matches!(slot.kind, SlotKind::First | SlotKind::Last)
        {
            continue;
        }
        let source = target(&slot.target)?.0;
        let last = slot.kind == SlotKind::Last;
        let field = if last { "last_frame" } else { "first_frame" };
        if input_to(graph, source, "MiniMaxH3ImageToVideo", field)
            || input_to(graph, source, "MiniMaxH3ReferenceToVideo", field)
        {
            continue;
        }
        let ok = graph.as_object().into_iter().flatten().any(|(id, n)| {
            if n["class_type"] != "MiniMaxH3AddGuide"
                || linked(&n["inputs"]["image"]) != Some(source)
                || n["inputs"]["image"][1] != 0
            {
                return false;
            }
            let path = format!("{id}.frame_idx");
            let index = n["inputs"]["frame_idx"].as_i64();
            if map.get("last_index").is_some_and(|v| v.contains(&path)) {
                return last;
            }
            if last {
                index == Some(-1)
                    || wf
                        .frames
                        .is_some_and(|f| f > 1 && index == Some(i64::from(f - 1)))
            } else {
                index == Some(0)
            }
        });
        if !ok {
            return Err(if last {
                "H3 尾帧必须连接 last_frame 或 AddGuide 最后一帧，不能用普通参考图或中间帧代替"
            } else {
                "H3 首帧必须连接 first_frame 或 AddGuide 第 0 帧"
            }
            .into());
        }
    }
    Ok(())
}

/// A named first/last pair must actually feed anchor ports of one video node.
pub(super) fn check_named_anchors(graph: &Value, slots: &[WorkflowSlot]) -> Result<()> {
    let source = |kind| {
        slots
            .iter()
            .find(|s| s.kind == kind)
            .and_then(|s| target(&s.target).ok())
            .map(|v| v.0)
    };
    let first = source(SlotKind::First).ok_or("缺少首帧输入")?;
    let last = source(SlotKind::Last).ok_or("缺少尾帧输入")?;
    for (_, node) in graph.as_object().ok_or("无效 API 图")? {
        let feeds = |input: &str, id: &str| {
            let value = &node["inputs"][input];
            linked(value) == Some(id) && value[1] == 0
        };
        if [
            "first_frame",
            "first_image",
            "start_image",
            "start_frame",
            "init_image",
        ]
        .iter()
        .any(|field| feeds(field, first))
            && [
                "last_frame",
                "last_image",
                "end_image",
                "end_frame",
                "final_image",
            ]
            .iter()
            .any(|field| feeds(field, last))
        {
            return Ok(());
        }
    }
    Err("未找到同一视频节点的首尾帧输入，普通参考图不能充当锚点".into())
}

/// A primitive can control several actual nodes. Do not let a prompt or a
/// custom scalar indirectly change filenames, model loaders or expressions.
pub(super) fn check_scalar_destinations(graph: &Value, source: &str) -> Result<()> {
    let mut queue = vec![source.to_owned()];
    let mut seen = BTreeSet::new();
    while let Some(node) = queue.pop() {
        if !seen.insert(node.clone()) {
            continue;
        }
        if seen.len() > 128 {
            return Err("标量连线过多，请简化工作流".into());
        }
        for path in consumers(graph, &node) {
            let (id, key) = target(&path)?;
            if params::protected_input(key) {
                return Err("标量输入还连接了素材、脚本或路径等受保护的字段".into());
            }
            let class = graph[id]["class_type"].as_str().unwrap_or_default();
            if class.starts_with("Primitive") || class.starts_with("String") || class == "Reroute" {
                queue.push(id.to_owned());
            }
        }
    }
    Ok(())
}
