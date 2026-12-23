//! Provider-specific endpoint hints plus re-exports of `paida_kit::errors`.
use crate::Driver;
pub use paida_kit::errors::{
    ERROR_BODY_LIMIT, ErrorKind, GenError, classify_network_error, is_rejected_status,
    parse_retry_after, probe_hint, redact_error_body,
};
use url::Url;

/// Real-time endpoint lint shown in provider settings to catch common typos.
pub fn endpoint_hint(driver: Driver, raw_url: &str) -> Option<String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return None;
    }
    let Ok(url) = Url::parse(trimmed) else {
        return Some("请输入完整的 http:// 或 https:// 基础地址".into());
    };
    if !matches!(url.scheme(), "http" | "https") {
        return Some("仅支持 http 或 https 协议".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Some("请勿在地址中嵌入账号或密钥，改用鉴权栏配置".into());
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Some("基础地址不应包含查询参数（?）或片段（#）".into());
    }
    let host = url.host_str().unwrap_or("");
    let local = matches!(host, "localhost" | "127.0.0.1" | "[::1]");
    if url.scheme() == "http" && !local {
        return Some("远程服务建议使用 HTTPS；非本机地址带密钥会被拒绝".into());
    }
    let path = url.path().trim_end_matches('/');
    let lower = path.to_ascii_lowercase();
    for bad in [
        "/chat/completions",
        "/images/generations",
        "/images/edits",
        "/videos/generations",
    ] {
        if lower.ends_with(bad) {
            return Some(format!("请只填写基础地址，不要包含具体操作路径 {bad}"));
        }
    }
    if driver == Driver::Openai && url.port() == Some(8188) {
        return Some("检测到 8188 端口，若为 ComfyUI 请切换驱动为 ComfyUI".into());
    }
    if driver == Driver::Openai && url.port() == Some(8765) {
        return Some("检测到 8765 端口，若为 Tela 请切换驱动为 Tela".into());
    }
    if driver == Driver::Comfyui && lower.ends_with("/v1") {
        return Some("ComfyUI 协议通常使用 /api 或留空，而非 /v1".into());
    }
    if driver == Driver::Openai
        && !local
        && !lower.ends_with("/v1")
        && !lower.ends_with("/v3")
        && !lower.ends_with("/openai")
        && !lower.contains("/api/v")
    {
        return Some("OpenAI 兼容接口通常需要以 /v1 结尾，请核对服务商文档".into());
    }
    if driver == Driver::Comfyui && path.is_empty() {
        return Some("提示：新版 ComfyUI 建议填到 /api；旧版可保持无后缀".into());
    }
    None
}
