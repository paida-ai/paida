//! Strict content, identifier, limit, and proposal validation for device-only
//! conversation records. Rejects embedded media bytes, data URLs, secrets,
//! auth headers, config keys, and unsafe filesystem paths.
use super::{Message, Proposal, Reference, Thread};
use serde_json::Value;
use std::collections::HashSet;

pub(super) const MAX_THREADS_PER_PROJECT: usize = 200;
const MAX_MESSAGES_PER_THREAD: usize = 500;
const MAX_TITLE_CHARS: usize = 128;
const MAX_TITLE_BYTES: usize = 512;
const MAX_SERVICE_BYTES: usize = 64;
const MAX_MODEL_BYTES: usize = 256;
const MAX_MESSAGE_TEXT_BYTES: usize = 64 * 1024;
const MAX_REFS_PER_MESSAGE: usize = 32;
const MAX_REF_TITLE_CHARS: usize = 128;
const MAX_REF_TITLE_BYTES: usize = 512;
const MAX_REF_KIND_BYTES: usize = 32;
const MAX_REF_VERSION_BYTES: usize = 135;
const MAX_PROPOSALS_PER_MESSAGE: usize = 16;
const MAX_CALL_ID_BYTES: usize = 128;
const MAX_PROPOSAL_NAME_BYTES: usize = 64;
const MAX_PROPOSAL_ARGS_BYTES: usize = 16 * 1024;
const MAX_PROPOSAL_ARGS_DEPTH: usize = 8;
const MAX_PROPOSAL_ARGS_KEYS: usize = 64;
const MAX_PROPOSAL_ARGS_ARRAY_LEN: usize = 64;
const MAX_PROPOSAL_ARGS_NODES: usize = 256;
const MAX_THREAD_BYTES: usize = 2 * 1024 * 1024;

const ALLOWED_PROPOSAL_NAMES: &[&str] = &[
    "draft_nodes",
    "revise_prompt",
    "stage_apply",
    "propose_generation",
    "canvas_state",
    "node_get",
    "node_create",
    "node_duplicate",
    "nodes_clone",
    "node_update",
    "nodes_move",
    "node_resize",
    "nodes_delete",
    "nodes_group",
    "group_update",
    "nodes_ungroup",
    "nodes_arrange",
    "canvas_apply_template",
    "nodes_connect",
    "nodes_disconnect",
    "nodes_reconnect",
    "canvas_batch",
    "canvas_select",
    "canvas_view",
    "canvas_undo",
    "canvas_redo",
    "project_rename",
    "project_save",
    "image_retouch",
    "panorama_create",
    "panorama_view",
    "panorama_capture",
    "generation_services",
    "generation_plan",
    "image_generate",
    "video_generate",
    "video_choose",
    "task_get",
    "task_list",
    "task_reconcile",
    "task_dismiss",
    "task_cancel",
];

const ALLOWED_PROPOSAL_STATUSES: &[&str] = &[
    "pending",
    "approved",
    "rejected",
    "cancelled",
    "completed",
    "executed",
    "failed",
    "expired",
    "interrupted",
];

const FORBIDDEN_ARG_KEYS: &[&str] = &[
    "apikey",
    "xapikey",
    "auth",
    "authorization",
    "proxyauthorization",
    "bearer",
    "basic",
    "cookie",
    "setcookie",
    "secret",
    "clientsecret",
    "privatekey",
    "token",
    "accesstoken",
    "refreshtoken",
    "idtoken",
    "authtoken",
    "password",
    "passwd",
    "pwd",
    "credential",
    "credentials",
    "header",
    "headers",
    "baseurl",
    "endpoint",
    "url",
    "uri",
    "webhook",
    "callbackurl",
    "downloadorigins",
    "dataurl",
    "datauri",
    "database64",
    "base64",
    "bytes",
    "binary",
    "blob",
    "rawbytes",
    "imagebytes",
    "audiobytes",
    "videobytes",
    "filebytes",
    "filepath",
    "hostpath",
    "localpath",
    "abspath",
    "absolutepath",
    "path",
    "paths",
    "config",
    "settings",
    "provider",
    "env",
    "environment",
    "workflow",
    "http",
    "systemprompt",
    "instructions",
];

