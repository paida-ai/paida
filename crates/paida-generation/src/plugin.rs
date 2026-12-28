//! Operator-owned Rust host bridging Paida's restricted `provider_js` sandbox
//! with `client::Wire` HTTP execution. JS scripts never receive credentials,
//! headers, raw media bytes, local paths, or direct network access.
use crate::{
    Capability, Driver, LipSyncWindow, ModelEntry, ModelModality, PerformanceMode, PluginSource,
    Profile, Result, check_stop,
    client::{GenError, MediaKind, Reply, Wire, event_loop, json_echoes_secret},
    provider_js::{
        self, HttpMethod, Manifest, ParseKind, Quote, RequestPlan, TaskResult, TaskState,
    },
    template, validate_voice_id,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Map, Value, json};
use std::{
    collections::HashSet,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::time::{sleep, timeout};

const MAX_PLUGIN_MEDIA_BODY_BYTES: usize = 140 * 1024 * 1024;
const MAX_PLUGIN_AUDIO_BODY_BYTES: usize = 64 * 1024;

const SELECTION_KEYS: &[&str] = &[
    "model",
    "capability",
    "aspect_ratio",
    "resolution",
    "seconds",
    "voice",
    "image_count",
    "has_mask",
    "generate_audio",
    "performance_mode",
];

const MODEL_ENTRY_KEYS: &[&str] = &[
    "id",
    "label",
    "modality",
    "source",
    "capabilities",
    "audio_control",
    "aspect_ratios",
    "resolutions",
    "image_profiles",
    "edit_profiles",
    "durations",
    "max_input_images",
    "max_input_videos",
    "unlisted",
    "text_model",
    "voices",
    "video_profiles",
];

pub(crate) struct PluginMediaRequest<'a> {
    pub capability: Capability,
    pub model: &'a str,
    pub prompt: &'a str,
    pub negative_prompt: Option<&'a str>,
    pub aspect_ratio: Option<&'a str>,
    pub resolution: Option<&'a str>,
    pub seconds: Option<u32>,
    pub voice: Option<&'a str>,
    pub generate_audio: Option<bool>,
    pub performance_mode: Option<PerformanceMode>,
    pub lip_sync_window: Option<LipSyncWindow>,
    pub images: &'a [Vec<u8>],
    pub mask: Option<&'a [u8]>,
    pub media_kind: MediaKind,
}

/// Validates profile driver/enabled state, pinned SHA-256 digest, manifest, and
/// required hook presence without touching disk or network.
pub(crate) fn verify_plugin(profile: &Profile) -> Result<(&PluginSource, Manifest)> {
    if profile.driver != Driver::Plugin {
        return Err("当前服务不是脚本插件驱动".into());
    }
    if !profile.enabled {
        return Err("插件服务已停用，未执行脚本".into());
    }
    let plugin = profile
        .plugin
        .as_ref()
        .ok_or("插件驱动缺少经过摘要校验的脚本源码")?;
    plugin.validate()?;
    let manifest = provider_js::inspect_pinned(&plugin.source, &plugin.sha256)?;
    let missing = manifest.missing_required_hooks();
    if !missing.is_empty() {
        return Err(format!("插件缺少必需钩子：{}", missing.join("、")));
    }
    Ok((plugin, manifest))
}

/// Validates and installs a plugin script into an in-memory `Profile` with no
/// disk or network access, leaving operator-supplied `base_url` and `credential`
/// empty until configured.
pub fn install_plugin(source: String, id: String) -> Result<Profile> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err("服务编号需为 1 至 64 位字母、数字、点、下划线或横线".into());
    }
    let plugin = PluginSource::new(source)?;
    let manifest = provider_js::inspect_pinned(&plugin.source, &plugin.sha256)?;
    let missing = manifest.missing_required_hooks();
    if !missing.is_empty() {
        return Err(format!("插件缺少必需钩子：{}", missing.join("、")));
    }
    let models = parse_plugin_models_array(&manifest.models)?;
    let mut profile = Profile::new(Driver::Plugin, id);
    profile.name = manifest.name;
    profile.base_url = String::new();
    profile.credential = None;
    profile.plugin = Some(plugin);
    profile.models = models;
    if !profile.models.is_empty() {
        profile.sync_capabilities_from_models();
    }
    Ok(profile)
}

