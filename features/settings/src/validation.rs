//! Pure validation helpers, protocol-aware endpoint hints, onboarding readiness
//! checks, and secret-free summary formatting.
use crate::state::{AuthMode, DriverChoice, short_sha256};
use paida_kit::chat::ChatProtocol;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidationSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidationIssue {
    pub field: &'static str,
    pub severity: ValidationSeverity,
    pub message: String,
}

/// Readiness checklist shown during provider/plugin onboarding.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnboardingChecklist {
    pub endpoint_ready: bool,
    pub auth_header_ready: bool,
    pub credential_ready: bool,
    pub models_or_plugin_ready: bool,
}

impl OnboardingChecklist {
    pub const fn complete(&self) -> bool {
        self.endpoint_ready
            && self.auth_header_ready
            && self.credential_ready
            && self.models_or_plugin_ready
    }

    pub const fn done_count(&self) -> usize {
        (self.endpoint_ready as usize)
            + (self.auth_header_ready as usize)
            + (self.credential_ready as usize)
            + (self.models_or_plugin_ready as usize)
    }
}

/// Normalizes an auth header name while preserving custom `X-*` casing.
/// Empty values resolve to the protocol default (`x-api-key` for Anthropic Messages,
/// `Authorization` otherwise).
pub fn normalize_auth_header(raw: &str, protocol: Option<ChatProtocol>) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return match protocol {
            Some(ChatProtocol::AnthropicMessages) => "x-api-key".into(),
            _ => "Authorization".into(),
        };
    }
    trimmed.to_owned()
}

/// Validates auth header syntax matching `paida-kit` and `paida-generation` rules.
pub fn validate_auth_header(raw: &str) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("凭据请求头不能为空，请选择 Authorization、api-key 或 X- 前缀".into());
    }
    if trimmed.len() > 128
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err("凭据请求头包含非法字符".into());
    }
    let lower = trimmed.to_ascii_lowercase();
    if !matches!(lower.as_str(), "authorization" | "api-key") && !lower.starts_with("x-") {
        return Err("凭据请求头仅支持 Authorization、api-key 或 X- 前缀".into());
    }
    Ok(())
}

/// Lightweight structural endpoint check honoring custom host prefixes (e.g. `/proxy/v1`).
pub fn validate_endpoint_prefix(raw: &str) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("请填写服务 Base URL".into());
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err("请填写完整的 http:// 或 https:// 基础地址".into());
    };
    if !matches!(scheme, "http" | "https") {
        return Err("仅支持 http 或 https 协议".into());
    }
    if rest.is_empty() || rest.starts_with('/') {
        return Err("基础地址缺少主机名".into());
    }
    if rest.contains('?') || rest.contains('#') {
        return Err("基础地址不应包含查询参数（?）或片段（#）".into());
    }
    let authority = rest.split('/').next().unwrap_or("");
    if authority.contains('@') {
        return Err("请勿在地址中嵌入账号或密钥，改用鉴权栏配置".into());
    }
    if scheme == "http" && !is_loopback_authority(authority) {
        return Err("非本机远程服务带密钥时必须使用 HTTPS".into());
    }
    Ok(())
}

