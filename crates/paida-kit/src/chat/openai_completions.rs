//! OpenAI Chat Completions protocol encoder and SSE/JSON decoder.
use super::StreamDecoder;
use super::types::{
    ChatEvent, ChatPart, ChatReply, ChatRequest, ChatRole, ChatUsage, FinishReason,
    MAX_REFUSAL_BYTES, MAX_TEXT_BYTES, MAX_TOOL_ARGS_BYTES, MAX_TOOL_CALLS, append_bounded,
    clean_model_id, parse_openai_usage, parse_tool_call,
};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

pub(super) fn build_body(req: &ChatRequest) -> Result<Value, String> {
    let mut messages = Vec::new();
    if let Some(system) = req.system.as_deref().filter(|s| !s.is_empty()) {
        messages.push(json!({ "role": "system", "content": system }));
    }
    for msg in &req.messages {
        match msg.role {
            ChatRole::User => {
                if msg.parts.len() == 1
                    && let ChatPart::Text { text } = &msg.parts[0]
                {
                    messages.push(json!({ "role": "user", "content": text }));
                } else {
                    let mut content = Vec::with_capacity(msg.parts.len());
                    for part in &msg.parts {
                        match part {
                            ChatPart::Text { text } => {
                                content.push(json!({ "type": "text", "text": text }));
                            }
                            ChatPart::Image(img) => {
                                content.push(json!({
                                    "type": "image_url",
                                    "image_url": { "url": img.data_url() }
                                }));
                            }
                            _ => return Err("用户消息包含不支持的内容片段".into()),
                        }
                    }
                    messages.push(json!({ "role": "user", "content": content }));
                }
            }
            ChatRole::Assistant => {
                let mut text = String::new();
                let mut tool_calls = Vec::new();
                for part in &msg.parts {
                    match part {
                        ChatPart::Text { text: chunk } => text.push_str(chunk),
                        ChatPart::ToolCall(call) => {
                            let args = serde_json::to_string(&call.arguments)
                                .map_err(|_| "历史工具调用参数无法序列化")?;
                            tool_calls.push(json!({
                                "id": call.id,
                                "type": "function",
                                "function": {
                                    "name": call.name,
                                    "arguments": args
                                }
                            }));
                        }
                        _ => return Err("助手消息包含不支持的内容片段".into()),
                    }
                }
                let mut obj = Map::new();
                obj.insert("role".into(), json!("assistant"));
                if text.is_empty() && !tool_calls.is_empty() {
                    obj.insert("content".into(), Value::Null);
                } else {
                    obj.insert("content".into(), json!(text));
                }
                if !tool_calls.is_empty() {
                    obj.insert("tool_calls".into(), Value::Array(tool_calls));
                }
                messages.push(Value::Object(obj));
            }
            ChatRole::Tool => {
                for part in &msg.parts {
                    let ChatPart::ToolResult(result) = part else {
                        return Err("工具消息包含不支持的内容片段".into());
                    };
                    let content = if result.content.is_empty() && result.is_error {
                        "error"
                    } else {
                        result.content.as_str()
                    };
                    messages.push(json!({
                        "role": "tool",
                        "tool_call_id": result.call_id,
                        "content": content
                    }));
                }
            }
        }
    }

    let mut body = Map::new();
    body.insert("model".into(), json!(req.model.trim()));
    body.insert("stream".into(), json!(true));
    body.insert("stream_options".into(), json!({ "include_usage": true }));
    body.insert("messages".into(), Value::Array(messages));
    if !req.tools.is_empty() {
        let tools: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters
                    }
                })
            })
            .collect();
        body.insert("tools".into(), Value::Array(tools));
    }
    if let Some(max) = req.max_output_tokens {
        body.insert("max_tokens".into(), json!(max));
    }
    if let Some(temp) = req.temperature {
        body.insert("temperature".into(), json!(temp));
    }
    Ok(Value::Object(body))
}

#[derive(Default)]
struct PendingTool {
    id: String,
    name: String,
    args: String,
    invalid: bool,
}

pub(super) struct CompletionsDecoder {
    secret: Option<String>,
    text: String,
    refusal: String,
    pending_tools: BTreeMap<u64, PendingTool>,
    finish_reason: Option<FinishReason>,
    usage: Option<ChatUsage>,
    model: Option<String>,
}

