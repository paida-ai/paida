//! Public types and validation helpers for the external chat transport.
use base64::{Engine, engine::general_purpose::STANDARD};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::fmt;

pub const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_TOTAL_IMAGE_BYTES: usize = 20 * 1024 * 1024;
pub const MAX_REQUEST_BODY_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_TEXT_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_REFUSAL_BYTES: usize = 256 * 1024;
pub const MAX_TOOL_ARGS_BYTES: usize = 1024 * 1024;
pub const MAX_TOOL_CALLS: usize = 64;
pub const DEFAULT_ANTHROPIC_MAX_TOKENS: u32 = 4096;

/// Supported external chat wire protocols.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChatProtocol {
    ChatCompletions,
    Responses,
    AnthropicMessages,
}

impl ChatProtocol {
    pub fn label(self) -> &'static str {
        match self {
            Self::ChatCompletions => "OpenAI Chat Completions",
            Self::Responses => "OpenAI Responses",
            Self::AnthropicMessages => "Anthropic Messages",
        }
    }
}

/// Conversation message role. System instructions live on `ChatRequest::system`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    User,
    Assistant,
    Tool,
}

/// Explicitly supported inline image formats. Arbitrary remote URLs are forbidden.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ImageMime {
    Png,
    Jpeg,
}

impl ImageMime {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
        }
    }
}

mod base64_bytes {
    use super::MAX_IMAGE_BYTES;
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer, de};

    pub fn serialize<S>(bytes: &Vec<u8>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&STANDARD.encode(bytes))
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Vec<u8>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let encoded = String::deserialize(deserializer)?;
        if encoded.len() > MAX_IMAGE_BYTES.div_ceil(3) * 4 {
            return Err(de::Error::custom("图片编码超出大小限制"));
        }
        let decoded = STANDARD
            .decode(encoded.as_bytes())
            .map_err(|_| de::Error::custom("图片 Base64 编码无效"))?;
        if decoded.len() > MAX_IMAGE_BYTES {
            return Err(de::Error::custom("图片超出大小限制"));
        }
        Ok(decoded)
    }
}

/// Validated inline PNG or JPEG bytes. `Debug` never prints raw image data.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ChatImage {
    pub mime: ImageMime,
    #[serde(with = "base64_bytes")]
    #[schemars(with = "String")]
    pub bytes: Vec<u8>,
}

impl fmt::Debug for ChatImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChatImage")
            .field("mime", &self.mime)
            .field("bytes_len", &self.bytes.len())
            .finish()
    }
}

impl ChatImage {
    pub fn png(bytes: Vec<u8>) -> Self {
        Self {
            mime: ImageMime::Png,
            bytes,
        }
    }

    pub fn jpeg(bytes: Vec<u8>) -> Self {
        Self {
            mime: ImageMime::Jpeg,
            bytes,
        }
    }

    /// Sniff PNG or JPEG magic bytes and build a validated `ChatImage`.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, String> {
        let mime = sniff_image_mime(&bytes)?;
        let image = Self { mime, bytes };
        image.validate()?;
        Ok(image)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.bytes.is_empty() || self.bytes.len() > MAX_IMAGE_BYTES {
            return Err("图片数据为空或超出 10 MiB 限制".into());
        }
        let detected = sniff_image_mime(&self.bytes)?;
        if detected != self.mime {
            return Err("图片格式声明与文件头不匹配，仅支持 PNG 或 JPEG 数据".into());
        }
        Ok(())
    }

    pub(crate) fn base64_data(&self) -> String {
        STANDARD.encode(&self.bytes)
    }

    pub(crate) fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime.as_str(), self.base64_data())
    }
}

fn sniff_image_mime(bytes: &[u8]) -> Result<ImageMime, String> {
    const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";
    if bytes.starts_with(PNG_MAGIC) {
        return Ok(ImageMime::Png);
    }
    if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Ok(ImageMime::Jpeg);
    }
    Err("仅支持有效的 PNG 或 JPEG 图片字节数据".into())
}

