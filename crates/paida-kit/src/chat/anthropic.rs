//! Anthropic Messages protocol encoder and SSE/nonstream JSON decoder.
use super::StreamDecoder;
use super::types::{
    ChatEvent, ChatPart, ChatReply, ChatRequest, ChatRole, ChatUsage, DEFAULT_ANTHROPIC_MAX_TOKENS,
    FinishReason, MAX_TEXT_BYTES, MAX_TOOL_ARGS_BYTES, MAX_TOOL_CALLS, append_bounded,
    clean_model_id, parse_anthropic_usage, parse_tool_call, parse_tool_call_value,
};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

pub(super) fn build_body(req: &ChatRequest) -> Result<Value, String> {
    let mut messages: Vec<Value> = Vec::new();
    let mut push_turn = |role: &'static str, mut blocks: Vec<Value>| {
        if let Some(last) = messages.last_mut()
            && last.get("role").and_then(Value::as_str) == Some(role)
            && let Some(existing) = last.get_mut("content").and_then(Value::as_array_mut)
        {
            existing.append(&mut blocks);
            return;
        }
        messages.push(json!({ "role": role, "content": blocks }));
    };

    for msg in &req.messages {
        match msg.role {
            ChatRole::User => {
                let mut blocks = Vec::with_capacity(msg.parts.len());
                for part in &msg.parts {
                    match part {
                        ChatPart::Text { text } => {
                            blocks.push(json!({ "type": "text", "text": text }));
                        }
                        ChatPart::Image(img) => {
                            blocks.push(json!({
                                "type": "image",
                                "source": {
                                    "type": "base64",
                                    "media_type": img.mime.as_str(),
                                    "data": img.base64_data()
                                }
                            }));
                        }
                        _ => return Err("用户消息包含不支持的内容片段".into()),
                    }
                }
                push_turn("user", blocks);
            }
            ChatRole::Tool => {
                let mut blocks = Vec::with_capacity(msg.parts.len());
                for part in &msg.parts {
                    let ChatPart::ToolResult(result) = part else {
                        return Err("工具消息包含不支持的内容片段".into());
                    };
                    let mut block = Map::new();
                    block.insert("type".into(), json!("tool_result"));
                    block.insert("tool_use_id".into(), json!(result.call_id));
                    block.insert("content".into(), json!(result.content));
                    if result.is_error {
                        block.insert("is_error".into(), json!(true));
                    }
                    blocks.push(Value::Object(block));
                }
                // Anthropic carries tool results on the `user` role and requires strict alternation.
                push_turn("user", blocks);
            }
            ChatRole::Assistant => {
                let mut blocks = Vec::with_capacity(msg.parts.len());
                for part in &msg.parts {
                    match part {
                        ChatPart::Text { text } => {
                            blocks.push(json!({ "type": "text", "text": text }));
                        }
                        ChatPart::ToolCall(call) => {
                            blocks.push(json!({
                                "type": "tool_use",
                                "id": call.id,
                                "name": call.name,
                                "input": call.arguments
                            }));
                        }
                        _ => return Err("助手消息包含不支持的内容片段".into()),
                    }
                }
                push_turn("assistant", blocks);
            }
        }
    }

    let mut body = Map::new();
    body.insert("model".into(), json!(req.model.trim()));
    body.insert("stream".into(), json!(true));
    body.insert(
        "max_tokens".into(),
        json!(
            req.max_output_tokens
                .unwrap_or(DEFAULT_ANTHROPIC_MAX_TOKENS)
        ),
    );
    if let Some(system) = req.system.as_deref().filter(|s| !s.is_empty()) {
        body.insert("system".into(), json!(system));
    }
    body.insert("messages".into(), Value::Array(messages));
    if !req.tools.is_empty() {
        let tools: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "input_schema": t.parameters
                })
            })
            .collect();
        body.insert("tools".into(), Value::Array(tools));
    }
    if let Some(temp) = req.temperature {
        body.insert("temperature".into(), json!(temp));
    }
    Ok(Value::Object(body))
}

#[derive(Default)]
struct PendingToolUse {
    id: String,
    name: String,
    partial_json: String,
    initial_input: Option<Value>,
    stopped: bool,
    invalid: bool,
}

pub(super) struct AnthropicDecoder {
    secret: Option<String>,
    text: String,
    tool_blocks: BTreeMap<u64, PendingToolUse>,
    usage_fields: Map<String, Value>,
    saw_input_usage: bool,
    saw_output_usage: bool,
    final_usage: Option<ChatUsage>,
    finish_reason: Option<FinishReason>,
    model: Option<String>,
    saw_stop: bool,
}

