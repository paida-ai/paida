use super::{Capability, Driver, ModelModality, Profile, ProviderKind};
use crate::Result;
use std::collections::HashSet;
use url::Url;

pub(super) fn endpoint(raw: &str) -> Result<Url> {
    let url = Url::parse(raw).map_err(|_| "请填写完整的 HTTP 或 HTTPS 服务地址")?;
    if !matches!(url.scheme(), "https" | "http")
        || url.host_str().is_none()
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.cannot_be_a_base()
    {
        return Err("服务地址只能包含协议、主机、端口和路径，不可嵌入密钥、查询参数或片段".into());
    }
    Ok(url)
}

/// Only device configuration controls routing. Even result downloads must
/// stay on the same origin or an explicitly approved HTTPS origin.
pub fn validate_profile(p: &Profile) -> Result<()> {
    if p.id.is_empty()
        || p.id.len() > 64
        || !p
            .id
            .bytes()
            .all(|v| v.is_ascii_alphanumeric() || b"._-".contains(&v))
    {
        return Err("服务编号需为 1 至 64 位字母、数字、点、下划线或横线".into());
    }
    if p.name.trim().is_empty()
        || p.name.chars().count() > 64
        || p.model.len() > 256
        || p.name.contains(['\n', '\r'])
        || p.model.contains(['\n', '\r'])
    {
        return Err("请填写有效的服务名称和模型标识".into());
    }
    validate_connection(p)?;
    validate_settings(p)
}

/// A draft model may be incomplete during the explicit, read-only node
/// catalogue check. The connection and credentials must still be valid.
pub(crate) fn validate_connection(p: &Profile) -> Result<()> {
    let url = p.url()?;
    if let Some(ref credential) = p.credential {
        credential.validate()?;
        if url.scheme() == "http"
            && !matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
        {
            return Err("带密钥的服务须使用 HTTPS 或本机回环地址".into());
        }
    }
    let h = p.auth_header.to_ascii_lowercase();
    if !matches!(h.as_str(), "authorization" | "api-key") && !h.starts_with("x-")
        || reqwest::header::HeaderName::from_bytes(h.as_bytes()).is_err()
    {
        return Err("凭据请求头仅支持 Authorization、api-key 或 X- 前缀".into());
    }
    Ok(())
}

fn validate_settings(p: &Profile) -> Result<()> {
    if !(1..=3600).contains(&p.timeout_seconds)
        || !(50..=60000).contains(&p.poll_ms)
        || !(1..=16).contains(&p.reference_limit())
    {
        return Err("请检查超时、轮询间隔和参考图数量上限".into());
    }
    if let Some(v) = p.size {
        v.checked()?;
    }
    if p.seconds.is_some_and(|v| !(1..=600).contains(&v)) {
        return Err("视频时长超出允许范围".into());
    }
    if (p.capabilities.is_empty() && !p.empty_connection())
        || p.capabilities.iter().collect::<HashSet<_>>().len() != p.capabilities.len()
    {
        return Err("至少选择一项能力，且不能重复".into());
    }
    if p.models.is_empty() {
        let has_chat = p.capabilities.contains(&Capability::Chat);
        let has_audio = p.capabilities.iter().any(|c| c.audio());
        let has_pic = p.capabilities.iter().any(|c| c.picture());
        if usize::from(has_chat) + usize::from(has_audio) + usize::from(has_pic) > 1 {
            return Err("混合文本对话、独立音频与画面能力时，请在 models 中逐个模型声明".into());
        }
    }
    if p.capabilities.contains(&Capability::Panorama)
        && let Some(size) = p.size
        && (!(256..=8192).contains(&size.width) || size.width != size.height * 2)
    {
        return Err("全景服务需要 2∶1 画幅，宽度 256 到 8192 像素".into());
    }
    let mut model_ids = HashSet::new();
    for m in &p.models {
        m.validate()?;
        if m.tela.is_some() {
            p.check_tela_options(m)?;
        }
        if !model_ids.insert(&m.id) {
            return Err(format!("模型编号 {} 重复", m.id));
        }
    }
    if p.options.keys().any(|v| {
        matches!(
            v.to_ascii_lowercase().as_str(),
            "prompt"
                | "model"
                | "image"
                | "mask"
                | "inpaint_mask"
                | "image[]"
                | "ref"
                | "input_reference"
                | "refs"
                | "n"
                | "api_key"
                | "token"
                | "authorization"
                | "password"
                | "stream"
                | "generate_audio"
                | "first_frame"
                | "last_frame"
                | "reference_images[]"
        )
    }) {
        return Err("扩展参数不能覆盖提示词、模型、输入素材、鉴权、音画或输出数量".into());
    }
    for origin in &p.download_origins {
        let u = endpoint(origin)?;
        if u.scheme() != "https" || u.path() != "/" {
            return Err("附加下载来源只能填完整的 HTTPS 来源，不含路径".into());
        }
    }
    if let Some(ref plugin) = p.plugin {
        plugin.validate()?;
    }
    if !p.workflows.is_empty() && p.driver != Driver::Comfyui {
        return Err("只有 ComfyUI 连接支持模型工作流".into());
    }
    match p.kind {
        Some(ProviderKind::Text) => {
            if p.driver != Driver::Openai {
                return Err("文本模型服务仅支持对话协议接口".into());
            }
            if p.capabilities != [Capability::Chat] {
                return Err("文本模型服务仅支持文本对话能力".into());
            }
            if p.models.iter().any(|m| m.modality != ModelModality::Text) {
                return Err("文本模型服务不能包含图像、视频或音频模型".into());
            }
            if p.size.is_some()
                || p.seconds.is_some()
                || p.max_references.is_some()
                || !p.download_origins.is_empty()
                || !p.options.is_empty()
                || p.http.is_some()
                || p.workflow.is_some()
                || p.plugin.is_some()
            {
                return Err("文本模型服务不支持媒体尺寸、时长、下载白名单或工作流字段".into());
            }
        }
        Some(ProviderKind::Media) => {
            if p.chat_protocol.is_some() {
                return Err("媒体模型服务不能配置文本对话协议".into());
            }
            if p.capabilities.contains(&Capability::Chat) {
                return Err("媒体模型服务不能声明文本对话能力".into());
            }
            if p.models.iter().any(|m| m.modality == ModelModality::Text) {
                return Err("媒体模型服务不能包含文本对话模型".into());
            }
        }
        None => {}
    }
    match p.driver {
        Driver::Openai
            if p.capabilities.contains(&Capability::ImageToVideo)
                && !p.capabilities.contains(&Capability::FirstLastFrame)
                && !p.capabilities.contains(&Capability::ReferenceToVideo)
                && p.reference_limit() != 1 =>
        {
            return Err("OpenAI 兼容视频一次只能发送一张首帧".into());
        }
        Driver::Comfyui => crate::flow::validate_catalogue(p)?,
        Driver::Custom => p
            .http
            .as_ref()
            .ok_or("请为自定义接口设置请求映射")?
            .validate(p)?,
        Driver::Plugin => {
            p.plugin
                .as_ref()
                .ok_or("插件驱动必须提供经过摘要校验的源码")?
                .validate()?;
        }
        _ => {}
    }
    Ok(())
}