/// Proposed function tool call. The transport never executes tools.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

/// Caller-supplied outcome of a previously proposed tool call.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ToolResult {
    pub call_id: String,
    #[serde(default)]
    pub name: String,
    pub content: String,
    #[serde(default)]
    pub is_error: bool,
}

/// Function tool schema declaration passed to the model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ToolDefinition {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub parameters: Value,
}

/// Individual content block inside a `ChatMessage`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatPart {
    Text { text: String },
    Image(ChatImage),
    ToolCall(ToolCall),
    ToolResult(ToolResult),
}

/// A single turn in the conversation history.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub parts: Vec<ChatPart>,
}

impl ChatMessage {
    pub fn user_text(text: impl Into<String>) -> Self {
        Self {
            role: ChatRole::User,
            parts: vec![ChatPart::Text { text: text.into() }],
        }
    }

    pub fn assistant_text(text: impl Into<String>) -> Self {
        Self {
            role: ChatRole::Assistant,
            parts: vec![ChatPart::Text { text: text.into() }],
        }
    }

    pub fn tool_result(result: ToolResult) -> Self {
        Self {
            role: ChatRole::Tool,
            parts: vec![ChatPart::ToolResult(result)],
        }
    }
}

/// Request payload for `chat::stream`. Carries the explicit model ID.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ChatRequest {
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    pub messages: Vec<ChatMessage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolDefinition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    /// Generated locally after matching the selected level to the model.
    /// Never deserialize wire overrides from caller-provided JSON.
    #[serde(skip)]
    #[schemars(skip)]
    pub reasoning: Option<super::ReasoningParams>,
}

/// Normalized token accounting returned by providers when available.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ChatUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub cache_write_tokens: u64,
    /// Reasoning tokens already included in `output_tokens`, when reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_tokens: Option<u64>,
}

impl ChatUsage {
    pub fn total_tokens(self) -> u64 {
        self.input_tokens
            .saturating_add(self.output_tokens)
            .saturating_add(self.cache_read_tokens)
            .saturating_add(self.cache_write_tokens)
    }
}

/// Normalized completion reason for a finished chat response.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FinishReason {
    Stop,
    Length,
    ToolCalls,
    ContentFilter,
    PauseTurn,
}

/// Incremental events delivered during `chat::stream`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatEvent {
    TextDelta { text: String },
    RefusalDelta { text: String },
    ToolCall { call: ToolCall },
    Usage { usage: ChatUsage },
    Done { finish_reason: FinishReason },
}

/// Final assembled response returned when a stream finishes cleanly.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ChatReply {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    pub finish_reason: FinishReason,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<ChatUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default)]
    pub dropped_tool_calls: usize,
}

/// Only declarative metadata is accepted from a provider directory.
/// Expressions and endpoint options are never imported from the network.
#[derive(Clone, Default, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct TextHints {
    pub video: Option<bool>,
    pub pdf: Option<bool>,
    pub structured: Option<bool>,
    pub search: Option<bool>,
    pub mid_system: Option<bool>,
    pub levels: Option<Vec<String>>,
}

impl TextHints {
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

/// Operator-only model entry discovered via `chat::models`.
/// Capabilities remain `None` unless explicitly stated by the remote directory.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DiscoveredModel {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supports_tools: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supports_vision: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owned_by: Option<String>,
    #[serde(default, skip_serializing_if = "TextHints::is_empty")]
    pub hints: TextHints,
}

pub(crate) fn is_valid_tool_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

pub(crate) fn is_valid_call_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 256 && !id.chars().any(char::is_control)
}

