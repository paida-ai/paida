//! Operator-only model directory discovery with pagination and conservative filtering.
//! Never guesses capabilities from model names; only explicit directory metadata is used.
use super::transport::{ChatTransport, EndpointKind};
use super::types::{ChatProtocol, DiscoveredModel, clean_model_id};
use crate::check_stop;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use tokio::time::timeout;

const MAX_MODEL_PAGES: usize = 100;
const MAX_DISCOVERED_MODELS: usize = 10_000;
const MAX_TOKEN_LIMIT: u64 = 100_000_000;

pub(super) async fn fetch_models(
    transport: &ChatTransport,
    protocol: ChatProtocol,
    stop: &AtomicBool,
) -> Result<Vec<DiscoveredModel>, String> {
    let mut base_url = transport.url(EndpointKind::Models)?;
    if protocol == ChatProtocol::AnthropicMessages {
        base_url.query_pairs_mut().append_pair("limit", "1000");
    }

    let mut collected: Vec<DiscoveredModel> = Vec::new();
    let mut index_by_id: HashMap<String, usize> = HashMap::new();
    let mut seen_cursors: HashSet<String> = HashSet::new();
    let mut cursor: Option<String> = None;

    for page in 0..MAX_MODEL_PAGES {
        check_stop(stop)?;
        let mut page_url = base_url.clone();
        if let Some(after_id) = cursor.as_deref() {
            page_url.query_pairs_mut().append_pair("after_id", after_id);
        }
        let resp = transport.send(transport.get(page_url), stop).await?;
        let body = timeout(transport.timeout(), transport.read_json(resp, stop))
            .await
            .map_err(|_| ChatTransport::deadline_error())??;

        let items = body
            .get("data")
            .and_then(Value::as_array)
            .ok_or("模型列表响应缺少 data 数组")?;
        for item in items {
            let raw_id = item
                .get("id")
                .and_then(Value::as_str)
                .ok_or("模型列表包含无效的模型 ID")?;
            let id =
                clean_model_id(raw_id, transport.secret()).ok_or("模型列表包含无效的模型 ID")?;
            if is_non_chat_model(&id, item) {
                continue;
            }
            let model = parse_model_entry(id, item, transport.secret());
            if let Some(&pos) = index_by_id.get(&model.id) {
                collected[pos] = model;
            } else {
                if collected.len() >= MAX_DISCOVERED_MODELS {
                    return Err("模型列表数量超过上限".into());
                }
                index_by_id.insert(model.id.clone(), collected.len());
                collected.push(model);
            }
        }

        let has_more = body
            .get("has_more")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let last_id = body
            .get("last_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());

        if protocol == ChatProtocol::AnthropicMessages {
            if !has_more {
                break;
            }
            let Some(next) = last_id else {
                return Err("模型列表缺少分页游标，无法继续获取".into());
            };
            if next.len() > 256 || !seen_cursors.insert(next.to_owned()) {
                return Err("模型列表返回了重复或无效的分页游标".into());
            }
            cursor = Some(next.to_owned());
        } else if has_more {
            let Some(next) = last_id else {
                break;
            };
            if next.len() > 256 || !seen_cursors.insert(next.to_owned()) {
                return Err("模型列表返回了重复或无效的分页游标".into());
            }
            cursor = Some(next.to_owned());
        } else {
            break;
        }
        if page + 1 == MAX_MODEL_PAGES {
            return Err("模型列表分页次数超过上限".into());
        }
    }
    Ok(collected)
}

fn parse_model_entry(id: String, item: &Value, secret: Option<&str>) -> DiscoveredModel {
    let label = ["display_name", "displayName", "name"]
        .iter()
        .find_map(|key| {
            let raw = item.get(*key).and_then(Value::as_str)?;
            if *key == "name" && raw.trim().starts_with("models/") {
                return None;
            }
            sanitize_label(raw, secret)
        })
        .unwrap_or_else(|| id.clone());
    let owned_by = item
        .get("owned_by")
        .and_then(Value::as_str)
        .and_then(|raw| sanitize_label(raw, secret));

    let context_window = positive_limit(
        item,
        &[
            "/context_window",
            "/contextWindow",
            "/context_length",
            "/max_context_length",
            "/max_input_tokens",
            "/inputTokenLimit",
            "/input_token_limit",
            "/top_provider/context_length",
            "/limits/context",
            "/limit/context",
        ],
    );
    let max_output_tokens = positive_limit(
        item,
        &[
            "/max_output_tokens",
            "/maxOutputTokens",
            "/max_completion_tokens",
            "/outputTokenLimit",
            "/output_token_limit",
            "/top_provider/max_completion_tokens",
            "/limits/output",
            "/limit/output",
        ],
    );
    let supports_tools = extract_supports_tools(item);
    let supports_vision = extract_supports_vision(item);

    DiscoveredModel {
        id,
        label,
        context_window,
        max_output_tokens,
        supports_tools,
        supports_vision,
        hints: text_hints(item, secret),
        owned_by,
    }
}

fn sanitize_label(raw: &str, secret: Option<&str>) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return None;
    }
    if let Some(s) = secret.map(str::trim).filter(|s| s.len() >= 4)
        && trimmed.contains(s)
    {
        return None;
    }
    Some(trimmed.chars().take(128).collect())
}

