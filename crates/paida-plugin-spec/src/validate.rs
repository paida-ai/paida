//! Strict schema and safety validators for Paida native provider v1 inputs,
//! manifests, request plans, quotes, and parsed task states.
use crate::{
    ALLOWED_HOOKS, FORBIDDEN_BODY_SECRET_KEYS, FORBIDDEN_BODY_TOP_KEYS, FORBIDDEN_QUERY_KEYS,
    FORBIDDEN_QUERY_SUFFIXES, HttpMethod, MAX_INPUT_BYTES, MAX_JSON_DEPTH, MAX_MODELS,
    MAX_OUTPUT_BYTES, MAX_PATH_BYTES, MAX_QUERY_ENTRIES, MAX_SOURCE_BYTES, ParseKind, Quote,
    RequestPlan, Result, TaskResult, TaskState,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};
use url::Url;

const MAX_INPUT_IMAGE_PLACEHOLDER: u64 = 16;
const MAX_QUERY_KEY_BYTES: usize = 64;
const MAX_QUERY_VALUE_BYTES: usize = 256;
const MAX_TASK_ID_BYTES: usize = 128;
const MAX_MODEL_ID_BYTES: usize = 256;
const MAX_RESULT_URL_BYTES: usize = 4096;
const MAX_QUOTE_AMOUNT: f64 = 1_000_000.0;

/// Checks that `source` is non-empty, within [`MAX_SOURCE_BYTES`], and NUL-free.
pub fn validate_source(source: &str) -> Result<()> {
    if source.trim().is_empty() {
        return Err("插件脚本为空".into());
    }
    if source.len() > MAX_SOURCE_BYTES {
        return Err("插件脚本超过 128 KiB 大小限制".into());
    }
    if source.as_bytes().contains(&0) {
        return Err("插件脚本包含非法空字符".into());
    }
    Ok(())
}

/// Checks that `expected_hex` is a 64-character lowercase ASCII SHA-256 hex string.
pub fn validate_sha256_hex(expected_hex: &str) -> Result<()> {
    if expected_hex.len() != 64
        || !expected_hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("插件 SHA-256 摘要格式无效".into());
    }
    Ok(())
}

/// Checks that `hook` is listed in [`ALLOWED_HOOKS`].
pub fn validate_hook_name(hook: &str) -> Result<()> {
    if ALLOWED_HOOKS.contains(&hook) {
        Ok(())
    } else {
        Err("不支持的插件钩子名称".into())
    }
}

