//! External generation protocols. UI, MCP and the headless host use the same
//! capability checks. The only inputs from projects are data, never URLs.
mod audio;
pub mod chat;
mod client;
mod comfy;
mod compatible;
mod custom;
pub mod flow;
pub mod media_limits;
mod plugin;
pub mod provider_js {
    pub use paida_plugin_runtime::{
        ALLOWED_HOOKS, API_VERSION, HttpMethod, MAX_EXECUTION_TIME, MAX_INPUT_BYTES,
        MAX_JSON_DEPTH, MAX_MODELS, MAX_OUTPUT_BYTES, MAX_PATH_BYTES, MAX_QUERY_ENTRIES,
        MAX_RUNTIME_MEMORY_BYTES, MAX_SOURCE_BYTES, MAX_STACK_BYTES, Manifest, ParseKind,
        PlanPlaceholders, Quote, REQUIRED_HOOKS, RequestPlan, TaskResult, TaskState, cancel,
        compute_sha256, estimate, inspect, inspect_pinned, invoke, invoke_pinned, models_request,
        parameters, parse, parse_models, parse_models_list, parse_parameters, parse_quote,
        parse_request_plan, parse_task_state, poll, submit, validate_relative_path,
        validate_task_id, verify_sha256,
    };
}
mod secrets;
mod settings;
mod template;

pub use audio::{AudioRequest, generate_audio, validate_audio_request};
pub use client::{
    CatalogModel, CatalogProbe, ErrorKind, GenError, Receipt, ReceiptStatus, ReceiptStore,
    account_hash, classify_network_error, endpoint_hint, generate, generate_with,
    generate_with_local_receipt, idempotency_key, idempotency_key_with_extras, probe,
    probe_catalog, probe_hint, receipts_path, recover_receipt, recover_receipt_for_capability,
    recover_receipt_for_workflow, redact_error_body, sha256_hex,
};
pub use comfy::Workflow;
pub use custom::{Encoding, HttpMapping};
pub use flow::tela::TelaModel;
pub use flow::{
    AnchorStrength, CreationSlot, CreationSpec, LipSyncWindow, MAX_LIP_SYNC_WINDOW_MS,
    MAX_NEGATIVE_PROMPT_BYTES, MotionGuidance, PerformanceMode, Placement, RefImageRole,
    ReferenceAudioUse, SlotKind, Timing, WorkflowAnalysis, WorkflowChange, WorkflowFormat,
    WorkflowParameter, WorkflowPlan, WorkflowPreset, WorkflowSelection, WorkflowSlot, resolve_plan,
    select_workflow, validate_lip_sync_window, validate_negative_prompt, workflow_idempotency_key,
    workflow_idempotency_key_v2, workflow_idempotency_key_v3,
};
pub use plugin::{install_plugin, plugin_models, provider_parameters, provider_quote};
use schemars::JsonSchema;
pub use secrets::{Credential, CredentialStatus};
use serde::{Deserialize, Serialize};
pub use settings::{
    AudioControl, Capability, Catalogue, DiscoveredDurationResolution, DiscoveredMediaModel,
    DiscoveredModelInfo, DiscoveredVoice, Driver, EditSizeProfile, GenParams, ImageSizeProfile,
    MAX_PLUGIN_SOURCE_BYTES, ModelDiscoverySummary, ModelEntry, ModelModality, ModelSource,
    PROVIDER_PRESETS, PluginSource, Profile, ProviderKind, ProviderPreset, ReconcileIntent,
    Settings, TextAdvanced, TextField, TextModel, VideoOptionSet, VideoProfile, apply_preset,
    config_path, expand_duration_resolution_map, merge_discovered_model, merge_media_directory,
    parse_media_directory, preview_discovered_models, reconcile_params, text_recommendation,
    validate_profile, validate_video_combination, validate_voice_id, validate_voice_selection,
};

pub type Result<T> = std::result::Result<T, String>;

