//! OpenAI Responses protocol encoder and SSE/final-object decoder.
use super::StreamDecoder;
use super::types::{
    ChatEvent, ChatPart, ChatReply, ChatRequest, ChatRole, ChatUsage, FinishReason,
    MAX_REFUSAL_BYTES, MAX_TEXT_BYTES, MAX_TOOL_ARGS_BYTES, MAX_TOOL_CALLS, append_bounded,
    clean_model_id, parse_openai_usage, parse_tool_call,
};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(super) fn build_body(req: &ChatRequest) -> Result<Value, String> {
    let mut input = Vec::new();
    for msg in &req.messages {
        match msg.role {
            ChatRole::User => {
                let mut content = Vec::with_capacity(msg.parts.len());
                for part in &msg.parts {
                    match part {
                        ChatPart::Text { text } => {
                            content.push(json!({ "type": "input_text", "text": text }));
                        }
                        ChatPart::Image(img) => {
                            content.push(json!({
                                "type": "input_image",
                                "image_url": img.data_url()
                            }));
                        }
                        _ => return Err("用户消息包含不支持的内容片段".into()),
                    }
                }
                input.push(json!({ "role": "user", "content": content }));
            }
            ChatRole::Assistant => {
                let mut text_parts = Vec::new();
                for part in &msg.parts {
                    match part {
                        ChatPart::Text { text } => {
                            text_parts.push(json!({ "type": "output_text", "text": text }));
                        }
                        ChatPart::ToolCall(call) => {
                            if !text_parts.is_empty() {
                                input.push(json!({
                                    "type": "message",
                                    "role": "assistant",
                                    "content": std::mem::take(&mut text_parts)
                                }));
                            }
                            let args = serde_json::to_string(&call.arguments)
                                .map_err(|_| "历史工具调用参数无法序列化")?;
                            input.push(json!({
                                "type": "function_call",
                                "call_id": call.id,
                                "name": call.name,
                                "arguments": args
                            }));
                        }
                        _ => return Err("助手消息包含不支持的内容片段".into()),
                    }
                }
                if !text_parts.is_empty() {
                    input.push(json!({
                        "type": "message",
                        "role": "assistant",
                        "content": text_parts
                    }));
                }
            }
            ChatRole::Tool => {
                for part in &msg.parts {
                    let ChatPart::ToolResult(result) = part else {
                        return Err("工具消息包含不支持的内容片段".into());
                    };
                    let output = if result.content.is_empty() && result.is_error {
                        "error"
                    } else {
                        result.content.as_str()
                    };
                    input.push(json!({
                        "type": "function_call_output",
                        "call_id": result.call_id,
                        "output": output
                    }));
                }
            }
        }
    }

    let mut body = Map::new();
    body.insert("model".into(), json!(req.model.trim()));
    body.insert("stream".into(), json!(true));
    if let Some(system) = req.system.as_deref().filter(|s| !s.is_empty()) {
        body.insert("instructions".into(), json!(system));
    }
    body.insert("input".into(), Value::Array(input));
    if !req.tools.is_empty() {
        let tools: Vec<Value> = req
            .tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters
                })
            })
            .collect();
        body.insert("tools".into(), Value::Array(tools));
    }
    if let Some(max) = req.max_output_tokens {
        body.insert("max_output_tokens".into(), json!(max));
    }
    if let Some(temp) = req.temperature {
        body.insert("temperature".into(), json!(temp));
    }
    Ok(Value::Object(body))
}

#[derive(Default)]
struct PendingCall {
    call_id: String,
    name: String,
    args: String,
    completed: bool,
    invalid: bool,
}

pub(super) struct ResponsesDecoder {
    secret: Option<String>,
    text: String,
    refusal: String,
    text_streamed: HashSet<u64>,
    refusal_streamed: HashSet<u64>,
    text_streamed_ids: HashSet<String>,
    refusal_streamed_ids: HashSet<String>,
    tool_slots: BTreeMap<u64, PendingCall>,
    item_to_index: HashMap<String, u64>,
    seen_call_ids: HashSet<String>,
    finish_reason: Option<FinishReason>,
    usage: Option<ChatUsage>,
    model: Option<String>,
    terminal: bool,
}

