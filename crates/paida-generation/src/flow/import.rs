//! Offline import of editor canvases, bare/wrapped API graphs and annotated
//! recipes. Never invent widget positions, evaluate expressions or follow URLs.
use super::*;
use serde_json::json;
use std::collections::BTreeSet;

impl WorkflowPreset {
    pub fn import(value: Value, model_id: &str, capability: Capability) -> Result<Self> {
        let raw = serde_json::to_vec(&value).map_err(|_| "无法读取工作流")?;
        if raw.len() > 4 * 1024 * 1024 {
            return Err("工作流 JSON 超过 4 MiB".into());
        }
        if value.get("variant_id").is_some() {
            let mut p: Self =
                serde_json::from_value(value).map_err(|_| "工作流方案字段或类型不正确")?;
            if !p.model_id.is_empty() && p.model_id != model_id {
                return Err("方案与当前模型标识不同，请确认权重后在对应模型下导入".into());
            }
            p.model_id = model_id.into();
            p.enabled = false;
            p.default = false;
            if let Some(wf) = &mut p.workflow {
                sanitize(wf)?;
            }
            p.validate()?;
            return Ok(p);
        }
        let mut p = Self::new(model_id, capability);
        if value["nodes"].is_array() {
            let report = analysis::canvas(&value)?;
            if report
                .required_classes
                .iter()
                .any(|s| s == "SelfLiftAvatarH3Sampler")
            {
                if capability == Capability::ReferenceToVideo
                    && let Some(converted) = selflift::convert(&value, model_id, &report)
                {
                    return Ok(converted);
                }
                p.label = "SelfLift 双采".into();
            }
            p.slots = report.sources.clone();
            p.analysis = Some(report);
            p.validate()?;
            return Ok(p);
        }
        let canvas = value
            .pointer("/extra_data/extra_pnginfo/workflow")
            .or_else(|| value.get("workflow"))
            .filter(|v| v["nodes"].is_array())
            .map(analysis::canvas)
            .transpose()?;
        let mut wf = Workflow::import(value)?;
        let mut report = canvas.unwrap_or_default();
        if report.source_fingerprint.is_empty() {
            report.source_fingerprint = sha256_hex(&raw);
        }
        if wf.output_node.is_none() {
            wf.output_node = graph::output_id(&wf, p.capability).ok();
        }
        report.output_node = wf.output_node.clone();
        if let Ok(active) = graph::active(&wf, p.capability) {
            if report.nodes == 0 {
                report.nodes = wf.graph.as_object().map_or(0, serde_json::Map::len);
                report.links = wf
                    .graph
                    .as_object()
                    .into_iter()
                    .flatten()
                    .flat_map(|(_, n)| n["inputs"].as_object().into_iter().flatten())
                    .filter(|(_, v)| graph::linked(v).is_some())
                    .count();
            }
            let classes = active
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(_, n)| n["class_type"].as_str())
                .filter(|s| params::safe_text(s, 128))
                .collect::<BTreeSet<_>>();
            report.required_classes = classes.iter().map(|s| s.to_string()).collect();
            let mut map = graph::targets(&active, &wf)?;
            p.slots = graph::legacy_slots(&mut map)?;
            p.infer_fields(&active, &mut map, &mut report)?;
            report.sources = p.slots.clone();
            wf.bindings = map;
        } else {
            report
                .warnings
                .push("输出节点或连线尚未确定，请先核对 API 图。".into());
        }
        sanitize(&mut wf)?;
        p.analysis = Some(report);
        p.workflow = Some(wf);
        p.validate()?;
        Ok(p)
    }

    fn infer_fields(
        &mut self,
        graph: &Value,
        map: &mut graph::Targets,
        report: &mut WorkflowAnalysis,
    ) -> Result<()> {
        let nodes = graph.as_object().ok_or("无效 API 图")?;
        let mut texts = BTreeSet::new();
        let mut positive = BTreeSet::new();
        let mut seeds = Vec::new();
        let mut dimensions = BTreeSet::new();
        let mut size_controls = Vec::new();
        let mut frames = BTreeSet::new();
        let mut fps = BTreeSet::new();
        let mut effective_slots = Vec::new();
        let mut discovered = Vec::new();
        for (id, n) in nodes {
            let class = n["class_type"].as_str().unwrap_or_default();
            let args = &n["inputs"];
            if let Some(parent) = graph::linked(&args["positive"]) {
                for field in ["text", "prompt"] {
                    if graph[parent]["inputs"][field].is_string() {
                        positive.insert(format!("{parent}.{field}"));
                    }
                }
            }
            for field in ["text", "prompt"] {
                if args[field].is_string() && (field == "prompt" || class == "CLIPTextEncode") {
                    let name = n["_meta"]["title"]
                        .as_str()
                        .unwrap_or_default()
                        .to_lowercase();
                    if !name.contains("negative") && !name.contains("负面") {
                        texts.insert(format!("{id}.{field}"));
                    }
                }
            }
            if let Some(src) = graph::linked(&args["prompt"])
                && matches!(
                    graph[src]["class_type"].as_str(),
                    Some("PrimitiveStringMultiline" | "PrimitiveString")
                )
                && graph[src]["inputs"]["value"].is_string()
            {
                positive.insert(format!("{src}.value"));
            }
            for key in ["seed", "noise_seed"] {
                if args[key].is_number() {
                    seeds.push(format!("{id}.{key}"));
                }
            }
            if (class.starts_with("Empty") || class.contains("MiniMaxH3"))
                && let (Some(w), Some(h)) =
                    (as_integer(&args["width"]), as_integer(&args["height"]))
            {
                dimensions.insert((w, h));
                size_controls.push(id.as_str());
            }
            if let Some((kind, key)) = graph::loader(class) {
                discovered.push(WorkflowSlot {
                    kind,
                    target: format!("{id}.{key}"),
                    ..Default::default()
                });
            }
            if matches!(class, "MiniMaxH3ReferenceToVideo" | "MiniMaxH3ImageToVideo") {
                if let Some(f) = as_integer(&args["length"]) {
                    frames.insert(f);
                }
                if class == "MiniMaxH3ReferenceToVideo"
                    && self.capability == Capability::ReferenceToVideo
                {
                    h3_slots(graph, id, &mut effective_slots);
                }
                if class == "MiniMaxH3ImageToVideo" {
                    for (field, kind) in [
                        ("first_frame", SlotKind::First),
                        ("last_frame", SlotKind::Last),
                    ] {
                        if let Some(src) = graph::linked(&args[field])
                            && graph[src]["class_type"] == "LoadImage"
                        {
                            effective_slots.push(WorkflowSlot {
                                kind,
                                target: format!("{src}.image"),
                                ..Default::default()
                            });
                        }
                    }
                }
            }
            if matches!(class, "CreateVideo" | "VHS_VideoCombine") {
                if let Some(f) =
                    as_integer(&args["frame_rate"]).or_else(|| as_integer(&args["fps"]))
                {
                    fps.insert(f);
                }
                if graph::linked(&args["audio"]).is_some() {
                    self.audio = AudioControl::AlwaysOn;
                }
            }
            if class == "SelfLiftAvatarH3Sampler" {
                self.label = "SelfLift 双采".into();
            }
        }
        let candidates = if positive.is_empty() { texts } else { positive };
        if candidates.len() == 1 && !map.contains_key("prompt") {
            map.insert("prompt".into(), candidates.into_iter().collect());
        }
        if seeds.len() == 1 && !map.contains_key("seed") {
            map.insert("seed".into(), seeds);
        }
        if map.contains_key("seed") {
            self.parameters.push(WorkflowParameter {
                key: "seed".into(),
                label: "种子".into(),
                placement: Placement::More,
                default: json!("random"),
                ..Default::default()
            });
        }
        if dimensions.len() == 1
            && let Some(&(width, height)) = dimensions.first()
        {
            self.dimensions = Some(Dimensions { width, height });
        }
        if let [id] = size_controls.as_slice()
            && !map.contains_key("width")
            && !map.contains_key("height")
        {
            let width = format!("{id}.width");
            let height = format!("{id}.height");
            if !map
                .values()
                .flatten()
                .any(|path| *path == width || *path == height)
            {
                map.insert("width".into(), vec![width]);
                map.insert("height".into(), vec![height]);
            }
        }
        if self.capability.video() && fps.len() == 1 {
            self.fps = fps.first().copied();
            if frames.len() == 1
                && let Some(&n) = frames.first()
                && let Some(f) = self.fps.filter(|x| *x > 0)
            {
                self.frames = Some(n);
                let nominal = (n / f).max(1);
                if (1..=600).contains(&nominal) && plan::h3_frames(nominal, f) == n {
                    self.durations.push(nominal);
                }
            }
        }
        if self.slots.is_empty() {
            self.slots = if !effective_slots.is_empty() {
                effective_slots
            } else {
                discovered
            };
            if self.slots.len() > 1
                && self
                    .slots
                    .iter()
                    .all(|s| s.kind == SlotKind::Image && s.required)
            {
                report.warnings.push(
                    "请按素材用途与实际输入次序核对多张参考图。两张图片不代表首尾帧。".into(),
                );
            }
        }
        if self.capability == Capability::ImageToVideo
            && self.slots.len() == 1
            && self.slots[0].kind == SlotKind::Image
        {
            self.slots[0].kind = SlotKind::First;
        }
        if self.capability.video() {
            h3::infer_controls(self, graph, map);
        }
        infer_fixed(self, graph, map);
        Ok(())
    }
}

