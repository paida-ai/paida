//! Deterministic form fingerprinting, validation error field mapping, and
//! blank-provider name derivation for Model Settings.
use super::super::{Field, Form};
use paida_generation::{Driver, ProviderKind, chat::ChatProtocol};

/// Deterministic 64-bit FNV-1a fingerprint covering all persisted form fields.
struct Fnv64(u64);

impl Fnv64 {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
    fn bytes(&mut self, data: &[u8]) {
        for &b in data {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
        self.0 ^= 0xff;
        self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
    }
    fn str(&mut self, s: &str) {
        self.bytes(s.as_bytes());
    }
    fn bool(&mut self, v: bool) {
        self.bytes(&[u8::from(v)]);
    }
    fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }
}

pub(in crate::studio::services) const WATCHED_BLUR_FIELDS: &[Field] = &[
    Field::Address,
    Field::Name,
    Field::Model,
    Field::AuthHeader,
    Field::Url,
    Field::Body,
    Field::Result,
    Field::Base64,
    Field::Poll,
    Field::Output,
    Field::Prompt,
    Field::Image,
    Field::Mask,
    Field::Seed,
    Field::Width,
    Field::Height,
    Field::Seconds,
    Field::Origins,
    Field::Extra,
    Field::Limit,
];

pub(in crate::studio::services) fn derive_blank_name(
    base_url: &str,
    domain: ProviderKind,
) -> String {
    let trimmed = base_url.trim();
    let stripped = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"));
    if let Some(rest) = stripped {
        let authority = rest.split('/').next().unwrap_or("");
        let host_port = authority.rsplit('@').next().unwrap_or(authority);
        let host = if host_port.starts_with('[') {
            host_port.split(']').next().map(|s| format!("{s}]"))
        } else {
            host_port.split(':').next().map(str::to_owned)
        };
        if let Some(h) = host.filter(|h| !h.is_empty()) {
            return h.chars().take(64).collect();
        }
    }
    match domain {
        ProviderKind::Text => "自定义文本服务".into(),
        ProviderKind::Media => "自定义媒体服务".into(),
    }
}

pub(in crate::studio::services) fn form_fingerprint(form: &Form) -> u64 {
    let mut h = Fnv64::new();
    h.str(&form.profile.id);
    h.u64(form.domain as u64);
    h.u64(match form.profile.kind {
        None => 0,
        Some(ProviderKind::Text) => 1,
        Some(ProviderKind::Media) => 2,
    });
    h.u64(form.profile.driver as u64);
    h.str(match form.profile.chat_protocol {
        None => "",
        Some(ChatProtocol::ChatCompletions) => "chat_completions",
        Some(ChatProtocol::Responses) => "responses",
        Some(ChatProtocol::AnthropicMessages) => "anthropic_messages",
    });
    h.bool(form.profile.enabled);
    h.str(form.profile.preset_id.as_deref().unwrap_or(""));
    h.u64(form.profile.timeout_seconds);
    h.u64(form.profile.poll_ms);
    h.u64(form.auth as u64);
    h.bool(form.default_for);
    h.bool(form.changed_default);
    h.bool(form.api_key_cleared);
    for &field in WATCHED_BLUR_FIELDS {
        h.str(form.fields[field as usize].text.trim());
    }
    h.str(form.fields[Field::Key as usize].text.trim());
    if let Ok(caps) = serde_json::to_string(&form.profile.capabilities) {
        h.str(&caps);
    }
    if let Ok(models) = serde_json::to_string(&form.profile.models) {
        h.str(&models);
    }
    if form.profile.driver == Driver::Custom
        && let Ok(http) = serde_json::to_string(&form.profile.http)
    {
        h.str(&http);
    }
    if let Ok(flow) = serde_json::to_string(&form.profile.workflow) {
        h.str(&flow);
    }
    if !form.profile.workflows.is_empty()
        && let Ok(presets) = serde_json::to_string(&form.profile.workflows)
    {
        h.str(&presets);
    }
    h.str(
        form.profile
            .plugin
            .as_ref()
            .map_or("", |p| p.sha256.as_str()),
    );
    if let Ok(cred) = serde_json::to_string(&form.profile.credential) {
        h.str(&cred);
    }
    h.0
}

pub(in crate::studio::services) fn map_validation_error(err: &str) -> Option<Field> {
    if err.contains("服务地址")
        || err.contains("Base URL")
        || err.contains("HTTPS")
        || err.contains("URL")
        || err.contains("http")
        || err.contains("主机")
        || err.contains("查询参数")
    {
        return Some(Field::Address);
    }
    if err.contains("服务名称") {
        return Some(Field::Name);
    }
    if err.contains("凭据请求头") {
        return Some(Field::AuthHeader);
    }
    if err.contains("宽和高") || err.contains("宽度") {
        return Some(Field::Width);
    }
    if err.contains("高度") {
        return Some(Field::Height);
    }
    if err.contains("时长") {
        return Some(Field::Seconds);
    }
    if err.contains("参考图上限") {
        return Some(Field::Limit);
    }
    if err.contains("扩展参数") {
        return Some(Field::Extra);
    }
    if err.contains("下载来源") {
        return Some(Field::Origins);
    }
    if err.contains("请求体") {
        return Some(Field::Body);
    }
    if err.contains("提交路径") || err.contains("映射") {
        return Some(Field::Url);
    }
    None
}