fn is_loopback_authority(authority: &str) -> bool {
    let host = if authority.starts_with('[') {
        authority
            .split_once(']')
            .map(|(h, _)| &h[1..])
            .unwrap_or(authority)
    } else {
        authority.split(':').next().unwrap_or(authority)
    };
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

/// Protocol-aware endpoint hint that avoids false `/v1` warnings on Anthropic Messages
/// or custom proxy prefixes.
pub fn endpoint_protocol_hint(
    driver: DriverChoice,
    raw_url: &str,
    protocol: Option<ChatProtocol>,
) -> Option<String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Err(err) = validate_endpoint_prefix(trimmed) {
        return Some(err);
    }
    let (_, rest) = trimmed.split_once("://")?;
    let path = rest
        .split_once('/')
        .map(|(_, p)| format!("/{}", p.trim_end_matches('/')))
        .unwrap_or_default();
    let lower = path.to_ascii_lowercase();
    for bad in [
        "/chat/completions",
        "/responses",
        "/messages",
        "/models",
        "/images/generations",
        "/images/edits",
        "/videos/generations",
    ] {
        if lower.ends_with(bad) {
            return Some(format!("请只填写基础地址前缀，不要包含具体操作路径 {bad}"));
        }
    }
    if protocol == Some(ChatProtocol::AnthropicMessages) {
        if lower.ends_with("/v1") {
            return Some(
                "已包含 /v1，Messages 协议将直接请求 /v1/models 与 /v1/messages（不会重复 /v1）"
                    .into(),
            );
        }
        return Some(
            "Messages 协议将在前缀后追加 /v1/models 与 /v1/messages（已有 /v1 时不会重复）".into(),
        );
    }
    if driver == DriverChoice::Plugin {
        return Some("插件将在此 Base URL 前缀下发起相对路径请求，脚本无法改写域名".into());
    }
    if driver == DriverChoice::Openai
        && !path.is_empty()
        && !lower.ends_with("/v1")
        && !lower.ends_with("/v3")
    {
        return Some("将保留自定义路径前缀并按所选协议追加 /models 或对应端点".into());
    }
    None
}

/// Computes the exact `/models` discovery URL path mirroring `paida_kit::chat::transport`,
/// avoiding doubled `/v1/v1` segments when the operator's Base URL already ends with `/v1`.
pub fn resolved_discovery_path(raw_url: &str, protocol: ChatProtocol) -> Option<String> {
    let trimmed = raw_url.trim().trim_end_matches('/');
    if validate_endpoint_prefix(trimmed).is_err() {
        return None;
    }
    let (scheme, rest) = trimmed.split_once("://")?;
    let (authority, path_raw) = match rest.split_once('/') {
        Some((a, p)) => (a, format!("/{}", p.trim_end_matches('/'))),
        None => (rest, String::new()),
    };
    let path = path_raw.trim_end_matches('/');
    let leaf = match protocol {
        ChatProtocol::ChatCompletions | ChatProtocol::Responses => {
            let root = if path.is_empty() { "/v1" } else { path };
            format!("{root}/models")
        }
        ChatProtocol::AnthropicMessages => {
            let root = path.strip_suffix("/v1").unwrap_or(path);
            format!("{root}/v1/models")
        }
    };
    Some(format!("{scheme}://{authority}{leaf}"))
}

/// Computes live onboarding readiness without inspecting secret contents.
pub fn build_onboarding_checklist(
    driver: DriverChoice,
    base_url: &str,
    auth_header: &str,
    auth_mode: AuthMode,
    credential_present: bool,
    has_models: bool,
    has_plugin: bool,
) -> OnboardingChecklist {
    let endpoint_ready = validate_endpoint_prefix(base_url).is_ok();
    let auth_header_ready = validate_auth_header(auth_header).is_ok();
    let credential_ready = match auth_mode {
        AuthMode::None => true,
        AuthMode::Password | AuthMode::Environment | AuthMode::File => credential_present,
    };
    let models_or_plugin_ready = match driver {
        DriverChoice::Plugin => has_plugin,
        DriverChoice::Comfyui | DriverChoice::Custom => true,
        DriverChoice::Openai | DriverChoice::Tela => has_models,
    };
    OnboardingChecklist {
        endpoint_ready,
        auth_header_ready,
        credential_ready,
        models_or_plugin_ready,
    }
}

/// Safe single-line summary for Settings footer/UI. Never includes credentials,
/// env/file secret values, or raw plugin JS source.
pub fn safe_provider_summary(
    profile_id: &str,
    driver: DriverChoice,
    auth_header: &str,
    plugin_sha256: Option<&str>,
) -> String {
    let hdr = if auth_header.trim().is_empty() {
        "默认请求头"
    } else {
        auth_header.trim()
    };
    match (driver, plugin_sha256) {
        (DriverChoice::Plugin, Some(sha)) => format!(
            "服务 ID {profile_id} · 插件摘要 {} · 请求头 {hdr} · 仅本机保存",
            short_sha256(sha)
        ),
        _ => format!("服务 ID {profile_id} · 请求头 {hdr} · 仅本机保存，不写入项目 JSON 或 MCP"),
    }
}
