//! External chat transport for OpenAI Chat Completions, OpenAI Responses, and
//! Anthropic Messages. Proposals for tool calls are emitted as data only; this
//! module never executes tools, stores credentials, or retries requests.
mod anthropic;
mod models;
mod openai_completions;
mod openai_responses;
mod reasoning;
mod sse;
mod transport;
mod types;

pub use crate::ProviderEndpoint;
pub use reasoning::{ReasoningParams, resolve_reasoning, validate_levels};
pub use types::{
    ChatEvent, ChatImage, ChatMessage, ChatPart, ChatProtocol, ChatReply, ChatRequest, ChatRole,
    ChatUsage, DiscoveredModel, FinishReason, ImageMime, TextHints, ToolCall, ToolDefinition,
    ToolResult,
};

use crate::check_stop;
use serde_json::Value;
use std::sync::atomic::AtomicBool;
use tokio::time::timeout;
use transport::{ChatTransport, EndpointKind, event_loop};

/// Internal protocol seam so adding a fourth wire protocol requires only a new
/// module, enum variant, and dispatch arm in `protocol_adapter`.
trait ProtocolAdapter {
    fn build_body(&self, req: &ChatRequest) -> Result<Value, String>;
    fn decoder(&self, secret: Option<&str>) -> Box<dyn StreamDecoder>;
}

pub(super) trait StreamDecoder {
    /// Returns `Ok(true)` once a protocol terminal event has been reached.
    fn on_sse(
        &mut self,
        event: &str,
        data: &str,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> Result<bool, String>;

    fn on_json(&mut self, value: &Value, emit: &mut dyn FnMut(ChatEvent)) -> Result<(), String>;

    fn finish(&mut self, emit: &mut dyn FnMut(ChatEvent)) -> Result<ChatReply, String>;
}

struct CompletionsAdapter;
impl ProtocolAdapter for CompletionsAdapter {
    fn build_body(&self, req: &ChatRequest) -> Result<Value, String> {
        openai_completions::build_body(req)
    }
    fn decoder(&self, secret: Option<&str>) -> Box<dyn StreamDecoder> {
        Box::new(openai_completions::CompletionsDecoder::new(secret))
    }
}

struct ResponsesAdapter;
impl ProtocolAdapter for ResponsesAdapter {
    fn build_body(&self, req: &ChatRequest) -> Result<Value, String> {
        openai_responses::build_body(req)
    }
    fn decoder(&self, secret: Option<&str>) -> Box<dyn StreamDecoder> {
        Box::new(openai_responses::ResponsesDecoder::new(secret))
    }
}

struct AnthropicAdapter;
impl ProtocolAdapter for AnthropicAdapter {
    fn build_body(&self, req: &ChatRequest) -> Result<Value, String> {
        anthropic::build_body(req)
    }
    fn decoder(&self, secret: Option<&str>) -> Box<dyn StreamDecoder> {
        Box::new(anthropic::AnthropicDecoder::new(secret))
    }
}

fn protocol_adapter(protocol: ChatProtocol) -> &'static dyn ProtocolAdapter {
    match protocol {
        ChatProtocol::ChatCompletions => &CompletionsAdapter,
        ChatProtocol::Responses => &ResponsesAdapter,
        ChatProtocol::AnthropicMessages => &AnthropicAdapter,
    }
}

/// Stream a single chat turn using the host-supplied `ProviderEndpoint` for
/// `base_url`, `auth_header`, lazy `read_secret`, and `timeout_seconds`.
///
/// When `endpoint.auth_header()` is empty, `AnthropicMessages` defaults to
/// `x-api-key` and OpenAI protocols default to `Authorization: Bearer`. A
/// non-empty header overrides the default (including `Authorization` for
/// Bearer auth on Anthropic gateways).
pub fn stream(
    endpoint: &dyn ProviderEndpoint,
    protocol: ChatProtocol,
    request: &ChatRequest,
    stop: &AtomicBool,
    on: &(dyn Fn(ChatEvent) + Send + Sync),
) -> Result<ChatReply, String> {
    check_stop(stop)?;
    types::validate_request(protocol, request)?;
    let adapter = protocol_adapter(protocol);
    let mut body_value = adapter.build_body(request)?;
    if let Some(reasoning) = &request.reasoning {
        reasoning.apply(&mut body_value)?;
    }
    let body_bytes =
        serde_json::to_vec(&body_value).map_err(|_| "对话请求无法序列化为 JSON".to_owned())?;
    if body_bytes.len() > types::MAX_REQUEST_BODY_BYTES {
        return Err("对话请求体超过 32 MiB 限制".into());
    }

    let transport = ChatTransport::new(endpoint, protocol)?;
    let url = transport.url(EndpointKind::Chat)?;
    let mut decoder = adapter.decoder(transport.secret());
    let mut emit = |ev: ChatEvent| on(ev);

    event_loop()?.block_on(async {
        let req = transport.post_json(url, body_bytes);
        let resp = transport.send(req, stop).await?;
        timeout(
            transport.timeout(),
            transport.read_sse_or_json(resp, stop, decoder.as_mut(), &mut emit),
        )
        .await
        .map_err(|_| ChatTransport::deadline_error())??;
        check_stop(stop)?;
        decoder.finish(&mut emit)
    })
}

/// Operator-only chat model discovery over GET `/models` (never exposed as MCP).
///
/// Uses the same `ProviderEndpoint` transport fields (`base_url`, `auth_header`,
/// lazy `read_secret`, `timeout_seconds`) and supports Anthropic cursor pagination.
/// Capabilities remain `None` unless explicitly supplied by the directory.
pub fn models(
    endpoint: &dyn ProviderEndpoint,
    protocol: ChatProtocol,
    stop: &AtomicBool,
) -> Result<Vec<DiscoveredModel>, String> {
    check_stop(stop)?;
    let transport = ChatTransport::new(endpoint, protocol)?;
    event_loop()?.block_on(models::fetch_models(&transport, protocol, stop))
}