/// Estimates cost from plugin metadata only (no network, credentials, or media).
/// Non-plugin providers have no quote and return `Ok(None)`. Unknown models
/// return `Ok(None)`.
pub fn provider_quote(
    profile: &Profile,
    selection: &Value,
    stop: &AtomicBool,
) -> Result<Option<Quote>> {
    check_stop(stop)?;
    if profile.driver != Driver::Plugin {
        return Ok(None);
    }
    let (plugin, _manifest) = verify_plugin(profile)?;
    let (clean, _cap, _model) = sanitize_selection(profile, selection, false)?;
    let raw = provider_js::invoke_pinned(&plugin.source, &plugin.sha256, "estimate", &clean, stop)?;
    provider_js::parse_quote(&raw)
}

/// Returns narrowed parameter metadata for the selected model and capability.
/// Uses the pinned `parameters` hook for plugins, or declared profile metadata
/// for non-plugin providers.
pub fn provider_parameters(
    profile: &Profile,
    selection: &Value,
    stop: &AtomicBool,
) -> Result<Value> {
    check_stop(stop)?;
    if !profile.enabled {
        return Err("此服务已停用，无法查询参数".into());
    }
    if profile.driver != Driver::Plugin {
        let (_clean, cap, model_id) = sanitize_selection(profile, selection, true)?;
        return non_plugin_parameters(profile, cap, model_id.as_deref());
    }
    let (plugin, _manifest) = verify_plugin(profile)?;
    let (clean, _cap, _model) = sanitize_selection(profile, selection, true)?;
    let raw =
        provider_js::invoke_pinned(&plugin.source, &plugin.sha256, "parameters", &clean, stop)?;
    provider_js::parse_parameters(&raw)
}

/// Explicit operator-only metadata GET probe returning discovered plugin models.
pub fn plugin_models(
    profile: &Profile,
    temporary_key: Option<&str>,
    stop: &AtomicBool,
) -> Result<Vec<ModelEntry>> {
    fetch_models_checked(profile, temporary_key, stop).map_err(|e| e.message)
}

pub(crate) fn fetch_models_checked(
    profile: &Profile,
    temporary_key: Option<&str>,
    stop: &AtomicBool,
) -> std::result::Result<Vec<ModelEntry>, GenError> {
    check_stop(stop).map_err(|m| GenError::rejected("cancelled", m))?;
    crate::validate_profile(profile).map_err(|m| GenError::rejected("invalid_profile", m))?;
    let (plugin, _manifest) =
        verify_plugin(profile).map_err(|m| GenError::rejected("invalid_plugin", m))?;
    let raw_plan = provider_js::invoke_pinned(
        &plugin.source,
        &plugin.sha256,
        "modelsRequest",
        &json!({}),
        stop,
    )
    .map_err(|m| GenError::rejected("plugin_hook_failed", m))?;
    let plan = provider_js::parse_request_plan(&raw_plan, HttpMethod::Get)
        .map_err(|m| GenError::rejected("invalid_request_plan", m))?;
    event_loop()?.block_on(async {
        let wire = Wire::new(
            profile,
            false,
            &|_| {},
            temporary_key,
            None,
            String::new(),
            None,
            None,
        )?;
        let req = wire
            .plugin_request(&plan)
            .map_err(|m| GenError::rejected("invalid_path", m))?;
        let cancelled = async {
            while !stop.load(Ordering::Acquire) {
                sleep(Duration::from_millis(50)).await;
            }
        };
        let data = tokio::select! {
            biased;
            _ = cancelled => {
                return Err(GenError::rejected("cancelled", "已取消模型目录探测"));
            }
            res = timeout(Duration::from_secs(12), wire.metadata_checked(req)) => {
                res.map_err(|_| GenError::unknown("timeout", "模型目录探测超时"))??
            }
        };
        check_stop(stop).map_err(|m| GenError::rejected("cancelled", m))?;
        let parse_in = json!({ "data": data });
        let raw_models = provider_js::invoke_pinned(
            &plugin.source,
            &plugin.sha256,
            "parseModels",
            &parse_in,
            stop,
        )
        .map_err(|m| GenError::unknown("plugin_parse_failed", m))?;
        if json_echoes_secret(&raw_models, wire.secret()) {
            return Err(GenError::unknown(
                "secret_echoed",
                "模型列表包含异常凭据片段，已拒绝",
            ));
        }
        let model_values = provider_js::parse_models_list(&raw_models)
            .map_err(|m| GenError::unknown("invalid_models", m))?;
        parse_plugin_models_array(&model_values).map_err(|m| GenError::unknown("invalid_models", m))
    })
}

