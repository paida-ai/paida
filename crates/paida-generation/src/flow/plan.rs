//! Resolve exactly one saved version. This module performs no I/O.
use super::{compile::Layout, *};
use crate::{Driver, ModelEntry, Profile, RequestExtras};
use serde_json::json;

pub fn select_workflow<'a>(
    p: &'a Profile,
    model_id: &str,
    capability: Capability,
    selection: Option<&WorkflowSelection>,
) -> Result<Option<&'a WorkflowPreset>> {
    route(p, model_id, capability, selection, None)
}

/// Resolve the newest enabled release of each alternative, then narrow by
/// the real upload counts before considering a preferred route. An old
/// release is never a fallback when today's one cannot consume the inputs.
pub(super) fn route<'a>(
    p: &'a Profile,
    model_id: &str,
    capability: Capability,
    selection: Option<&WorkflowSelection>,
    counts: Option<[usize; 3]>,
) -> Result<Option<&'a WorkflowPreset>> {
    route_where(p, model_id, capability, selection, |wf| {
        counts.is_none_or(|c| wf.accepts_counts(c))
    })
}

fn route_where<'a>(
    p: &'a Profile,
    model_id: &str,
    capability: Capability,
    selection: Option<&WorkflowSelection>,
    accepts: impl Fn(&WorkflowPreset) -> bool,
) -> Result<Option<&'a WorkflowPreset>> {
    let scoped = |wf: &&WorkflowPreset| wf.model_id == model_id;
    if !p.workflows.iter().any(|wf| scoped(&wf)) {
        if selection.is_some() {
            return Err("模型配置已改变，请重新预检".into());
        }
        return Ok(None);
    }
    if p.driver != Driver::Comfyui {
        return Err("当前服务不支持此模型配置".into());
    }
    let id = selection.map(|s| s.variant_id.as_str()).unwrap_or("");
    let version = selection.map_or(0, |s| s.version);
    if selection.is_some_and(|s| !s.overrides.is_empty()) {
        return Err("生成请求不能改写模型内部参数，请在模型设置中调整".into());
    }
    if selection.is_some() && (id.is_empty() || version == 0) {
        return Err("原预检信息不完整，请重新预检".into());
    }
    let mut latest = BTreeMap::<&str, &WorkflowPreset>::new();
    for wf in p.workflows.iter().filter(scoped).filter(|wf| {
        wf.ready()
            && (id.is_empty() || wf.variant_id == id)
            && (version == 0 || wf.version == version)
    }) {
        if let Some(other) = latest.get(wf.variant_id.as_str()) {
            if wf.version == other.version {
                return Err("模型配置重复，请检查模型设置".into());
            }
            if wf.version < other.version {
                continue;
            }
        }
        latest.insert(&wf.variant_id, wf);
    }
    latest.retain(|_, wf| wf.capability == capability && p.viable_inputs(wf));
    latest.retain(|_, wf| accepts(wf));
    if latest.len() == 1 {
        return Ok(latest.into_values().next());
    }
    if latest.is_empty() {
        return Err(format!(
            "所选模型的{}不支持当前素材组合，或原预检已失效，请检查模型设置",
            capability.label()
        ));
    }
    let mut defaults = latest.into_values().filter(|wf| wf.default);
    let chosen = defaults
        .next()
        .ok_or("所选模型有多个匹配方案，请在模型设置中指定默认方案")?;
    if defaults.next().is_some() {
        return Err("模型设置中有多个默认方案，请先指定一个".into());
    }
    Ok(Some(chosen))
}

