//! Turn trusted graph metadata into checked, direct scalar writes.
//! All links and optional branches are verified prior to network I/O.
use super::{
    graph::{self, Targets, scalar_target, target},
    *,
};
use crate::{Input, RequestExtras};
use serde_json::json;
use std::collections::BTreeSet;

pub(super) struct Layout {
    graph: Value,
    targets: Targets,
    pub(super) slots: Vec<WorkflowSlot>,
    pub(super) h3: bool,
}

impl Layout {
    pub(super) fn new(preset: &WorkflowPreset) -> Result<Self> {
        let workflow = preset
            .workflow
            .as_ref()
            .ok_or("请先配对可提交的 ComfyUI API 图")?;
        let graph = graph::active(workflow, preset.capability)?;
        let mut targets = graph::targets(&graph, workflow)?;
        let legacy = graph::legacy_slots(&mut targets)?;
        let slots = if preset.slots.is_empty() {
            legacy
        } else {
            if legacy
                .iter()
                .any(|s| !preset.slots.iter().any(|v| s.target == v.target))
            {
                return Err("素材名称绑定与工作流槽位不一致，请删除旧绑定或逐一对应".into());
            }
            preset.slots.clone()
        };
        let h3 = preset.timing == Timing::H3
            || graph.as_object().into_iter().flatten().any(|(_, n)| {
                n["class_type"]
                    .as_str()
                    .is_some_and(|name| name.contains("MiniMaxH3"))
            });
        let layout = Self {
            graph,
            targets,
            slots,
            h3,
        };
        layout.validate_slots(preset)?;
        layout.validate_targets(preset)?;
        layout.validate_shapes(preset)?;
        h3::check(preset, &layout.graph, &layout.targets, h3)?;
        if h3 {
            graph::check_anchors(preset, &layout.graph, &layout.slots, &layout.targets)?;
        } else if preset.capability == Capability::FirstLastFrame {
            graph::check_named_anchors(&layout.graph, &layout.slots)?;
        }
        Ok(layout)
    }

    pub(super) fn has(&self, key: &str) -> bool {
        self.targets.contains_key(key)
    }