pub(crate) fn media_kind_for_model(profile: &Profile, model_id: &str) -> MediaKind {
    match profile.find_model(model_id).map(|m| m.modality) {
        Some(ModelModality::Audio) => MediaKind::Audio,
        Some(ModelModality::Image) => MediaKind::Image,
        Some(ModelModality::Video) => MediaKind::Video,
        _ => MediaKind::Video,
    }
}

pub(crate) fn cancel_plan(profile: &Profile, task_id: &str) -> Option<RequestPlan> {
    let (plugin, manifest) = verify_plugin(profile).ok()?;
    if !manifest.has_hook("cancel") {
        return None;
    }
    provider_js::validate_task_id(task_id).ok()?;
    // Outer stop flag is already set when cancelling; run hook with a fresh
    // flag bounded by `MAX_EXECUTION_TIME` (500ms).
    let fresh_stop = AtomicBool::new(false);
    let raw = provider_js::invoke_pinned(
        &plugin.source,
        &plugin.sha256,
        "cancel",
        &json!({ "taskId": task_id }),
        &fresh_stop,
    )
    .ok()?;
    provider_js::parse_request_plan(&raw, HttpMethod::Delete).ok()
}

pub(crate) async fn execute_media(
    wire: &Wire<'_>,
    req: PluginMediaRequest<'_>,
    stop: &AtomicBool,
) -> std::result::Result<Vec<u8>, GenError> {
    let (plugin, _manifest) =
        verify_plugin(wire.p).map_err(|m| GenError::rejected("invalid_plugin", m))?;
    check_stop(stop).map_err(|m| GenError::rejected("cancelled", m))?;

    let mut payload = Map::new();
    payload.insert("model".into(), json!(req.model));
    payload.insert("capability".into(), json!(req.capability));
    payload.insert("prompt".into(), json!(req.prompt));
    if let Some(neg) = req
        .negative_prompt
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        payload.insert("negative_prompt".into(), json!(neg));
    }
    if let Some(ar) = req.aspect_ratio.map(str::trim).filter(|s| !s.is_empty()) {
        payload.insert("aspect_ratio".into(), json!(ar));
    }
    if let Some(res) = req.resolution.map(str::trim).filter(|s| !s.is_empty()) {
        payload.insert("resolution".into(), json!(res));
    }
    if let Some(secs) = req.seconds {
        payload.insert("seconds".into(), json!(secs));
    }
    if let Some(voice) = req.voice.filter(|s| !s.trim().is_empty()) {
        payload.insert("voice".into(), json!(voice));
    }
    if !req.images.is_empty() {
        payload.insert("image_count".into(), json!(req.images.len()));
    }
    if req.mask.is_some() {
        payload.insert("has_mask".into(), json!(true));
    }
    if let Some(ga) = req.generate_audio {
        payload.insert("generate_audio".into(), json!(ga));
    }
    if let Some(mode) = req.performance_mode.filter(|m| !m.is_default()) {
        payload.insert("performance_mode".into(), json!(mode));
    }
    if let Some(window) = req.lip_sync_window {
        payload.insert("lip_sync_window".into(), json!(window));
    }

    let raw_plan = provider_js::invoke_pinned(
        &plugin.source,
        &plugin.sha256,
        "submit",
        &Value::Object(payload),
        stop,
    )
    .map_err(|m| GenError::rejected("plugin_hook_failed", m))?;
    let plan = provider_js::parse_request_plan(&raw_plan, HttpMethod::Post)
        .map_err(|m| GenError::rejected("invalid_request_plan", m))?;

    let body = bind_placeholders(&plan, req.images, req.mask, req.media_kind)
        .map_err(|m| GenError::rejected("placeholder_binding", m))?;
    let post = wire
        .plugin_request(&plan)
        .map_err(|m| GenError::rejected("invalid_path", m))?
        .json(&body);

    check_stop(stop).map_err(|m| GenError::rejected("cancelled", m))?;
    let first = match wire.response_checked(post).await? {
        Reply::Bytes(bytes) => {
            if bytes.len() > req.media_kind.limit() {
                return Err(GenError::unknown("payload_limit", "返回素材超出大小限制"));
            }
            return Ok(bytes);
        }
        Reply::Json(val) => val,
    };
    if json_echoes_secret(&first, wire.secret()) {
        return Err(GenError::unknown(
            "secret_echoed",
            "服务端响应异常，已拦截疑似凭据回显",
        ));
    }
    let state = parse_hook(plugin, &first, ParseKind::Submit, None, stop)?;
    let (task_id, initial_progress) = match state {
        TaskState::Succeeded(result) => {
            return resolve_result(wire, result, req.media_kind).await;
        }
        TaskState::Failed => {
            return Err(GenError::unknown(
                "remote_failed",
                "外部服务未接受或任务已失败，未自动重发",
            ));
        }
        TaskState::Pending { task_id, progress } => (task_id, progress),
    };
    provider_js::validate_task_id(&task_id).map_err(|m| GenError::unknown("invalid_job_id", m))?;
    let id = wire
        .accepted(task_id)
        .map_err(|m| GenError::unknown("invalid_job_id", m))?;
    let mut progress = initial_progress;

    loop {
        let stage = match req.media_kind {
            MediaKind::Video => "外部服务制作视频",
            MediaKind::Audio => "外部服务制作音频",
            MediaKind::Image => "外部服务处理中",
        };
        wire.note(stage, progress);
        wire.pause().await;
        check_stop(stop).map_err(|m| GenError::unknown("cancelled_after_submit", m))?;
        let raw_poll = provider_js::invoke_pinned(
            &plugin.source,
            &plugin.sha256,
            "poll",
            &json!({ "taskId": id }),
            stop,
        )
        .map_err(|m| GenError::unknown("plugin_hook_failed", m))?;
        let poll_plan = provider_js::parse_request_plan(&raw_poll, HttpMethod::Get)
            .map_err(|m| GenError::unknown("invalid_request_plan", m))?;
        let reply = wire.poll_plugin_get(&poll_plan).await?;
        let json_state = match reply {
            Reply::Bytes(bytes) => {
                if bytes.len() > req.media_kind.limit() {
                    return Err(GenError::unknown("payload_limit", "返回素材超出大小限制"));
                }
                wire.mark_succeeded();
                return Ok(bytes);
            }
            Reply::Json(val) => val,
        };
        if json_echoes_secret(&json_state, wire.secret()) {
            return Err(GenError::unknown(
                "secret_echoed",
                "服务端响应异常，已拦截疑似凭据回显",
            ));
        }
        match parse_hook(plugin, &json_state, ParseKind::Poll, Some(&id), stop)? {
            TaskState::Pending {
                task_id: next_id,
                progress: next_p,
            } => {
                if next_id != id {
                    return Err(GenError::unknown(
                        "task_id_changed",
                        "轮询返回的任务编号与已绑定记录不一致，已中止",
                    ));
                }
                progress = next_p;
            }
            TaskState::Succeeded(result) => {
                // Persist `Succeeded` BEFORE downloading result bytes.
                wire.mark_succeeded();
                return resolve_result(wire, result, req.media_kind).await;
            }
            TaskState::Failed => {
                wire.mark_failed();
                return Err(GenError::unknown(
                    "remote_failed",
                    "外部任务失败或已取消，请在对应服务核对",
                ));
            }
        }
    }
}

