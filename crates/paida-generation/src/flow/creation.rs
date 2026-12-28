//! The only model controls a creator needs. No graph, binding, revision,
//! workflow identifier, sampler setting or private defaults cross this boundary.
use super::*;
use crate::Profile;
use serde_json::json;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, JsonSchema)]
pub struct CreationSlot {
    pub kind: SlotKind,
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
pub struct CreationSpec {
    pub capability: Capability,
    pub formats: Vec<WorkflowFormat>,
    pub durations: Vec<u32>,
    pub dimensions: Option<Dimensions>,
    pub frames: Option<u32>,
    pub fps: Option<u32>,
    pub audio: AudioControl,
    pub timing: Timing,
    pub parameters: Vec<WorkflowParameter>,
    pub seed_bound: bool,
    pub slots: Vec<CreationSlot>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub supports_anchored_reference: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub supports_negative_prompt: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub supports_anchor_strength: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub supports_motion_guidance: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub supports_lip_sync: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub supports_lip_sync_window: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub supports_voice_guide: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cfg_active: bool,
}

impl CreationSpec {
    pub fn choose_format(
        &self,
        ratio: Option<&str>,
        resolution: Option<&str>,
    ) -> Option<&WorkflowFormat> {
        plan::choose_row(&self.formats, &self.parameters, None, ratio, resolution)
    }
    pub fn seconds_default(&self) -> Option<u32> {
        self.parameter("seconds")
            .and_then(|p| p.default.as_u64())
            .and_then(|n| u32::try_from(n).ok())
            .or_else(|| plan::nominal_seconds(&self.durations, self.frames, self.fps))
    }
    /// Frame count for the default shot, including the H3 scheduler's alignment.
    /// A settings draft may contain incomplete or out-of-range timing data.
    pub fn frames_default(&self) -> Option<u32> {
        if self.timing == Timing::Fixed {
            return self.frames;
        }
        self.frames_for_seconds(self.seconds_default()?)
    }

    /// Use the same alignment for the editor and the submitted plan.
    pub fn frames_for_seconds(&self, seconds: u32) -> Option<u32> {
        if self.timing == Timing::Fixed {
            return self.frames;
        }
        if !(1..=600).contains(&seconds) {
            return None;
        }
        let fps = self.fps.filter(|s| (1..=240).contains(s))?;
        Some(if self.timing == Timing::H3 {
            plan::h3_frames(seconds, fps)
        } else {
            seconds * fps
        })
    }
    pub fn slot_limit(&self, kind: SlotKind) -> usize {
        self.slots.iter().filter(|s| s.kind == kind).count()
    }
    pub fn slot_min(&self, kind: SlotKind) -> usize {
        self.slots
            .iter()
            .filter(|s| s.kind == kind && s.required)
            .count()
    }
    pub fn parameter(&self, key: &str) -> Option<&WorkflowParameter> {
        self.parameters.iter().find(|p| p.key == key)
    }