/// A version from a project, a service-wide default and a workflow setting
/// are distinct. Only the workflow is authoritative for this model and mode.
pub fn resolve_plan(
    service: &Profile,
    capability: Capability,
    count: usize,
    size: Option<Dimensions>,
    seconds: Option<u32>,
    extras: &RequestExtras,
) -> Result<Option<WorkflowPlan>> {
    let model = service.select_model(capability, extras.model_override.as_deref())?;
    if let Some(mapping) = &model.tela {
        return tela::resolve(
            service, &model, mapping, capability, count, size, seconds, extras,
        )
        .map(Some);
    }
    let has_first = extras.first_frame.is_some();
    let has_last = extras.last_frame.is_some();
    if has_first && capability != Capability::ReferenceToVideo {
        return Err("仅全能参考模式可通过首帧锚点与参考素材组合".into());
    }
    if has_last && capability == Capability::ReferenceToVideo && !has_first {
        return Err("全能参考模式下指定尾帧锚点前必须先指定首帧锚点".into());
    }
    if has_last && !matches!(capability, Capability::FirstLastFrame | Capability::ReferenceToVideo)
    {
        return Err("尾帧图片只可用于首尾帧或带起幅锚点的全能参考模式".into());
    }
    let first = usize::from(has_first);
    let last = usize::from(has_last);
    let Some(wf) = route_where(service, &model.id, capability, extras.flow.as_ref(), |wf| {
        wf.accepts_request(count, first, last, extras.videos.len(), extras.audios.len())
    })?
    else {
        if !extras.videos.is_empty() || !extras.audios.is_empty() {
            return Err("所选服务或模型没有配置视频和音频参考槽位".into());
        }
        return Ok(None);
    };
    let layout = wf.validated_layout()?;
    validate_counts(service, &model, wf, &layout, count, extras)?;
    media::validate_extra(extras, layout.h3, false)?;
    for data in [&extras.first_frame, &extras.last_frame]
        .into_iter()
        .flatten()
        .filter(|d| !d.is_empty())
    {
        media::validate_reference_image(data)?;
    }
    let plan = wf.plan(&model, size, seconds, extras, &layout)?;
    if capability == Capability::Panorama
        && let Some(d) = plan.dimensions
        && (!(256..=8192).contains(&d.width) || d.width != 2 * d.height)
    {
        return Err("全景服务需要 2∶1 画幅，宽度 256 到 8192 像素".into());
    }
    // Validate the exact set of slots and effective scalar values before any upload.
    layout.dry_run(wf, &plan, count, extras)?;
    Ok(Some(plan))
}