pub(crate) fn validate_request(protocol: ChatProtocol, req: &ChatRequest) -> Result<(), String> {
    let model = req.model.trim();
    if model.is_empty() || model.len() > 256 || model.chars().any(char::is_control) {
        return Err("请指定有效的模型编号".into());
    }
    if req.messages.is_empty() {
        return Err("对话消息列表不能为空".into());
    }
    if let Some(max) = req.max_output_tokens
        && max == 0
    {
        return Err("输出 token 上限需大于 0".into());
    }
    if let Some(temp) = req.temperature {
        let upper = if protocol == ChatProtocol::AnthropicMessages {
            1.0
        } else {
            2.0
        };
        if !temp.is_finite() || temp < 0.0 || temp > upper {
            return Err(format!("采样温度需在 0 至 {upper} 之间"));
        }
    }
    if let Some(system) = &req.system
        && system.len() > MAX_TEXT_BYTES
    {
        return Err("系统指令超出大小限制".into());
    }

    let mut tool_names = HashSet::new();
    for tool in &req.tools {
        if !is_valid_tool_name(&tool.name) {
            return Err("工具名称仅支持 1 至 128 位字母、数字、下划线或横线".into());
        }
        if !tool_names.insert(tool.name.as_str()) {
            return Err("工具定义存在重复名称".into());
        }
        if !tool.parameters.is_object() {
            return Err("工具参数 schema 必须是 JSON 对象".into());
        }
    }

    let mut total_image_bytes = 0usize;
    for msg in &req.messages {
        if msg.parts.is_empty() {
            return Err("对话消息内容不能为空".into());
        }
        for part in &msg.parts {
            match (msg.role, part) {
                (ChatRole::User, ChatPart::Text { .. }) => {}
                (ChatRole::User, ChatPart::Image(img)) => {
                    img.validate()?;
                    total_image_bytes = total_image_bytes
                        .checked_add(img.bytes.len())
                        .ok_or("请求图片总大小溢出")?;
                    if total_image_bytes > MAX_TOTAL_IMAGE_BYTES {
                        return Err("请求图片总大小超过 20 MiB 限制".into());
                    }
                }
                (ChatRole::Assistant, ChatPart::Text { .. }) => {}
                (ChatRole::Assistant, ChatPart::ToolCall(call)) => {
                    if !is_valid_call_id(&call.id) || !is_valid_tool_name(&call.name) {
                        return Err("历史工具调用标识或名称无效".into());
                    }
                    if !call.arguments.is_object() {
                        return Err("历史工具调用参数必须是 JSON 对象".into());
                    }
                }
                (ChatRole::Tool, ChatPart::ToolResult(result)) => {
                    if !is_valid_call_id(&result.call_id) {
                        return Err("工具结果缺少有效的调用编号".into());
                    }
                    if !result.name.is_empty() && !is_valid_tool_name(&result.name) {
                        return Err("工具结果中的工具名称无效".into());
                    }
                }
                _ => return Err("消息角色与内容片段类型不匹配".into()),
            }
        }
    }
    if protocol == ChatProtocol::AnthropicMessages && req.messages[0].role != ChatRole::User {
        return Err("Anthropic Messages 的首条消息必须来自用户".into());
    }
    Ok(())
}

pub(crate) fn parse_tool_call(id: &str, name: &str, raw_args: &str) -> Option<ToolCall> {
    if !is_valid_call_id(id) || !is_valid_tool_name(name) || raw_args.len() > MAX_TOOL_ARGS_BYTES {
        return None;
    }
    let trimmed = raw_args.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed: Value = serde_json::from_str(trimmed).ok()?;
    if !parsed.is_object() {
        return None;
    }
    Some(ToolCall {
        id: id.to_owned(),
        name: name.to_owned(),
        arguments: parsed,
    })
}

pub(crate) fn parse_tool_call_value(id: &str, name: &str, args: &Value) -> Option<ToolCall> {
    if !is_valid_call_id(id) || !is_valid_tool_name(name) || !args.is_object() {
        return None;
    }
    let encoded_len = serde_json::to_vec(args).ok()?.len();
    if encoded_len > MAX_TOOL_ARGS_BYTES {
        return None;
    }
    Some(ToolCall {
        id: id.to_owned(),
        name: name.to_owned(),
        arguments: args.clone(),
    })
}