    fn validate_slots(&self, wf: &WorkflowPreset) -> Result<()> {
        use SlotKind::*;
        let count = |kind| self.slots.iter().filter(|s| s.kind == kind).count();
        let images = count(Image);
        let first = count(First);
        let last = count(Last);
        let videos = count(Video);
        let audios = count(Audio);
        let valid = match wf.capability {
            Capability::Image | Capability::Video => self.slots.is_empty(),
            Capability::Edit => images >= 1 && first + last == 0,
            Capability::Inpaint | Capability::Panorama => images == 1 && first + last == 0,
            Capability::ImageToVideo => images + first == 1 && last == 0,
            Capability::FirstLastFrame => first == 1 && last == 1 && images == 0,
            Capability::ReferenceToVideo => {
                first <= 1 && last <= first && images + first + last + videos + audios > 0
            }
            _ => false,
        };
        if !valid
            || count(Mask) != usize::from(wf.capability.mask())
            || (wf.capability != Capability::ReferenceToVideo && videos + audios > 0)
            || images + first + last > if self.h3 { 9 } else { 16 }
            || videos > 3
            || audios > 3
        {
            return Err("槽位与生成方式不符，请分别配置首帧、尾帧、参考素材或蒙版".into());
        }
        if wf.capability == Capability::ReferenceToVideo && last == 1 {
            let first_req = self
                .slots
                .iter()
                .any(|s| s.kind == First && s.required);
            let last_req = self
                .slots
                .iter()
                .any(|s| s.kind == Last && s.required);
            if last_req && !first_req {
                return Err("全能参考模式下尾帧槽位不能早于首帧设为必填".into());
            }
        }
        if wf.capability == Capability::ReferenceToVideo
            && self
                .graph
                .as_object()
                .into_iter()
                .flatten()
                .any(|(_, n)| n["class_type"] == "MiniMaxH3ImageToVideo")
            && !self
                .graph
                .as_object()
                .into_iter()
                .flatten()
                .any(|(_, n)| n["class_type"] == "MiniMaxH3ReferenceToVideo")
        {
            return Err("该 H3 工作流仅含首尾帧锚点，未接入全能参考输入".into());
        }
        let mut optional = BTreeSet::new();
        let mut sources = BTreeSet::new();
        let mut used = BTreeSet::new();
        let mut positions = BTreeMap::<SlotKind, usize>::new();
        for slot in &self.slots {
            let (node, field) = target(&slot.target)?;
            let class = self.graph[node]["class_type"].as_str().unwrap_or_default();
            let (kind, expected) = graph::loader(class).ok_or("素材必须连接到支持的加载节点")?;
            let loader_is_image = kind == Image && matches!(slot.kind, First | Last | Mask);
            if (kind != slot.kind && !loader_is_image)
                || field != expected
                || !scalar_target(&self.graph, &slot.target)?.is_string()
                || !sources.insert(node)
            {
                return Err("素材类型与加载节点不符，或多个素材使用了同一加载节点".into());
            }
            let references = graph::consumers(&self.graph, node);
            if references.is_empty() {
                return Err("素材加载节点未接到指定输出".into());
            }
            let position = positions.entry(slot.kind).or_default();
            self.check_h3_position(slot.kind, *position, &references)?;
            *position += 1;
            if slot.required {
                if optional.contains(&slot.kind) || !slot.optional_inputs.is_empty() {
                    return Err("同类必填槽应排在可选槽之前，且不能声明移除连线".into());
                }
            } else {
                let can_be_optional = match wf.capability {
                    Capability::Edit => slot.kind == Image,
                    Capability::ReferenceToVideo => {
                        matches!(slot.kind, Image | Video | Audio | First | Last)
                    }
                    _ => false,
                };
                if !can_be_optional {
                    return Err("首尾帧、蒙版等必要素材不能设为可选".into());
                }
                optional.insert(slot.kind);
                if slot.optional_inputs.len() != references.len()
                    || slot
                        .optional_inputs
                        .iter()
                        .any(|p| !references.contains(p) || !used.insert(p))
                {
                    return Err("可选槽位必须逐一列出加载节点对应的全部可选输入".into());
                }
            }
        }
        for (node, n) in self.graph.as_object().into_iter().flatten() {
            if graph::loader(n["class_type"].as_str().unwrap_or_default()).is_some()
                && !sources.contains(node.as_str())
            {
                return Err("图中仍有未绑定素材的加载节点，请清除示例素材或配置槽位".into());
            }
        }
        Ok(())
    }

    fn check_h3_position(
        &self,
        kind: SlotKind,
        position: usize,
        references: &BTreeSet<String>,
    ) -> Result<()> {
        if !self.h3 {
            return Ok(());
        }
        let role = match kind {
            SlotKind::Image => "image",
            SlotKind::Video => "video",
            SlotKind::Audio => "audio",
            _ => return Ok(()),
        };
        for path in references {
            let (id, key) = target(path)?;
            if self.graph[id]["class_type"] == "MiniMaxH3ReferenceToVideo"
                && (key != format!("ref_{role}s.ref_{role}_{position}")
                    || self.graph[id]["inputs"][key][1] != 0)
            {
                return Err("H3 参考素材须按图像、视频、音频各自的实际输入顺序连续绑定".into());
            }
        }
        Ok(())
    }