const FORBIDDEN_KEY_SEGMENTS: &[&str] = &[
    "auth",
    "secret",
    "password",
    "passwd",
    "credential",
    "credentials",
    "authorization",
    "cookie",
    "header",
    "headers",
    "config",
    "settings",
    "env",
    "url",
    "uri",
    "path",
    "paths",
    "base64",
    "bytes",
    "blob",
    "binary",
    "webhook",
    "apikey",
    "token",
];

pub(super) struct PreparedMessage {
    pub id: i64,
    pub role: &'static str,
    pub state: &'static str,
    pub refs_json: String,
    pub proposals_json: String,
    pub created_ms: i64,
}

pub(super) fn validate_thread(thread: &Thread) -> Result<Vec<PreparedMessage>, String> {
    if thread.id == 0 || thread.id > i64::MAX as u64 {
        return Err("对话编号无效".into());
    }
    if thread.version >= i64::MAX as u64 {
        return Err("对话版本号超出范围".into());
    }
    validate_single_line_text(&thread.title, MAX_TITLE_CHARS, MAX_TITLE_BYTES, "对话标题")?;
    validate_service(&thread.service)?;
    validate_model(&thread.model)?;
    if thread.messages.len() > MAX_MESSAGES_PER_THREAD {
        return Err(format!("单个对话最多包含 {MAX_MESSAGES_PER_THREAD} 条消息"));
    }

    let mut total_bytes = thread.title.len() + thread.service.len() + thread.model.len();
    let mut seen_ids = HashSet::with_capacity(thread.messages.len());
    let mut prepared = Vec::with_capacity(thread.messages.len());
    for msg in &thread.messages {
        let item = validate_message(msg, &mut seen_ids, &mut total_bytes)?;
        prepared.push(item);
    }
    Ok(prepared)
}

fn validate_message(
    msg: &Message,
    seen_ids: &mut HashSet<u64>,
    total_bytes: &mut usize,
) -> Result<PreparedMessage, String> {
    if msg.id == 0 || msg.id > i64::MAX as u64 {
        return Err("消息编号无效".into());
    }
    if !seen_ids.insert(msg.id) {
        return Err("对话中存在重复的消息编号".into());
    }
    let created_ms = i64::try_from(msg.created_ms).map_err(|_| "消息时间戳超出范围")?;
    validate_message_text(&msg.text)?;

    if msg.refs.len() > MAX_REFS_PER_MESSAGE {
        return Err(format!("单条消息最多引用 {MAX_REFS_PER_MESSAGE} 个节点"));
    }
    for reference in &msg.refs {
        validate_reference(reference)?;
    }

    if msg.proposals.len() > MAX_PROPOSALS_PER_MESSAGE {
        return Err(format!(
            "单条消息最多包含 {MAX_PROPOSALS_PER_MESSAGE} 个待确认操作"
        ));
    }
    let mut seen_calls = HashSet::with_capacity(msg.proposals.len());
    for proposal in &msg.proposals {
        validate_proposal(proposal, &mut seen_calls)?;
    }

    let refs_json = serde_json::to_string(&msg.refs).map_err(|_| "引用序列化失败")?;
    let actions = match msg.canvas_id {
        None => super::StoredActions::Main(&msg.proposals),
        Some(canvas_id) if canvas_id > 0 && msg.role == super::Role::Assistant => {
            super::StoredActions::Canvas {
                canvas_id,
                proposals: &msg.proposals,
            }
        }
        Some(_) => return Err("对话画布编号无效".into()),
    };
    let proposals_json = serde_json::to_string(&actions).map_err(|_| "待确认操作序列化失败")?;
    *total_bytes = total_bytes
        .saturating_add(msg.text.len())
        .saturating_add(refs_json.len())
        .saturating_add(proposals_json.len());
    if *total_bytes > MAX_THREAD_BYTES {
        return Err("对话总大小超出限制".into());
    }

    Ok(PreparedMessage {
        id: i64::try_from(msg.id).map_err(|_| "消息编号无效")?,
        role: msg.role.as_str(),
        state: msg.state.as_str(),
        refs_json,
        proposals_json,
        created_ms,
    })
}