pub(crate) fn append_bounded(target: &mut String, chunk: &str, limit: usize) -> Result<(), String> {
    if target.len().saturating_add(chunk.len()) > limit {
        return Err("模型响应文本超出大小限制".into());
    }
    target.push_str(chunk);
    Ok(())
}

pub(crate) fn parse_openai_usage(value: &Value, responses: bool) -> Option<ChatUsage> {
    let obj = value.as_object()?;
    let input_key = if responses {
        "input_tokens"
    } else {
        "prompt_tokens"
    };
    let output_key = if responses {
        "output_tokens"
    } else {
        "completion_tokens"
    };
    let details_key = if responses {
        "input_tokens_details"
    } else {
        "prompt_tokens_details"
    };
    let output_details_key = if responses {
        "output_tokens_details"
    } else {
        "completion_tokens_details"
    };
    let input = obj.get(input_key)?.as_u64()?;
    let output = obj.get(output_key)?.as_u64()?;
    let details_val = obj.get(details_key);
    let details = match details_val {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_object()?),
    };
    let cached_val = if let Some(d) = details
        && let Some(v) = d.get("cached_tokens")
    {
        Some(v)
    } else if !responses {
        obj.get("prompt_cache_hit_tokens")
            .or_else(|| obj.get("cached_tokens"))
    } else {
        None
    };
    let cache_read = optional_u64(cached_val)?;
    let cache_write = optional_u64(details.and_then(|d| d.get("cache_write_tokens")))?;
    let total_cached = cache_read.checked_add(cache_write)?;
    if total_cached > input {
        return None;
    }
    // Reasoning tokens are a subset of output tokens; invalid optional fields yield None.
    let reasoning_tokens = parse_reasoning_tokens(obj, output_details_key, output);
    // OpenAI reports cached tokens inside prompt/input totals; subtract for plain input.
    Some(ChatUsage {
        input_tokens: input - total_cached,
        output_tokens: output,
        cache_read_tokens: cache_read,
        cache_write_tokens: cache_write,
        reasoning_tokens,
    })
}

fn parse_reasoning_tokens(
    obj: &serde_json::Map<String, Value>,
    details_key: &str,
    output_tokens: u64,
) -> Option<u64> {
    let candidate = match obj.get(details_key) {
        Some(Value::Object(details)) => details
            .get("reasoning_tokens")
            .filter(|v| !v.is_null())
            .or_else(|| obj.get("reasoning_tokens")),
        None | Some(Value::Null) => obj.get("reasoning_tokens"),
        Some(_) => return None,
    };
    candidate
        .and_then(Value::as_u64)
        .filter(|&n| n <= output_tokens)
}

pub(crate) fn parse_anthropic_usage(value: &Value) -> Option<ChatUsage> {
    let obj = value.as_object()?;
    let input = obj.get("input_tokens")?.as_u64()?;
    let output = obj.get("output_tokens")?.as_u64()?;
    let cache_read = optional_u64(obj.get("cache_read_input_tokens"))?;
    let cache_write = optional_u64(obj.get("cache_creation_input_tokens"))?;
    Some(ChatUsage {
        input_tokens: input,
        output_tokens: output,
        cache_read_tokens: cache_read,
        cache_write_tokens: cache_write,
        reasoning_tokens: None,
    })
}

fn optional_u64(val: Option<&Value>) -> Option<u64> {
    match val {
        None | Some(Value::Null) => Some(0),
        Some(v) => v.as_u64(),
    }
}

pub(crate) fn clean_model_id(raw: &str, secret: Option<&str>) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 256 || trimmed.chars().any(char::is_control) {
        return None;
    }
    if let Some(s) = secret.map(str::trim).filter(|s| s.len() >= 4)
        && trimmed.contains(s)
    {
        return None;
    }
    Some(trimmed.to_owned())
}

#[cfg(test)]
mod usage_tests;