impl ResponsesDecoder {
    pub fn new(secret: Option<&str>) -> Self {
        Self {
            secret: secret.map(str::to_owned),
            text: String::new(),
            refusal: String::new(),
            text_streamed: HashSet::new(),
            refusal_streamed: HashSet::new(),
            text_streamed_ids: HashSet::new(),
            refusal_streamed_ids: HashSet::new(),
            tool_slots: BTreeMap::new(),
            item_to_index: HashMap::new(),
            seen_call_ids: HashSet::new(),
            finish_reason: None,
            usage: None,
            model: None,
            terminal: false,
        }
    }

    fn resolve_index(&self, value: &Value) -> Option<u64> {
        if let Some(idx) = value.get("output_index").and_then(Value::as_u64) {
            return Some(idx);
        }
        value
            .get("item_id")
            .and_then(Value::as_str)
            .and_then(|id| self.item_to_index.get(id).copied())
    }

    fn sanitize_error(&self, value: &Value) -> String {
        let raw = value
            .get("error")
            .or_else(|| value.pointer("/response/error"))
            .unwrap_or(value)
            .to_string();
        let (_, clean) = crate::errors::redact_error_body(raw.as_bytes(), self.secret.as_deref());
        if clean.trim().is_empty() {
            "上游服务返回错误".into()
        } else {
            format!("上游服务返回错误（{clean}）")
        }
    }

    fn capture_model(&mut self, obj: &Value) {
        if self.model.is_none()
            && let Some(m) = obj
                .get("model")
                .and_then(Value::as_str)
                .and_then(|s| clean_model_id(s, self.secret.as_deref()))
        {
            self.model = Some(m);
        }
    }