/// Single read-only GET recovery for a previously persisted plugin task receipt.
pub(crate) async fn recover(
    wire: &Wire<'_>,
    task_id: &str,
    media_kind: MediaKind,
    stop: &AtomicBool,
) -> std::result::Result<Option<Vec<u8>>, GenError> {
    let (plugin, _manifest) =
        verify_plugin(wire.p).map_err(|m| GenError::rejected("invalid_plugin", m))?;
    provider_js::validate_task_id(task_id).map_err(|m| GenError::rejected("invalid_job_id", m))?;
    let raw_poll = provider_js::invoke_pinned(
        &plugin.source,
        &plugin.sha256,
        "poll",
        &json!({ "taskId": task_id }),
        stop,
    )
    .map_err(|m| GenError::rejected("plugin_hook_failed", m))?;
    let poll_plan = provider_js::parse_request_plan(&raw_poll, HttpMethod::Get)
        .map_err(|m| GenError::rejected("invalid_request_plan", m))?;
    let req = wire
        .plugin_request(&poll_plan)
        .map_err(|m| GenError::rejected("invalid_path", m))?;
    let json_state = match wire.response_checked(req).await? {
        Reply::Bytes(bytes) => {
            if bytes.len() > media_kind.limit() {
                return Err(GenError::unknown("payload_limit", "返回素材超出大小限制"));
            }
            wire.mark_succeeded();
            return Ok(Some(bytes));
        }
        Reply::Json(val) => val,
    };
    if json_echoes_secret(&json_state, wire.secret()) {
        return Err(GenError::unknown(
            "secret_echoed",
            "服务端响应异常，已拦截疑似凭据回显",
        ));
    }
    match parse_hook(plugin, &json_state, ParseKind::Poll, Some(task_id), stop)? {
        TaskState::Pending {
            task_id: next_id, ..
        } => {
            if next_id != task_id {
                return Err(GenError::unknown(
                    "task_id_changed",
                    "恢复查询返回的任务编号与记录不一致",
                ));
            }
            Ok(None)
        }
        TaskState::Succeeded(result) => {
            wire.mark_succeeded();
            let bytes = resolve_result(wire, result, media_kind).await?;
            Ok(Some(bytes))
        }
        TaskState::Failed => {
            wire.mark_failed();
            Err(GenError::unknown(
                "remote_failed",
                "外部任务失败或已取消，请在对应服务核对",
            ))
        }
    }
}