    pub(crate) fn summary(&self) -> Value {
        use SlotKind::*;
        let mut result = json!(self);
        result["slot_limits"] = json!({
            "images":self.slot_limit(Image)+self.slot_limit(First)+self.slot_limit(Last),
            "videos":self.slot_limit(Video),
            "audios":self.slot_limit(Audio)
        });
        result
    }
}

impl WorkflowPreset {
    pub(super) fn creation_spec(&self) -> CreationSpec {
        let slots: Vec<CreationSlot> = self
            .declared_slots()
            .iter()
            .map(|s| CreationSlot {
                kind: s.kind,
                required: s.required,
            })
            .collect();
        let allowed = |key: &str, value: Value| {
            self.parameter(key)
                .is_none_or(|parameter| parameter.check_value(&value, true).is_ok())
        };
        let durations = self
            .durations
            .iter()
            .copied()
            .filter(|v| allowed("seconds", json!(v)))
            .collect();
        let formats = self
            .formats
            .iter()
            .filter(|row| {
                allowed("aspect_ratio", json!(row.ratio))
                    && allowed("resolution", json!(row.resolution))
            })
            .map(|row| WorkflowFormat {
                ratio: row.ratio.clone(),
                resolution: row.resolution.clone(),
                width: row.width,
                height: row.height,
                ..Default::default()
            })
            .collect();
        let parameters = self
            .parameters
            .iter()
            .filter(|p| p.standard())
            .cloned()
            .collect();
        let seed_bound = self.workflow.as_ref().is_some_and(|w| {
            w.bindings.contains_key("seed")
                || w.graph
                    .as_object()
                    .into_iter()
                    .flatten()
                    .flat_map(|(_, n)| n["inputs"].as_object().into_iter().flatten())
                    .any(|(_, v)| crate::template::token(v) == Some("seed"))
        });
        let supports_anchored_reference = self.capability == Capability::ReferenceToVideo
            && slots.iter().any(|s| s.kind == SlotKind::First);
        let has_audio_slot = self.capability == Capability::ReferenceToVideo
            && self.audio != AudioControl::Unsupported
            && slots.iter().any(|s| s.kind == SlotKind::Audio);
        let supports_negative_prompt = self.workflow.as_ref().is_some_and(|w| {
            w.bindings.contains_key("negative_prompt")
                || graph::active(w, self.capability)
                    .ok()
                    .as_ref()
                    .unwrap_or(&w.graph)
                    .as_object()
                    .into_iter()
                    .flatten()
                    .flat_map(|(_, n)| n["inputs"].as_object().into_iter().flatten())
                    .any(|(_, v)| crate::template::token(v) == Some("negative_prompt"))
        });
        CreationSpec {
            capability: self.capability,
            formats,
            durations,
            dimensions: self.dimensions,
            frames: self.frames,
            fps: self.fps,
            audio: self.audio,
            timing: self.timing,
            parameters,
            seed_bound,
            slots,
            supports_anchored_reference,
            supports_negative_prompt,
            supports_anchor_strength: false,
            supports_motion_guidance: false,
            supports_lip_sync: has_audio_slot,
            supports_lip_sync_window: false,
            supports_voice_guide: has_audio_slot,
            cfg_active: false,
        }
    }

    fn input_range(&self) -> ([usize; 3], [usize; 3]) {
        let slots = self.declared_slots();
        let mut min = [0usize; 3];
        let mut max = [0usize; 3];
        for slot in &*slots {
            let index = match slot.kind {
                SlotKind::Image | SlotKind::First | SlotKind::Last => 0,
                SlotKind::Video => 1,
                SlotKind::Audio => 2,
                SlotKind::Mask => continue,
            };
            max[index] += 1;
            if slot.required {
                min[index] += 1;
            }
        }
        (min, max)
    }
    pub(super) fn accepts_counts(&self, counts: [usize; 3]) -> bool {
        let (min, max) = self.input_range();
        (0..3).all(|i| (min[i]..=max[i]).contains(&counts[i]))
    }
    pub(super) fn accepts_request(
        &self,
        ref_images: usize,
        first: usize,
        last: usize,
        videos: usize,
        audios: usize,
    ) -> bool {
        if self.capability != Capability::ReferenceToVideo {
            return self.accepts_counts([ref_images + first + last, videos, audios]);
        }
        let slots = self.declared_slots();
        let range = |kind| {
            let mut min = 0usize;
            let mut max = 0usize;
            for slot in &*slots {
                if slot.kind == kind {
                    max += 1;
                    if slot.required {
                        min += 1;
                    }
                }
            }
            (min, max)
        };
        [
            (SlotKind::Image, ref_images),
            (SlotKind::First, first),
            (SlotKind::Last, last),
            (SlotKind::Video, videos),
            (SlotKind::Audio, audios),
        ]
        .into_iter()
        .all(|(kind, n)| {
            let (min, max) = range(kind);
            (min..=max).contains(&n)
        })
    }
}

impl Profile {
    pub fn has_model_routes(&self, model: &str) -> bool {
        self.tela_model(model).is_some()
            || (self.driver == crate::Driver::Comfyui
                && self.workflows.iter().any(|wf| wf.model_id == model))
    }
    pub fn supports_model_route(&self, model: &str, cap: Capability) -> bool {
        if let Some((m, tela)) = self.tela_model(model) {
            return self.enabled
                && m.enabled
                && m.capabilities.contains(&cap)
                && self.capabilities.contains(&cap)
                && tela.advertised(self, m, cap);
        }
        self.has_model_routes(model)
            && self.enabled
            && self.capabilities.contains(&cap)
            && self
                .current_routes(model, cap)
                .any(|wf| self.viable_inputs(wf) && self.advertisable(wf))
            && (self.models.is_empty() && self.model.trim() == model
                || self.models.iter().any(|entry| {
                    entry.enabled && entry.id == model && entry.capabilities.contains(&cap)
                }))
    }
    fn asset_limits(&self, model: &str) -> [usize; 3] {
        let entry = self.models.iter().find(|m| m.id == model);
        [
            entry
                .and_then(|m| m.max_input_images)
                .unwrap_or(16)
                .min(self.max_references.unwrap_or(16)),
            entry.and_then(|m| m.max_input_videos).unwrap_or(3).min(3),
            3,
        ]
    }
    pub(crate) fn viable_inputs(&self, wf: &WorkflowPreset) -> bool {
        let limits = self.asset_limits(&wf.model_id);
        let (min, max) = wf.input_range();
        (0..3).all(|i| min[i] <= limits[i])
            && (!wf.capability.reference() || (0..3).any(|i| max[i].min(limits[i]) > 0))
    }

