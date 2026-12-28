//! A single resolver for preview, direct dispatch, and stored task metadata.
use super::*;
use crate::{RequestExtras, WorkflowSelection};
use serde_json::json;

impl TelaModel {
    /// Reuse declared preset dimensions when upgrading a legacy connection.
    /// Prefer exact matches over nominal labels, and don't guess across ties.
    pub fn format_index(&self, size: Dimensions) -> Option<usize> {
        let unique = |matches: &dyn Fn(&ImageSizeProfile) -> bool| {
            let mut rows = self.formats.iter().enumerate().filter(|(_, f)| matches(f));
            let (i, _) = rows.next()?;
            rows.next().is_none().then_some(i)
        };
        if self.formats.iter().any(|f| f.dimensions == size) {
            return unique(&|f| f.dimensions == size);
        }
        unique(&|f| nominal(&f.ratio, &f.resolution) == Some(size))
    }

    pub(crate) fn counts(
        &self,
        p: &Profile,
        m: &ModelEntry,
        cap: Capability,
        counts: [usize; 3],
    ) -> Result<()> {
        let [im, vid, aud] = counts;
        let [max_im, max_vid, max_aud] = self.limits(p, m);
        if aud > 0 && m.audio_control == AudioControl::Unsupported {
            return Err("此模型固定为静音视频，无法使用音频参考".into());
        }
        if im > max_im || vid > max_vid || aud > max_aud {
            return Err(format!(
                "超出所选模型的参考上限，最多 {max_im} 张图片、{max_vid} 段视频、{max_aud} 段音频"
            ));
        }
        if cap != Capability::ReferenceToVideo && (vid > 0 || aud > 0) {
            return Err("视频和声音素材仅用于全能参考".into());
        }
        match cap {
            Capability::Image | Capability::Video if im == 0 => Ok(()),
            Capability::ImageToVideo if im == 1 => Ok(()),
            Capability::FirstLastFrame if im == 2 => Ok(()),
            Capability::ReferenceToVideo if im + vid + aud > 0 => Ok(()),
            Capability::ImageToVideo => Err("请指定一张首帧图".into()),
            Capability::FirstLastFrame => Err("请分别指定首帧和尾帧图".into()),
            Capability::ReferenceToVideo => Err("全能参考至少需要一份素材".into()),
            _ => Err("所选生成方式不能使用这些素材".into()),
        }
    }

    pub(crate) fn spec(
        &self,
        p: &Profile,
        m: &ModelEntry,
        cap: Capability,
    ) -> Result<CreationSpec> {
        self.validate(m)?;
        let formats: Vec<_> = self
            .formats
            .iter()
            .map(|f| WorkflowFormat {
                resolution: f.resolution.clone(),
                ratio: f.ratio.clone(),
                width: f.dimensions.width,
                height: f.dimensions.height,
                ..Default::default()
            })
            .collect();
        let video = cap.video();
        let mut durations = Vec::new();
        let audio = self.audio(m, cap);
        let default = |key: &str, label: &str, value: Value| WorkflowParameter {
            key: key.to_owned(),
            label: label.to_owned(),
            placement: Placement::Common,
            default: value,
            ..Default::default()
        };
        let mut parameters = vec![
            default("aspect_ratio", "画幅比例", json!(formats[0].ratio)),
            default("resolution", "分辨率", json!(formats[0].resolution)),
            default("seed", "种子", json!("random")),
        ];
        if video {
            durations = if m.durations.is_empty() {
                vec![self.default_seconds]
            } else {
                m.durations.clone()
            };
            parameters.push(default("seconds", "时长", json!(self.default_seconds)));
            if audio == AudioControl::Toggle {
                parameters.push(default(
                    "generate_audio",
                    "视频声音",
                    json!(self.generate_audio),
                ));
            }
        }
        let [max_images, max_videos, max_audios] = self.limits(p, m);
        let supports_anchored_reference =
            cap == Capability::ReferenceToVideo && max_images >= 1;
        let supports_anchor_strength = matches!(
            cap,
            Capability::ImageToVideo | Capability::FirstLastFrame
        ) || supports_anchored_reference;
        let supports_motion_guidance =
            cap == Capability::ReferenceToVideo && max_videos >= 1;
        let supports_audio_dialogue = cap == Capability::ReferenceToVideo
            && audio != AudioControl::Unsupported
            && max_audios >= 1;
        let mut spec = CreationSpec {
            capability: cap,
            dimensions: Some(formats[0].dimensions()),
            formats,
            durations,
            parameters,
            frames: video.then(|| Self::frames(self.default_seconds)),
            fps: video.then_some(Self::FPS),
            audio,
            timing: if video { Timing::H3 } else { Timing::Fixed },
            seed_bound: true,
            slots: self.slots(p, m, cap),
            supports_anchored_reference,
            supports_negative_prompt: true,
            supports_anchor_strength,
            supports_motion_guidance,
            supports_lip_sync: supports_audio_dialogue,
            supports_lip_sync_window: supports_audio_dialogue,
            supports_voice_guide: supports_audio_dialogue,
            cfg_active: self.cfg_active(),
        };
        spec.apply_model_limits(m)?;
        if !video && !m.image_profiles.is_empty() {
            let allowed = |f: &WorkflowFormat| {
                m.image_profiles.iter().any(|r| {
                    r.ratio == f.ratio
                        && r.resolution == f.resolution
                        && (r.dimensions == f.dimensions()
                            || Some(r.dimensions) == nominal(&f.ratio, &f.resolution))
                })
            };
            if !spec.formats.first().is_some_and(allowed) {
                return Err("默认尺寸与原有图片规格不一致，请在模型设置中调整".into());
            }
            spec.formats.retain(allowed);
        }
        Ok(spec)
    }