fn validate_single_line_text(
    text: &str,
    max_chars: usize,
    max_bytes: usize,
    label: &str,
) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err(format!("{label}不能为空"));
    }
    if text.len() > max_bytes || text.chars().count() > max_chars {
        return Err(format!("{label}超出长度限制"));
    }
    if text
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        return Err(format!("{label}不能包含换行或控制字符"));
    }
    reject_forbidden_content(text, false, label)?;
    Ok(())
}

fn validate_service(service: &str) -> Result<(), String> {
    if service.is_empty() {
        return Ok(());
    }
    if service.len() > MAX_SERVICE_BYTES
        || service.contains("..")
        || !service
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err("服务标识格式无效".into());
    }
    reject_forbidden_content(service, true, "服务标识")
}

fn validate_model(model: &str) -> Result<(), String> {
    if model.is_empty() {
        return Ok(());
    }
    if model.len() > MAX_MODEL_BYTES
        || model.starts_with('/')
        || model.contains("..")
        || model.contains("//")
        || model.contains("://")
        || !model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:/@-".contains(&b))
    {
        return Err("模型标识格式无效".into());
    }
    reject_forbidden_content(model, true, "模型标识")
}

fn validate_message_text(text: &str) -> Result<(), String> {
    if text.len() > MAX_MESSAGE_TEXT_BYTES {
        return Err("消息正文超出长度限制".into());
    }
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err("消息正文包含不允许的控制字符或二进制内容".into());
    }
    reject_forbidden_content(text, false, "消息正文")
}

fn validate_reference(r: &Reference) -> Result<(), String> {
    if r.node_id == 0 {
        return Err("引用节点编号无效".into());
    }
    validate_single_line_text(
        &r.title,
        MAX_REF_TITLE_CHARS,
        MAX_REF_TITLE_BYTES,
        "引用标题",
    )?;
    reject_forbidden_content(&r.title, true, "引用标题")?;
    if r.kind.is_empty() || r.kind.len() > MAX_REF_KIND_BYTES || !is_snake_ident(&r.kind) {
        return Err("引用类型格式无效".into());
    }
    validate_digest(&r.version)?;
    Ok(())
}

fn validate_digest(version: &str) -> Result<(), String> {
    if version.is_empty() || version.len() > MAX_REF_VERSION_BYTES {
        return Err("引用快照摘要长度无效".into());
    }
    let hex = version.strip_prefix("sha256:").unwrap_or(version);
    if !(8..=128).contains(&hex.len()) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("引用快照摘要必须是合法摘要值".into());
    }
    Ok(())
}

fn validate_proposal(proposal: &Proposal, seen_calls: &mut HashSet<String>) -> Result<(), String> {
    if proposal.call_id.is_empty()
        || proposal.call_id.len() > MAX_CALL_ID_BYTES
        || !proposal
            .call_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err("操作调用编号格式无效".into());
    }
    if !seen_calls.insert(proposal.call_id.clone()) {
        return Err("单条消息内存在重复的调用编号".into());
    }
    if proposal.name.is_empty()
        || proposal.name.len() > MAX_PROPOSAL_NAME_BYTES
        || !ALLOWED_PROPOSAL_NAMES.contains(&proposal.name.as_str())
    {
        return Err("操作名称不在允许的创作能力范围内".into());
    }
    if !ALLOWED_PROPOSAL_STATUSES.contains(&proposal.status.as_str()) {
        return Err("操作状态值无效".into());
    }
    if !proposal.arguments.is_object() {
        return Err("操作参数必须是 JSON 对象".into());
    }
    let encoded = serde_json::to_string(&proposal.arguments).map_err(|_| "操作参数序列化失败")?;
    if encoded.len() > MAX_PROPOSAL_ARGS_BYTES {
        return Err("操作参数超出大小限制".into());
    }
    let mut nodes = 0usize;
    validate_json_value(&proposal.arguments, 0, &mut nodes)?;
    Ok(())
}