    /// Preview a single workflow's declared controls, including locked values
    /// and this connection's material limits. This also works for local drafts.
    /// Use creation_spec_for_inputs to select a runnable route for a shot.
    pub fn preview_workflow(&self, wf: &WorkflowPreset) -> Result<CreationSpec> {
        let mut spec = wf.creation_spec();
        if let Some(model) = self.models.iter().find(|m| m.id == wf.model_id) {
            spec.apply_model_limits(model)?;
        }
        let [mut images, mut video, mut audio] = self.asset_limits(&wf.model_id);
        spec.slots.retain(|slot| {
            let left = match slot.kind {
                SlotKind::Image | SlotKind::First | SlotKind::Last => &mut images,
                SlotKind::Video => &mut video,
                SlotKind::Audio => &mut audio,
                SlotKind::Mask => return true,
            };
            if *left == 0 {
                return false;
            }
            *left -= 1;
            true
        });
        spec.supports_anchored_reference = spec.capability == Capability::ReferenceToVideo
            && spec.slots.iter().any(|s| s.kind == SlotKind::First);
        let has_audio_slot = spec.capability == Capability::ReferenceToVideo
            && spec.audio != AudioControl::Unsupported
            && spec.slots.iter().any(|s| s.kind == SlotKind::Audio);
        spec.supports_lip_sync = has_audio_slot;
        spec.supports_lip_sync_window = false;
        spec.supports_voice_guide = has_audio_slot;
        Ok(spec)
    }