/// A short-lived, opaque handle for a local cost review. It carries no task
/// parameters and cannot be used as an API credential.
pub fn new_review_id() -> Result<String> {
    settings::nonce()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Dimensions {
    pub width: u32,
    pub height: u32,
}
impl Dimensions {
    pub fn checked(self) -> Result<Self> {
        if !(32..=16384).contains(&self.width)
            || !(32..=16384).contains(&self.height)
            || u64::from(self.width) * u64::from(self.height) > 36_000_000
        {
            return Err("画幅需为 32 至 16384 像素，总像素不超过 3600 万".into());
        }
        Ok(self)
    }
}

/// PNG bytes are always prepared by the project owner. Masks use white to edit.
pub struct Input {
    pub capability: Capability,
    pub prompt: String,
    pub dimensions: Option<Dimensions>,
    pub seconds: Option<u32>,
    pub seed: Option<u32>,
    pub images: Vec<Vec<u8>>,
    pub mask: Option<Vec<u8>>,
}

/// Optional Phase-09+ request fields kept outside `Input` for API stability.
#[derive(Clone, Default)]
pub struct RequestExtras {
    pub model_override: Option<String>,
    pub aspect_ratio: Option<String>,
    pub resolution: Option<String>,
    pub generate_audio: Option<bool>,
    pub first_frame: Option<Vec<u8>>,
    pub last_frame: Option<Vec<u8>>,
    pub negative_prompt: Option<String>,
    pub anchor_strength: Option<AnchorStrength>,
    pub motion_guidance: Option<MotionGuidance>,
    pub image_roles: Vec<RefImageRole>,
    pub performance_mode: Option<PerformanceMode>,
    pub lip_sync_window: Option<LipSyncWindow>,
    pub idempotency_key: Option<String>,
    /// Only for replaying an internally prepared version. New creative
    /// requests leave this empty and rely on the model's input routing.
    pub flow: Option<WorkflowSelection>,
    pub videos: Vec<Vec<u8>>,
    pub audios: Vec<Vec<u8>>,
}

impl std::fmt::Debug for RequestExtras {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RequestExtras")
            .field("flow", &self.flow)
            .field("first_frame", &self.first_frame.is_some())
            .field("last_frame", &self.last_frame.is_some())
            .field(
                "negative_prompt",
                &self
                    .negative_prompt
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty()),
            )
            .field("anchor_strength", &self.anchor_strength)
            .field("motion_guidance", &self.motion_guidance)
            .field("image_role_count", &self.image_roles.len())
            .field("performance_mode", &self.performance_mode)
            .field("lip_sync_window", &self.lip_sync_window)
            .field("video_count", &self.videos.len())
            .field("audio_count", &self.audios.len())
            .finish_non_exhaustive()
    }
}

#[derive(Default, Clone)]
pub struct Progress {
    pub stage: String,
    pub percent: Option<u8>,
    pub external_id: Option<String>,
}
pub type Observer<'a> = dyn Fn(Progress) + Send + Sync + 'a;

pub(crate) use paida_kit::check_stop;

pub fn validate_inputs(
    service: &Profile,
    capability: Capability,
    prompt: &str,
    count: usize,
    size: Option<Dimensions>,
    seconds: Option<u32>,
) -> Result<()> {
    validate_inputs_with(service, capability, prompt, count, size, seconds, None)
}

fn clean_media_param<'a>(
    raw: Option<&'a str>,
    label: &str,
    max_bytes: usize,
) -> Result<Option<&'a str>> {
    let Some(s) = raw else {
        return Ok(None);
    };
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.len() > max_bytes || trimmed.chars().any(char::is_control) {
        return Err(format!("{label}格式无效"));
    }
    Ok(Some(trimmed))
}

pub const MAX_MEDIA_PROMPT_BYTES: usize = 8192;