fn as_integer(value: &Value) -> Option<u32> {
    value
        .as_f64()
        .filter(|&x| x.fract() == 0. && x > 0. && x <= 144_000.)
        .map(|x| x as u32)
}

fn infer_fixed(p: &mut WorkflowPreset, graph: &Value, targets: &mut graph::Targets) {
    let fields = [
        ("steps", "基础步数", "steps", 1., 200., 1.),
        ("cfg", "引导强度", "cfg", 0., 100., 0.1),
        ("lora", "LoRA 强度", "strength_model", -10., 10., 0.05),
        ("transition_step", "切换步", "transition_step", 1., 200., 1.),
        ("crf", "编码质量", "crf", 0., 63., 1.),
    ];
    for (key, label, field, min, max, step) in fields {
        let values = graph
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(node, n)| {
                let value = &n["inputs"][field];
                value
                    .as_f64()
                    .filter(|n| *n >= min && *n <= max)
                    .map(|_| (format!("{node}.{field}"), value))
            })
            .collect::<Vec<_>>();
        if let [(path, value)] = values.as_slice() {
            if targets.values().flatten().any(|p| p == path) || targets.contains_key(key) {
                continue;
            }
            let parameter = WorkflowParameter {
                key: key.into(),
                label: label.into(),
                default: (*value).clone(),
                min: Some(min),
                max: Some(max),
                step: Some(step),
                ..Default::default()
            };
            if parameter.check_definition().is_ok() {
                targets.insert(key.into(), vec![path.clone()]);
                p.parameters.push(parameter);
            }
        }
    }
}