fn positive_limit(item: &Value, pointers: &[&str]) -> Option<u64> {
    pointers.iter().find_map(|ptr| {
        let n = item.pointer(ptr)?.as_u64()?;
        (1..=MAX_TOKEN_LIMIT).contains(&n).then_some(n)
    })
}

fn bool_or_supported(val: &Value) -> Option<bool> {
    if let Some(b) = val.as_bool() {
        return Some(b);
    }
    val.get("supported").and_then(Value::as_bool)
}

fn extract_supports_tools(item: &Value) -> Option<bool> {
    for ptr in [
        "/supports_tools",
        "/supportsTools",
        "/tool_call",
        "/function_calling",
        "/capabilities/tools",
        "/capabilities/tool_use",
        "/capabilities/function_calling",
    ] {
        if let Some(b) = item.pointer(ptr).and_then(bool_or_supported) {
            return Some(b);
        }
    }
    if let Some(params) = item.get("supported_parameters").and_then(Value::as_array) {
        let strings: Vec<&str> = params.iter().filter_map(Value::as_str).collect();
        if !strings.is_empty() {
            return Some(strings.iter().any(|s| {
                s.eq_ignore_ascii_case("tools") || s.eq_ignore_ascii_case("tool_choice")
            }));
        }
    }
    None
}

fn extract_supports_vision(item: &Value) -> Option<bool> {
    for ptr in [
        "/supports_vision",
        "/supportsVision",
        "/vision",
        "/capabilities/vision",
        "/capabilities/image_input",
    ] {
        if let Some(b) = item.pointer(ptr).and_then(bool_or_supported) {
            return Some(b);
        }
    }
    for ptr in [
        "/architecture/input_modalities",
        "/input_modalities",
        "/modalities/input",
    ] {
        if let Some(arr) = item.pointer(ptr).and_then(Value::as_array) {
            let strings: Vec<&str> = arr.iter().filter_map(Value::as_str).collect();
            if !strings.is_empty() {
                return Some(strings.iter().any(|s| s.eq_ignore_ascii_case("image")));
            }
        }
    }
    None
}

fn text_hints(item: &Value, secret: Option<&str>) -> super::TextHints {
    let declared = |keys: &[&str]| {
        keys.iter()
            .find_map(|key| item.pointer(key).and_then(bool_or_supported))
    };
    let has = |feature: &str| {
        [
            "/architecture/input_modalities",
            "/input_modalities",
            "/modalities/input",
        ]
        .iter()
        .find_map(|key| {
            let list = item.pointer(key)?.as_array()?;
            if list.is_empty() || !list.iter().all(Value::is_string) {
                return None;
            }
            Some(
                list.iter()
                    .filter_map(Value::as_str)
                    .any(|v| v.eq_ignore_ascii_case(feature)),
            )
        })
    };
    let param = |name: &str| {
        item.get("supported_parameters")?
            .as_array()?
            .iter()
            .any(|value| value.as_str() == Some(name))
            .then_some(true)
    };
    let levels = [
        "/reasoning_levels",
        "/reasoning/levels",
        "/reasoning_efforts",
        "/capabilities/reasoning_levels",
    ]
    .into_iter()
    .find_map(|key| {
        let raw = item.pointer(key)?.as_array()?;
        if raw.len() > super::reasoning::MAX_LEVELS {
            return None;
        }
        let list = raw
            .iter()
            .map(|entry| sanitize_label(entry.as_str()?, secret))
            .collect::<Option<Vec<_>>>()?;
        super::validate_levels(&list).ok()?;
        Some(list)
    });
    super::TextHints {
        video: declared(&["/supports_video", "/capabilities/video_input"]).or_else(|| has("video")),
        pdf: declared(&["/supports_pdf", "/capabilities/pdf_input"]).or_else(|| has("pdf")),
        structured: declared(&[
            "/structured_output",
            "/supports_structured_outputs",
            "/capabilities/structured_outputs",
            "/capabilities/json_schema",
        ])
        .or_else(|| param("structured_outputs"))
        .or_else(|| param("json_schema")),
        search: declared(&[
            "/native_search",
            "/supports_web_search",
            "/capabilities/web_search",
        ])
        .or_else(|| param("web_search_options")),
        mid_system: declared(&[
            "/supports_mid_system_message",
            "/capabilities/mid_system_message",
        ]),
        levels,
    }
}

