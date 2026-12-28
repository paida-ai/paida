//! Conservative media directory parsing, merging, and typed UI discovery.
//! Directory payloads are untrusted DATA: never guess capabilities from model
//! names, and never overwrite explicit manual overrides.
use super::{
    AudioControl, Capability, ModelEntry, ModelModality, ModelSource, TextModel, VideoProfile,
    validate_voice_id,
};
use crate::{Result, chat::ChatProtocol};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

const MAX_DIRECTORY_MODELS: usize = 2000;
const MAX_MAP_ROWS: usize = 256;
const MAX_EXPANDED_PROFILES: usize = 512;
const MAX_STRING_LIST: usize = 128;
const MAX_VOICES: usize = 1000;

/// Toonflow-style `durationResolutionMap` entry parsed from a remote directory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiscoveredDurationResolution {
    pub duration: Vec<u32>,
    pub resolution: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ratio: Vec<String>,
}

/// Voice metadata from a media directory (`{ title, voice }` or plain string).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiscoveredVoice {
    #[serde(default)]
    pub title: String,
    pub voice: String,
}

/// Normalized capability metadata from `modelInfo` and top-level fields.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiscoveredModelInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Vec<Capability>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_control: Option<AudioControl>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub image_ratios: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub image_sizes: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub duration_resolution_map: Vec<DiscoveredDurationResolution>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub voices: Vec<DiscoveredVoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_input_images: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_input_videos: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_model: Option<TextModel>,
}

/// Untrusted media directory entry normalized for preview and conservative merge.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiscoveredMediaModel {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modality: Option<ModelModality>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owned_by: Option<String>,
    #[serde(default)]
    pub info: DiscoveredModelInfo,
}

/// Typed UI summary combining discovered metadata with current configuration state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ModelDiscoverySummary {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modality: Option<ModelModality>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<Capability>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub legal_durations: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub legal_resolutions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aspect_ratios: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub video_profiles: Vec<VideoProfile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub voices: Vec<String>,
    pub audio_control: AudioControl,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_model: Option<TextModel>,
    pub already_configured: bool,
    pub manual_override: bool,
    pub unlisted: bool,
}

fn push_unique_str(out: &mut Vec<String>, value: String) {
    if !out.iter().any(|x| x == &value) {
        out.push(value);
    }
}

fn clean_label(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return None;
    }
    Some(trimmed.chars().take(80).collect())
}

fn parse_modality_str(raw: &str) -> Result<ModelModality> {
    match raw {
        "text" => Ok(ModelModality::Text),
        "image" => Ok(ModelModality::Image),
        "video" => Ok(ModelModality::Video),
        "audio" => Ok(ModelModality::Audio),
        other => Err(format!("未知的模型类型：{other}")),
    }
}

fn parse_string_list(val: Option<&Value>, max_len: usize) -> Vec<String> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return vec![];
    };
    let mut out = Vec::new();
    for item in arr.iter().take(MAX_STRING_LIST) {
        if let Some(s) = item.as_str() {
            let trimmed = s.trim();
            if !trimmed.is_empty()
                && trimmed.len() <= max_len
                && !trimmed.chars().any(char::is_control)
            {
                push_unique_str(&mut out, trimmed.to_owned());
            }
        }
    }
    out
}

fn parse_audio_control(val: Option<&Value>) -> Option<AudioControl> {
    match val {
        Some(Value::String(s)) if s == "optional" => Some(AudioControl::Toggle),
        Some(Value::Bool(true)) => Some(AudioControl::AlwaysOn),
        Some(Value::Bool(false)) => Some(AudioControl::Unsupported),
        _ => None,
    }
}