    /// Maximum for adding another source, including routes of a different
    /// arity. Current controls always belong to the one effective route.
    pub fn model_slot_limit(&self, model: &str, cap: Capability, kind: SlotKind) -> usize {
        if !self.supports_model_route(model, cap) {
            return 0;
        }
        if let Some((m, tela)) = self.tela_model(model) {
            return tela.limit_for(self, m, cap, kind);
        }
        let limits = self.asset_limits(model);
        let ceiling = match kind {
            SlotKind::Image | SlotKind::First | SlotKind::Last => limits[0],
            SlotKind::Video => limits[1],
            SlotKind::Audio => limits[2],
            SlotKind::Mask => 1,
        };
        self.current_routes(model, cap)
            .filter(|route| self.viable_inputs(route) && self.advertisable(route))
            .map(|p| p.slot_limit(kind))
            .max()
            .unwrap_or_default()
            .min(ceiling)
    }
    pub(crate) fn is_current_route(&self, wf: &WorkflowPreset) -> bool {
        wf.ready()
            && !self.workflows.iter().any(|other| {
                other.ready()
                    && other.model_id == wf.model_id
                    && other.variant_id == wf.variant_id
                    && other.version > wf.version
            })
    }
    pub(super) fn current_routes<'a>(
        &'a self,
        model: &'a str,
        cap: Capability,
    ) -> impl Iterator<Item = &'a WorkflowPreset> {
        self.workflows.iter().filter(move |wf| {
            wf.model_id == model && wf.capability == cap && self.is_current_route(wf)
        })
    }
    pub fn creation_spec(
        &self,
        model: &str,
        capability: Capability,
        image_count: usize,
    ) -> Result<Option<CreationSpec>> {
        self.creation_spec_for_inputs(model, capability, image_count, 0, 0)
    }
    /// Counts contain all chosen images, including a separate tail. With no
    /// media yet the editor can preview the model's preferred controls.
    pub fn creation_spec_for_inputs(
        &self,
        model: &str,
        capability: Capability,
        image_count: usize,
        video_count: usize,
        audio_count: usize,
    ) -> Result<Option<CreationSpec>> {
        if !self.has_model_routes(model) {
            return Ok(None);
        }
        if !self.supports_model_route(model, capability) {
            for wf in self.current_routes(model, capability) {
                self.preview_workflow(wf)?;
            }
            return Err("模型未启用此生成方式，请检查模型设置".into());
        }
        let counts = [image_count, video_count, audio_count];
        let limits = self.asset_limits(model);
        if (0..3).any(|i| counts[i] > limits[i]) {
            return Err("所选素材数量超出模型限制".into());
        }
        if let Some((m, tela)) = self.tela_model(model) {
            if counts != [0, 0, 0] {
                tela.counts(self, m, capability, counts)?;
            }
            return tela.spec(self, m, capability).map(Some);
        }
        let mut filter = Some(counts);
        if counts == [0, 0, 0] && capability.reference() {
            // An unfilled composer may have several disjoint routes. Start
            // with the configured preference or the smallest attainable
            // input set. Do not turn this hint into a dispatch fallback.
            if self.current_routes(model, capability).any(|wf| wf.default) {
                filter = None;
            } else {
                filter = self
                    .current_routes(model, capability)
                    .filter_map(|p| {
                        let (mut min, max) = p.input_range();
                        if min == [0, 0, 0] {
                            min[(0..3).find(|&i| max[i] > 0)?] = 1;
                        }
                        Some(min)
                    })
                    .min_by_key(|counts| (counts.iter().sum::<usize>(), counts[2], counts[1]));
            }
        }
        plan::route(self, model, capability, None, filter)
            .and_then(|wf| wf.map(|f| self.preview_workflow(f)).transpose())
    }
    pub(crate) fn creation_summaries(&self, id: &str, capabilities: &[Capability]) -> Vec<Value> {
        let mut result = Vec::new();
        for &cap in capabilities {
            if !self.supports_model_route(id, cap) {
                continue;
            }
            if let Some((m, tela)) = self.tela_model(id) {
                if let Ok(spec) = tela.spec(self, m, cap) {
                    result.push(spec.summary());
                }
                continue;
            }
            let preferred = self
                .current_routes(id, cap)
                .find(|p| p.default && self.viable_inputs(p))
                .map(WorkflowPreset::input_range);
            for route in self
                .current_routes(id, cap)
                .filter(|p| self.viable_inputs(p))
            {
                if !route.default
                    && let Some((lo, hi)) = preferred
                {
                    let (min, max) = route.input_range();
                    // A fully shadowed alternative can never be selected
                    // from a real shot. Do not advertise unavailable values.
                    if (0..3).all(|i| lo[i] <= min[i] && hi[i] >= max[i]) {
                        continue;
                    }
                }
                let Ok(spec) = self.preview_workflow(route) else {
                    continue;
                };
                let summary = spec.summary();
                if !result.contains(&summary) {
                    result.push(summary);
                }
            }
        }
        result
    }
}