fn parse_hook(
    plugin: &PluginSource,
    data: &Value,
    kind: ParseKind,
    task_id: Option<&str>,
    stop: &AtomicBool,
) -> std::result::Result<TaskState, GenError> {
    let mut input = Map::new();
    input.insert("data".into(), data.clone());
    input.insert("kind".into(), json!(kind.as_str()));
    if let Some(id) = task_id {
        provider_js::validate_task_id(id).map_err(|m| GenError::unknown("invalid_job_id", m))?;
        input.insert("taskId".into(), json!(id));
    }
    let raw = provider_js::invoke_pinned(
        &plugin.source,
        &plugin.sha256,
        "parse",
        &Value::Object(input),
        stop,
    )
    .map_err(|m| GenError::unknown("plugin_parse_failed", m))?;
    provider_js::parse_task_state(&raw).map_err(|m| GenError::unknown("invalid_task_state", m))
}

async fn resolve_result(
    wire: &Wire<'_>,
    result: TaskResult,
    media_kind: MediaKind,
) -> std::result::Result<Vec<u8>, GenError> {
    match result {
        TaskResult::Base64(raw) => decode_media_base64(&raw, media_kind, media_kind.limit())
            .map_err(|m| GenError::unknown("invalid_media", m)),
        TaskResult::Url(url) => wire
            .plugin_download(&url, media_kind.limit())
            .await
            .map_err(|m| GenError::unknown("download_failed", m)),
    }
}