fn is_non_chat_model(id: &str, item: &Value) -> bool {
    if item
        .pointer("/capabilities/chat")
        .and_then(bool_or_supported)
        == Some(false)
    {
        return true;
    }
    for ptr in [
        "/architecture/output_modalities",
        "/output_modalities",
        "/modalities/output",
    ] {
        if let Some(arr) = item.pointer(ptr).and_then(Value::as_array) {
            let strings: Vec<&str> = arr.iter().filter_map(Value::as_str).collect();
            if !strings.is_empty() && !strings.iter().any(|s| s.eq_ignore_ascii_case("text")) {
                return true;
            }
        }
    }
    if let Some(methods) = item
        .get("supportedGenerationMethods")
        .and_then(Value::as_array)
    {
        let strings: Vec<&str> = methods.iter().filter_map(Value::as_str).collect();
        if !strings.is_empty()
            && !strings.iter().any(|s| {
                s.eq_ignore_ascii_case("generateContent")
                    || s.eq_ignore_ascii_case("streamGenerateContent")
            })
        {
            return true;
        }
    }
    let mut explicit_chat = item
        .pointer("/capabilities/chat")
        .and_then(bool_or_supported)
        == Some(true);
    for key in ["object", "type", "task", "mode", "model_type"] {
        if let Some(raw) = item.get(key).and_then(Value::as_str) {
            let val = raw.trim().to_ascii_lowercase();
            if matches!(
                val.as_str(),
                "embedding"
                    | "embeddings"
                    | "rerank"
                    | "reranker"
                    | "moderation"
                    | "image"
                    | "image_generation"
                    | "video"
                    | "video_generation"
                    | "audio"
                    | "audio_speech"
                    | "audio_transcription"
                    | "tts"
                    | "stt"
                    | "speech"
                    | "transcription"
            ) {
                return true;
            }
            if val == "chat" {
                explicit_chat = true;
            }
        }
    }
    if explicit_chat {
        return false;
    }

    let lower = id.to_ascii_lowercase();
    let tokens: Vec<&str> = lower
        .split(|c: char| matches!(c, '/' | ':' | '-' | '_' | '.'))
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.iter().any(|t| {
        matches!(
            *t,
            "embedding"
                | "embeddings"
                | "embed"
                | "rerank"
                | "reranker"
                | "moderation"
                | "whisper"
                | "tts"
                | "transcribe"
                | "transcription"
                | "dalle"
                | "imagen"
                | "sora"
                | "veo"
        )
    }) {
        return true;
    }
    tokens.windows(2).any(|w| {
        matches!(
            (w[0], w[1]),
            ("dall", "e")
                | ("gpt", "image")
                | ("text", "search")
                | ("text", "similarity")
                | ("code", "search")
        )
    })
}
#[cfg(test)]
mod capability_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_import_explicit_capabilities_and_level_labels() {
        let item = json!({
            "architecture":{"input_modalities":["text","video","pdf"]},
            "supported_parameters":["tools","structured_outputs","web_search_options"],
            "capabilities":{"mid_system_message": true},
            "reasoning":{"levels":["low","high"]},
            "reasoning_mapping":"do not trust remote expressions"
        });
        let model = parse_model_entry("director".into(), &item, None);
        assert_eq!(model.supports_vision, Some(false));
        assert_eq!(model.supports_tools, Some(true));
        assert_eq!(model.hints.video, Some(true));
        assert_eq!(model.hints.pdf, Some(true));
        assert_eq!(model.hints.structured, Some(true));
        assert_eq!(model.hints.search, Some(true));
        assert_eq!(model.hints.mid_system, Some(true));
        assert_eq!(model.hints.levels.unwrap(), ["low", "high"]);
        let empty = parse_model_entry(
            "pdf-flash-web".into(),
            &json!({"reasoning_mapping":"override"}),
            None,
        );
        assert!(empty.hints.is_empty());
        assert!(!serde_json::to_string(&empty).unwrap().contains("override"));
    }

    #[test]
    fn reject_non_identifiers_secrets_and_duplicate_levels_from_discovery() {
        for hints in [
            json!(["regular", "secret-key"]),
            json!(["a", "A"]),
            json!([1]),
            json!(["a/b"]),
        ] {
            let item = json!({"reasoning_levels":hints});
            assert!(text_hints(&item, Some("secret-key")).levels.is_none());
        }
    }
}