fn parse_voices(val: Option<&Value>) -> Vec<DiscoveredVoice> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return vec![];
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for item in arr.iter().take(MAX_VOICES) {
        let parsed = if let Some(raw) = item.as_str() {
            let voice = raw.trim();
            validate_voice_id(voice).ok().map(|()| DiscoveredVoice {
                title: String::new(),
                voice: voice.to_owned(),
            })
        } else if let Some(obj) = item.as_object() {
            obj.get("voice")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|v| validate_voice_id(v).is_ok())
                .map(|voice| DiscoveredVoice {
                    title: obj
                        .get("title")
                        .and_then(Value::as_str)
                        .and_then(clean_label)
                        .unwrap_or_default(),
                    voice: voice.to_owned(),
                })
        } else {
            None
        };
        if let Some(entry) = parsed
            && seen.insert(entry.voice.clone())
        {
            out.push(entry);
        }
    }
    out
}

fn parse_duration_resolution_map(val: Option<&Value>) -> Vec<DiscoveredDurationResolution> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return vec![];
    };
    let mut out = Vec::new();
    for item in arr.iter().take(MAX_MAP_ROWS) {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let mut duration = Vec::new();
        if let Some(durs) = obj.get("duration").and_then(Value::as_array) {
            for d in durs.iter().take(MAX_STRING_LIST) {
                if let Some(n) = d.as_u64()
                    && (1..=600).contains(&n)
                {
                    let sec = n as u32;
                    if !duration.contains(&sec) {
                        duration.push(sec);
                    }
                }
            }
        }
        let resolution = parse_string_list(obj.get("resolution"), 64);
        let ratio = parse_string_list(obj.get("ratio"), 32);
        if !duration.is_empty() && !resolution.is_empty() {
            out.push(DiscoveredDurationResolution {
                duration,
                resolution,
                ratio,
            });
        }
    }
    out
}

fn infer_modality_from_caps(caps: &[Capability]) -> Option<ModelModality> {
    if caps.is_empty() {
        return None;
    }
    if caps.iter().any(|c| c.video()) && caps.iter().all(|c| c.picture()) {
        Some(ModelModality::Video)
    } else if caps.iter().all(|c| c.audio()) {
        Some(ModelModality::Audio)
    } else if caps.iter().all(|c| *c == Capability::Chat) {
        Some(ModelModality::Text)
    } else if caps.iter().all(|c| c.image()) {
        Some(ModelModality::Image)
    } else {
        None
    }
}

fn parse_boolean_capabilities_map(
    cap_map: &serde_json::Map<String, Value>,
    declared_modality: Option<ModelModality>,
    is_tela: bool,
    model_id: &str,
) -> Result<(
    Option<ModelModality>,
    Option<Vec<Capability>>,
    Option<AudioControl>,
)> {
    let flag = |k: &str| cap_map.get(k).and_then(Value::as_bool) == Some(true);
    let collect = |pairs: &[(&str, Capability)]| -> Vec<Capability> {
        pairs
            .iter()
            .filter_map(|&(k, cap)| flag(k).then_some(cap))
            .collect()
    };
    let mut video_caps = collect(&[
        ("video", Capability::Video),
        ("image_to_video", Capability::ImageToVideo),
        ("first_last_frame", Capability::FirstLastFrame),
        ("reference_to_video", Capability::ReferenceToVideo),
    ]);
    let image_caps = collect(&[
        ("image", Capability::Image),
        ("edit", Capability::Edit),
        ("inpaint", Capability::Inpaint),
        ("panorama", Capability::Panorama),
    ]);
    let audio_caps = collect(&[
        ("speech", Capability::Speech),
        ("music", Capability::Music),
        ("sound_effect", Capability::SoundEffect),
    ]);
    let has_chat = flag("chat");
    let audio_bool = cap_map.get("audio").and_then(Value::as_bool);
    if is_tela && video_caps == [Capability::Video] && flag("image") {
        for (key, cap) in [
            ("image_to_video", Capability::ImageToVideo),
            ("first_last_frame", Capability::FirstLastFrame),
            ("reference_to_video", Capability::ReferenceToVideo),
        ] {
            if !cap_map.contains_key(key) {
                video_caps.push(cap);
            }
        }
    }
    let video_audio_ctrl = match audio_bool {
        Some(true) => Some(AudioControl::AlwaysOn),
        Some(false) => Some(AudioControl::Unsupported),
        None => None,
    };

    if let Some(m) = declared_modality {
        let mut check_caps = Vec::new();
        if has_chat {
            check_caps.push(Capability::Chat);
        }
        check_caps.extend(&audio_caps);
        check_caps.extend(&image_caps);
        check_caps.extend(&video_caps);
        for &cap in &check_caps {
            if !modality_allows_capability(m, cap) {
                return Err(format!(
                    "模型 {model_id}（{}）不可声明{}能力",
                    m.label(),
                    cap.label()
                ));
            }
        }
        let caps = match m {
            ModelModality::Text => check_caps,
            ModelModality::Audio => audio_caps,
            ModelModality::Image | ModelModality::Video => [image_caps, video_caps].concat(),
        };
        let audio_ctrl = caps
            .iter()
            .any(|c| c.video())
            .then_some(video_audio_ctrl)
            .flatten();
        return Ok((Some(m), (!caps.is_empty()).then_some(caps), audio_ctrl));
    }

    if !video_caps.is_empty() {
        let caps = [image_caps, video_caps].concat();
        return Ok((Some(ModelModality::Video), Some(caps), video_audio_ctrl));
    }
    if !image_caps.is_empty() {
        return Ok((Some(ModelModality::Image), Some(image_caps), None));
    }
    if !audio_caps.is_empty() {
        return Ok((Some(ModelModality::Audio), Some(audio_caps), None));
    }
    if audio_bool == Some(true) {
        return Ok((Some(ModelModality::Audio), None, None));
    }
    if has_chat {
        return Ok((
            Some(ModelModality::Text),
            Some(vec![Capability::Chat]),
            None,
        ));
    }
    Ok((None, None, None))
}

