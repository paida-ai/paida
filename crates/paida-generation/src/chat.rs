//! Integration edge adapting `paida_generation::Profile` to `paida_kit::chat`.
pub use paida_kit::ProviderEndpoint;
pub use paida_kit::chat::{
    ChatEvent, ChatImage, ChatMessage, ChatPart, ChatProtocol, ChatReply, ChatRequest, ChatRole,
    ChatUsage, DiscoveredModel, FinishReason, ImageMime, ReasoningParams, TextHints, ToolCall,
    ToolDefinition, ToolResult, resolve_reasoning, validate_levels,
};

use crate::Profile;
use std::sync::atomic::AtomicBool;
use zeroize::Zeroizing;

impl ProviderEndpoint for Profile {
    fn enabled(&self) -> bool {
        self.enabled
    }

    fn base_url(&self) -> &str {
        &self.base_url
    }

    fn auth_header(&self) -> &str {
        &self.auth_header
    }

    fn timeout_seconds(&self) -> u64 {
        self.timeout_seconds
    }

    fn read_secret(&self) -> Result<Option<Zeroizing<String>>, String> {
        self.credential.as_ref().map(|c| c.read()).transpose()
    }
}

/// Stream a single chat turn using the operator-configured `Profile` for
/// `base_url`, `auth_header`, `credential`, and `timeout_seconds`.
///
/// Media capabilities on `profile` are intentionally ignored. When
/// `profile.auth_header` is empty, `AnthropicMessages` defaults to `x-api-key`
/// and OpenAI protocols default to `Authorization: Bearer`. A non-empty
/// `auth_header` overrides the header explicitly (including `Authorization` for
/// Bearer auth on Anthropic gateways).
pub fn stream(
    profile: &Profile,
    protocol: ChatProtocol,
    request: &ChatRequest,
    stop: &AtomicBool,
    on: &(dyn Fn(ChatEvent) + Send + Sync),
) -> Result<ChatReply, String> {
    paida_kit::chat::stream(profile, protocol, request, stop, on)
}

/// Operator-only chat model discovery over GET `/models` (never exposed as MCP).
///
/// Uses the same `Profile` transport fields (`base_url`, `auth_header`,
/// `credential`, `timeout_seconds`) and supports Anthropic cursor pagination.
/// Capabilities remain `None` unless explicitly supplied by the directory.
pub fn models(
    profile: &Profile,
    protocol: ChatProtocol,
    stop: &AtomicBool,
) -> Result<Vec<DiscoveredModel>, String> {
    paida_kit::chat::models(profile, protocol, stop)
}

struct ProbeEndpoint<'a> {
    profile: &'a Profile,
    temp_key: Option<Zeroizing<String>>,
}

impl ProviderEndpoint for ProbeEndpoint<'_> {
    fn enabled(&self) -> bool {
        self.profile.enabled
    }

    fn base_url(&self) -> &str {
        &self.profile.base_url
    }

    fn auth_header(&self) -> &str {
        &self.profile.auth_header
    }

    fn timeout_seconds(&self) -> u64 {
        self.profile.timeout_seconds.min(30)
    }

    fn read_secret(&self) -> Result<Option<Zeroizing<String>>, String> {
        if let Some(ref key) = self.temp_key {
            return Ok(Some(key.clone()));
        }
        <Profile as ProviderEndpoint>::read_secret(self.profile)
    }
}

/// Operator-only chat model discovery over GET `/models` with an optional
/// unsaved temporary key (never persisted or exposed as MCP).
pub fn discover_models(
    profile: &Profile,
    protocol: ChatProtocol,
    temporary_key: Option<&str>,
    stop: &AtomicBool,
) -> Result<Vec<DiscoveredModel>, String> {
    if !profile.enabled {
        return Err("此服务已停用，未拉取模型目录".into());
    }
    let endpoint = ProbeEndpoint {
        profile,
        temp_key: temporary_key.map(|k| Zeroizing::new(k.to_owned())),
    };
    paida_kit::chat::models(&endpoint, protocol, stop)
}

/// Run a minimal real chat request against one declared text model.
///
/// Output tokens are clamped to `1..=64` (never exceeding `max_output_tokens`),
/// no tools are sent, and `temporary_key` lets unsaved keys be verified without
/// touching credential storage.
pub fn probe_model(
    profile: &Profile,
    protocol: ChatProtocol,
    model_id: &str,
    max_output_tokens: Option<u32>,
    temporary_key: Option<&str>,
    stop: &AtomicBool,
) -> Result<(), String> {
    if !profile.enabled {
        return Err("此服务已停用，未发送探测请求".into());
    }
    let model = model_id.trim();
    if model.is_empty() {
        return Err("请填写有效的模型标识".into());
    }
    let budget = max_output_tokens.map_or(64, |m| m.clamp(1, 64));
    let endpoint = ProbeEndpoint {
        profile,
        temp_key: temporary_key.map(|k| Zeroizing::new(k.to_owned())),
    };
    let req = ChatRequest {
        model: model.to_owned(),
        system: Some("You are Paida connectivity probe.".into()),
        messages: vec![ChatMessage::user_text("hi")],
        tools: vec![],
        max_output_tokens: Some(budget),
        temperature: None,
        reasoning: None,
    };
    paida_kit::chat::stream(&endpoint, protocol, &req, stop, &|_| {}).map(|_| ())
}