impl AnthropicDecoder {
    pub fn new(secret: Option<&str>) -> Self {
        Self {
            secret: secret.map(str::to_owned),
            text: String::new(),
            tool_blocks: BTreeMap::new(),
            usage_fields: Map::new(),
            saw_input_usage: false,
            saw_output_usage: false,
            final_usage: None,
            finish_reason: None,
            model: None,
            saw_stop: false,
        }
    }

    fn map_stop_reason(raw: &str) -> FinishReason {
        match raw {
            "end_turn" | "stop_sequence" => FinishReason::Stop,
            "max_tokens" => FinishReason::Length,
            "tool_use" => FinishReason::ToolCalls,
            "refusal" => FinishReason::ContentFilter,
            "pause_turn" => FinishReason::PauseTurn,
            _ => FinishReason::Stop,
        }
    }

    fn sanitize_error(&self, value: &Value) -> String {
        let raw = value.get("error").unwrap_or(value).to_string();
        let (_, clean) = crate::errors::redact_error_body(raw.as_bytes(), self.secret.as_deref());
        if clean.trim().is_empty() {
            "Anthropic 服务返回错误".into()
        } else {
            format!("Anthropic 服务返回错误（{clean}）")
        }
    }

    fn merge_usage(&mut self, obj: &Map<String, Value>, is_start: bool) {
        if is_start {
            self.usage_fields = obj.clone();
            self.saw_input_usage = obj.get("input_tokens").and_then(Value::as_u64).is_some();
        } else {
            for key in [
                "input_tokens",
                "output_tokens",
                "cache_read_input_tokens",
                "cache_creation_input_tokens",
            ] {
                if let Some(v) = obj.get(key)
                    && !v.is_null()
                {
                    self.usage_fields.insert(key.into(), v.clone());
                }
            }
            if obj.get("input_tokens").and_then(Value::as_u64).is_some() {
                self.saw_input_usage = true;
            }
            if obj.get("output_tokens").and_then(Value::as_u64).is_some() {
                self.saw_output_usage = true;
            }
        }
        if self.saw_input_usage && self.saw_output_usage {
            let val = Value::Object(self.usage_fields.clone());
            self.final_usage = parse_anthropic_usage(&val);
        }
    }
}