fn decode_media_base64(raw: &str, media_kind: MediaKind, limit: usize) -> Result<Vec<u8>> {
    if raw.starts_with("data:") {
        let (meta, body) = raw.split_once(',').ok_or("无效的内嵌素材")?;
        let Some(mime) = meta
            .strip_prefix("data:")
            .and_then(|s| s.strip_suffix(";base64"))
        else {
            return Err("内嵌媒体仅支持 base64 编码".into());
        };
        let mime_lower = mime.to_ascii_lowercase();
        let ok = match media_kind {
            MediaKind::Image => mime_lower.starts_with("image/") && !mime_lower.contains("svg"),
            MediaKind::Video => mime_lower.starts_with("video/"),
            MediaKind::Audio => mime_lower.starts_with("audio/"),
        };
        if !ok {
            return Err("内嵌媒体类型与请求能力不符".into());
        }
        return decode_raw_base64(body, limit);
    }
    if media_kind == MediaKind::Audio {
        decode_raw_base64(raw, limit)
    } else {
        template::decode(raw, limit)
    }
}

fn decode_raw_base64(body: &str, limit: usize) -> Result<Vec<u8>> {
    if body.len() > limit.div_ceil(3) * 4 {
        return Err("编码后的素材超过大小限制".into());
    }
    let bytes = STANDARD
        .decode(body.as_bytes())
        .map_err(|_| "无效的 Base64 素材")?;
    if bytes.is_empty() || bytes.len() > limit {
        return Err("服务返回的媒体数据为空或过大".into());
    }
    Ok(bytes)
}

fn bind_placeholders(
    plan: &RequestPlan,
    images: &[Vec<u8>],
    mask: Option<&[u8]>,
    media_kind: MediaKind,
) -> Result<Value> {
    let ph = plan.placeholders();
    for &idx in &ph.images {
        if idx >= images.len() {
            return Err("插件请求了未授权的输入图片索引".into());
        }
    }
    if (0..images.len()).any(|i| !ph.images.contains(&i)) {
        return Err("插件未绑定全部输入参考图，未提交".into());
    }
    if ph.mask != mask.is_some() {
        return Err("插件蒙版占位符与当前请求不符，未提交".into());
    }
    let body = plan.body.as_ref().ok_or("插件提交计划缺少 POST 请求体")?;
    let encoded_images: Vec<String> = images.iter().map(|b| template::image_url(b)).collect();
    let encoded_mask = mask.map(template::image_url);
    let filled = replace_placeholders(body, &encoded_images, encoded_mask.as_deref())?;
    let size = serde_json::to_vec(&filled)
        .map_err(|_| "插件请求体无法序列化")?
        .len();
    let max_body = if media_kind == MediaKind::Audio {
        MAX_PLUGIN_AUDIO_BODY_BYTES
    } else {
        MAX_PLUGIN_MEDIA_BODY_BYTES
    };
    if size > max_body {
        return Err("插件请求体超出大小限制".into());
    }
    Ok(filled)
}