    fn validate_targets(&self, wf: &WorkflowPreset) -> Result<()> {
        if !self.has("prompt") {
            return Err("请明确绑定正面提示词".into());
        }
        for (key, paths) in &self.targets {
            if !matches!(
                key.as_str(),
                "prompt"
                    | "negative_prompt"
                    | "seed"
                    | "width"
                    | "height"
                    | "frames"
                    | "last_index"
                    | "fps"
                    | "ratio_label"
                    | "megapixels"
                    | "resolution"
                    | "aspect_ratio"
                    | "seconds"
                    | "generate_audio"
            ) && wf.parameter(key).is_none()
            {
                return Err("存在未声明或不支持的工作流参数".into());
            }
            for path in paths {
                let (node, field) = target(path)?;
                let class = self.graph[node]["class_type"].as_str().unwrap_or_default();
                if params::protected_input(field)
                    || graph::loader(class).is_some()
                    || self.slots.iter().any(|s| s.target == *path)
                {
                    return Err("不能通过参数修改素材、模型文件、路径、凭据或脚本".into());
                }
                if class.starts_with("Primitive") {
                    graph::check_scalar_destinations(&self.graph, node)?;
                }
                if !creation::compatible_role(&self.graph, node, field, key) {
                    return Err("不能用其他参数覆盖画幅、时长、锚点、提示词或种子等专用输入".into());
                }
                let current = scalar_target(&self.graph, path)?;
                let placeholder = crate::template::token(current).is_some();
                let correct_type = match key.as_str() {
                    "prompt" => {
                        current.is_string()
                            && matches!(
                                field,
                                "text"
                                    | "prompt"
                                    | "value"
                                    | "positive"
                                    | "positive_prompt"
                                    | "string"
                                    | "text_g"
                                    | "text_l"
                            )
                    }
                    "negative_prompt" => {
                        current.is_string()
                            && matches!(
                                field,
                                "text"
                                    | "value"
                                    | "negative"
                                    | "negative_prompt"
                                    | "string"
                                    | "text_g"
                                    | "text_l"
                            )
                    }
                    "resolution" | "aspect_ratio" | "ratio_label" => current.is_string(),
                    "generate_audio" => current.is_boolean() || placeholder,
                    "seed" | "width" | "height" | "seconds" | "frames" | "fps" | "last_index"
                    | "megapixels" => current.is_number() || placeholder,
                    _ => wf.parameter(key).is_some_and(|p| {
                        placeholder
                            || (p.default.is_number() && current.is_number())
                            || (p.default.is_boolean() && current.is_boolean())
                            || (p.default.is_string() && current.is_string())
                    }),
                };
                if !correct_type {
                    return Err("参数类型与节点输入不匹配，请检查绑定位置".into());
                }
            }
        }
        for param in &wf.parameters {
            let permitted = match param.key.as_str() {
                "seconds" => !wf.durations.is_empty(),
                "resolution" | "aspect_ratio" => !wf.formats.is_empty(),
                "generate_audio" => self.has("generate_audio") && wf.audio == AudioControl::Toggle,
                key => self.has(key),
            };
            if !permitted {
                return Err(format!("{}未绑定有效的工作流输入或规格", param.label));
            }
        }
        Ok(())
    }

    fn validate_shapes(&self, wf: &WorkflowPreset) -> Result<()> {
        let direct = self.has("width") && self.has("height");
        let selector =
            self.has("megapixels") && (self.has("ratio_label") || self.has("aspect_ratio"));
        let names = self.has("resolution") && self.has("aspect_ratio");
        if self.has("width") != self.has("height")
            || self.has("width") && wf.formats.is_empty() && wf.dimensions.is_none()
            || !wf.formats.is_empty() && !(direct || selector || names)
            || wf.formats.is_empty()
                && ["resolution", "aspect_ratio", "megapixels", "ratio_label"]
                    .iter()
                    .any(|key| self.has(key))
            || self.has("megapixels") && wf.formats.iter().any(|f| f.megapixels.is_none())
            || self.has("ratio_label") && wf.formats.iter().any(|f| f.ratio_label.is_none())
        {
            return Err("画幅需绑定宽高，或绑定比例与像素档位，并补齐对应规格表".into());
        }
        if wf.timing != Timing::Fixed && !self.has("frames") && !self.has("seconds")
            || self.has("seconds") && wf.durations.is_empty()
            || self.has("fps") && wf.fps.is_none()
            || (self.has("frames") || self.has("last_index"))
                && wf.frames.is_none()
                && (wf.timing == Timing::Fixed || wf.fps.is_none())
        {
            return Err("调整时长需绑定秒数或帧数，尾帧定位还需可计算的总帧数".into());
        }
        if self.has("generate_audio") != (wf.audio == AudioControl::Toggle)
            || wf.audio == AudioControl::Toggle && wf.parameter("generate_audio").is_none()
        {
            return Err("可切换音频需声明布尔默认值并绑定工作流音频开关".into());
        }
        self.check_fixed_fields(wf)
    }

