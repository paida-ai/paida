//! Integration edge adapting `paida_generation::Profile` to `paida_kit::chat`.
pub use paida_kit::ProviderEndpoint;
pub use paida_kit::chat::{
    ChatEvent, ChatImage, ChatMessage, ChatPart, ChatProtocol, ChatReply, ChatRequest, ChatRole,
    ChatUsage, DiscoveredModel, FinishReason, ImageMime, ToolCall, ToolDefinition, ToolResult,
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