impl CompletionsDecoder {
    pub fn new(secret: Option<&str>) -> Self {
        Self {
            secret: secret.map(str::to_owned),
            text: String::new(),
            refusal: String::new(),
            pending_tools: BTreeMap::new(),
            finish_reason: None,
            usage: None,
            model: None,
        }
    }

    fn map_finish_reason(raw: &str) -> Result<FinishReason, String> {
        Ok(match raw {
            "stop" => FinishReason::Stop,
            "length" | "max_tokens" => FinishReason::Length,
            "tool_calls" | "function_call" => FinishReason::ToolCalls,
            "content_filter" => FinishReason::ContentFilter,
            "pause_turn" => FinishReason::PauseTurn,
            "error" | "failed" => return Err("模型生成失败".into()),
            _ => FinishReason::Stop,
        })
    }

    fn check_error(&self, value: &Value) -> Result<(), String> {
        if let Some(err) = value.get("error").filter(|v| !v.is_null()) {
            let raw = err.to_string();
            let (_, clean) =
                crate::errors::redact_error_body(raw.as_bytes(), self.secret.as_deref());
            return Err(if clean.trim().is_empty() {
                "上游服务返回流式错误".into()
            } else {
                format!("上游服务返回错误（{clean}）")
            });
        }
        Ok(())
    }

    fn apply_usage(&mut self, value: &Value, choice: Option<&Value>, choices_empty: bool) {
        if self.finish_reason.is_none() && !choices_empty {
            return;
        }
        let raw = value
            .get("usage")
            .filter(|v| !v.is_null())
            .or_else(|| choice.and_then(|c| c.get("usage")).filter(|v| !v.is_null()));
        if let Some(u) = raw.and_then(|v| parse_openai_usage(v, false)) {
            self.usage = Some(u);
        }
    }
}