fn validate_counts(
    service: &Profile,
    model: &ModelEntry,
    wf: &WorkflowPreset,
    layout: &Layout,
    count: usize,
    extras: &RequestExtras,
) -> Result<()> {
    let cap = wf.capability;
    let has_first = extras.first_frame.is_some();
    let has_last = extras.last_frame.is_some();
    if has_first && cap != Capability::ReferenceToVideo {
        return Err("仅全能参考模式可通过首帧锚点与参考素材组合".into());
    }
    if has_last && cap == Capability::ReferenceToVideo && !has_first {
        return Err("全能参考模式下指定尾帧锚点前必须先指定首帧锚点".into());
    }
    if has_last && !matches!(cap, Capability::FirstLastFrame | Capability::ReferenceToVideo) {
        return Err("尾帧图片只可用于首尾帧或带起幅锚点的全能参考模式".into());
    }
    if !extras.image_roles.is_empty() && extras.image_roles.len() != count {
        return Err("参考图角色数量必须与参考图数量一致".into());
    }
    let neg = validate_negative_prompt(extras.negative_prompt.as_deref())?;
    if neg.is_some() && !layout.has("negative_prompt") {
        return Err("当前工作流未绑定负向提示词，不支持负向约束".into());
    }
    let has_anchors = matches!(cap, Capability::ImageToVideo | Capability::FirstLastFrame)
        || (cap == Capability::ReferenceToVideo && has_first);
    if let Some(strength) = extras.anchor_strength {
        if !has_anchors {
            return Err("起收幅保护力度仅在指定首帧或首尾帧锚点时有效".into());
        }
        if strength != AnchorStrength::Strict {
            return Err("当前工作流不支持调节起收幅保护力度".into());
        }
    }
    let mode = extras.performance_mode.unwrap_or(PerformanceMode::Auto);
    if let Some(window) = extras.lip_sync_window {
        validate_lip_sync_window(window)?;
        if mode != PerformanceMode::LipSync {
            return Err("局部口型同步区间仅在口型同步模式下有效".into());
        }
        return Err("当前 ComfyUI 工作流不支持局部口型同步区间".into());
    }
    if !cap.video() && mode != PerformanceMode::Auto {
        return Err("对白与口型表演模式仅支持视频生成".into());
    }
    let first = usize::from(has_first);
    let last = usize::from(has_last);
    let images = count
        .checked_add(first + last)
        .ok_or("参考图数量超出限制")?;
    if images
        > model
            .max_input_images
            .unwrap_or(16)
            .min(service.max_references.unwrap_or(16))
    {
        return Err("参考图数量超出模型或服务允许的上限".into());
    }
    let videos = extras.videos.len();
    let audios = extras.audios.len();
    if videos > model.max_input_videos.unwrap_or(3) || videos > 3 || audios > 3 {
        return Err("参考视频或参考音频数量超出模型允许的上限".into());
    }
    if cap != Capability::ReferenceToVideo && (videos > 0 || audios > 0) {
        return Err("视频和音频素材只可用于全能参考模式".into());
    }
    let audio_slots = layout
        .slots
        .iter()
        .filter(|s| s.kind == SlotKind::Audio)
        .count();
    match mode {
        PerformanceMode::Auto => {}
        PerformanceMode::LipSync => {
            if cap != Capability::ReferenceToVideo || audio_slots == 0 {
                return Err("当前工作流未配置音频参考槽位，不支持口型同步".into());
            }
            if wf.audio == AudioControl::Unsupported || extras.generate_audio == Some(false) {
                return Err("当前工作流不支持开启视频声音，无法执行口型同步".into());
            }
            if audios != 1 {
                return Err("口型同步模式必须且只能提供 1 段音频参考".into());
            }
        }
        PerformanceMode::VoiceGuide => {
            if cap != Capability::ReferenceToVideo || audio_slots == 0 {
                return Err("当前工作流未配置音频参考槽位，不支持音色引导".into());
            }
            if wf.audio == AudioControl::Unsupported || extras.generate_audio == Some(false) {
                return Err("当前工作流不支持开启视频声音，无法执行音色引导".into());
            }
            if audios == 0 {
                return Err("音色引导模式至少需要 1 段音频参考".into());
            }
            if audios > audio_slots {
                return Err(format!(
                    "当前工作流仅有 {audio_slots} 个音频槽位，无法承载 {audios} 段音色引导音频"
                ));
            }
        }
        PerformanceMode::SilentListen => {
            if audios > 0 {
                return Err("闭嘴聆听模式禁止上传参考音频".into());
            }
            if extras.generate_audio == Some(true) {
                return Err("闭嘴聆听模式不能开启视频声音".into());
            }
            if wf.audio == AudioControl::AlwaysOn {
                return Err("当前工作流固定开启视频声音，不支持闭嘴聆听静音模式".into());
            }
        }
        PerformanceMode::AmbientOnly => {
            if audios > 0 {
                return Err("纯环境模式不能上传参考音频".into());
            }
        }
    }
    if let Some(guidance) = extras.motion_guidance {
        if cap != Capability::ReferenceToVideo || videos == 0 {
            return Err("动作视频引导模式仅在携带参考视频时有效".into());
        }
        if guidance != MotionGuidance::Full {
            return Err("当前工作流不支持切换动作视频引导模式".into());
        }
    }
    let valid = match cap {
        Capability::Video | Capability::Image => images == 0,
        Capability::Inpaint | Capability::Panorama | Capability::ImageToVideo => images == 1,
        Capability::FirstLastFrame => images == 2,
        Capability::Edit => images > 0,
        Capability::ReferenceToVideo => images + videos + audios > 0,
        _ => false,
    };
    if !valid {
        return Err(match cap {
            Capability::ReferenceToVideo => "全能参考至少需要一张图片、一段视频或一段音频",
            Capability::FirstLastFrame => "首尾帧模式需要分别指定一张首帧图和一张尾帧图",
            _ => "参考图数量与生成方式不匹配",
        }
        .into());
    }
    layout.check_slots(cap, count, first, last, videos, audios)
}