fn validate_json_value(value: &Value, depth: usize, nodes: &mut usize) -> Result<(), String> {
    if depth > MAX_PROPOSAL_ARGS_DEPTH {
        return Err("操作参数嵌套层级过深".into());
    }
    *nodes += 1;
    if *nodes > MAX_PROPOSAL_ARGS_NODES {
        return Err("操作参数字段数量超出限制".into());
    }
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => Ok(()),
        Value::String(s) => {
            if s.len() > MAX_MESSAGE_TEXT_BYTES {
                return Err("操作参数文本超出长度限制".into());
            }
            if s.chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
            {
                return Err("操作参数包含不允许的控制字符".into());
            }
            reject_forbidden_content(s, true, "操作参数")
        }
        Value::Array(items) => {
            if items.len() > MAX_PROPOSAL_ARGS_ARRAY_LEN {
                return Err("操作参数数组元素过多".into());
            }
            for item in items {
                validate_json_value(item, depth + 1, nodes)?;
            }
            Ok(())
        }
        Value::Object(map) => {
            if map.len() > MAX_PROPOSAL_ARGS_KEYS {
                return Err("操作参数对象键数量过多".into());
            }
            for (k, v) in map {
                validate_arg_key(k)?;
                validate_json_value(v, depth + 1, nodes)?;
            }
            Ok(())
        }
    }
}

fn validate_arg_key(key: &str) -> Result<(), String> {
    if key.is_empty()
        || key.len() > 64
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err("操作参数键名格式无效".into());
    }
    let lower = key.to_ascii_lowercase();
    let compact: String = lower.chars().filter(|c| *c != '_' && *c != '-').collect();
    if FORBIDDEN_ARG_KEYS.contains(&compact.as_str())
        || lower
            .split(['_', '-'])
            .any(|seg| FORBIDDEN_KEY_SEGMENTS.contains(&seg))
    {
        return Err("操作参数不能包含鉴权、配置、路径或二进制字段".into());
    }
    Ok(())
}

fn is_snake_ident(s: &str) -> bool {
    let mut bytes = s.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn reject_forbidden_content(
    text: &str,
    block_paths_and_urls: bool,
    label: &str,
) -> Result<(), String> {
    if contains_data_url(text) {
        return Err(format!("{label}不能包含 data URL 或内联媒体"));
    }
    if contains_secret_or_header(text) {
        return Err(format!("{label}不能包含密钥、凭据或鉴权请求头"));
    }
    if contains_media_or_base64_blob(text) {
        return Err(format!("{label}不能包含编码媒体或大段二进制数据"));
    }
    if block_paths_and_urls && contains_fs_path_or_url(text) {
        return Err(format!("{label}不能包含本机路径或网络地址"));
    }
    Ok(())
}

fn contains_data_url(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut start = 0;
    while let Some(rel) = lower[start..].find("data:") {
        let idx = start + rel;
        let boundary = idx == 0 || !is_ident_byte(bytes[idx - 1]);
        if boundary {
            let rest = lower[idx + 5..].trim_start_matches([' ', '\t']);
            if rest.starts_with(";base64,") || rest.starts_with(',') {
                return true;
            }
            if let Some((mime, _)) = rest.split_once([',', ';']) {
                if let Some((top, sub)) = mime.split_once('/')
                    && !top.is_empty()
                    && !sub.is_empty()
                    && top
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'+' | b'.'))
                    && sub
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'+' | b'.'))
                {
                    return true;
                }
            }
        }
        start = idx + 5;
    }
    false
}