/// Validates JSON nesting depth and rejects non-finite floating-point numbers.
pub fn validate_json_depth(value: &Value, max_depth: usize) -> Result<()> {
    let mut stack = vec![(value, 0usize)];
    while let Some((node, depth)) = stack.pop() {
        if depth > max_depth {
            return Err("JSON 嵌套层级超出限制".into());
        }
        match node {
            Value::Array(items) => {
                for item in items {
                    stack.push((item, depth + 1));
                }
            }
            Value::Object(map) => {
                for val in map.values() {
                    stack.push((val, depth + 1));
                }
            }
            Value::Number(n) => {
                if n.as_f64().is_some_and(|f| !f.is_finite()) {
                    return Err("JSON 包含非有限数值".into());
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Validates depth and serializes hook input within [`MAX_INPUT_BYTES`].
pub fn serialize_input(input: &Value) -> Result<String> {
    validate_json_depth(input, MAX_JSON_DEPTH)?;
    let encoded = serde_json::to_string(input).map_err(|_| "插件输入无法序列化为 JSON")?;
    if encoded.len() > MAX_INPUT_BYTES {
        return Err("插件输入超出大小限制".into());
    }
    Ok(encoded)
}

/// Parses bounded JSON output within [`MAX_OUTPUT_BYTES`] and [`MAX_JSON_DEPTH`].
pub fn parse_bounded_json(raw: &str) -> Result<Value> {
    if raw.len() > MAX_OUTPUT_BYTES {
        return Err("插件输出超出大小限制".into());
    }
    let value: Value = serde_json::from_str(raw).map_err(|_| "插件输出不是有效 JSON")?;
    validate_json_depth(&value, MAX_JSON_DEPTH)?;
    Ok(value)
}

/// Validates a provider identifier extracted from `globalThis.paida.id`.
pub fn validate_provider_id(id: &str) -> Result<()> {
    if id.is_empty()
        || id.len() > 64
        || matches!(id, "." | "..")
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err("插件编号需为 1 至 64 位字母、数字、点、下划线或横线".into());
    }
    Ok(())
}

/// Validates a provider display name extracted from `globalThis.paida.name`.
pub fn validate_provider_name(name: &str) -> Result<()> {
    if name.trim().is_empty() || name.chars().count() > 64 || name.chars().any(|c| c.is_control()) {
        return Err("插件名称无效".into());
    }
    Ok(())
}

/// Validates optional manifest or quote text against character limit and control chars.
pub fn validate_optional_text(value: &str, max_chars: usize, label: &str) -> Result<()> {
    if value.chars().count() > max_chars || value.chars().any(|c| c.is_control()) {
        return Err(format!("{label}超出长度限制或包含控制字符"));
    }
    Ok(())
}

/// Validates a task identifier before embedding it in `poll` or `cancel` paths.
pub fn validate_task_id(task_id: &str) -> Result<()> {
    if task_id.is_empty()
        || task_id.len() > MAX_TASK_ID_BYTES
        || matches!(task_id, "." | "..")
        || !task_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err("任务编号格式无效".into());
    }
    Ok(())
}

/// Validates that a request plan path is strictly relative to the operator API
/// prefix with no scheme, host, credentials, query, fragment, encoding, or traversal.
pub fn validate_relative_path(path: &str) -> Result<()> {
    if path.is_empty() || path.len() > MAX_PATH_BYTES {
        return Err("请求路径长度无效".into());
    }
    if path.starts_with('/')
        || path.starts_with('~')
        || path.contains(['\\', '?', '#', '@', '%'])
        || path.contains("://")
        || path.bytes().any(|b| b <= 0x20 || b == 0x7f)
    {
        return Err(
            "请求路径只能是安全的相对路径，不得包含协议、域名、凭据、查询、片段或编码".into(),
        );
    }
    for (idx, segment) in path.split('/').enumerate() {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err("请求路径不得包含空段或目录穿越".into());
        }
        if idx == 0 && segment.contains(':') {
            return Err("请求路径首段不得包含冒号或协议前缀".into());
        }
        if segment.contains(':') {
            let mut parts = segment.split(':');
            let left = parts.next().unwrap_or_default();
            let right = parts.next().unwrap_or_default();
            if left.is_empty() || right.is_empty() || parts.next().is_some() {
                return Err("请求路径中的冒号用法无效".into());
            }
        }
        if !segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._~:-".contains(&b))
        {
            return Err("请求路径包含非法字符".into());
        }
    }
    Ok(())
}

fn validate_query(value: &Value) -> Result<BTreeMap<String, String>> {
    let map = value.as_object().ok_or("查询参数必须是对象")?;
    if map.len() > MAX_QUERY_ENTRIES {
        return Err("查询参数数量超出限制".into());
    }
    let mut out = BTreeMap::new();
    for (k, v) in map {
        if k.is_empty()
            || k.len() > MAX_QUERY_KEY_BYTES
            || !k
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return Err("查询参数键名无效".into());
        }
        let lower = k.to_ascii_lowercase();
        if FORBIDDEN_QUERY_KEYS.contains(&lower.as_str())
            || FORBIDDEN_QUERY_SUFFIXES.iter().any(|s| lower.ends_with(s))
        {
            return Err("查询参数不得包含鉴权、密钥或重定向字段".into());
        }
        let s = v.as_str().ok_or("查询参数值必须是字符串")?;
        if s.len() > MAX_QUERY_VALUE_BYTES || s.bytes().any(|b| b < 0x20 || b == 0x7f) {
            return Err("查询参数值无效".into());
        }
        let s_lower = s.to_ascii_lowercase();
        if s_lower.contains("://")
            || s_lower.starts_with("bearer ")
            || s_lower.starts_with("basic ")
            || s_lower.starts_with("file:")
            || s_lower.starts_with("javascript:")
            || s_lower.starts_with("vbscript:")
            || s_lower.starts_with("data:")
        {
            return Err("查询参数值不得包含协议地址或凭据".into());
        }
        out.insert(k.clone(), s.to_owned());
    }
    Ok(out)
}

fn validate_body(body: &Value) -> Result<()> {
    let top = body.as_object().ok_or("请求体必须是对象")?;
    for key in top.keys() {
        let lower = key.to_ascii_lowercase();
        if FORBIDDEN_BODY_TOP_KEYS.contains(&lower.as_str()) {
            return Err("请求体不得覆盖请求头、鉴权、地址或重定向设置".into());
        }
    }
    let mut stack = vec![(body, 0usize)];
    while let Some((node, depth)) = stack.pop() {
        if depth > MAX_JSON_DEPTH {
            return Err("请求体嵌套层级超出限制".into());
        }
        match node {
            Value::Object(map) => {
                for key in map.keys() {
                    let lower = key.to_ascii_lowercase();
                    if FORBIDDEN_BODY_SECRET_KEYS.contains(&lower.as_str()) {
                        return Err("请求体不得包含鉴权或密钥字段".into());
                    }
                }
                let has_dollar = map.keys().any(|k| k.starts_with('$'));
                if has_dollar {
                    if map.len() != 1 {
                        return Err("占位符对象只能包含单个占位字段".into());
                    }
                    if let Some(v) = map.get("$image") {
                        let idx = v.as_u64().ok_or("$image 占位符必须是非负整数")?;
                        if idx >= MAX_INPUT_IMAGE_PLACEHOLDER {
                            return Err("$image 占位符索引超出上限".into());
                        }
                        continue;
                    }
                    if let Some(v) = map.get("$mask") {
                        if v.as_bool() != Some(true) {
                            return Err("$mask 占位符值必须为 true".into());
                        }
                        continue;
                    }
                    return Err("请求体包含未知的 $ 占位符".into());
                }
                for val in map.values() {
                    stack.push((val, depth + 1));
                }
            }
            Value::Array(items) => {
                for item in items {
                    stack.push((item, depth + 1));
                }
            }
            Value::Number(n) => {
                if n.as_f64().is_some_and(|f| !f.is_finite()) {
                    return Err("请求体包含非有限数值".into());
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Validates and parses a [`RequestPlan`] JSON object for the expected HTTP method.
pub fn parse_request_plan(value: &Value, expected_method: HttpMethod) -> Result<RequestPlan> {
    let map = value.as_object().ok_or("请求计划必须是对象")?;
    for key in map.keys() {
        if !matches!(key.as_str(), "path" | "method" | "query" | "body") {
            return Err("请求计划包含不允许的字段".into());
        }
    }
    let path = map
        .get("path")
        .and_then(Value::as_str)
        .ok_or("请求计划缺少 path 字符串")?;
    validate_relative_path(path)?;

    let method = match map.get("method").and_then(Value::as_str) {
        Some("GET") => HttpMethod::Get,
        Some("POST") => HttpMethod::Post,
        Some("DELETE") => HttpMethod::Delete,
        _ => return Err("请求计划 method 必须为 GET、POST 或 DELETE".into()),
    };
    if method != expected_method {
        return Err(format!("当前钩子只允许 {} 方法", expected_method.as_str()));
    }

    let query = match map.get("query") {
        None | Some(Value::Null) => BTreeMap::new(),
        Some(q) => validate_query(q)?,
    };

    let body = match map.get("body") {
        None | Some(Value::Null) => None,
        Some(b) => {
            if method != HttpMethod::Post {
                return Err("只有 POST 请求计划允许携带 body".into());
            }
            validate_body(b)?;
            Some(b.clone())
        }
    };

    Ok(RequestPlan {
        path: path.to_owned(),
        method,
        query,
        body,
    })
}

/// Validates the raw array of model descriptor objects returned by `inspect` or `parseModels`.
pub fn parse_models_list(value: &Value) -> Result<Vec<Value>> {
    validate_json_depth(value, MAX_JSON_DEPTH)?;
    let items = value.as_array().ok_or("模型列表必须是数组")?;
    if items.len() > MAX_MODELS {
        return Err("模型数量超过上限".into());
    }
    let mut seen = HashSet::with_capacity(items.len());
    for item in items {
        let obj = item.as_object().ok_or("模型条目必须是对象")?;
        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .ok_or("模型条目缺少有效的 id 字符串")?;
        if id.trim().is_empty() || id.len() > MAX_MODEL_ID_BYTES || id.chars().any(char::is_control)
        {
            return Err("模型 id 格式无效".into());
        }
        if !seen.insert(id.to_owned()) {
            return Err("模型列表中存在重复的 id".into());
        }
    }
    Ok(items.clone())
}

/// Validates narrowed parameter metadata returned by `parameters`.
pub fn parse_parameters(value: &Value) -> Result<Value> {
    validate_json_depth(value, MAX_JSON_DEPTH)?;
    if !value.is_object() {
        return Err("参数描述必须是对象".into());
    }
    Ok(value.clone())
}

/// Validates a cost quote (or `null`) returned by `estimate`.
pub fn parse_quote(value: &Value) -> Result<Option<Quote>> {
    if value.is_null() {
        return Ok(None);
    }
    let map = value.as_object().ok_or("费用估算结果必须是对象或 null")?;
    for key in map.keys() {
        if !matches!(key.as_str(), "amount" | "unit" | "detail") {
            return Err("费用估算结果包含未知字段".into());
        }
    }
    let amount = map
        .get("amount")
        .and_then(Value::as_f64)
        .ok_or("费用估算 amount 必须是有限数字")?;
    if !amount.is_finite() || amount < 0.0 || amount > MAX_QUOTE_AMOUNT {
        return Err("费用估算 amount 超出有效范围".into());
    }
    let unit = map
        .get("unit")
        .and_then(Value::as_str)
        .ok_or("费用估算 unit 必须是字符串")?;
    if unit.trim().is_empty() || unit.chars().count() > 32 || unit.chars().any(char::is_control) {
        return Err("费用估算 unit 格式无效".into());
    }
    let detail = match map.get("detail") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let s = v.as_str().ok_or("费用估算 detail 必须是字符串")?;
            validate_optional_text(s, 200, "费用说明")?;
            Some(s.to_owned())
        }
    };
    Ok(Some(Quote {
        amount,
        unit: unit.to_owned(),
        detail,
    }))
}

fn validate_result_url(raw: &str) -> Result<String> {
    if raw.is_empty()
        || raw.len() > MAX_RESULT_URL_BYTES
        || raw.bytes().any(|b| b <= 0x20 || b == 0x7f)
    {
        return Err("结果地址格式无效".into());
    }
    let url = Url::parse(raw).map_err(|_| "结果地址不是合法 URL")?;
    if !matches!(url.scheme(), "https" | "http")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err("结果地址仅支持不含凭据或片段的 HTTP/HTTPS URL".into());
    }
    Ok(raw.to_owned())
}

fn validate_result_base64(raw: &str) -> Result<String> {
    if raw.is_empty() || raw.len() > MAX_OUTPUT_BYTES {
        return Err("内嵌媒体 base64 长度无效".into());
    }
    let payload = if let Some(rest) = raw.strip_prefix("data:") {
        let (meta, body) = rest.split_once(',').ok_or("内嵌媒体格式无效")?;
        let Some(mime) = meta.strip_suffix(";base64") else {
            return Err("内嵌媒体仅支持 base64 编码".into());
        };
        let mime_lower = mime.to_ascii_lowercase();
        let valid_chars = mime_lower
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".+-/".contains(&b));
        let allowed_family = mime_lower.starts_with("image/")
            || mime_lower.starts_with("video/")
            || mime_lower.starts_with("audio/");
        if !valid_chars
            || !allowed_family
            || ["svg", "xml", "html", "script"]
                .iter()
                .any(|bad| mime_lower.contains(bad))
        {
            return Err("内嵌媒体 MIME 类型不受支持".into());
        }
        body
    } else {
        raw
    };
    if payload.is_empty() || payload.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return Err("内嵌媒体 base64 内容无效".into());
    }
    let decoded = STANDARD
        .decode(payload.as_bytes())
        .map_err(|_| "内嵌媒体不是有效的 Base64")?;
    if decoded.is_empty() {
        return Err("内嵌媒体数据为空".into());
    }
    Ok(raw.to_owned())
}

fn check_only_keys(map: &Map<String, Value>, allowed: &[&str], err: &str) -> Result<()> {
    for key in map.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(err.into());
        }
    }
    Ok(())
}