fn parse_explicit_capabilities(
    val: Option<&Value>,
    modality: Option<ModelModality>,
    model_id: &str,
) -> Result<Option<Vec<Capability>>> {
    let Some(val) = val else {
        return Ok(None);
    };
    let arr = val
        .as_array()
        .ok_or_else(|| format!("模型 {model_id} 的 capabilities 字段需为数组或能力对象"))?;
    let mut out = Vec::new();
    for item in arr.iter().take(Capability::ALL.len()) {
        let cap: Capability = serde_json::from_value(item.clone())
            .map_err(|_| format!("模型 {model_id} 包含未知能力声明"))?;
        if let Some(m) = modality
            && !modality_allows_capability(m, cap)
        {
            return Err(format!(
                "模型 {model_id}（{}）不可声明{}能力",
                m.label(),
                cap.label()
            ));
        }
        if !out.contains(&cap) {
            out.push(cap);
        }
    }
    Ok((!out.is_empty()).then_some(out))
}

fn parse_mode_capabilities(
    val: Option<&Value>,
    modality: Option<ModelModality>,
) -> (Option<Vec<Capability>>, Option<usize>, Option<usize>) {
    let Some(arr) = val.and_then(Value::as_array) else {
        return (None, None, None);
    };
    let Some(modality) = modality else {
        return (None, None, None);
    };
    let mut caps = Vec::new();
    let mut max_images: Option<usize> = None;
    let mut max_videos: Option<usize> = None;
    for item in arr.iter().take(MAX_STRING_LIST) {
        if let Some(mode) = item.as_str() {
            let cap = match (modality, mode) {
                (ModelModality::Image, "text") => Some(Capability::Image),
                (ModelModality::Image, "singleImage" | "multiReference") => Some(Capability::Edit),
                (ModelModality::Video, "text") => Some(Capability::Video),
                (ModelModality::Video, "singleImage") => Some(Capability::ImageToVideo),
                (ModelModality::Video, "startEndRequired") => Some(Capability::FirstLastFrame),
                _ => None,
            };
            if let Some(c) = cap
                && !caps.contains(&c)
            {
                caps.push(c);
            }
        } else if modality == ModelModality::Video
            && let Some(refs) = item.as_array()
        {
            let mut saw_image_ref = false;
            for r in refs {
                let Some(spec) = r.as_str() else { continue };
                if let Some(n) = spec
                    .strip_prefix("imageReference:")
                    .and_then(|s| s.parse::<usize>().ok())
                    .filter(|&n| (1..=16).contains(&n))
                {
                    saw_image_ref = true;
                    max_images = Some(max_images.map_or(n, |cur| cur.max(n)));
                } else if let Some(n) = spec
                    .strip_prefix("videoReference:")
                    .and_then(|s| s.parse::<usize>().ok())
                    .filter(|&n| (1..=8).contains(&n))
                {
                    max_videos = Some(max_videos.map_or(n, |cur| cur.max(n)));
                }
            }
            if saw_image_ref && !caps.contains(&Capability::ReferenceToVideo) {
                caps.push(Capability::ReferenceToVideo);
            }
        }
    }
    ((!caps.is_empty()).then_some(caps), max_images, max_videos)
}