fn default_value<'a>(p: &'a WorkflowPreset, key: &str) -> Option<&'a Value> {
    p.parameter(key).map(|param| &param.default)
}
fn standard(wf: &WorkflowPreset, key: &str, value: &Value) -> Result<()> {
    if let Some(param) = wf.parameter(key) {
        param.check_value(value, true)?;
    }
    Ok(())
}
pub(super) fn h3_frames(seconds: u32, fps: u32) -> u32 {
    let requested = seconds * fps;
    requested.saturating_sub(5).div_ceil(17) * 17 + 5
}

impl WorkflowPreset {
    pub(super) fn choose_format(
        &self,
        size: Option<Dimensions>,
        ratio: Option<&str>,
        resolution: Option<&str>,
    ) -> Result<Option<&WorkflowFormat>> {
        if let Some(size) = size {
            size.checked()?;
        }
        if self.formats.is_empty() {
            // A mask workflow may derive its canvas from the actual input
            // image. Only that case can inherit a concrete input size.
            let inherited = self.capability.mask() && self.dimensions.is_none();
            if ratio.is_some()
                || resolution.is_some()
                || size.is_some() && size != self.dimensions && !inherited
            {
                return Err("当前模型未提供所选画幅或尺寸，请检查模型设置".into());
            }
            return Ok(None);
        }
        let best = choose_row(&self.formats, &self.parameters, size, ratio, resolution);
        best.map(Some)
            .ok_or_else(|| "所选比例、尺寸或分辨率不匹配，或该规格已固定".into())
    }

    /// Also covers fixed legacy clips declaring just a frame count and rate.
    pub fn nominal_seconds(&self) -> Option<u32> {
        nominal_seconds(&self.durations, self.frames, self.fps)
    }

    fn timing_plan(&self, requested: Option<u32>) -> Result<(Option<u32>, Option<u32>)> {
        let default = default_value(self, "seconds")
            .and_then(Value::as_u64)
            .map(|n| n as u32);
        let nominal = self.nominal_seconds();
        let seconds = requested.or(default).or(nominal);
        if let Some(s) = seconds {
            if !self.capability.video()
                || !(1..=600).contains(&s)
                || if self.durations.is_empty() {
                    nominal != Some(s)
                } else {
                    !self.durations.contains(&s)
                }
            {
                return Err("当前模型不支持所选时长".into());
            }
            standard(self, "seconds", &json!(s))?;
        }
        let frames = match self.timing {
            Timing::Fixed => self.frames,
            Timing::H3 => Some(h3_frames(
                seconds.ok_or("缺少 H3 时长")?,
                self.fps.ok_or("缺少帧率")?,
            )),
            Timing::Seconds => seconds.zip(self.fps).map(|(s, f)| s * f),
        };
        Ok((seconds, frames))
    }

    fn audio_plan(&self, requested: Option<bool>) -> Result<Option<bool>> {
        if !self.capability.video() {
            return if requested.is_some() {
                Err("仅视频模式支持音频开关".into())
            } else {
                Ok(None)
            };
        }
        let audio = match self.audio {
            AudioControl::Unknown => None,
            AudioControl::Toggle => {
                requested.or_else(|| default_value(self, "generate_audio").and_then(Value::as_bool))
            }
            AudioControl::AlwaysOn => Some(true),
            AudioControl::Unsupported => Some(false),
        };
        if requested.is_some() && requested != audio {
            return Err("当前模型不支持所选音频设置".into());
        }
        if let Some(value) = audio {
            standard(self, "generate_audio", &json!(value))?;
        }
        Ok(audio)
    }