fn contains_secret_or_header(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if lower.contains("-----begin ")
        && (lower.contains("private key")
            || lower.contains("key-----")
            || lower.contains("certificate-----"))
    {
        return true;
    }
    for header in [
        "authorization:",
        "proxy-authorization:",
        "x-api-key:",
        "x-auth-token:",
        "x-access-token:",
        "cookie:",
        "set-cookie:",
    ] {
        if has_boundary_prefix(&lower, header) {
            return true;
        }
    }
    if has_auth_scheme(text, &lower, "bearer", false)
        || has_auth_scheme(text, &lower, "basic", true)
    {
        return true;
    }
    if contains_url_credentials(&lower) {
        return true;
    }
    has_token_prefix(text, &lower, &["sk-"], 8, false)
        || has_token_prefix(
            text,
            &lower,
            &[
                "pk_live_", "pk_test_", "sk_live_", "sk_test_", "rk_live_", "rk_test_",
            ],
            6,
            false,
        )
        || has_token_prefix(
            text,
            &lower,
            &["ghp_", "gho_", "ghu_", "ghs_", "ghr_"],
            16,
            false,
        )
        || has_token_prefix(text, &lower, &["github_pat_"], 16, false)
        || has_token_prefix(
            text,
            &lower,
            &["xoxb-", "xoxp-", "xoxs-", "xoxa-"],
            10,
            false,
        )
        || has_token_prefix(text, &lower, &["hf_"], 16, false)
        || has_token_prefix(text, &lower, &["glpat-"], 12, false)
        || has_token_prefix(text, &lower, &["key-", "rk-", "ak-"], 16, true)
        || has_exact_prefix(text, "AIza", 16, |b| {
            b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')
        })
        || has_exact_prefix(text, "AKIA", 16, |b| {
            b.is_ascii_uppercase() || b.is_ascii_digit()
        })
        || has_exact_prefix(text, "ASIA", 16, |b| {
            b.is_ascii_uppercase() || b.is_ascii_digit()
        })
        || has_jwt(text)
}

fn contains_url_credentials(lower: &str) -> bool {
    let mut start = 0;
    while let Some(rel) = lower[start..].find("://") {
        let auth_start = start + rel + 3;
        let rest = &lower[auth_start..];
        let end = rest
            .find(['/', '?', '#', ' ', '\t', '\r', '\n'])
            .unwrap_or(rest.len());
        if rest[..end].contains('@')
            && rest[..end]
                .split_once('@')
                .is_some_and(|(u, _)| u.contains(':'))
        {
            return true;
        }
        start = auth_start;
    }
    false
}

fn has_boundary_prefix(lower: &str, needle: &str) -> bool {
    let bytes = lower.as_bytes();
    let mut start = 0;
    while let Some(rel) = lower[start..].find(needle) {
        let idx = start + rel;
        let ok = idx == 0 || !is_ident_byte(bytes[idx - 1]);
        if ok && !lower[idx + needle.len()..].trim_start().is_empty() {
            return true;
        }
        start = idx + needle.len();
    }
    false
}

fn has_auth_scheme(raw: &str, lower: &str, scheme: &str, require_credential_shape: bool) -> bool {
    let bytes = lower.as_bytes();
    let mut start = 0;
    while let Some(rel) = lower[start..].find(scheme) {
        let idx = start + rel;
        let end = idx + scheme.len();
        let left_ok = idx == 0 || !is_ident_byte(bytes[idx - 1]);
        if left_ok && end < bytes.len() {
            let sep = bytes[end];
            if matches!(sep, b':' | b' ' | b'\t') {
                let tail = raw[end + 1..].trim_start_matches([' ', '\t']);
                let tok_bytes: Vec<u8> = tail
                    .bytes()
                    .take_while(|b| {
                        b.is_ascii_alphanumeric()
                            || matches!(b, b'.' | b'_' | b'~' | b'+' | b'/' | b'=' | b'-')
                    })
                    .collect();
                let shaped = !require_credential_shape
                    || sep == b':'
                    || tok_bytes
                        .iter()
                        .any(|b| b.is_ascii_digit() || matches!(b, b'=' | b'+' | b'/'))
                    || (tok_bytes.iter().any(u8::is_ascii_uppercase)
                        && tok_bytes.iter().any(u8::is_ascii_lowercase));
                if tok_bytes.len() >= 8 && shaped {
                    return true;
                }
            }
        }
        start = end;
    }
    false
}