fn replace_placeholders(node: &Value, images: &[String], mask: Option<&str>) -> Result<Value> {
    match node {
        Value::Object(map) => {
            if map.len() == 1 {
                if let Some(idx) = map.get("$image").and_then(Value::as_u64) {
                    let i = usize::try_from(idx).map_err(|_| "无效的 $image 索引")?;
                    let data_url = images.get(i).ok_or("插件请求了未授权的输入图片索引")?;
                    return Ok(Value::String(data_url.clone()));
                }
                if map.get("$mask").and_then(Value::as_bool) == Some(true) {
                    let data_url = mask.ok_or("缺少蒙版数据")?;
                    return Ok(Value::String(data_url.to_owned()));
                }
            }
            let mut out = Map::with_capacity(map.len());
            for (k, v) in map {
                out.insert(k.clone(), replace_placeholders(v, images, mask)?);
            }
            Ok(Value::Object(out))
        }
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(replace_placeholders(item, images, mask)?);
            }
            Ok(Value::Array(out))
        }
        _ => Ok(node.clone()),
    }
}

fn sanitize_selection(
    profile: &Profile,
    selection: &Value,
    enforce_model_capability: bool,
) -> Result<(Value, Option<Capability>, Option<String>)> {
    let obj = selection.as_object().ok_or("参数选择必须是 JSON 对象")?;
    let mut out = Map::new();
    for (k, v) in obj {
        if !SELECTION_KEYS.contains(&k.as_str()) {
            return Err(format!("不支持的参数选择字段：{k}"));
        }
        if v.is_null() {
            continue;
        }
        match k.as_str() {
            "model" => {
                let s = v.as_str().ok_or("model 必须是字符串")?;
                if s.trim().is_empty() || s.len() > 256 || s.chars().any(char::is_control) {
                    return Err("model 字段格式无效".into());
                }
                out.insert(k.clone(), json!(s.trim()));
            }
            "capability" => {
                let s = v.as_str().ok_or("capability 必须是字符串")?;
                let cap: Capability =
                    serde_json::from_value(json!(s)).map_err(|_| "未知的能力标识")?;
                out.insert(k.clone(), json!(cap));
            }
            "aspect_ratio" => {
                let s = v.as_str().ok_or("aspect_ratio 必须是字符串")?;
                if s.trim().is_empty() || s.len() > 32 || s.chars().any(char::is_control) {
                    return Err("aspect_ratio 字段格式无效".into());
                }
                out.insert(k.clone(), json!(s.trim()));
            }
            "resolution" => {
                let s = v.as_str().ok_or("resolution 必须是字符串")?;
                if s.trim().is_empty() || s.len() > 64 || s.chars().any(char::is_control) {
                    return Err("resolution 字段格式无效".into());
                }
                out.insert(k.clone(), json!(s.trim()));
            }
            "seconds" => {
                let n = v.as_u64().ok_or("seconds 必须是正整数")?;
                if !(1..=600).contains(&n) {
                    return Err("seconds 需在 1 到 600 之间".into());
                }
                out.insert(k.clone(), json!(n));
            }
            "voice" => {
                let s = v.as_str().ok_or("voice 必须是字符串")?;
                validate_voice_id(s)?;
                out.insert(k.clone(), json!(s));
            }
            "image_count" => {
                let n = v.as_u64().ok_or("image_count 必须是非负整数")?;
                if n > 16 {
                    return Err("image_count 不能超过 16".into());
                }
                out.insert(k.clone(), json!(n));
            }
            "has_mask" | "generate_audio" => {
                let b = v.as_bool().ok_or_else(|| format!("{k} 必须是布尔值"))?;
                out.insert(k.clone(), json!(b));
            }
            "performance_mode" => {
                let s = v.as_str().ok_or("performance_mode 必须是字符串")?;
                let mode: PerformanceMode =
                    serde_json::from_value(json!(s)).map_err(|_| "未知的表演模式")?;
                out.insert(k.clone(), json!(mode));
            }
            _ => unreachable!(),
        }
    }
    let cap = out
        .get("capability")
        .and_then(|v| serde_json::from_value::<Capability>(v.clone()).ok());
    let model = out.get("model").and_then(Value::as_str).map(str::to_owned);
    if enforce_model_capability
        && let Some(c) = cap
        && (!profile.models.is_empty() || model.is_some())
    {
        let selected = profile.select_model(c, model.as_deref())?;
        if model.is_none() {
            out.insert("model".into(), json!(selected.id));
        }
    } else if model.is_none()
        && let Some(c) = cap
        && let Ok(selected) = profile.select_model(c, None)
    {
        out.insert("model".into(), json!(selected.id));
    } else if model.is_none() && !profile.model.trim().is_empty() {
        out.insert("model".into(), json!(profile.model.trim()));
    }
    let resolved_model = out.get("model").and_then(Value::as_str).map(str::to_owned);
    Ok((Value::Object(out), cap, resolved_model))
}

