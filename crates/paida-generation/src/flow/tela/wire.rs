//! Construct an allowlisted Tela HTTP body from the verified shot. No
//! editing controls, file names, labels, or model configuration are sent.
use super::*;
use crate::{Input, RequestExtras};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Map, json};

fn normalize_option_key(key: &str) -> String {
    key.trim()
        .to_ascii_lowercase()
        .replace('-', "_")
        .trim_end_matches("[]")
        .to_owned()
}

pub(crate) fn validate_options(profile: &Profile) -> Result<()> {
    for key in profile.options.keys() {
        let field = normalize_option_key(key);
        if matches!(
            field.as_str(),
            "size"
                | "width"
                | "height"
                | "aspect_ratio"
                | "resolution"
                | "fps"
                | "seed"
                | "duration"
                | "seconds"
                | "frames"
                | "audio"
                | "audio_mode"
                | "audios"
                | "dub"
                | "videos"
                | "video"
                | "images"
                | "image"
                | "refs"
                | "ref"
                | "input_reference"
                | "reference_images"
                | "first_frame"
                | "last_frame"
                | "generate_audio"
                | "canvas"
                | "response_format"
                | "out"
                | "prompt"
                | "prompt_neg"
                | "prompt_negative"
                | "negative_prompt"
                | "cfg"
                | "guidance"
                | "slg"
                | "pins"
                | "keyframe_until"
                | "guide_megapixels"
                | "sheet_megapixels"
                | "prefix_noise_aug"
                | "model"
                | "input"
                | "n"
                | "mask"
        ) {
            return Err(
                "Tela 的素材、尺寸、时长、种子、声音与一致性控制由所选模型处理，请移除重复的服务扩展参数"
                    .into(),
            );
        }
    }
    Ok(())
}

pub(crate) fn validate_cfg_options(profile: &Profile) -> Result<()> {
    for key in profile.options.keys() {
        let field = normalize_option_key(key);
        if matches!(field.as_str(), "dwd_adapter" | "window_frames") {
            return Err(
                "启用 Tela 负向引导（CFG > 1.0）时不能在扩展参数中同时配置 dwd_adapter 或 window_frames"
                    .into(),
            );
        }
    }
    Ok(())
}

fn round_f32(v: f32) -> f64 {
    (f64::from(v) * 10_000.0).round() / 10_000.0
}

fn format_megapixels(v: f32) -> String {
    let raw = format!("{:.4}", round_f32(v));
    let trimmed = raw.trim_end_matches('0').trim_end_matches('.');
    format!("{trimmed}mp")
}

fn insert_anchor_strength(
    output: &mut Map<String, Value>,
    mapping: &TelaModel,
    strength: Option<AnchorStrength>,
) {
    match strength {
        None | Some(AnchorStrength::Strict) => {}
        Some(AnchorStrength::Balanced) => {
            output.insert(
                "keyframe_until".into(),
                json!(round_f32(mapping.anchor_balanced_until)),
            );
        }
        Some(AnchorStrength::Loose) => {
            output.insert(
                "keyframe_until".into(),
                json!(round_f32(mapping.anchor_loose_until)),
            );
            output.insert("prefix_noise_aug".into(), json!(0.1));
        }
    }
}

fn data_uri(mime: &str, raw: &[u8]) -> Value {
    let mut data = String::with_capacity(raw.len().div_ceil(3) * 4 + 48);
    data.push_str("data:");
    data.push_str(mime);
    data.push_str(";base64,");
    STANDARD.encode_string(raw, &mut data);
    Value::String(data)
}

fn picture(raw: &[u8]) -> Result<Value> {
    let (_, mime) = media::image_media_type(raw)?;
    Ok(data_uri(mime, raw))
}