fn parse_text_model(
    top: &serde_json::Map<String, Value>,
    info: Option<&serde_json::Map<String, Value>>,
) -> Option<TextModel> {
    let pick = |k: &str| info.and_then(|m| m.get(k)).or_else(|| top.get(k));
    let protocol_val = pick("protocol");
    let ctx_val = pick("context_window").or_else(|| pick("context_length"));
    let max_out_val = pick("max_output_tokens");
    let vision_val = pick("supports_vision");
    let tools_val = pick("supports_tools");
    if protocol_val.is_none()
        && ctx_val.is_none()
        && max_out_val.is_none()
        && vision_val.is_none()
        && tools_val.is_none()
    {
        return None;
    }
    let protocol = protocol_val
        .and_then(|v| serde_json::from_value::<ChatProtocol>(v.clone()).ok())
        .unwrap_or(ChatProtocol::ChatCompletions);
    let context_window = ctx_val.and_then(Value::as_u64).filter(|&n| n > 0);
    let max_output_tokens = max_out_val
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|&n| n > 0);
    let supports_vision = vision_val.and_then(Value::as_bool).unwrap_or(false);
    let supports_tools = tools_val.and_then(Value::as_bool).unwrap_or(false);
    let tm = TextModel {
        protocol,
        supports_vision,
        supports_tools,
        context_window,
        max_output_tokens,
        advanced: None,
    };
    tm.validate().ok().map(|()| tm)
}

/// Whether `modality` may legitimately declare `cap`.
/// Strictly forbids `Chat` or independent `audio()` on `Image`/`Video`,
/// and forbids `picture()` on `Text`/`Audio`.
pub(crate) fn modality_allows_capability(modality: ModelModality, cap: Capability) -> bool {
    match modality {
        ModelModality::Text => cap == Capability::Chat,
        ModelModality::Audio => cap.audio(),
        ModelModality::Image | ModelModality::Video => cap.picture(),
    }
}