impl StreamDecoder for AnthropicDecoder {
    fn on_sse(
        &mut self,
        event: &str,
        data: &str,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> Result<bool, String> {
        let value: Value = serde_json::from_str(data)
            .map_err(|_| "无法解析 Anthropic SSE 事件 JSON".to_owned())?;
        let ev_type = value
            .get("type")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(event);
        match ev_type {
            "ping" => {}
            "error" => return Err(self.sanitize_error(&value)),
            "message_start" => {
                if let Some(msg) = value.get("message") {
                    if self.model.is_none()
                        && let Some(m) = msg
                            .get("model")
                            .and_then(Value::as_str)
                            .and_then(|s| clean_model_id(s, self.secret.as_deref()))
                    {
                        self.model = Some(m);
                    }
                    if let Some(u) = msg.get("usage").and_then(Value::as_object) {
                        self.merge_usage(u, true);
                    }
                }
            }
            "content_block_start" => {
                let idx = value.get("index").and_then(Value::as_u64).unwrap_or(0);
                if let Some(block) = value.get("content_block").and_then(Value::as_object) {
                    match block.get("type").and_then(Value::as_str) {
                        Some("text") => {
                            if let Some(t) = block
                                .get("text")
                                .and_then(Value::as_str)
                                .filter(|s| !s.is_empty())
                            {
                                append_bounded(&mut self.text, t, MAX_TEXT_BYTES)?;
                                emit(ChatEvent::TextDelta { text: t.to_owned() });
                            }
                        }
                        Some("tool_use") => {
                            if self.tool_blocks.len() >= MAX_TOOL_CALLS * 2 {
                                return Ok(false);
                            }
                            let slot = PendingToolUse {
                                id: block
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_owned(),
                                name: block
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_owned(),
                                partial_json: String::new(),
                                initial_input: block
                                    .get("input")
                                    .filter(|v| v.is_object())
                                    .cloned(),
                                stopped: false,
                                invalid: false,
                            };
                            self.tool_blocks.insert(idx, slot);
                        }
                        _ => {}
                    }
                }
            }
            "content_block_delta" => {
                let idx = value.get("index").and_then(Value::as_u64).unwrap_or(0);
                if let Some(delta) = value.get("delta").and_then(Value::as_object) {
                    match delta.get("type").and_then(Value::as_str) {
                        Some("text_delta") => {
                            if let Some(t) = delta
                                .get("text")
                                .and_then(Value::as_str)
                                .filter(|s| !s.is_empty())
                            {
                                append_bounded(&mut self.text, t, MAX_TEXT_BYTES)?;
                                emit(ChatEvent::TextDelta { text: t.to_owned() });
                            }
                        }
                        Some("input_json_delta") => {
                            if let Some(partial) = delta.get("partial_json").and_then(Value::as_str)
                                && let Some(slot) = self.tool_blocks.get_mut(&idx)
                            {
                                if slot.partial_json.len().saturating_add(partial.len())
                                    > MAX_TOOL_ARGS_BYTES
                                {
                                    slot.invalid = true;
                                } else {
                                    slot.partial_json.push_str(partial);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            "content_block_stop" => {
                let idx = value.get("index").and_then(Value::as_u64).unwrap_or(0);
                if let Some(slot) = self.tool_blocks.get_mut(&idx) {
                    slot.stopped = true;
                }
            }
            "message_delta" => {
                if let Some(u) = value.get("usage").and_then(Value::as_object) {
                    self.merge_usage(u, false);
                }
                if let Some(reason) = value
                    .pointer("/delta/stop_reason")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    self.finish_reason = Some(Self::map_stop_reason(reason));
                }
            }
            "message_stop" => {
                self.saw_stop = true;
                return Ok(true);
            }
            _ => {}
        }
        Ok(false)
    }

    fn on_json(&mut self, value: &Value, emit: &mut dyn FnMut(ChatEvent)) -> Result<(), String> {
        if value.get("type").and_then(Value::as_str) == Some("error")
            || value.get("error").is_some_and(|v| !v.is_null())
        {
            return Err(self.sanitize_error(value));
        }
        if let Some(m) = value
            .get("model")
            .and_then(Value::as_str)
            .and_then(|s| clean_model_id(s, self.secret.as_deref()))
        {
            self.model = Some(m);
        }
        let reason = value
            .get("stop_reason")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or("Anthropic 响应缺少 stop_reason")?;
        self.finish_reason = Some(Self::map_stop_reason(reason));
        let content = value
            .get("content")
            .and_then(Value::as_array)
            .ok_or("Anthropic 响应缺少 content 数组")?;
        for (i, block) in content.iter().enumerate() {
            match block.get("type").and_then(Value::as_str) {
                Some("text") => {
                    if let Some(t) = block
                        .get("text")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        append_bounded(&mut self.text, t, MAX_TEXT_BYTES)?;
                        emit(ChatEvent::TextDelta { text: t.to_owned() });
                    }
                }
                Some("tool_use") => {
                    let id = block.get("id").and_then(Value::as_str).unwrap_or("");
                    let name = block.get("name").and_then(Value::as_str).unwrap_or("");
                    let initial_input = block.get("input").filter(|v| v.is_object()).cloned();
                    self.tool_blocks.insert(
                        i as u64,
                        PendingToolUse {
                            id: id.to_owned(),
                            name: name.to_owned(),
                            partial_json: String::new(),
                            initial_input,
                            stopped: true,
                            invalid: block.get("input").is_some_and(|v| !v.is_object()),
                        },
                    );
                }
                _ => {}
            }
        }
        self.final_usage = value.get("usage").and_then(parse_anthropic_usage);
        self.saw_stop = true;
        Ok(())
    }

    fn finish(&mut self, emit: &mut dyn FnMut(ChatEvent)) -> Result<ChatReply, String> {
        let Some(finish_reason) = self.finish_reason.filter(|_| self.saw_stop) else {
            return Err("流提前结束，响应不完整".into());
        };
        let mut tool_calls = Vec::new();
        let mut dropped_tool_calls = 0usize;
        let blocks = std::mem::take(&mut self.tool_blocks);
        for (_, slot) in blocks {
            if !slot.stopped || slot.invalid || tool_calls.len() >= MAX_TOOL_CALLS {
                dropped_tool_calls += 1;
                continue;
            }
            let parsed = if !slot.partial_json.trim().is_empty() {
                parse_tool_call(&slot.id, &slot.name, &slot.partial_json)
            } else if let Some(input) = &slot.initial_input {
                let is_empty_obj = input.as_object().is_some_and(Map::is_empty);
                if finish_reason == FinishReason::Length && is_empty_obj {
                    None
                } else {
                    parse_tool_call_value(&slot.id, &slot.name, input)
                }
            } else {
                None
            };
            if let Some(call) = parsed {
                emit(ChatEvent::ToolCall { call: call.clone() });
                tool_calls.push(call);
            } else {
                dropped_tool_calls += 1;
            }
        }
        if let Some(usage) = self.final_usage {
            emit(ChatEvent::Usage { usage });
        }
        emit(ChatEvent::Done { finish_reason });
        Ok(ChatReply {
            text: std::mem::take(&mut self.text),
            refusal: None,
            tool_calls,
            finish_reason,
            usage: self.final_usage,
            model: self.model.take(),
            dropped_tool_calls,
        })
    }
}