pub(crate) fn fields(
    profile: &Profile,
    input: &Input,
    extra: &RequestExtras,
    plan: &WorkflowPlan,
) -> Result<Map<String, Value>> {
    let (_, mapping) = profile
        .tela_model(&plan.model_id)
        .ok_or("未找到 Tela 模型配置")?;
    validate_options(profile)?;
    let cfg_active = mapping.cfg_active();
    if cfg_active {
        validate_cfg_options(profile)?;
    }
    let d = plan.dimensions.ok_or("请选择输出尺寸")?;
    let mut output = Map::from_iter(profile.options.clone());
    output.insert("prompt".into(), json!(input.prompt));
    output.insert("model".into(), json!(plan.model_id));
    output.insert("size".into(), json!(format!("{}x{}", d.width, d.height)));
    if let Some(seed) = plan.resolve_seed(input.seed)? {
        output.insert("seed".into(), json!(seed));
    }
    let req_neg = validate_negative_prompt(extra.negative_prompt.as_deref())?;
    let model_neg = validate_negative_prompt(Some(&mapping.default_negative_prompt))?;
    let effective_neg = req_neg
        .or(model_neg)
        .or_else(|| cfg_active.then_some(DEFAULT_CFG_NEGATIVE_PROMPT));
    if let Some(neg) = effective_neg {
        // Tela v0.6.1 strictly expects `prompt_neg` (never `negative_prompt`).
        output.insert("prompt_neg".into(), json!(neg));
    }
    if cfg_active && let Some(cfg) = mapping.cfg {
        output.insert("cfg".into(), json!(round_f32(cfg)));
    }
    media::validate_tela_media(extra, true)?;
    let first = || input.images.first().ok_or_else(|| "缺少首帧图".to_owned());
    let anchor_strength = plan.anchor_strength.or(extra.anchor_strength);
    match plan.capability {
        Capability::Image => {
            output.insert("n".into(), json!(1));
            output.insert("response_format".into(), json!("b64_json"));
            return Ok(output);
        }
        Capability::Video => {}
        Capability::FirstLastFrame | Capability::ImageToVideo => {
            output.insert("first_frame".into(), picture(first()?)?);
            if plan.capability == Capability::FirstLastFrame {
                let last = extra
                    .last_frame
                    .as_ref()
                    .or_else(|| input.images.get(1))
                    .ok_or("缺少尾帧图")?;
                output.insert("last_frame".into(), picture(last)?);
            }
            insert_anchor_strength(&mut output, mapping, anchor_strength);
        }
        Capability::ReferenceToVideo => {
            if !extra.image_roles.is_empty() && extra.image_roles.len() != input.images.len() {
                return Err("参考图角色数量必须与参考图数量一致".into());
            }
            if extra.last_frame.is_some() && extra.first_frame.is_none() {
                return Err("全能参考模式下指定尾帧锚点前必须先指定首帧锚点".into());
            }
            if !input.images.is_empty() {
                let refs = input
                    .images
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        let uri = picture(v)?;
                        let role = extra
                            .image_roles
                            .get(i)
                            .copied()
                            .unwrap_or(RefImageRole::General);
                        Ok(match role {
                            RefImageRole::Character | RefImageRole::Prop => {
                                json!({ "data": uri, "size": "match" })
                            }
                            RefImageRole::General | RefImageRole::Scene => uri,
                        })
                    })
                    .collect::<Result<Vec<_>>>()?;
                output.insert("refs".into(), Value::Array(refs));
            }
            if let Some(head) = extra.first_frame.as_deref() {
                output.insert("first_frame".into(), picture(head)?);
                if let Some(tail) = extra.last_frame.as_deref() {
                    output.insert("last_frame".into(), picture(tail)?);
                }
                insert_anchor_strength(&mut output, mapping, anchor_strength);
            }
            if !extra.videos.is_empty() {
                let guidance = plan.motion_guidance.or(extra.motion_guidance);
                let guide_size = format_megapixels(mapping.guide_megapixels_balanced);
                let values = extra
                    .videos
                    .iter()
                    .map(|v| {
                        let uri = data_uri("video/mp4", v);
                        match guidance {
                            None | Some(MotionGuidance::Full) => uri,
                            Some(MotionGuidance::Balanced) => {
                                json!({ "data": uri, "size": guide_size })
                            }
                            Some(MotionGuidance::SemanticOnly) => {
                                json!({ "data": uri, "size": guide_size, "prompt_only": true })
                            }
                        }
                    })
                    .collect();
                output.insert("videos".into(), Value::Array(values));
            }
            if !extra.audios.is_empty() {
                let values = extra
                    .audios
                    .iter()
                    .map(|v| data_uri("audio/wav", v))
                    .collect();
                output.insert("audios".into(), Value::Array(values));
            }
        }
        _ => return Err("Tela H3 未声明此生成方式".into()),
    }
    let frames = plan.frames.ok_or("请指定时长")?;
    let mode = plan.performance_mode.unwrap_or(PerformanceMode::Auto);
    let audio: String = match mode {
        PerformanceMode::Auto => match (
            plan.generate_audio,
            plan.reference_audio_use,
            extra.audios.len(),
        ) {
            (Some(false), None, 0) => "none".into(),
            (Some(true), None, 0) | (Some(true), Some(ReferenceAudioUse::Guide), 1..) => {
                "generate".into()
            }
            (Some(true), Some(ReferenceAudioUse::Soundtrack), 1) => "forced".into(),
            _ => return Err("音轨与参考素材不一致，请重新选择成片声音".into()),
        },
        PerformanceMode::LipSync => {
            if plan.generate_audio != Some(true) || extra.audios.len() != 1 {
                return Err("口型同步模式必须开启视频声音并提供 1 段音频参考".into());
            }
            if let Some(window) = plan.lip_sync_window {
                validate_lip_sync_window(window)?;
                let duration_ms = u64::from(frames) * 1000 / u64::from(TelaModel::FPS);
                if u64::from(window.start_ms) >= duration_ms {
                    return Err("局部口型同步起始时间超出视频时长".into());
                }
                format!("forced:{}ms-{}ms", window.start_ms, window.end_ms)
            } else {
                "forced".into()
            }
        }
        PerformanceMode::VoiceGuide => {
            if plan.generate_audio != Some(true)
                || extra.audios.is_empty()
                || plan.lip_sync_window.is_some()
            {
                return Err("音色引导模式必须开启视频声音并提供音频参考".into());
            }
            "generate".into()
        }
        PerformanceMode::SilentListen => {
            if plan.generate_audio != Some(false)
                || !extra.audios.is_empty()
                || plan.lip_sync_window.is_some()
            {
                return Err("闭嘴聆听模式必须静音且不能上传参考音频".into());
            }
            "none".into()
        }
        PerformanceMode::AmbientOnly => {
            if !extra.audios.is_empty() || plan.lip_sync_window.is_some() {
                return Err("纯环境模式不能上传参考音频".into());
            }
            match plan.generate_audio {
                Some(false) => "none".into(),
                Some(true) => "generate".into(),
                None => return Err("音轨与参考素材不一致，请重新选择成片声音".into()),
            }
        }
    };
    output.insert("audio".into(), json!(audio));
    output.insert("frames".into(), json!(frames));
    Ok(output)
}