pub fn validate_inputs_with(
    service: &Profile,
    capability: Capability,
    prompt: &str,
    count: usize,
    size: Option<Dimensions>,
    seconds: Option<u32>,
    extras: Option<&RequestExtras>,
) -> Result<()> {
    if capability == Capability::Chat {
        return Err("文本对话模型不能用于图片或视频生成".into());
    }
    if capability.audio() {
        return Err("独立音频生成请使用音频接口，不能进入图片或视频流程".into());
    }
    let model_id = extras
        .and_then(|e| e.model_override.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let model = service.select_model(capability, model_id)?;
    if prompt.trim().is_empty() || prompt.len() > MAX_MEDIA_PROMPT_BYTES {
        return Err("请输入不超过 8192 字节的生成提示词".into());
    }
    if let Some(size) = size {
        size.checked()?;
    }
    if seconds.is_some_and(|s| !capability.video() || !(1..=600).contains(&s)) {
        return Err("视频时长应在 1 到 600 秒之间".into());
    }
    if !service.workflows.is_empty()
        || model.tela.is_some()
        || extras.is_some_and(|e| e.flow.is_some() || !e.videos.is_empty() || !e.audios.is_empty())
    {
        let default_extras = RequestExtras::default();
        if resolve_plan(
            service,
            capability,
            count,
            size,
            seconds,
            extras.unwrap_or(&default_extras),
        )?
        .is_some()
        {
            return Ok(());
        }
    }
    let effective_seconds = if capability.video() {
        seconds.or(service.seconds)
    } else {
        None
    };
    let clean_ratio = clean_media_param(
        extras.and_then(|e| e.aspect_ratio.as_deref()),
        "画幅比例",
        32,
    )?;
    let clean_res = clean_media_param(
        extras.and_then(|e| e.resolution.as_deref()),
        "分辨率档位",
        64,
    )?;
    if capability.video() {
        model.validate_video_combo(effective_seconds, clean_res, clean_ratio)?;
    } else if extras.is_some() {
        if let Some(res) = clean_res
            && !model.resolutions.is_empty()
            && !model.resolutions.iter().any(|r| r == res)
        {
            return Err(format!("所选模型不支持 {res} 分辨率"));
        }
        if let Some(ratio) = clean_ratio
            && !model.aspect_ratios.is_empty()
            && !model.aspect_ratios.iter().any(|r| r == ratio)
        {
            return Err(format!("所选模型不支持画幅比例 {ratio}"));
        }
        let rows: Option<Vec<(&str, &str, Option<usize>)>> = match capability {
            Capability::Edit | Capability::Inpaint | Capability::Panorama
                if !model.edit_profiles.is_empty() =>
            {
                Some(
                    model
                        .edit_profiles
                        .iter()
                        .map(|p| (p.ratio.as_str(), p.resolution.as_str(), p.max_inputs))
                        .collect(),
                )
            }
            Capability::Image if !model.image_profiles.is_empty() => Some(
                model
                    .image_profiles
                    .iter()
                    .map(|p| (p.ratio.as_str(), p.resolution.as_str(), None))
                    .collect(),
            ),
            _ => None,
        };
        if let Some(rows) = rows
            && (clean_ratio.is_some() || clean_res.is_some())
        {
            let matched: Vec<_> = rows
                .into_iter()
                .filter(|(ratio, res, _)| {
                    clean_ratio.is_none_or(|r| *ratio == r) && clean_res.is_none_or(|v| *res == v)
                })
                .collect();
            if matched.is_empty() {
                return Err("所选画幅比例与分辨率组合不受当前模型支持".into());
            }
            if capability == Capability::Edit
                && let Some(max_in) = matched.iter().filter_map(|(_, _, m)| *m).max()
                && count > max_in
            {
                return Err(format!(
                    "所选编辑规格最多支持 {max_in} 张参考图，已选择 {count} 张"
                ));
            }
        }
    }
    let mut has_negative_prompt = false;
    let mut perf_mode = PerformanceMode::Auto;
    let mut lip_sync_window = None;
    if let Some(e) = extras {
        has_negative_prompt = validate_negative_prompt(e.negative_prompt.as_deref())?.is_some();
        perf_mode = e.performance_mode.unwrap_or(PerformanceMode::Auto);
        if let Some(window) = e.lip_sync_window {
            let checked = validate_lip_sync_window(window)?;
            if perf_mode != PerformanceMode::LipSync {
                return Err("局部口型同步区间仅在口型同步模式下有效".into());
            }
            lip_sync_window = Some(checked);
        }
        if perf_mode != PerformanceMode::Auto {
            if !capability.video() {
                return Err("对白与口型表演模式仅支持视频生成".into());
            }
            if perf_mode == PerformanceMode::SilentListen {
                if e.generate_audio == Some(true) {
                    return Err("闭嘴聆听模式不能开启视频声音".into());
                }
                if model.audio_control == AudioControl::AlwaysOn {
                    return Err("当前模型固定开启视频声音，不支持闭嘴聆听静音模式".into());
                }
            }
            if matches!(
                perf_mode,
                PerformanceMode::LipSync | PerformanceMode::VoiceGuide
            ) {
                if e.generate_audio == Some(false) {
                    return Err("口型同步与音色引导模式不能关闭视频声音".into());
                }
                if model.audio_control == AudioControl::Unsupported {
                    return Err("当前模型固定为静音视频，不支持口型同步或音色引导".into());
                }
            }
            if matches!(service.driver, Driver::Openai | Driver::Tela) {
                return Err("当前模型不支持对白与口型表演模式".into());
            }
        }
        if !e.image_roles.is_empty() && e.image_roles.len() != count {
            return Err("参考图角色数量必须与参考图数量一致".into());
        }
        if e.first_frame.is_some() {
            return Err("当前模型不支持在全能参考中附加起幅锚点".into());
        }
        if let Some(strength) = e.anchor_strength {
            let has_anchors = matches!(
                capability,
                Capability::ImageToVideo | Capability::FirstLastFrame
            );
            if !has_anchors {
                return Err("起收幅保护力度仅在指定首帧或首尾帧锚点时有效".into());
            }
            if strength != AnchorStrength::Strict {
                return Err("当前模型不支持调节起收幅保护力度".into());
            }
        }
        if e.motion_guidance.is_some() {
            return Err("当前模型不支持动作视频引导模式".into());
        }
        if has_negative_prompt && matches!(service.driver, Driver::Openai | Driver::Tela) {
            return Err("当前模型不支持负向提示词".into());
        }
        if e.generate_audio.is_some() {
            if !capability.video() {
                return Err("仅视频生成支持音频开关；独立音频请使用音频能力".into());
            }
            if model.audio_control != AudioControl::Toggle {
                return Err("当前模型不支持切换音频生成".into());
            }
        }
        if e.last_frame.is_some() && capability != Capability::FirstLastFrame {
            return Err("仅首尾帧视频模式可传递尾帧图片".into());
        }
    }
    let limit = service.model_reference_limit(&model);
    let has_last_frame = extras.is_some_and(|e| e.last_frame.is_some());
    let effective_count = count + usize::from(has_last_frame);
    if effective_count > limit {
        return Err(format!(
            "此服务最多接受 {limit} 张参考图，已选择 {effective_count} 张"
        ));
    }
    let valid = match capability {
        Capability::Image | Capability::Video => effective_count == 0,
        Capability::Edit | Capability::ImageToVideo | Capability::ReferenceToVideo => {
            effective_count > 0
        }
        Capability::FirstLastFrame => effective_count == 2,
        Capability::Inpaint | Capability::Panorama => effective_count == 1,
        Capability::Chat | Capability::Speech | Capability::Music | Capability::SoundEffect => {
            false
        }
    };
    if !valid {
        return Err("参考图数量与生成方式不匹配".into());
    }
    if service.driver == Driver::Plugin {
        let limits = media_limits::fetch_dynamic_limits(service, &model.id, capability);
        limits.check(
            capability,
            effective_count,
            effective_seconds,
            clean_res,
            clean_ratio,
            extras.and_then(|e| e.generate_audio),
        )?;
        limits.check_performance(perf_mode, lip_sync_window)?;
    }
    if capability.video()
        && service.options.contains_key("frames")
        && seconds.or(service.seconds).is_some()
    {
        return Err("请在帧数和秒数中只指定一项".into());
    }
    // Resolve templates before reserving a task or sending any media. Values here
    // stand in for fields supplied later by the worker, never a real credential.
    if matches!(service.driver, Driver::Comfyui | Driver::Custom) {
        let test = Input {
            capability,
            prompt: prompt.into(),
            dimensions: size,
            seconds,
            seed: Some(0),
            images: vec![Vec::new(); count],
            mask: capability.mask().then(Vec::new),
        };
        let names = vec!["input".to_owned(); count];
        let dry = template::Bindings {
            profile: service,
            input: &test,
            extras,
            images: &names,
            mask: test.mask.as_ref().map(|_| "mask"),
        };
        if service.driver == Driver::Comfyui {
            if has_last_frame {
                return Err("旧版 ComfyUI 工作流未绑定尾帧，请先为模型配置首尾帧工作流".into());
            }
            if lip_sync_window.is_some()
                || matches!(
                    perf_mode,
                    PerformanceMode::LipSync | PerformanceMode::VoiceGuide
                )
            {
                return Err("旧版 ComfyUI 工作流未配置音频参考槽位，不支持口型同步或音色引导".into());
            }
            let flow = service.workflow.as_ref().ok_or("未指定 ComfyUI 工作流")?;
            let graph = flow.prepare(capability, count, true)?;
            if has_negative_prompt {
                let mut keys = Vec::new();
                template::variables(&graph, &mut keys);
                if !keys.contains(&"negative_prompt") {
                    return Err("旧版 ComfyUI 工作流未绑定负向提示词，不支持负向约束".into());
                }
            }
            comfy::fill(graph, &dry)?;
        } else {
            let mapping = service.http.as_ref().ok_or("未提供服务映射")?;
            let mut keys = Vec::new();
            template::variables(&mapping.body, &mut keys);
            if (0..count).any(|i| !template::uses_reference(&keys, i)) {
                return Err("接口未绑定全部参考图，未提交".into());
            }
            if has_last_frame && !keys.contains(&"last_frame") {
                return Err("自定义接口未绑定 {{last_frame}}，无法发送尾帧，未提交".into());
            }
            if has_negative_prompt && !keys.contains(&"negative_prompt") {
                return Err("自定义接口未绑定 {{negative_prompt}}，无法发送负向提示词，未提交".into());
            }
            if lip_sync_window.is_some() {
                return Err("自定义接口不支持局部口型同步区间，未提交".into());
            }
            if matches!(
                perf_mode,
                PerformanceMode::LipSync | PerformanceMode::VoiceGuide
            ) {
                return Err("自定义接口未声明音频口型参考能力，不支持口型同步或音色引导，未提交".into());
            }
            if perf_mode != PerformanceMode::Auto && !keys.contains(&"performance_mode") {
                return Err("自定义接口未绑定 {{performance_mode}}，无法发送表演模式，未提交".into());
            }
            dry.fill(&mapping.body)?;
        }
    }
    Ok(())
}