    fn plan(
        &self,
        model: &ModelEntry,
        size: Option<Dimensions>,
        seconds: Option<u32>,
        extras: &RequestExtras,
        layout: &Layout,
    ) -> Result<WorkflowPlan> {
        let (seconds, frames) = self.timing_plan(seconds)?;
        let ratio = extras.aspect_ratio.as_deref();
        let resolution = extras.resolution.as_deref();
        let mut format = self.choose_format(size, ratio, resolution)?;
        if let Err(error) = model.check_workflow_output(self.capability, seconds, format) {
            // A creator who explicitly picks just one axis sees the first
            // *jointly* legal row for that choice. Never repair an unedited
            // default, explicit dimensions, or a fully specified pair.
            if size.is_some() || ratio.is_some() == resolution.is_some() {
                return Err(error);
            }
            format = Some(
                choose_row_where(
                    &self.formats,
                    &self.parameters,
                    size,
                    ratio,
                    resolution,
                    |f| {
                        model
                            .check_workflow_output(self.capability, seconds, Some(f))
                            .is_ok()
                    },
                )
                .ok_or(error)?,
            );
        }
        let mode = extras.performance_mode.unwrap_or(PerformanceMode::Auto);
        let audio_request = match (self.audio, mode, extras.generate_audio) {
            (AudioControl::Toggle, PerformanceMode::SilentListen, None) => Some(false),
            (
                AudioControl::Toggle,
                PerformanceMode::LipSync | PerformanceMode::VoiceGuide,
                None,
            ) => Some(true),
            (_, _, req) => req,
        };
        let generate_audio = self.audio_plan(audio_request)?;
        let selection = self.selection();
        // Kept for decoding historical receipts. Private values are taken
        // directly from the approved catalogue entry only at dispatch.
        let values = BTreeMap::new();
        let mut defaults = BTreeMap::new();
        let mut labels = BTreeMap::new();
        if let Some(first) = self.formats.first() {
            defaults.insert("aspect_ratio".into(), json!(first.ratio));
            labels.insert("aspect_ratio".into(), "画幅比例".into());
            defaults.insert("resolution".into(), json!(first.resolution));
            labels.insert("resolution".into(), "分辨率".into());
        }
        if let Some(duration) = self.durations.first() {
            defaults.insert("seconds".into(), json!(duration));
            labels.insert("seconds".into(), "时长".into());
        }
        for param in self.parameters.iter().filter(|p| p.standard()) {
            labels.insert(param.key.clone(), param.label.clone());
            defaults.insert(param.key.clone(), param.default.clone());
        }
        let seed = default_value(self, "seed")
            .and_then(Value::as_u64)
            .map(|n| n as u32);
        let negative_prompt_active =
            validate_negative_prompt(extras.negative_prompt.as_deref())?.is_some();
        Ok(WorkflowPlan {
            selection,
            label: self.label.clone(),
            model_id: self.model_id.clone(),
            capability: self.capability,
            dimensions: format
                .map(WorkflowFormat::dimensions)
                .or(self.dimensions)
                .or_else(|| size.filter(|_| self.capability.mask())),
            seconds,
            frames,
            fps: self.fps,
            resolution: format.map(|f| f.resolution.clone()),
            aspect_ratio: format.map(|f| f.ratio.clone()),
            generate_audio,
            reference_audio_use: None,
            performance_mode: (!mode.is_default()).then_some(mode),
            lip_sync_window: None,
            anchored_reference: self.capability == Capability::ReferenceToVideo
                && extras.first_frame.is_some(),
            anchor_strength: extras.anchor_strength,
            motion_guidance: extras.motion_guidance,
            negative_prompt_active,
            cfg_active: false,
            seed,
            seed_min: None,
            seed_fixed: self
                .parameter("seed")
                .is_some_and(|p| p.placement == Placement::Fixed && p.default != "random")
                || !layout.has("seed"),
            fingerprint: self.fingerprint(),
            values,
            labels,
            defaults,
        })
    }
}