fn parse_single_media_object(
    obj: &serde_json::Map<String, Value>,
    default_modality: Option<ModelModality>,
    is_tela: bool,
    allow_modality_alias: bool,
) -> Result<DiscoveredMediaModel> {
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .ok_or("模型目录条目缺少 id")?;
    if id.is_empty() || id.len() > 256 || id.chars().any(char::is_control) {
        return Err("模型目录包含无效的模型编号".into());
    }
    let declared_modality = match obj.get("type").and_then(Value::as_str) {
        Some(s) => Some(parse_modality_str(s)?),
        None if allow_modality_alias => obj
            .get("modality")
            .and_then(Value::as_str)
            .and_then(|s| parse_modality_str(s).ok()),
        None => None,
    };
    if let (Some(req), Some(decl)) = (default_modality, declared_modality)
        && req != decl
    {
        return Err(format!("模型 {id} 的类型与请求类型不一致"));
    }
    let label = obj
        .get("label")
        .or_else(|| obj.get("display_name"))
        .or_else(|| obj.get("displayName"))
        .and_then(Value::as_str)
        .and_then(clean_label);
    let owned_by = obj
        .get("owned_by")
        .and_then(Value::as_str)
        .and_then(clean_label);
    let info_obj = obj.get("modelInfo").and_then(Value::as_object);
    let pick = |key: &str| info_obj.and_then(|m| m.get(key)).or_else(|| obj.get(key));

    let tela = is_tela || owned_by.as_deref() == Some("tela");
    let (inferred_mod, explicit_caps, map_audio) = match pick("capabilities") {
        Some(Value::Object(cap_map)) => {
            parse_boolean_capabilities_map(cap_map, declared_modality, tela, id)?
        }
        other => {
            let caps =
                parse_explicit_capabilities(other, declared_modality.or(default_modality), id)?;
            let inferred = if declared_modality.is_none() {
                caps.as_deref().and_then(infer_modality_from_caps)
            } else {
                None
            };
            (inferred, caps, None)
        }
    };
    if let (Some(req), Some(decl)) = (default_modality, inferred_mod)
        && req != decl
    {
        return Err(format!("模型 {id} 的类型与请求类型不一致"));
    }
    let modality = declared_modality.or(inferred_mod).or(default_modality);

    let image_ratios = parse_string_list(pick("imageRatios"), 32);
    let image_sizes = parse_string_list(pick("imageSizes"), 64);
    let duration_resolution_map = parse_duration_resolution_map(pick("durationResolutionMap"));
    let voices = parse_voices(pick("voices"));
    let audio_control = parse_audio_control(pick("audio")).or(map_audio);
    let (mode_caps, mode_max_img, mode_max_vid) = parse_mode_capabilities(pick("mode"), modality);
    let capabilities = explicit_caps.or(mode_caps);
    let max_input_images = pick("max_input_images")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .filter(|&n| n <= 16)
        .or(mode_max_img);
    let max_input_videos = pick("max_input_videos")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .filter(|&n| n <= 8)
        .or(mode_max_vid);
    let text_model = if modality == Some(ModelModality::Text) {
        parse_text_model(obj, info_obj)
    } else {
        None
    };
    Ok(DiscoveredMediaModel {
        id: id.to_owned(),
        label,
        modality,
        owned_by,
        info: DiscoveredModelInfo {
            capabilities,
            audio_control,
            image_ratios,
            image_sizes,
            duration_resolution_map,
            voices,
            max_input_images,
            max_input_videos,
            text_model,
        },
    })
}

/// Fault-tolerant single-item parser for `/v1/models` items during `probe_catalog`.
/// Returns `Some(ModelEntry)` only when the server explicitly declared valid
/// modality and capabilities; never guesses from model names and never blocks
/// unrelated items when one entry contains unknown vendor fields.
pub(crate) fn parse_catalog_media_entry(item: &Value, driver: crate::Driver) -> Option<ModelEntry> {
    let obj = item.as_object()?;
    let discovered =
        parse_single_media_object(obj, None, driver == crate::Driver::Tela, true).ok()?;
    let mut entry = merge_discovered_model(None, &discovered).ok().flatten()?;
    if driver == crate::Driver::Tela {
        crate::flow::tela::from_catalogue(&mut entry, item);
    }
    Some(entry)
}

/// Parse a `{ "data": [...] }` media directory JSON payload conservatively.
/// Fails if `default_modality` conflicts with an entry's declared `type`,
/// and never guesses capabilities or modality from the model ID/name.
pub fn parse_media_directory(
    raw: &Value,
    default_modality: Option<ModelModality>,
) -> Result<Vec<DiscoveredMediaModel>> {
    let items = raw
        .get("data")
        .and_then(Value::as_array)
        .ok_or("模型目录响应缺少 data 数组")?;
    if items.len() > MAX_DIRECTORY_MODELS {
        return Err("模型目录条目超过 2000 个限制".into());
    }
    let mut out = Vec::with_capacity(items.len());
    let mut seen = HashSet::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            return Err("模型目录包含非对象条目".into());
        };
        let entry = parse_single_media_object(obj, default_modality, false, false)?;
        if !seen.insert(entry.id.clone()) {
            return Err(format!("模型目录存在重复的模型编号：{}", entry.id));
        }
        out.push(entry);
    }
    Ok(out)
}