fn non_plugin_parameters(
    profile: &Profile,
    capability: Option<Capability>,
    model_id: Option<&str>,
) -> Result<Value> {
    if let Some(cap) = capability {
        let model = profile.select_model(cap, model_id)?;
        return Ok(json!({
            "model": model.id,
            "modality": model.modality,
            "capabilities": model.capabilities,
            "audio_control": model.audio_control,
            "aspect_ratios": model.aspect_ratios,
            "resolutions": model.resolutions,
            "durations": model.legal_video_durations(),
            "video_profiles": model.video_profiles,
            "voices": model.voices,
            "max_input_images": profile.model_reference_limit(&model),
        }));
    }
    if let Some(id) = model_id {
        let model = profile
            .find_model(id)
            .ok_or_else(|| format!("所选模型 {id} 未在当前服务声明"))?;
        return Ok(json!({
            "model": model.id,
            "modality": model.modality,
            "capabilities": model.capabilities,
            "audio_control": model.audio_control,
            "aspect_ratios": model.aspect_ratios,
            "resolutions": model.resolutions,
            "durations": model.legal_video_durations(),
            "video_profiles": model.video_profiles,
            "voices": model.voices,
            "max_input_images": profile.model_reference_limit(&model),
        }));
    }
    Ok(json!({
        "capabilities": profile.capabilities,
        "models": profile.effective_models(),
    }))
}

fn parse_plugin_models_array(items: &[Value]) -> Result<Vec<ModelEntry>> {
    let mut out = Vec::with_capacity(items.len());
    let mut seen = HashSet::with_capacity(items.len());
    for item in items {
        let entry = parse_plugin_model_entry(item)?;
        if !seen.insert(entry.id.clone()) {
            return Err(format!("插件模型编号 {} 重复", entry.id));
        }
        out.push(entry);
    }
    Ok(out)
}

fn parse_plugin_model_entry(raw: &Value) -> Result<ModelEntry> {
    let obj = raw.as_object().ok_or("插件模型条目必须是对象")?;
    let mut filtered = Map::new();
    let is_audio = obj.get("modality").and_then(Value::as_str) == Some("audio");
    for (k, v) in obj {
        if !MODEL_ENTRY_KEYS.contains(&k.as_str()) {
            continue;
        }
        // `ModelEntry::validate()` forbids `durations` on `ModelModality::Audio`;
        // plugin audio durations are validated via the `parameters` hook instead.
        if is_audio && k == "durations" {
            if let Some(arr) = v.as_array()
                && arr
                    .iter()
                    .any(|d| !d.as_u64().is_some_and(|n| (1..=600).contains(&n)))
            {
                return Err("音频模型支持时长需在 1 到 600 秒之间".into());
            }
            continue;
        }
        filtered.insert(k.clone(), v.clone());
    }
    filtered
        .entry("source".to_owned())
        .or_insert_with(|| json!("catalog"));
    let entry: ModelEntry = serde_json::from_value(Value::Object(filtered))
        .map_err(|_| "插件模型描述格式无效，无法解析为模型条目")?;
    entry.validate()?;
    Ok(entry)
}