pub(super) fn nominal_seconds(
    durations: &[u32],
    frames: Option<u32>,
    fps: Option<u32>,
) -> Option<u32> {
    durations.first().copied().or_else(|| {
        let (frames, fps) = (frames?, fps?);
        (fps > 0)
            .then(|| frames.saturating_add(fps / 2) / fps)
            .filter(|n| (1..=600).contains(n))
    })
}

pub(super) fn choose_row<'a>(
    formats: &'a [WorkflowFormat],
    parameters: &[WorkflowParameter],
    size: Option<Dimensions>,
    ratio: Option<&str>,
    resolution: Option<&str>,
) -> Option<&'a WorkflowFormat> {
    choose_row_where(formats, parameters, size, ratio, resolution, |_| true)
}

fn choose_row_where<'a>(
    formats: &'a [WorkflowFormat],
    parameters: &[WorkflowParameter],
    size: Option<Dimensions>,
    ratio: Option<&str>,
    resolution: Option<&str>,
    allowed: impl Fn(&WorkflowFormat) -> bool,
) -> Option<&'a WorkflowFormat> {
    let parameter = |k: &str| parameters.iter().find(|p| p.key == k);
    let default_ratio = parameter("aspect_ratio").and_then(|p| p.default.as_str());
    let default_res = parameter("resolution").and_then(|p| p.default.as_str());
    let mut best = None;
    let mut score = None;
    for row in formats {
        if ratio.is_some_and(|r| row.ratio != r)
            || resolution.is_some_and(|r| row.resolution != r)
            || size.is_some_and(|d| d != row.dimensions())
            || parameter("resolution")
                .is_some_and(|p| p.check_value(&json!(row.resolution), true).is_err())
            || parameter("aspect_ratio")
                .is_some_and(|p| p.check_value(&json!(row.ratio), true).is_err())
            || !allowed(row)
        {
            continue;
        }
        let n = usize::from(default_ratio == Some(&row.ratio))
            + usize::from(default_res == Some(&row.resolution));
        if score.is_none_or(|s| n > s) {
            score = Some(n);
            best = Some(row);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset(cap: Capability) -> WorkflowPreset {
        serde_json::from_value(json!({
            "variant_id": "test",
            "model_id": "editor",
            "label": "test",
            "capability": cap
        }))
        .unwrap()
    }

    #[test]
    fn implicit_canvas_size_is_reserved_for_mask_inputs() {
        let source = Dimensions {
            width: 832,
            height: 544,
        };
        for cap in [Capability::Inpaint, Capability::Panorama] {
            let mut wf = preset(cap);
            assert!(
                wf.choose_format(Some(source), None, None)
                    .unwrap()
                    .is_none()
            );
            assert!(wf.choose_format(Some(source), Some("16:9"), None).is_err());
            assert!(wf.choose_format(Some(source), None, Some("720P")).is_err());
            wf.dimensions = Some(Dimensions {
                width: 1024,
                height: 512,
            });
            assert!(wf.choose_format(Some(source), None, None).is_err());
            assert!(wf.choose_format(wf.dimensions, None, None).is_ok());
        }
        for cap in [
            Capability::Image,
            Capability::Edit,
            Capability::ImageToVideo,
            Capability::FirstLastFrame,
            Capability::ReferenceToVideo,
        ] {
            assert!(preset(cap).choose_format(Some(source), None, None).is_err());
        }
    }

    #[test]
    fn a_mask_inheriting_size_still_obeys_pixel_limits() {
        let wf = preset(Capability::Inpaint);
        for (width, height) in [(512, 0), (31, 320), (16385, 512), (8192, 8192)] {
            let size = Dimensions { width, height };
            assert!(wf.choose_format(Some(size), None, None).is_err());
        }
    }
}