    fn check_fixed_fields(&self, wf: &WorkflowPreset) -> Result<()> {
        let bound = |node: &str, field: &str| {
            self.targets
                .values()
                .flatten()
                .any(|p| p == &format!("{node}.{field}"))
        };
        for (id, n) in self.graph.as_object().into_iter().flatten() {
            let class = n["class_type"].as_str().unwrap_or_default();
            let args = &n["inputs"];
            if matches!(class, "CreateVideo" | "VHS_VideoCombine") {
                let connected = graph::linked(&args["audio"]).is_some();
                if (wf.audio == AudioControl::AlwaysOn && !connected)
                    || (wf.audio == AudioControl::Unsupported && connected)
                {
                    return Err("音频声明与视频合成节点的实际接线不符".into());
                }
            }
            if let Some(size) = wf.dimensions
                && (class.starts_with("Empty") || class.contains("MiniMaxH3"))
            {
                for (key, expected) in [("width", size.width), ("height", size.height)] {
                    if args[key].as_u64().is_some_and(|v| v != u64::from(expected))
                        && !bound(id, key)
                    {
                        return Err("声明的固定尺寸与实际节点尺寸不符".into());
                    }
                }
            }
            if matches!(
                class,
                "MiniMaxH3ImageToVideo" | "MiniMaxH3ReferenceToVideo" | "EmptyMiniMaxH3LatentAV"
            ) {
                if let Some(length) = args["length"].as_u64()
                    && !bound(id, "length")
                    && (wf.timing != Timing::Fixed
                        || wf.frames.is_some_and(|v| u64::from(v) != length))
                {
                    return Err("H3 实际帧数与时长设置不符，请绑定长度或确认固定帧数".into());
                }
                if !wf.formats.is_empty()
                    && ["width", "height"]
                        .iter()
                        .any(|f| args[*f].is_number() && !bound(id, f))
                {
                    return Err("H3 长宽仍固定在生成节点上，所选规格不会生效".into());
                }
            }
            if matches!(class, "CreateVideo" | "VHS_VideoCombine")
                && let Some(fps) = wf.fps
            {
                let key = if class == "CreateVideo" {
                    "fps"
                } else {
                    "frame_rate"
                };
                if args[key].as_f64().is_some_and(|n| n != f64::from(fps)) && !bound(id, key) {
                    return Err("帧率与视频合成节点不符".into());
                }
            }
        }
        Ok(())
    }

    pub(super) fn check_slots(
        &self,
        cap: Capability,
        ref_images: usize,
        first: usize,
        last: usize,
        videos: usize,
        audios: usize,
    ) -> Result<()> {
        use SlotKind::*;
        let total = |kind| self.slots.iter().filter(|s| s.kind == kind).count();
        let check = |kind, n| {
            let min = self
                .slots
                .iter()
                .filter(|s| s.kind == kind && s.required)
                .count();
            let max = total(kind);
            if !(min..=max).contains(&n) {
                return Err(format!(
                    "{}数量应为 {min} 至 {max}，当前为 {n}",
                    kind.label()
                ));
            }
            Ok(())
        };
        if cap == Capability::ReferenceToVideo {
            for (kind, n) in [
                (Image, ref_images),
                (First, first),
                (Last, last),
                (Video, videos),
                (Audio, audios),
            ] {
                check(kind, n)?;
            }
            return Ok(());
        }
        let images = ref_images + first + last;
        for (kind, n) in [
            (Image, images.saturating_sub(total(First) + total(Last))),
            (Video, videos),
            (Audio, audios),
        ] {
            check(kind, n)?;
        }
        Ok(())
    }