fn has_token_prefix(
    raw: &str,
    lower: &str,
    prefixes: &[&str],
    min_rest: usize,
    require_digit: bool,
) -> bool {
    let lbytes = lower.as_bytes();
    for prefix in prefixes {
        let mut start = 0;
        while let Some(rel) = lower[start..].find(prefix) {
            let idx = start + rel;
            let left_ok = idx == 0 || !is_ident_byte(lbytes[idx - 1]);
            if left_ok {
                let rest = &raw[idx + prefix.len()..];
                let taken: Vec<u8> = rest
                    .bytes()
                    .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                    .collect();
                if taken.len() >= min_rest
                    && (!require_digit || taken.iter().any(u8::is_ascii_digit))
                {
                    return true;
                }
            }
            start = idx + prefix.len();
        }
    }
    false
}

fn has_exact_prefix(raw: &str, prefix: &str, min_rest: usize, pred: impl Fn(u8) -> bool) -> bool {
    let bytes = raw.as_bytes();
    let mut start = 0;
    while let Some(rel) = raw[start..].find(prefix) {
        let idx = start + rel;
        let left_ok = idx == 0 || !is_ident_byte(bytes[idx - 1]);
        if left_ok {
            let count = raw[idx + prefix.len()..]
                .bytes()
                .take_while(|&b| pred(b))
                .count();
            if count >= min_rest {
                return true;
            }
        }
        start = idx + prefix.len();
    }
    false
}

fn has_jwt(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    let mut start = 0;
    while let Some(rel) = raw[start..].find("eyJ") {
        let idx = start + rel;
        if idx == 0 || !is_ident_byte(bytes[idx - 1]) {
            let tok_len = raw[idx..]
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
                .count();
            let candidate = &raw[idx..idx + tok_len];
            let mut parts = candidate.split('.');
            if let (Some(h), Some(p), Some(s), None) =
                (parts.next(), parts.next(), parts.next(), parts.next())
                && h.len() >= 12
                && p.len() >= 12
                && p.starts_with("eyJ")
                && s.len() >= 10
            {
                return true;
            }
        }
        start = idx + 3;
    }
    false
}

fn contains_media_or_base64_blob(text: &str) -> bool {
    const MAGIC_PREFIXES: &[&str] = &[
        "iVBORw0KGgo",
        "/9j/",
        "UklGR",
        "SUQz",
        "R0lGOD",
        "GkXfo59ChoEB",
        "AAAAIGZ0eXA",
        "AAAAFGZ0eXA",
        "AAAAGGZ0eXA",
    ];
    let bytes = text.as_bytes();
    for magic in MAGIC_PREFIXES {
        let mut start = 0;
        while let Some(rel) = text[start..].find(magic) {
            let idx = start + rel;
            let left_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
            if left_ok {
                let b64_len = text[idx..]
                    .bytes()
                    .take_while(|b| {
                        b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'_' | b'-')
                    })
                    .count();
                if b64_len >= 20 {
                    return true;
                }
            }
            start = idx + magic.len();
        }
    }

    let mut run = 0usize;
    let mut upper = false;
    let mut lower = false;
    let mut digit = false;
    let mut saw_pad = false;
    for b in bytes {
        if b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=') {
            run += 1;
            upper |= b.is_ascii_uppercase();
            lower |= b.is_ascii_lowercase();
            digit |= b.is_ascii_digit();
            saw_pad |= *b == b'=';
            if (run >= 512 && upper && lower && digit)
                || (run >= 256 && saw_pad && upper && lower && digit)
            {
                return true;
            }
        } else {
            run = 0;
            upper = false;
            lower = false;
            digit = false;
            saw_pad = false;
        }
    }
    false
}

fn contains_fs_path_or_url(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if lower.contains("://") || lower.contains("../") || lower.contains("..\\") {
        return true;
    }
    let trimmed = text.trim_start();
    if trimmed.starts_with('/') || trimmed.starts_with("~/") || trimmed.starts_with("\\\\") {
        return true;
    }
    for prefix in [
        "/users/",
        "/home/",
        "/tmp/",
        "/var/",
        "/etc/",
        "/private/",
        "/opt/",
        "/root/",
        "/proc/",
        "/sys/",
    ] {
        if lower.contains(prefix) {
            return true;
        }
    }
    let bytes = text.as_bytes();
    for i in 0..bytes.len().saturating_sub(2) {
        if bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && matches!(bytes[i + 2], b'\\' | b'/')
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            return true;
        }
    }
    false
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')
}