fn h3_slots(graph: &Value, id: &str, slots: &mut Vec<WorkflowSlot>) {
    for (kind, key, max) in [
        (SlotKind::Image, "image", 9),
        (SlotKind::Video, "video", 3),
        (SlotKind::Audio, "audio", 3),
    ] {
        for i in 0..max {
            let field = format!("ref_{key}s.ref_{key}_{i}");
            let Some(node) = graph::linked(&graph[id]["inputs"][&field]) else {
                continue;
            };
            let Some((loader_type, name)) =
                graph::loader(graph[node]["class_type"].as_str().unwrap_or_default())
            else {
                continue;
            };
            if kind != loader_type {
                continue;
            }
            let required = graph::consumers(graph, node).len() != 1;
            let optional_inputs = if required {
                vec![]
            } else {
                vec![format!("{id}.{field}")]
            };
            slots.push(WorkflowSlot {
                kind,
                target: format!("{node}.{name}"),
                required,
                optional_inputs,
            });
        }
    }
}

fn sanitize(wf: &mut Workflow) -> Result<()> {
    let prompt = wf.bindings.get("prompt").cloned().unwrap_or_default();
    for (id, n) in wf.graph.as_object_mut().ok_or("工作流图无效")? {
        let class = n["class_type"].as_str().unwrap_or_default().to_owned();
        let fields = n["inputs"].as_object_mut().ok_or("无效节点输入")?;
        for (key, value) in fields {
            if !value.is_string() || crate::template::token(value).is_some() {
                continue;
            }
            if graph::loader(&class).is_some_and(|(_, k)| k == key)
                || prompt.contains(&format!("{id}.{key}"))
                || key == "prompt"
                || key == "text" && class == "CLIPTextEncode"
                || key == "value"
                    && matches!(
                        class.as_str(),
                        "PrimitiveString" | "PrimitiveStringMultiline"
                    )
            {
                *value = json!("");
                continue;
            }
            if key == "filename_prefix" {
                let prefix = value.as_str().unwrap_or_default();
                if !params::safe_text(prefix, 64)
                    || !prefix
                        .chars()
                        .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
                {
                    *value = json!("Paida");
                }
                continue;
            }
            let s = value.as_str().unwrap_or_default();
            if s.contains("://")
                || s.starts_with(['/', '\\', '~'])
                || s.starts_with("data:")
                || s.as_bytes().get(1) == Some(&b':')
                    && s.as_bytes().get(2).is_some_and(|c| b"/\\".contains(c))
                || (!s.is_empty()
                    && matches!(
                        key.to_ascii_lowercase().as_str(),
                        "api_key"
                            | "apikey"
                            | "authorization"
                            | "secret"
                            | "password"
                            | "token"
                            | "access_token"
                            | "url"
                            | "path"
                    ))
            {
                return Err("导入图含外部链接、路径或凭据字段，请先移除再导入".into());
            }
        }
        n.as_object_mut()
            .ok_or("无效 API 节点")?
            .retain(|key, _| matches!(key.as_str(), "class_type" | "inputs"));
    }
    Ok(())
}