    fn apply_message_item(
        &mut self,
        idx: u64,
        item: &Value,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> Result<(), String> {
        let Some(content) = item.get("content").and_then(Value::as_array) else {
            return Ok(());
        };
        let item_id = item
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        let text_done = self.text_streamed.contains(&idx)
            || item_id.is_some_and(|id| self.text_streamed_ids.contains(id));
        if !text_done {
            let mut emitted_any = false;
            for part in content {
                if part.get("type").and_then(Value::as_str) == Some("output_text")
                    && let Some(t) = part
                        .get("text")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                {
                    append_bounded(&mut self.text, t, MAX_TEXT_BYTES)?;
                    emit(ChatEvent::TextDelta { text: t.to_owned() });
                    emitted_any = true;
                }
            }
            if emitted_any {
                self.text_streamed.insert(idx);
                if let Some(id) = item_id {
                    self.text_streamed_ids.insert(id.to_owned());
                }
            }
        }
        let refusal_done = self.refusal_streamed.contains(&idx)
            || item_id.is_some_and(|id| self.refusal_streamed_ids.contains(id));
        if !refusal_done {
            let mut emitted_any = false;
            for part in content {
                if part.get("type").and_then(Value::as_str) == Some("refusal")
                    && let Some(r) = part
                        .get("refusal")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                {
                    append_bounded(&mut self.refusal, r, MAX_REFUSAL_BYTES)?;
                    emit(ChatEvent::RefusalDelta { text: r.to_owned() });
                    emitted_any = true;
                }
            }
            if emitted_any {
                self.refusal_streamed.insert(idx);
                if let Some(id) = item_id {
                    self.refusal_streamed_ids.insert(id.to_owned());
                }
            }
        }
        Ok(())
    }

    fn register_function_call(&mut self, idx: u64, item: &Value, finalize: bool) {
        if let Some(item_id) = item.get("id").and_then(Value::as_str)
            && !item_id.is_empty()
        {
            self.item_to_index.insert(item_id.to_owned(), idx);
        }
        let call_id = item.get("call_id").and_then(Value::as_str).unwrap_or("");
        if !self.tool_slots.contains_key(&idx)
            && !call_id.is_empty()
            && self.seen_call_ids.contains(call_id)
        {
            return;
        }
        if !self.tool_slots.contains_key(&idx) && self.tool_slots.len() >= MAX_TOOL_CALLS * 2 {
            return;
        }
        let slot = self.tool_slots.entry(idx).or_default();
        if !call_id.is_empty() {
            slot.call_id = call_id.to_owned();
            self.seen_call_ids.insert(call_id.to_owned());
        }
        if let Some(name) = item.get("name").and_then(Value::as_str)
            && !name.is_empty()
        {
            slot.name = name.to_owned();
        }
        if let Some(args) = item.get("arguments").and_then(Value::as_str) {
            if args.len() > MAX_TOOL_ARGS_BYTES {
                slot.invalid = true;
            } else if finalize || !args.is_empty() {
                slot.args = args.to_owned();
            }
        }
        if finalize {
            let status = item.get("status").and_then(Value::as_str);
            if matches!(status, Some("incomplete" | "in_progress" | "failed")) {
                slot.invalid = true;
                slot.completed = false;
            } else {
                slot.completed = true;
            }
        }
    }

    fn apply_response_object(
        &mut self,
        resp: &Value,
        incomplete: bool,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> Result<(), String> {
        self.capture_model(resp);
        if let Some(u) = resp
            .get("usage")
            .filter(|v| !v.is_null())
            .and_then(|v| parse_openai_usage(v, true))
        {
            self.usage = Some(u);
        }
        if let Some(output) = resp.get("output").and_then(Value::as_array) {
            for (i, item) in output.iter().enumerate() {
                let idx = i as u64;
                match item.get("type").and_then(Value::as_str) {
                    Some("message") => self.apply_message_item(idx, item, emit)?,
                    Some("function_call") => self.register_function_call(idx, item, true),
                    _ => {}
                }
            }
        }
        let reason = if incomplete {
            match resp
                .pointer("/incomplete_details/reason")
                .and_then(Value::as_str)
            {
                Some("max_output_tokens") => FinishReason::Length,
                Some("content_filter") => FinishReason::ContentFilter,
                _ => return Err("Responses 响应未完成".into()),
            }
        } else if !self.refusal.is_empty() && self.text.is_empty() && self.tool_slots.is_empty() {
            FinishReason::ContentFilter
        } else if self.tool_slots.values().any(|s| s.completed && !s.invalid) {
            FinishReason::ToolCalls
        } else {
            FinishReason::Stop
        };
        self.finish_reason = Some(reason);
        self.terminal = true;
        Ok(())
    }
}

impl StreamDecoder for ResponsesDecoder {
    fn on_sse(
        &mut self,
        event: &str,
        data: &str,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> Result<bool, String> {
        if data.trim() == "[DONE]" {
            return if self.terminal {
                Ok(true)
            } else {
                Err("流提前结束，响应未完成".into())
            };
        }
        let value: Value = serde_json::from_str(data)
            .map_err(|_| "无法解析 Responses SSE 事件 JSON".to_owned())?;
        let ev_type = value
            .get("type")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(event);
        match ev_type {
            "response.created" | "response.in_progress" => {
                if let Some(resp) = value.get("response") {
                    self.capture_model(resp);
                }
            }
            "response.output_item.added" => {
                if let Some(item) = value.get("item")
                    && item.get("type").and_then(Value::as_str) == Some("function_call")
                {
                    let idx = value
                        .get("output_index")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    self.register_function_call(idx, item, false);
                }
            }
            "response.output_text.delta" => {
                if let Some(delta) = value
                    .get("delta")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    let idx = value
                        .get("output_index")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    self.text_streamed.insert(idx);
                    if let Some(id) = value
                        .get("item_id")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        self.text_streamed_ids.insert(id.to_owned());
                    }
                    append_bounded(&mut self.text, delta, MAX_TEXT_BYTES)?;
                    emit(ChatEvent::TextDelta {
                        text: delta.to_owned(),
                    });
                }
            }
            "response.output_text.done" => {
                let idx = value
                    .get("output_index")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let item_id = value
                    .get("item_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty());
                let seen = self.text_streamed.contains(&idx)
                    || item_id.is_some_and(|id| self.text_streamed_ids.contains(id));
                if !seen
                    && let Some(text) = value
                        .get("text")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                {
                    self.text_streamed.insert(idx);
                    if let Some(id) = item_id {
                        self.text_streamed_ids.insert(id.to_owned());
                    }
                    append_bounded(&mut self.text, text, MAX_TEXT_BYTES)?;
                    emit(ChatEvent::TextDelta {
                        text: text.to_owned(),
                    });
                }
            }
            "response.refusal.delta" => {
                if let Some(delta) = value
                    .get("delta")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    let idx = value
                        .get("output_index")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    self.refusal_streamed.insert(idx);
                    if let Some(id) = value
                        .get("item_id")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        self.refusal_streamed_ids.insert(id.to_owned());
                    }
                    append_bounded(&mut self.refusal, delta, MAX_REFUSAL_BYTES)?;
                    emit(ChatEvent::RefusalDelta {
                        text: delta.to_owned(),
                    });
                }
            }
            "response.refusal.done" => {
                let idx = value
                    .get("output_index")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                let item_id = value
                    .get("item_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty());
                let seen = self.refusal_streamed.contains(&idx)
                    || item_id.is_some_and(|id| self.refusal_streamed_ids.contains(id));
                if !seen
                    && let Some(refusal) = value
                        .get("refusal")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                {
                    self.refusal_streamed.insert(idx);
                    if let Some(id) = item_id {
                        self.refusal_streamed_ids.insert(id.to_owned());
                    }
                    append_bounded(&mut self.refusal, refusal, MAX_REFUSAL_BYTES)?;
                    emit(ChatEvent::RefusalDelta {
                        text: refusal.to_owned(),
                    });
                }
            }
            "response.function_call_arguments.delta" => {
                if let Some(idx) = self.resolve_index(&value)
                    && let Some(delta) = value.get("delta").and_then(Value::as_str)
                {
                    let slot = self.tool_slots.entry(idx).or_default();
                    if slot.args.len().saturating_add(delta.len()) > MAX_TOOL_ARGS_BYTES {
                        slot.invalid = true;
                    } else {
                        slot.args.push_str(delta);
                    }
                }
            }
            "response.function_call_arguments.done" => {
                if let Some(idx) = self.resolve_index(&value)
                    && let Some(args) = value.get("arguments").and_then(Value::as_str)
                {
                    let slot = self.tool_slots.entry(idx).or_default();
                    if args.len() > MAX_TOOL_ARGS_BYTES {
                        slot.invalid = true;
                    } else {
                        slot.args = args.to_owned();
                    }
                }
            }
            "response.output_item.done" => {
                if let Some(item) = value.get("item") {
                    let idx = value
                        .get("output_index")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    match item.get("type").and_then(Value::as_str) {
                        Some("message") => self.apply_message_item(idx, item, emit)?,
                        Some("function_call") => self.register_function_call(idx, item, true),
                        _ => {}
                    }
                }
            }
            "response.completed" => {
                let resp = value
                    .get("response")
                    .ok_or("response.completed 缺少 response 对象")?;
                self.apply_response_object(resp, false, emit)?;
                return Ok(true);
            }
            "response.incomplete" => {
                let resp = value
                    .get("response")
                    .ok_or("response.incomplete 缺少 response 对象")?;
                self.apply_response_object(resp, true, emit)?;
                return Ok(true);
            }
            "response.failed" | "error" => return Err(self.sanitize_error(&value)),
            _ => {}
        }
        Ok(false)
    }

    fn on_json(&mut self, value: &Value, emit: &mut dyn FnMut(ChatEvent)) -> Result<(), String> {
        if value.get("error").is_some_and(|v| !v.is_null())
            && value.get("status").and_then(Value::as_str) != Some("failed")
        {
            return Err(self.sanitize_error(value));
        }
        let resp = value.get("response").unwrap_or(value);
        match resp.get("status").and_then(Value::as_str) {
            Some("completed") => self.apply_response_object(resp, false, emit),
            Some("incomplete") => self.apply_response_object(resp, true, emit),
            Some("failed") => Err(self.sanitize_error(resp)),
            _ => Err("Responses 响应状态无效或未完成".into()),
        }
    }

    fn finish(&mut self, emit: &mut dyn FnMut(ChatEvent)) -> Result<ChatReply, String> {
        let Some(finish_reason) = self.finish_reason.filter(|_| self.terminal) else {
            return Err("流提前结束，响应不完整".into());
        };
        let mut tool_calls = Vec::new();
        let mut dropped_tool_calls = 0usize;
        let slots = std::mem::take(&mut self.tool_slots);
        for (_, slot) in slots {
            if !slot.completed || slot.invalid || tool_calls.len() >= MAX_TOOL_CALLS {
                dropped_tool_calls += 1;
                continue;
            }
            if let Some(call) = parse_tool_call(&slot.call_id, &slot.name, &slot.args) {
                emit(ChatEvent::ToolCall { call: call.clone() });
                tool_calls.push(call);
            } else {
                dropped_tool_calls += 1;
            }
        }
        let final_reason = if finish_reason == FinishReason::ToolCalls && tool_calls.is_empty() {
            FinishReason::Stop
        } else {
            finish_reason
        };
        if let Some(usage) = self.usage {
            emit(ChatEvent::Usage { usage });
        }
        emit(ChatEvent::Done {
            finish_reason: final_reason,
        });
        Ok(ChatReply {
            text: std::mem::take(&mut self.text),
            refusal: (!self.refusal.is_empty()).then(|| std::mem::take(&mut self.refusal)),
            tool_calls,
            finish_reason: final_reason,
            usage: self.usage,
            model: self.model.take(),
            dropped_tool_calls,
        })
    }
}