impl StreamDecoder for CompletionsDecoder {
    fn on_sse(
        &mut self,
        _event: &str,
        data: &str,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> Result<bool, String> {
        if data.trim() == "[DONE]" {
            return Ok(true);
        }
        let value: Value =
            serde_json::from_str(data).map_err(|_| "无法解析 OpenAI SSE 事件 JSON".to_owned())?;
        self.check_error(&value)?;
        if self.model.is_none()
            && let Some(m) = value
                .get("model")
                .and_then(Value::as_str)
                .and_then(|s| clean_model_id(s, self.secret.as_deref()))
        {
            self.model = Some(m);
        }
        let choices = value.get("choices").and_then(Value::as_array);
        let choices_empty = choices.is_some_and(Vec::is_empty);
        let choice = choices.and_then(|arr| {
            arr.iter()
                .find(|c| c.get("index").and_then(Value::as_u64) == Some(0))
                .or_else(|| {
                    arr.iter()
                        .find(|c| c.get("index").is_none())
                        .or_else(|| (arr.len() == 1).then(|| &arr[0]))
                })
        });
        if let Some(c) = choice {
            if let Some(delta) = c.get("delta").and_then(Value::as_object) {
                if let Some(chunk) = delta
                    .get("content")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    append_bounded(&mut self.text, chunk, MAX_TEXT_BYTES)?;
                    emit(ChatEvent::TextDelta {
                        text: chunk.to_owned(),
                    });
                }
                if let Some(chunk) = delta
                    .get("refusal")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    append_bounded(&mut self.refusal, chunk, MAX_REFUSAL_BYTES)?;
                    emit(ChatEvent::RefusalDelta {
                        text: chunk.to_owned(),
                    });
                }
                if let Some(tool_deltas) = delta.get("tool_calls").and_then(Value::as_array) {
                    for tc in tool_deltas {
                        let idx = tc.get("index").and_then(Value::as_u64).unwrap_or(0);
                        let over_limit = !self.pending_tools.contains_key(&idx)
                            && self.pending_tools.len() >= MAX_TOOL_CALLS;
                        let slot = self.pending_tools.entry(idx).or_default();
                        if over_limit {
                            slot.invalid = true;
                            continue;
                        }
                        if let Some(kind) = tc.get("type").and_then(Value::as_str)
                            && kind != "function"
                        {
                            slot.invalid = true;
                        }
                        if let Some(id) = tc.get("id").and_then(Value::as_str)
                            && !id.is_empty()
                        {
                            if !slot.id.is_empty() && slot.id != id {
                                slot.invalid = true;
                            } else if slot.id.is_empty() {
                                slot.id.push_str(id);
                            }
                        }
                        if let Some(func) = tc.get("function").and_then(Value::as_object) {
                            if let Some(name) = func.get("name").and_then(Value::as_str) {
                                if slot.name.len().saturating_add(name.len()) > 128 {
                                    slot.invalid = true;
                                } else {
                                    slot.name.push_str(name);
                                }
                            }
                            if let Some(args) = func.get("arguments").and_then(Value::as_str) {
                                if slot.args.len().saturating_add(args.len()) > MAX_TOOL_ARGS_BYTES
                                {
                                    slot.invalid = true;
                                } else {
                                    slot.args.push_str(args);
                                }
                            }
                        }
                    }
                }
            }
            if let Some(raw_reason) = c
                .get("finish_reason")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                self.finish_reason = Some(Self::map_finish_reason(raw_reason)?);
                // Discard any running intermediate usage captured before termination.
                self.usage = None;
            }
        }
        self.apply_usage(&value, choice, choices_empty);
        Ok(false)
    }

    fn on_json(&mut self, value: &Value, emit: &mut dyn FnMut(ChatEvent)) -> Result<(), String> {
        self.check_error(value)?;
        if let Some(m) = value
            .get("model")
            .and_then(Value::as_str)
            .and_then(|s| clean_model_id(s, self.secret.as_deref()))
        {
            self.model = Some(m);
        }
        let choice = value
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .ok_or("OpenAI 响应缺少 choices 字段")?;
        if let Some(msg) = choice.get("message").and_then(Value::as_object) {
            if let Some(text) = msg
                .get("content")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                append_bounded(&mut self.text, text, MAX_TEXT_BYTES)?;
                emit(ChatEvent::TextDelta {
                    text: text.to_owned(),
                });
            }
            if let Some(refusal) = msg
                .get("refusal")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                append_bounded(&mut self.refusal, refusal, MAX_REFUSAL_BYTES)?;
                emit(ChatEvent::RefusalDelta {
                    text: refusal.to_owned(),
                });
            }
            if let Some(calls) = msg.get("tool_calls").and_then(Value::as_array) {
                for (i, tc) in calls.iter().enumerate() {
                    let slot = self.pending_tools.entry(i as u64).or_default();
                    if tc
                        .get("type")
                        .and_then(Value::as_str)
                        .is_some_and(|t| t != "function")
                    {
                        slot.invalid = true;
                    }
                    if let Some(id) = tc.get("id").and_then(Value::as_str) {
                        slot.id = id.to_owned();
                    }
                    if let Some(func) = tc.get("function").and_then(Value::as_object) {
                        if let Some(name) = func.get("name").and_then(Value::as_str) {
                            slot.name = name.to_owned();
                        }
                        if let Some(args) = func.get("arguments").and_then(Value::as_str) {
                            if args.len() > MAX_TOOL_ARGS_BYTES {
                                slot.invalid = true;
                            } else {
                                slot.args = args.to_owned();
                            }
                        }
                    }
                }
            }
        }
        let raw_reason = choice
            .get("finish_reason")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or("OpenAI 响应缺少 finish_reason")?;
        self.finish_reason = Some(Self::map_finish_reason(raw_reason)?);
        self.apply_usage(value, Some(choice), false);
        Ok(())
    }

    fn finish(&mut self, emit: &mut dyn FnMut(ChatEvent)) -> Result<ChatReply, String> {
        let Some(finish_reason) = self.finish_reason else {
            return Err("流提前结束，响应不完整".into());
        };
        let mut tool_calls = Vec::new();
        let mut dropped_tool_calls = 0usize;
        let pending = std::mem::take(&mut self.pending_tools);
        for (_, slot) in pending {
            if slot.invalid
                || finish_reason == FinishReason::Length
                || tool_calls.len() >= MAX_TOOL_CALLS
            {
                dropped_tool_calls += 1;
                continue;
            }
            if let Some(call) = parse_tool_call(&slot.id, &slot.name, &slot.args) {
                emit(ChatEvent::ToolCall { call: call.clone() });
                tool_calls.push(call);
            } else {
                dropped_tool_calls += 1;
            }
        }
        if let Some(usage) = self.usage {
            emit(ChatEvent::Usage { usage });
        }
        emit(ChatEvent::Done { finish_reason });
        Ok(ChatReply {
            text: std::mem::take(&mut self.text),
            refusal: (!self.refusal.is_empty()).then(|| std::mem::take(&mut self.refusal)),
            tool_calls,
            finish_reason,
            usage: self.usage,
            model: self.model.take(),
            dropped_tool_calls,
        })
    }
}
