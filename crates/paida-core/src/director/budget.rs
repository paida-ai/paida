//! Reserve space for this reply before including older complete turns.
//! This is a local estimate, not a provider token count. Never remove part of
//! a tool exchange, the current user input, or explicitly attached data.
use crate::generation::chat::{ChatMessage, ChatPart, ChatRequest, ChatRole};

fn text_estimate(text: &str) -> u64 {
    let ascii = text.bytes().filter(u8::is_ascii).count() as u64;
    ascii.div_ceil(4) + text.chars().filter(|c| !c.is_ascii()).count() as u64
}

fn message_estimate(msg: &ChatMessage) -> u64 {
    5 + msg
        .parts
        .iter()
        .map(|part| match part {
            ChatPart::Text { text } => text_estimate(text),
            ChatPart::Image(_) => 1024,
            ChatPart::ToolCall(tool) => {
                text_estimate(&tool.name)
                    + text_estimate(&tool.id)
                    + text_estimate(&tool.arguments.to_string())
            }
            ChatPart::ToolResult(tool) => {
                text_estimate(&tool.call_id) + text_estimate(&tool.content)
            }
        })
        .sum::<u64>()
}

pub(crate) fn fit(request: &mut ChatRequest, context_window: Option<u64>) -> Result<(), String> {
    let Some(window) = context_window else {
        return Ok(());
    };
    let mut overhead = 8 + request.system.as_deref().map_or(0, text_estimate);
    for tool in &request.tools {
        overhead += text_estimate(&tool.name)
            + text_estimate(&tool.description)
            + text_estimate(&tool.parameters.to_string())
            + 8;
    }
    let Some((current, history)) = request.messages.split_last() else {
        return Err("缺少本次输入".into());
    };
    let current_cost = overhead + message_estimate(current);
    if current_cost >= window {
        return Err("本次输入和引用预计超出模型的上下文窗口，请减少引用或缩短输入".into());
    }
    let requested = u64::from(
        request
            .max_output_tokens
            .unwrap_or(super::context::DEFAULT_TURN_OUTPUT_TOKENS),
    );
    let remaining = window - current_cost;
    // An advertised output limit can be as large as the whole window. Reserve
    // at most a quarter for history pruning, then allow all remaining space.
    let reserve = requested.min((window / 4).max(1)).min(remaining);
    let mut room = remaining - reserve;
    let mut keep_from = history.len();
    let mut pending = 0;
    for (index, prior) in history.iter().enumerate().rev() {
        pending += message_estimate(prior);
        if pending > room {
            break;
        }
        if prior.role == ChatRole::User {
            room -= pending;
            pending = 0;
            keep_from = index;
        }
    }
    if keep_from > 0 {
        request.messages.drain(..keep_from);
    }
    request.max_output_tokens = Some(requested.min(room + reserve) as u32);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generation::chat::{ToolCall, ToolResult};
    use serde_json::json;

    fn request() -> ChatRequest {
        ChatRequest {
            model: "local-label".into(),
            messages: vec![
                ChatMessage::user_text("旧问题".repeat(500)),
                ChatMessage {
                    role: ChatRole::Assistant,
                    parts: vec![ChatPart::ToolCall(ToolCall {
                        id: "t".into(),
                        name: "draft_nodes".into(),
                        arguments: json!({}),
                    })],
                },
                ChatMessage::tool_result(ToolResult {
                    call_id: "t".into(),
                    name: "draft_nodes".into(),
                    content: "accepted".into(),
                    is_error: false,
                }),
                ChatMessage::user_text("上一镜头"),
                ChatMessage::assistant_text("雨夜"),
                ChatMessage::user_text("当前输入"),
            ],
            system: Some("导演".into()),
            tools: vec![],
            max_output_tokens: Some(1024),
            temperature: None,
            reasoning: None,
        }
    }

    #[test]
    fn prune_complete_turns_and_reserve_space() {
        let mut sent = request();
        let prior = sent.clone();
        fit(&mut sent, Some(256)).unwrap();
        assert_eq!(sent.messages, prior.messages[3..]);
        assert!(sent.max_output_tokens.unwrap() < 256);
        assert_eq!(sent.system, prior.system);
        let mut all = prior.clone();
        fit(&mut all, Some(1_000_000)).unwrap();
        assert_eq!(all, prior);
    }

    #[test]
    fn no_window_preserves_payload_and_no_room_rejects_without_truncation() {
        let mut sent = request();
        let prior = sent.clone();
        fit(&mut sent, None).unwrap();
        assert_eq!(sent, prior);
        assert!(fit(&mut sent, Some(9)).is_err());
        assert_eq!(sent, prior);
    }
}