/// Expand Toonflow `durationResolutionMap` rows into tied `VideoProfile` entries.
/// Rows sharing `(seconds, resolution)` merge non-empty ratios; rows omitting
/// ratios (`[]`) are retained so fallback to general `aspect_ratios` still works.
pub fn expand_duration_resolution_map(
    rows: &[DiscoveredDurationResolution],
) -> Result<Vec<VideoProfile>> {
    let mut out: Vec<VideoProfile> = Vec::new();
    for row in rows.iter().take(MAX_MAP_ROWS) {
        for &seconds in &row.duration {
            if !(1..=600).contains(&seconds) {
                return Err("视频配置时长需在 1 到 600 秒之间".into());
            }
            for res in &row.resolution {
                let resolution = res.trim();
                if resolution.is_empty()
                    || resolution.len() > 64
                    || resolution.chars().any(char::is_control)
                {
                    return Err("视频配置分辨率档位无效".into());
                }
                if let Some(existing) = out.iter_mut().find(|vp| {
                    vp.seconds == seconds
                        && vp.resolution == resolution
                        && vp.aspect_ratios.is_empty() == row.ratio.is_empty()
                }) {
                    for ratio in &row.ratio {
                        let r = ratio.trim();
                        if !r.is_empty() {
                            push_unique_str(&mut existing.aspect_ratios, r.to_owned());
                        }
                    }
                    continue;
                }
                if out.len() >= MAX_EXPANDED_PROFILES {
                    return Err("展开后的视频规格组合超出 512 项限制".into());
                }
                let mut aspect_ratios = Vec::new();
                for ratio in &row.ratio {
                    let r = ratio.trim();
                    if !r.is_empty() {
                        push_unique_str(&mut aspect_ratios, r.to_owned());
                    }
                }
                let vp = VideoProfile {
                    seconds,
                    resolution: resolution.to_owned(),
                    aspect_ratios,
                };
                vp.validate()?;
                out.push(vp);
            }
        }
    }
    Ok(out)
}

fn voice_ids(voices: &[DiscoveredVoice]) -> Vec<String> {
    let mut out = Vec::new();
    for v in voices {
        if validate_voice_id(&v.voice).is_ok() {
            push_unique_str(&mut out, v.voice.clone());
        }
    }
    out
}

