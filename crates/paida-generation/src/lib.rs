//! External generation protocols. UI, MCP and the headless host use the same
//! capability checks. The only inputs from projects are data, never URLs.
mod client;
mod comfy;
mod compatible;
mod custom;
mod secrets;
mod settings;
mod template;

pub use client::{
    CatalogModel, CatalogProbe, ErrorKind, GenError, Receipt, ReceiptStatus, ReceiptStore,
    account_hash, classify_network_error, endpoint_hint, generate, generate_with, idempotency_key,
    probe, probe_catalog, probe_hint, receipts_path, recover_receipt, redact_error_body,
    sha256_hex,
};
pub use comfy::Workflow;
pub use custom::{Encoding, HttpMapping};
use schemars::JsonSchema;
pub use secrets::{Credential, CredentialStatus};
use serde::{Deserialize, Serialize};
pub use settings::{
    AudioControl, Capability, Catalogue, Driver, EditSizeProfile, GenParams, ImageSizeProfile,
    ModelEntry, ModelModality, ModelSource, PROVIDER_PRESETS, Profile, ProviderPreset,
    ReconcileIntent, Settings, apply_preset, config_path, reconcile_params, validate_profile,
};
use std::sync::atomic::{AtomicBool, Ordering};

pub type Result<T> = std::result::Result<T, String>;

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

/// Optional Phase-09 request fields kept outside `Input` for API stability.
#[derive(Clone, Debug, Default)]
pub struct RequestExtras {
    pub model_override: Option<String>,
    pub aspect_ratio: Option<String>,
    pub resolution: Option<String>,
    pub generate_audio: Option<bool>,
    pub last_frame: Option<Vec<u8>>,
    pub idempotency_key: Option<String>,
}

#[derive(Default, Clone)]
pub struct Progress {
    pub stage: &'static str,
    pub percent: Option<u8>,
    pub external_id: Option<String>,
}
pub type Observer<'a> = dyn Fn(Progress) + Send + Sync + 'a;

pub(crate) fn check_stop(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::Acquire) {
        return Err("已停止接收结果，外部服务可能仍在执行".into());
    }
    Ok(())
}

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

pub fn validate_inputs_with(
    service: &Profile,
    capability: Capability,
    prompt: &str,
    count: usize,
    size: Option<Dimensions>,
    seconds: Option<u32>,
    extras: Option<&RequestExtras>,
) -> Result<()> {
    let model_id = extras
        .and_then(|e| e.model_override.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let model = if let Some(id) = model_id {
        if !service.models.is_empty() {
            Some(
                service
                    .find_model(id)
                    .ok_or_else(|| format!("所选模型 {id} 未在当前服务声明"))?,
            )
        } else if !service.model.is_empty() && service.model != id {
            return Err(format!("所选模型 {id} 与当前服务配置不符"));
        } else {
            None
        }
    } else {
        None
    };

    if !service.enabled {
        return Err(format!("此服务已停用，不支持{}", capability.label()));
    }
    let cap_supported = if let Some(m) = &model {
        service.capabilities.contains(&capability) && m.capabilities.contains(&capability)
    } else {
        service.capabilities.contains(&capability)
    };
    if !cap_supported {
        return Err(format!("此服务或模型不支持{}", capability.label()));
    }
    if prompt.trim().is_empty() || prompt.len() > 8192 {
        return Err("请输入不超过 8192 字节的生成提示词".into());
    }
    if let Some(size) = size {
        size.checked()?;
    }
    if seconds.is_some_and(|s| !capability.video() || !(1..=600).contains(&s)) {
        return Err("视频时长应在 1 到 600 秒之间".into());
    }
    if let Some(m) = &model
        && !m.durations.is_empty()
        && let Some(s) = seconds
        && !m.durations.contains(&s)
    {
        return Err(format!("所选模型不支持 {s} 秒时长"));
    }
    if let Some(e) = extras {
        if e.generate_audio.is_some() {
            let allow = model
                .as_ref()
                .is_some_and(|m| m.audio_control == AudioControl::Toggle);
            if !allow {
                return Err("当前模型不支持切换音频生成".into());
            }
        }
        if e.last_frame.is_some() && capability != Capability::FirstLastFrame {
            return Err("仅首尾帧视频模式可传递尾帧图片".into());
        }
    }
    let limit = model
        .as_ref()
        .and_then(|m| m.max_input_images)
        .unwrap_or_else(|| service.reference_limit());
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
    };
    if !valid {
        return Err("参考图数量与生成方式不匹配".into());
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
            let flow = service.workflow.as_ref().ok_or("未指定 ComfyUI 工作流")?;
            let graph = flow.prepare(capability, count, true)?;
            comfy::fill(graph, &dry)?;
        } else {
            let mapping = service.http.as_ref().ok_or("未提供服务映射")?;
            let mut keys = Vec::new();
            template::variables(&mapping.body, &mut keys);
            if (0..count).any(|i| !template::uses_reference(&keys, i)) {
                return Err("接口未绑定全部参考图，未提交".into());
            }
            dry.fill(&mapping.body)?;
        }
    }
    Ok(())
}