/// Named output controls have one writer. Neither hand-edited device
/// JSON nor aliases through a primitive may repurpose them as sampler knobs.
pub(super) fn compatible_role(g: &Value, node: &str, field: &str, role: &str) -> bool {
    let allows = |name: &str| match name {
        "seed" | "noise_seed" => role == "seed",
        "prompt" | "positive" | "positive_prompt" => role == "prompt",
        "text" | "text_g" | "text_l" => matches!(role, "prompt" | "negative_prompt"),
        "negative" | "negative_prompt" => role == "negative_prompt",
        "width" | "height" | "frames" | "seconds" | "resolution" | "generate_audio"
        | "megapixels" => role == name,
        "frame_idx" => role == "last_index",
        "fps" | "frame_rate" => role == "fps",
        "length" => matches!(role, "seconds" | "frames"),
        "aspect_ratio" => matches!(role, "aspect_ratio" | "ratio_label"),
        "multiple" | "batch_size" => false,
        _ => true,
    };
    if !allows(field) {
        return false;
    }
    if !g[node]["class_type"]
        .as_str()
        .is_some_and(|s| s.starts_with("Primitive"))
    {
        return true;
    }
    graph::consumers(g, node).iter().all(|path| {
        graph::target(path).is_ok_and(|(id, key)| {
            if key == "values.a" && g[id]["class_type"] == "ComfyMathExpression" {
                return role == "seconds";
            }
            allows(key)
        })
    })
}

/// Settings may expose only literal, safe scalar controls. A creator can
/// change standard controls only, irrespective of private editor placement.
pub fn editable_scalar_target(graph: &Value, path: &str) -> bool {
    let Ok((id, field)) = graph::target(path) else {
        return false;
    };
    let Some(class) = graph[id]["class_type"].as_str() else {
        return false;
    };
    if graph::loader(class).is_some()
        || protected_input(field)
        || !compatible_role(graph, id, field, "")
        || class.starts_with("Primitive") && graph::check_scalar_destinations(graph, id).is_err()
    {
        return false;
    }
    graph::scalar_target(graph, path)
        .is_ok_and(|value| params::scalar(value) && crate::template::token(value).is_none())
}

impl Profile {
    /// Diagnose *overlapping* inputs, not merely a repeated capability.
    /// For example a single-source edit and a two-source composition can
    /// coexist without choosing a preferred variant.
    pub fn model_route_issues(&self, model: &str) -> Vec<String> {
        let mut issues = Vec::new();
        let caps = self
            .workflows
            .iter()
            .filter(|wf| wf.model_id == model && wf.ready())
            .map(|wf| wf.capability)
            .collect::<std::collections::BTreeSet<_>>();
        for cap in caps {
            let routes = self
                .current_routes(model, cap)
                .map(|wf| (wf.input_range(), wf.default))
                .collect::<Vec<_>>();
            if routes.len() < 2 {
                continue;
            }
            let motion = if cap == Capability::ReferenceToVideo {
                3
            } else {
                0
            };
            'counts: for images in 0..=16 {
                for videos in 0..=motion {
                    for audios in 0..=motion {
                        let counts = [images, videos, audios];
                        if cap.reference() && counts == [0, 0, 0] {
                            continue;
                        }
                        let mut matching = 0;
                        let mut preferred = 0;
                        for ((min, max), primary) in &routes {
                            if (0..3).all(|i| (min[i]..=max[i]).contains(&counts[i])) {
                                matching += 1;
                                preferred += usize::from(*primary);
                            }
                        }
                        if matching > 1 && preferred != 1 {
                            let mut sizes = vec![format!("{images} 张图片")];
                            if videos > 0 {
                                sizes.push(format!("{videos} 段视频"));
                            }
                            if audios > 0 {
                                sizes.push(format!("{audios} 段音频"));
                            }
                            issues.push(format!("{}使用{}时有 {matching} 个方案匹配，请在模型设置中指定唯一默认方案",
                                cap.label(),sizes.join("、")));
                            break 'counts;
                        }
                    }
                }
            }
        }
        issues
    }
}