    fn output_audio(
        &self,
        spec: &CreationSpec,
        requested: Option<bool>,
        audios: usize,
    ) -> Result<Option<bool>> {
        if !spec.capability.video() {
            if requested.is_some() {
                return Err("图片任务不能指定视频声音".into());
            }
            return Ok(None);
        }
        let enabled = match spec.audio {
            AudioControl::AlwaysOn => true,
            AudioControl::Toggle => requested.unwrap_or(self.generate_audio),
            _ => false,
        };
        if requested.is_some_and(|v| v != enabled) {
            return Err("模型固定了视频声音，请在模型设置里调整".into());
        }
        // H3 skips standalone audio conditioning entirely when audio_t is zero.
        if !enabled && audios > 0 {
            return Err("此模型静音时不使用音频参考。请开启视频声音或移除音频参考。".into());
        }
        Ok(Some(enabled))
    }
}

fn selection() -> WorkflowSelection {
    WorkflowSelection {
        variant_id: VARIANT.into(),
        version: VERSION,
        overrides: BTreeMap::new(),
    }
}

fn fingerprint(p: &Profile, m: &ModelEntry) -> String {
    // URLs, credentials and provider options are never exposed with a shot.
    // The receipt independently pins the original service account.
    // Renaming an entry or refreshing its directory presence does not change
    // an accepted request. Keep all dispatch inputs bound to the route.
    let mut execution = m.clone();
    execution.label.clear();
    execution.unlisted = false;
    execution.source = crate::ModelSource::Manual;
    let private = (VARIANT, VERSION, execution, &p.options, p.max_references);
    sha256_hex(&serde_json::to_vec(&private).expect("model translation is serializable"))
}

/// Some API clients give a nominal pixel size instead of the two labels.
/// Match an exact stored row first. Only a well-defined nominal size such as
/// 1280x720 can select the corresponding 16:9 / 720P row implicitly.
fn nominal(ratio: &str, resolution: &str) -> Option<Dimensions> {
    let (x, y) = ratio.split_once(':')?;
    let x = x.parse::<u32>().ok()?;
    let y = y.parse::<u32>().ok()?;
    let short = resolution.strip_suffix('P')?.parse::<u32>().ok()?;
    let side = |n: u32| {
        let d = x.min(y);
        n.checked_mul(short)?.checked_add(d / 2)?.checked_div(d)
    };
    Some(Dimensions {
        width: side(x)?,
        height: side(y)?,
    })
}