/// Validates a [`TaskState`] returned by `parse`.
pub fn parse_task_state(value: &Value) -> Result<TaskState> {
    let map = value.as_object().ok_or("任务状态必须是对象")?;
    match map.get("state").and_then(Value::as_str) {
        Some("pending") => {
            check_only_keys(
                map,
                &["state", "taskId", "progress"],
                "pending 状态包含未知字段",
            )?;
            let task_id = map
                .get("taskId")
                .and_then(Value::as_str)
                .ok_or("pending 状态缺少 taskId 字符串")?;
            validate_task_id(task_id)?;
            let progress = match map.get("progress") {
                None | Some(Value::Null) => None,
                Some(v) => {
                    let n = v
                        .as_u64()
                        .ok_or("pending 状态 progress 必须是 0 到 100 的整数")?;
                    if n > 100 {
                        return Err("pending 状态 progress 超出 0 到 100 范围".into());
                    }
                    Some(n as u8)
                }
            };
            Ok(TaskState::Pending {
                task_id: task_id.to_owned(),
                progress,
            })
        }
        Some("succeeded") => {
            check_only_keys(
                map,
                &["state", "url", "base64"],
                "succeeded 状态包含未知字段",
            )?;
            let url = map.get("url").filter(|v| !v.is_null());
            let base64 = map.get("base64").filter(|v| !v.is_null());
            match (url, base64) {
                (Some(u), None) => {
                    let s = u.as_str().ok_or("succeeded 状态 url 必须是字符串")?;
                    Ok(TaskState::Succeeded(TaskResult::Url(validate_result_url(
                        s,
                    )?)))
                }
                (None, Some(b)) => {
                    let s = b.as_str().ok_or("succeeded 状态 base64 必须是字符串")?;
                    Ok(TaskState::Succeeded(TaskResult::Base64(
                        validate_result_base64(s)?,
                    )))
                }
                _ => Err("succeeded 状态必须且只能提供 url 或 base64 之一".into()),
            }
        }
        Some("failed") => {
            check_only_keys(map, &["state"], "failed 状态不得包含额外字段")?;
            Ok(TaskState::Failed)
        }
        _ => Err("任务状态 state 必须为 pending、succeeded 或 failed".into()),
    }
}

/// Builds the JSON payload passed to the `parse` hook.
pub fn build_parse_input(data: &Value, kind: ParseKind, task_id: Option<&str>) -> Result<Value> {
    let mut obj = Map::new();
    obj.insert("data".into(), data.clone());
    obj.insert("kind".into(), Value::String(kind.as_str().into()));
    if let Some(id) = task_id {
        validate_task_id(id)?;
        obj.insert("taskId".into(), Value::String(id.into()));
    }
    Ok(Value::Object(obj))
}

/// Clones `input` (or creates a new object for `null`) with a validated `taskId`.
pub fn with_task_id(task_id: &str, input: &Value) -> Result<Value> {
    validate_task_id(task_id)?;
    let mut map = match input {
        Value::Null => Map::new(),
        Value::Object(m) => m.clone(),
        _ => return Err("钩子输入必须是对象或 null".into()),
    };
    map.insert("taskId".into(), Value::String(task_id.to_owned()));
    Ok(Value::Object(map))
}
