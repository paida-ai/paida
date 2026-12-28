//! Construct an allowlisted Tela HTTP body from the verified shot. No
//! editing controls, file names, labels, or model configuration are sent.
use super::*;
use crate::{Input, RequestExtras};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Map, json};

pub(crate) fn validate_options(profile: &Profile) -> Result<()> {
    for key in profile.options.keys() {
        let field = key.trim().to_ascii_lowercase().replace('-', "_");
        let field = field.trim_end_matches("[]");
        if matches!(
            field,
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
                | "audios"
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
                | "model"
                | "input"
                | "n"
                | "mask"
        ) {
            return Err(
                "Tela 的素材、尺寸、时长、种子与声音由所选模型处理，请移除重复的服务扩展参数"
                    .into(),
            );
        }
    }
    Ok(())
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
    profile
        .tela_model(&plan.model_id)
        .ok_or("未找到 Tela 模型配置")?;
    let d = plan.dimensions.ok_or("请选择输出尺寸")?;
    let mut output = Map::from_iter(profile.options.clone());
    output.insert("prompt".into(), json!(input.prompt));
    output.insert("model".into(), json!(plan.model_id));
    output.insert("size".into(), json!(format!("{}x{}", d.width, d.height)));
    if let Some(seed) = plan.resolve_seed(input.seed)? {
        output.insert("seed".into(), json!(seed));
    }
    media::validate_tela_media(extra, true)?;
    let first = || input.images.first().ok_or_else(|| "缺少首帧图".to_owned());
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
        }
        Capability::ReferenceToVideo => {
            if !input.images.is_empty() {
                let refs = input
                    .images
                    .iter()
                    .map(|v| picture(v))
                    .collect::<Result<Vec<_>>>()?;
                output.insert("refs".into(), Value::Array(refs));
            }
            for (key, mime, items) in [
                ("videos", "video/mp4", &extra.videos),
                ("audios", "audio/wav", &extra.audios),
            ] {
                if !items.is_empty() {
                    let values = items.iter().map(|v| data_uri(mime, v)).collect();
                    output.insert(key.into(), Value::Array(values));
                }
            }
        }
        _ => return Err("Tela H3 未声明此生成方式".into()),
    }
    let audio = match (
        plan.generate_audio,
        plan.reference_audio_use,
        extra.audios.len(),
    ) {
        (Some(false), None, 0) => "none",
        (Some(true), None, 0) | (Some(true), Some(ReferenceAudioUse::Guide), 1..) => "generate",
        (Some(true), Some(ReferenceAudioUse::Soundtrack), 1) => "forced",
        _ => return Err("音轨与参考素材不一致，请重新选择成片声音".into()),
    };
    output.insert("audio".into(), json!(audio));
    output.insert("frames".into(), json!(plan.frames.ok_or("请指定时长")?));
    Ok(output)
}