    /// Ordered by each media role. A tail supplied separately is still index 1.
    pub(super) fn files<'a>(
        &self,
        input: &'a Input,
        extras: &'a RequestExtras,
    ) -> Vec<Option<&'a [u8]>> {
        let mut images = input.images.iter();
        let mut videos = extras.videos.iter();
        let mut audios = extras.audios.iter();
        let mixed_ref = input.capability == Capability::ReferenceToVideo;
        self.slots
            .iter()
            .map(|s| {
                let raw = match s.kind {
                    SlotKind::First => {
                        if mixed_ref {
                            extras.first_frame.as_ref()
                        } else {
                            input.images.first()
                        }
                    }
                    SlotKind::Last => {
                        if mixed_ref {
                            extras.last_frame.as_ref()
                        } else {
                            extras.last_frame.as_ref().or(input.images.get(1))
                        }
                    }
                    SlotKind::Mask => input.mask.as_ref(),
                    SlotKind::Image => images.next(),
                    SlotKind::Video => videos.next(),
                    SlotKind::Audio => audios.next(),
                };
                raw.map(Vec::as_slice)
            })
            .collect()
    }

    pub(super) fn dry_run(
        &self,
        wf: &WorkflowPreset,
        plan: &WorkflowPlan,
        count: usize,
        extras: &RequestExtras,
    ) -> Result<()> {
        let neg = validate_negative_prompt(extras.negative_prompt.as_deref())?;
        let sample = Input {
            prompt: "preview".into(),
            capability: wf.capability,
            dimensions: plan.dimensions,
            seconds: plan.seconds,
            seed: plan.seed,
            images: vec![vec![]; count],
            mask: wf.capability.mask().then(Vec::new),
        };
        let names = self
            .files(&sample, extras)
            .iter()
            .map(|v| v.map(|_| "sample".to_string()))
            .collect::<Vec<_>>();
        self.render(
            wf,
            plan,
            &sample.prompt,
            neg,
            plan.seed.unwrap_or(0),
            &names,
        )?;
        Ok(())
    }

    pub(super) fn render(
        &self,
        wf: &WorkflowPreset,
        plan: &WorkflowPlan,
        prompt: &str,
        negative_prompt: Option<&str>,
        seed: u32,
        files: &[Option<String>],
    ) -> Result<Value> {
        if files.len() != self.slots.len() {
            return Err("参考素材数量与工作流不符".into());
        }
        let mut graph = self.graph.clone();
        let format = wf.formats.iter().find(|f| {
            plan.resolution.as_ref() == Some(&f.resolution)
                && plan.aspect_ratio.as_ref() == Some(&f.ratio)
        });
        for (key, paths) in &self.targets {
            let value = match key.as_str() {
                "prompt" => json!(prompt),
                "negative_prompt" => json!(negative_prompt.unwrap_or("")),
                "seed" => json!(seed),
                "width" => json!(plan.dimensions.map(|d| d.width)),
                "height" => json!(plan.dimensions.map(|d| d.height)),
                "seconds" => json!(plan.seconds),
                "frames" => json!(plan.frames),
                "last_index" => json!(plan.frames.and_then(|f| f.checked_sub(1))),
                "fps" => json!(plan.fps),
                "ratio_label" => json!(format.and_then(|f| f.ratio_label.as_ref())),
                "megapixels" => json!(format.and_then(|f| f.megapixels)),
                "resolution" => json!(plan.resolution),
                "aspect_ratio" => json!(plan.aspect_ratio),
                "generate_audio" => json!(plan.generate_audio),
                _ => wf
                    .parameter(key)
                    .map(|p| p.default.clone())
                    .ok_or("工作流包含未解析的参数")?,
            };
            if value.is_null() {
                return Err("工作流缺少有效参数，未上传素材".into());
            }
            for path in paths {
                let (node, field) = target(path)?;
                graph[node]["inputs"][field] = value.clone();
            }
        }
        for (slot, file) in self.slots.iter().zip(files) {
            let (node, key) = target(&slot.target)?;
            if let Some(name) = file {
                graph[node]["inputs"][key] = json!(name);
            } else if !slot.required {
                for path in &slot.optional_inputs {
                    let (id, field) = target(path)?;
                    graph[id]["inputs"]
                        .as_object_mut()
                        .ok_or("可选素材连线无效")?
                        .remove(field);
                }
                graph.as_object_mut().ok_or("无效的工作流图")?.remove(node);
            } else {
                return Err(format!("缺少{}", slot.kind.label()));
            }
        }
        Ok(graph)
    }
}