fn format<'a>(
    spec: &'a CreationSpec,
    size: Option<Dimensions>,
    extra: &RequestExtras,
) -> Result<&'a WorkflowFormat> {
    let ratio = extra.aspect_ratio.as_deref();
    let res = extra.resolution.as_deref();
    if let Some(f) =
        super::super::plan::choose_row(&spec.formats, &spec.parameters, size, ratio, res)
    {
        return Ok(f);
    }
    if let Some(size) = size {
        let mut options = spec.formats.iter().filter(|f| {
            ratio.is_none_or(|r| f.ratio == r)
                && res.is_none_or(|r| f.resolution == r)
                && nominal(&f.ratio, &f.resolution) == Some(size)
        });
        if let Some(row) = options.next()
            && options.next().is_none()
        {
            return Ok(row);
        }
    }
    Err("请在此模型的画幅与分辨率列表中选择匹配的尺寸".into())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve(
    profile: &Profile,
    model: &ModelEntry,
    mapping: &TelaModel,
    cap: Capability,
    count: usize,
    size: Option<Dimensions>,
    seconds: Option<u32>,
    extra: &RequestExtras,
) -> Result<WorkflowPlan> {
    if profile.driver != Driver::Tela || extra.flow.as_ref().is_some_and(|v| *v != selection()) {
        return Err("模型的转换方案已改变，请重新选择模型".into());
    }
    validate_options(profile)?;
    if mapping.cfg_active() {
        validate_cfg_options(profile)?;
    }
    let has_first = extra.first_frame.is_some();
    let has_last = extra.last_frame.is_some();
    if has_first && cap != Capability::ReferenceToVideo {
        return Err("仅全能参考模式可通过首帧锚点与参考素材组合".into());
    }
    if has_last && cap == Capability::ReferenceToVideo && !has_first {
        return Err("全能参考模式下指定尾帧锚点前必须先指定首帧锚点".into());
    }
    if has_last && !matches!(cap, Capability::FirstLastFrame | Capability::ReferenceToVideo) {
        return Err("尾帧图片只可用于首尾帧或带起幅锚点的全能参考模式".into());
    }
    if !extra.image_roles.is_empty() && extra.image_roles.len() != count {
        return Err("参考图角色数量必须与参考图数量一致".into());
    }
    let req_neg = validate_negative_prompt(extra.negative_prompt.as_deref())?;
    let default_neg = validate_negative_prompt(Some(&mapping.default_negative_prompt))?;
    let has_anchors = matches!(cap, Capability::ImageToVideo | Capability::FirstLastFrame)
        || (cap == Capability::ReferenceToVideo && has_first);
    if extra.anchor_strength.is_some() && !has_anchors {
        return Err("起收幅保护力度仅在指定首帧或首尾帧锚点时有效".into());
    }
    if extra.motion_guidance.is_some()
        && (cap != Capability::ReferenceToVideo || extra.videos.is_empty())
    {
        return Err("动作视频引导模式仅在携带参考视频时有效".into());
    }
    let mode = extra.performance_mode.unwrap_or(PerformanceMode::Auto);
    let lip_sync_window = match extra.lip_sync_window {
        Some(window) => {
            if mode != PerformanceMode::LipSync {
                return Err("局部口型同步区间仅在口型同步模式下有效".into());
            }
            Some(validate_lip_sync_window(window)?)
        }
        None => None,
    };
    if !cap.video() && mode != PerformanceMode::Auto {
        return Err("对白与口型表演模式仅支持视频生成".into());
    }
    match mode {
        PerformanceMode::Auto => {}
        PerformanceMode::LipSync => {
            if cap != Capability::ReferenceToVideo {
                return Err("口型同步模式需要使用全能参考并绑定 1 段音频".into());
            }
            if extra.generate_audio == Some(false) {
                return Err("口型同步模式不能关闭视频声音".into());
            }
            if extra.audios.len() != 1 {
                return Err("口型同步模式必须且只能提供 1 段音频参考".into());
            }
        }
        PerformanceMode::VoiceGuide => {
            if cap != Capability::ReferenceToVideo {
                return Err("音色引导模式需要使用全能参考并绑定音频参考".into());
            }
            if extra.generate_audio == Some(false) {
                return Err("音色引导模式不能关闭视频声音".into());
            }
            if extra.audios.is_empty() {
                return Err("音色引导模式至少需要 1 段音频参考".into());
            }
        }
        PerformanceMode::SilentListen => {
            if !extra.audios.is_empty() {
                return Err("闭嘴聆听模式禁止上传参考音频，请勿将画外或电话人声发往视频模型".into());
            }
            if extra.generate_audio == Some(true) {
                return Err("闭嘴聆听模式必须静音，不能开启视频声音".into());
            }
        }
        PerformanceMode::AmbientOnly => {
            if !extra.audios.is_empty() {
                return Err("纯环境模式不能上传参考音频".into());
            }
        }
    }
    let images = count
        .checked_add(usize::from(has_first) + usize::from(has_last))
        .ok_or("参考图片数量超出限制")?;
    mapping.counts(
        profile,
        model,
        cap,
        [images, extra.videos.len(), extra.audios.len()],
    )?;
    let spec = mapping.spec(profile, model, cap)?;
    let format = format(&spec, size, extra)?;
    let seconds = if cap.video() {
        let s = seconds.unwrap_or(mapping.default_seconds);
        if !spec.durations.contains(&s) {
            return Err("所选时长超出 Tela 模型允许范围".into());
        }
        Some(s)
    } else {
        if seconds.is_some() {
            return Err("图片任务不能指定时长".into());
        }
        None
    };
    let frames = seconds.map(TelaModel::frames);
    model.check_workflow_output(cap, seconds, Some(format))?;
    let (generate_audio, reference_audio_use) = match mode {
        PerformanceMode::Auto => {
            if mapping.force_reference_audio && extra.audios.len() > 1 {
                return Err("原声锁定仅支持 1 段音频，请改用音色引导模式、调整模型设置或移除多余声音".into());
            }
            let ga = mapping.output_audio(&spec, extra.generate_audio, extra.audios.len())?;
            let audio_use = (!extra.audios.is_empty()).then_some(
                if mapping.force_reference_audio {
                    ReferenceAudioUse::Soundtrack
                } else {
                    ReferenceAudioUse::Guide
                },
            );
            (ga, audio_use)
        }
        PerformanceMode::LipSync => {
            if spec.audio == AudioControl::Unsupported {
                return Err("此模型固定为静音视频，不支持口型同步".into());
            }
            if let Some(window) = lip_sync_window {
                let total_frames = frames.ok_or("请指定视频时长")?;
                let duration_ms = u64::from(total_frames) * 1000 / u64::from(TelaModel::FPS);
                if u64::from(window.start_ms) >= duration_ms {
                    return Err("局部口型同步起始时间超出视频时长".into());
                }
            }
            (Some(true), Some(ReferenceAudioUse::Soundtrack))
        }
        PerformanceMode::VoiceGuide => {
            if spec.audio == AudioControl::Unsupported {
                return Err("此模型固定为静音视频，不支持音色引导".into());
            }
            (Some(true), Some(ReferenceAudioUse::Guide))
        }
        PerformanceMode::SilentListen => {
            if spec.audio == AudioControl::AlwaysOn {
                return Err("当前模型固定开启视频声音，不支持闭嘴聆听静音模式".into());
            }
            (Some(false), None)
        }
        PerformanceMode::AmbientOnly => (mapping.output_audio(&spec, extra.generate_audio, 0)?, None),
    };
    media::validate_tela_media(extra, false)?;
    for frame in [&extra.first_frame, &extra.last_frame]
        .into_iter()
        .flatten()
        .filter(|x| !x.is_empty())
    {
        media::validate_reference_image(frame)?;
    }
    let labels = spec
        .parameters
        .iter()
        .map(|p| (p.key.clone(), p.label.clone()))
        .collect();
    let defaults = spec
        .parameters
        .iter()
        .map(|p| (p.key.clone(), p.default.clone()))
        .collect();
    let cfg_active = mapping.cfg_active();
    let negative_prompt_active = req_neg.is_some() || default_neg.is_some() || cfg_active;
    Ok(WorkflowPlan {
        selection: selection(),
        label: "Tela H3".into(),
        model_id: model.id.clone(),
        capability: cap,
        dimensions: Some(format.dimensions()),
        seconds,
        frames,
        fps: spec.fps,
        resolution: Some(format.resolution.clone()),
        aspect_ratio: Some(format.ratio.clone()),
        generate_audio,
        reference_audio_use,
        performance_mode: (!mode.is_default()).then_some(mode),
        lip_sync_window,
        anchored_reference: cap == Capability::ReferenceToVideo && has_first,
        anchor_strength: extra.anchor_strength,
        motion_guidance: extra.motion_guidance,
        negative_prompt_active,
        cfg_active,
        seed: None,
        seed_fixed: false,
        seed_min: Some(1),
        fingerprint: fingerprint(profile, model),
        values: BTreeMap::new(),
        labels,
        defaults,
    })
}

pub(crate) fn verify_recovery(profile: &Profile, plan: &WorkflowPlan) -> Result<()> {
    let m = profile.select_model(plan.capability, Some(&plan.model_id))?;
    if m.tela.is_none()
        || !plan.capability.video()
        || plan.selection != selection()
        || plan.fingerprint != fingerprint(profile, &m)
    {
        return Err("Tela 模型参数与原任务不一致，未查询".into());
    }
    Ok(())
}