/// Conservatively merge a single discovered directory model with an optional
/// existing model. Manual entries retain all explicitly declared fields; new
/// entries without explicit modality/capabilities are skipped (`Ok(None)`).
pub fn merge_discovered_model(
    existing: Option<&ModelEntry>,
    discovered: &DiscoveredMediaModel,
) -> Result<Option<ModelEntry>> {
    if let Some(prev) = existing {
        // Never coerce modality across Text, Audio, and Picture (`Image`/`Video`).
        if let Some(dm) = discovered.modality
            && dm != prev.modality
            && !(prev.modality.is_picture() && dm.is_picture())
        {
            return Ok(Some(prev.clone()));
        }
        let mut merged = prev.clone();
        merged.unlisted = false;
        // An existing adapter may contain deliberately narrowed upload permissions.
        if prev.tela.is_some() {
            return Ok(Some(merged));
        }
        let has_video = merged.capabilities.iter().any(|c| c.video());
        let is_picture = merged.modality.is_picture();
        let is_manual = prev.source == ModelSource::Manual;
        if !is_manual
            && let Some(dm) = discovered.modality
            && is_picture
            && dm.is_picture()
        {
            merged.modality = dm;
        }

        if let Some(label) = &discovered.label
            && (prev.label.trim().is_empty() || !is_manual)
        {
            merged.label = label.clone();
        }
        if !is_manual
            && let Some(caps) = &discovered.info.capabilities
            && !caps.is_empty()
            && caps
                .iter()
                .all(|&c| modality_allows_capability(merged.modality, c))
        {
            merged.capabilities = caps.clone();
        }
        let has_video = has_video || merged.capabilities.iter().any(|c| c.video());
        if has_video
            && let Some(ac) = discovered.info.audio_control
            && (!is_manual || merged.audio_control == AudioControl::Unknown)
        {
            merged.audio_control = ac;
        }
        if is_picture
            && !discovered.info.image_ratios.is_empty()
            && (!is_manual || merged.aspect_ratios.is_empty())
        {
            merged.aspect_ratios = discovered.info.image_ratios.clone();
        }
        if has_video && !discovered.info.duration_resolution_map.is_empty() {
            let no_manual_video_constraints = merged.video_profiles.is_empty()
                && merged.durations.is_empty()
                && merged.resolutions.is_empty();
            if !is_manual || no_manual_video_constraints {
                merged.video_profiles =
                    expand_duration_resolution_map(&discovered.info.duration_resolution_map)?;
                if !is_manual {
                    merged.durations.clear();
                    merged.resolutions.clear();
                }
            }
        }
        if merged.modality == ModelModality::Image
            && !has_video
            && !discovered.info.image_sizes.is_empty()
            && (!is_manual || merged.resolutions.is_empty())
        {
            merged.resolutions = discovered.info.image_sizes.clone();
        }
        if merged.modality == ModelModality::Audio && !discovered.info.voices.is_empty() {
            let ids = voice_ids(&discovered.info.voices);
            if !ids.is_empty() && (!is_manual || merged.voices.is_empty()) {
                merged.voices = ids;
            }
        }
        if is_picture
            && let Some(limit) = discovered.info.max_input_images
            && (!is_manual || merged.max_input_images.is_none())
        {
            merged.max_input_images = Some(limit);
        }
        if has_video
            && let Some(limit) = discovered.info.max_input_videos
            && (!is_manual || merged.max_input_videos.is_none())
        {
            merged.max_input_videos = Some(limit);
        }
        if merged.modality == ModelModality::Text
            && let Some(tm) = &discovered.info.text_model
            && (!is_manual || merged.text_model.is_none())
        {
            merged.text_model = Some(tm.clone());
        }
        merged.validate()?;
        return Ok(Some(merged));
    }

    let Some(modality) = discovered.modality else {
        return Ok(None);
    };
    let capabilities = if let Some(caps) = &discovered.info.capabilities
        && !caps.is_empty()
        && caps
            .iter()
            .all(|&c| modality_allows_capability(modality, c))
    {
        caps.clone()
    } else if modality == ModelModality::Text {
        vec![Capability::Chat]
    } else {
        return Ok(None);
    };
    let mut entry = ModelEntry::new(discovered.id.clone(), modality);
    entry.source = ModelSource::Catalog;
    entry.capabilities = capabilities;
    if let Some(label) = &discovered.label {
        entry.label = label.clone();
    }
    let has_video = entry.capabilities.iter().any(|c| c.video());
    if has_video {
        if let Some(ac) = discovered.info.audio_control {
            entry.audio_control = ac;
        }
        if !discovered.info.duration_resolution_map.is_empty() {
            entry.video_profiles =
                expand_duration_resolution_map(&discovered.info.duration_resolution_map)?;
        }
        entry.max_input_videos = discovered.info.max_input_videos;
    }
    if modality.is_picture() {
        entry.aspect_ratios = discovered.info.image_ratios.clone();
        entry.max_input_images = discovered.info.max_input_images;
    }
    if modality == ModelModality::Image && !has_video {
        entry.resolutions = discovered.info.image_sizes.clone();
    }
    if modality == ModelModality::Audio {
        entry.voices = voice_ids(&discovered.info.voices);
    }
    if modality == ModelModality::Text
        && let Some(tm) = &discovered.info.text_model
    {
        entry.text_model = Some(tm.clone());
    }
    entry.validate()?;
    Ok(Some(entry))
}

