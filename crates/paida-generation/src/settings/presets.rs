//! Static provider presets. Only prefill endpoint, header, driver, and
//! suggested capabilities. Never contain credentials or regex permission rules.
use super::{Capability, Driver, Profile};
use crate::HttpMapping;
use serde_json::json;

#[derive(Clone, Copy, Debug)]
pub struct ProviderPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub driver: Driver,
    pub base_url: &'static str,
    pub auth_header: &'static str,
    pub suggested_capabilities: &'static [Capability],
    pub note: &'static str,
}

const IMG_CAPS: &[Capability] = &[Capability::Image, Capability::Edit, Capability::Inpaint];
const VID_CAPS: &[Capability] = &[
    Capability::Video,
    Capability::ImageToVideo,
    Capability::FirstLastFrame,
    Capability::ReferenceToVideo,
];
const IMG_AND_VID: &[Capability] = &[
    Capability::Image,
    Capability::Edit,
    Capability::Video,
    Capability::ImageToVideo,
];

pub const PROVIDER_PRESETS: &[ProviderPreset] = &[
    ProviderPreset {
        id: "openai",
        name: "OpenAI",
        driver: Driver::Openai,
        base_url: "https://api.openai.com/v1",
        auth_header: "Authorization",
        suggested_capabilities: IMG_AND_VID,
        note: "标准 /v1/images 与 /v1/videos 兼容接口",
    },
    ProviderPreset {
        id: "deepseek",
        name: "DeepSeek",
        driver: Driver::Openai,
        base_url: "https://api.deepseek.com/v1",
        auth_header: "Authorization",
        suggested_capabilities: &[Capability::Image],
        note: "仅预填地址与鉴权头；需手动确认所接模型是否支持图像或视频接口",
    },
    ProviderPreset {
        id: "gemini",
        name: "Gemini 兼容",
        driver: Driver::Openai,
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
        auth_header: "Authorization",
        suggested_capabilities: &[Capability::Image],
        note: "OpenAI 兼容网关地址，请填写可用模型 ID",
    },
    ProviderPreset {
        id: "openrouter",
        name: "OpenRouter",
        driver: Driver::Openai,
        base_url: "https://openrouter.ai/api/v1",
        auth_header: "Authorization",
        suggested_capabilities: &[Capability::Image, Capability::Edit],
        note: "聚合网关，请按供应商实际支持的端点声明能力",
    },
    ProviderPreset {
        id: "ark",
        name: "火山方舟 Ark",
        driver: Driver::Openai,
        base_url: "https://ark.cn-beijing.volces.com/api/v3",
        auth_header: "Authorization",
        suggested_capabilities: IMG_AND_VID,
        note: "预填方舟 /api/v3 基础地址，需自行填入推理接入点或模型 ID",
    },
    ProviderPreset {
        id: "new-api",
        name: "New API",
        driver: Driver::Openai,
        base_url: "https://your-gateway.example/v1",
        auth_header: "Authorization",
        suggested_capabilities: IMG_CAPS,
        note: "请替换为自建 New API 网关 HTTPS 地址",
    },
    ProviderPreset {
        id: "fal",
        name: "fal",
        driver: Driver::Custom,
        base_url: "https://queue.fal.run",
        auth_header: "Authorization",
        suggested_capabilities: IMG_AND_VID,
        note: "异步队列接口，请在「接口映射」按目标模型调整提交与轮询路径",
    },
    ProviderPreset {
        id: "wavespeed",
        name: "WaveSpeed",
        driver: Driver::Custom,
        base_url: "https://api.wavespeed.ai/api/v3",
        auth_header: "Authorization",
        suggested_capabilities: VID_CAPS,
        note: "预填 WaveSpeed /api/v3 地址，请在「接口映射」确认模型路径与状态字段",
    },
    ProviderPreset {
        id: "runway",
        name: "Runway",
        driver: Driver::Custom,
        base_url: "https://api.dev.runwayml.com/v1",
        auth_header: "Authorization",
        suggested_capabilities: &[Capability::ImageToVideo, Capability::Video],
        note: "预填 Runway API 地址，请在「接口映射」补充版本头或请求模板",
    },
    ProviderPreset {
        id: "comfyui",
        name: "ComfyUI",
        driver: Driver::Comfyui,
        base_url: "http://127.0.0.1:8188/api",
        auth_header: "Authorization",
        suggested_capabilities: &[Capability::Image],
        note: "导入受信任的 API 格式工作流 JSON 后启用",
    },
    ProviderPreset {
        id: "tela",
        name: "Tela",
        driver: Driver::Tela,
        base_url: "http://127.0.0.1:8765",
        auth_header: "Authorization",
        suggested_capabilities: &[
            Capability::Image,
            Capability::Edit,
            Capability::Inpaint,
            Capability::Video,
            Capability::ImageToVideo,
        ],
        note: "连接已运行的 tela serve HTTP 接口",
    },
];

pub fn apply_preset(preset_id: &str, profile_id: String) -> Option<Profile> {
    let preset = PROVIDER_PRESETS.iter().find(|p| p.id == preset_id)?;
    let mut p = Profile::new(preset.driver, profile_id);
    p.name = preset.name.to_owned();
    p.preset_id = Some(preset.id.to_owned());
    p.base_url = preset.base_url.to_owned();
    p.auth_header = preset.auth_header.to_owned();
    p.capabilities = preset.suggested_capabilities.to_vec();
    if preset.driver == Driver::Custom {
        let mut mapping = HttpMapping::simple("/generate");
        mapping.poll_path = Some("/tasks/{id}".into());
        mapping.body = json!({
            "model": "{{model}}",
            "prompt": "{{prompt}}",
            "image": "{{image}}"
        });
        if !p.capabilities.iter().any(|c| c.reference()) {
            mapping.body = json!({
                "model": "{{model}}",
                "prompt": "{{prompt}}"
            });
        }
        p.http = Some(mapping);
    }
    Some(p)
}