/// Merge a fetched media directory into an existing model list while keeping
/// manual overrides intact and only marking `unlisted` within modalities
/// covered by the directory response.
pub fn merge_media_directory(
    existing: &[ModelEntry],
    discovered: &[DiscoveredMediaModel],
) -> Result<Vec<ModelEntry>> {
    let covered_modalities: HashSet<ModelModality> =
        discovered.iter().filter_map(|d| d.modality).collect();
    let mut out = Vec::with_capacity(existing.len() + discovered.len());
    let mut seen_ids = HashSet::new();

    for prev in existing {
        seen_ids.insert(prev.id.as_str());
        if let Some(hit) = discovered.iter().find(|d| d.id == prev.id) {
            if let Some(merged) = merge_discovered_model(Some(prev), hit)? {
                out.push(merged);
            }
        } else {
            let mut kept = prev.clone();
            if covered_modalities.contains(&prev.modality) {
                kept.unlisted = true;
            }
            out.push(kept);
        }
    }
    for item in discovered {
        if seen_ids.contains(item.id.as_str()) {
            continue;
        }
        if let Some(created) = merge_discovered_model(None, item)? {
            seen_ids.insert(item.id.as_str());
            out.push(created);
        }
    }
    Ok(out)
}

/// Produce a typed discovery preview for UI without mutating configuration.
/// Models lacking explicit capabilities still appear with `capabilities: []`
/// so operators can declare them manually.
pub fn preview_discovered_models(
    existing: &[ModelEntry],
    discovered: &[DiscoveredMediaModel],
) -> Vec<ModelDiscoverySummary> {
    let mut summaries = Vec::with_capacity(discovered.len());
    for item in discovered {
        let prev = existing.iter().find(|m| m.id == item.id);
        let merged = merge_discovered_model(prev, item).ok().flatten();
        if let Some(entry) = merged {
            let legal_durations = entry.legal_video_durations();
            let legal_resolutions = entry.legal_video_resolutions(None);
            let aspect_ratios = entry.aspect_ratios.clone();
            summaries.push(ModelDiscoverySummary {
                id: entry.id,
                label: entry.label,
                modality: Some(entry.modality),
                capabilities: entry.capabilities,
                legal_durations,
                legal_resolutions,
                aspect_ratios,
                video_profiles: entry.video_profiles,
                voices: entry.voices,
                audio_control: entry.audio_control,
                text_model: entry.text_model,
                already_configured: prev.is_some(),
                manual_override: prev.is_some_and(|m| m.source == ModelSource::Manual),
                unlisted: entry.unlisted,
            });
            continue;
        }
        let video_profiles =
            expand_duration_resolution_map(&item.info.duration_resolution_map).unwrap_or_default();
        let mut legal_durations = Vec::new();
        let mut legal_resolutions = Vec::new();
        for vp in &video_profiles {
            if !legal_durations.contains(&vp.seconds) {
                legal_durations.push(vp.seconds);
            }
            push_unique_str(&mut legal_resolutions, vp.resolution.clone());
        }
        if legal_resolutions.is_empty() {
            legal_resolutions = item.info.image_sizes.clone();
        }
        summaries.push(ModelDiscoverySummary {
            id: item.id.clone(),
            label: item.label.clone().unwrap_or_default(),
            modality: item.modality,
            capabilities: item.info.capabilities.clone().unwrap_or_default(),
            legal_durations,
            legal_resolutions,
            aspect_ratios: item.info.image_ratios.clone(),
            video_profiles,
            voices: voice_ids(&item.info.voices),
            audio_control: item.info.audio_control.unwrap_or(AudioControl::Unknown),
            text_model: item.info.text_model.clone(),
            already_configured: prev.is_some(),
            manual_override: prev.is_some_and(|m| m.source == ModelSource::Manual),
            unlisted: false,
        });
    }
    summaries
}
