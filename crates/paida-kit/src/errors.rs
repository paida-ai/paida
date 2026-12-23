//! Structured error classification, 4 KiB bounded error body redaction,
//! 6-class network error mapping, and HTTP probe hints.
use reqwest::StatusCode;
use serde_json::Value;
use std::fmt;

pub const ERROR_BODY_LIMIT: usize = 4096;

/// Distinguishes safe-to-retry explicit rejections from ambiguous outcomes
/// where the remote provider may have accepted and billed the request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Rejected,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenError {
    pub kind: ErrorKind,
    pub code: String,
    pub status: Option<u16>,
    pub message: String,
    pub retry_after_secs: Option<u64>,
}

impl GenError {
    pub fn rejected(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Rejected,
            code: code.into(),
            status: None,
            message: message.into(),
            retry_after_secs: None,
        }
    }
    pub fn unknown(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Unknown,
            code: code.into(),
            status: None,
            message: message.into(),
            retry_after_secs: None,
        }
    }
    pub fn can_retry(&self) -> bool {
        self.kind == ErrorKind::Rejected
    }
}

impl fmt::Display for GenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<GenError> for String {
    fn from(err: GenError) -> Self {
        err.message
    }
}

/// Only `4xx` excluding `408`, `409`, and `429` are definite rejections.
/// Timeouts, conflicts, rate limits, `5xx`, network errors, and parse errors
/// are always `Unknown` and must never trigger automatic POST resubmission.
pub fn is_rejected_status(status: StatusCode) -> bool {
    status.is_client_error() && !matches!(status.as_u16(), 408 | 409 | 429)
}

pub fn parse_retry_after(raw: Option<&str>) -> Option<u64> {
    let val = raw?.trim().parse::<u64>().ok()?;
    Some(val.clamp(1, 60))
}

pub fn probe_hint(status: u16) -> &'static str {
    match status {
        401 => "鉴权失败（401）：请检查 API Key 是否有效、是否过期或请求头名称是否正确",
        402 => "账户额度不足（402）：请前往对应服务商后台核对余额或套餐状态",
        403 => "无访问权限（403）：请确认密钥是否具备该模型或接口权限",
        404 => "接口不存在（404）：请检查基础地址是否遗漏或重复 /v1，或驱动类型是否匹配",
        429 => "请求触发限流（429）：请稍后再试或核对服务商并发配额",
        408 => "服务响应超时（408）：请检查网络连通性，切勿频繁重发",
        500..=599 => "服务端异常（5xx）：请稍后查看对应服务商运行状态",
        _ => "服务未完成请求，请检查服务端状态与参数",
    }
}

/// Map a reqwest/system error message to one of the 6 canonical network codes.
pub fn classify_network_error(raw: &str) -> (&'static str, &'static str) {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("invalid url") || lower.contains("relative url") || lower.contains("bad url")
    {
        ("invalid_url", "服务地址格式无效，请检查协议、主机与路径")
    } else if lower.contains("connection refused") || lower.contains("refused") {
        (
            "connection_refused",
            "连接被拒绝，请确认服务已启动且端口可访问",
        )
    } else if lower.contains("dns")
        || lower.contains("failed to lookup")
        || lower.contains("name or service not known")
        || lower.contains("no such host")
    {
        (
            "dns_not_found",
            "无法解析服务域名，请检查地址拼写或 DNS 设置",
        )
    } else if lower.contains("timed out") || lower.contains("timeout") {
        ("timeout", "连接或响应超时，不会自动重复提交")
    } else if lower.contains("tls")
        || lower.contains("ssl")
        || lower.contains("certificate")
        || lower.contains("handshake")
    {
        ("tls_error", "TLS 安全握手失败，请检查证书链与系统时间")
    } else {
        (
            "network_unreachable",
            "网络不可达或连接中断，请检查网络环境",
        )
    }
}

/// Read up to 4 KiB from an HTTP error body, extract any structured error code,
/// and redact bearer tokens, keys, URLs, and local filesystem paths.
pub fn redact_error_body(raw: &[u8], explicit_secret: Option<&str>) -> (Option<String>, String) {
    let slice = &raw[..raw.len().min(ERROR_BODY_LIMIT)];
    let text = String::from_utf8_lossy(slice);
    let mut code = None;
    let mut message = None;
    if let Ok(val) = serde_json::from_str::<Value>(text.trim()) {
        code = val
            .pointer("/error/code")
            .or_else(|| val.get("code"))
            .or_else(|| val.pointer("/error/type"))
            .and_then(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .or_else(|| v.as_i64().map(|n| n.to_string()))
            });
        message = val
            .pointer("/error/message")
            .or_else(|| val.get("message"))
            .or_else(|| val.get("detail"))
            .and_then(Value::as_str)
            .map(str::to_owned);
    } else if let Some(idx) = text.find("\"code\"") {
        // Recover structured error code even when an error body exceeds 4 KiB.
        let rest = text[idx + 6..].trim_start();
        if let Some(after_colon) = rest.strip_prefix(':').map(str::trim_start) {
            if let Some(quoted) = after_colon.strip_prefix('"') {
                if let Some(end) = quoted.find('"') {
                    code = Some(quoted[..end].to_owned());
                }
            }
        }
    }
    let clean_code = code.map(|c| {
        c.chars()
            .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
            .take(64)
            .collect::<String>()
    });
    let clean_code = clean_code.filter(|c| !c.is_empty());
    let summary = sanitize_text(
        &message.unwrap_or_else(|| text.into_owned()),
        explicit_secret,
    );
    (clean_code, summary)
}

pub fn sanitize_text(input: &str, explicit_secret: Option<&str>) -> String {
    let mut out = input.replace(['\r', '\n', '\t'], " ");
    if let Some(secret) = explicit_secret.map(str::trim).filter(|s| s.len() >= 4) {
        out = out.replace(secret, "[REDACTED]");
    }
    let words: Vec<String> = out
        .split(' ')
        .filter(|w| !w.is_empty())
        .map(redact_token)
        .collect();
    let joined = words.join(" ");
    joined.chars().take(180).collect()
}

fn redact_token(token: &str) -> String {
    let trimmed = token.trim_matches(|c: char| {
        matches!(
            c,
            '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}'
        )
    });
    let lower = trimmed.to_ascii_lowercase();
    if lower == "bearer" {
        return "Bearer".into();
    }
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.contains("://") {
        return "[URL]".into();
    }
    if lower.starts_with("bearer:")
        || lower.starts_with("sk-")
        || lower.starts_with("aiza")
        || lower.starts_with("key-")
        || lower.starts_with("rk-")
        || lower.starts_with("ak-")
        || lower.starts_with("pk_")
    {
        return "[REDACTED]".into();
    }
    if trimmed.starts_with("/Users/")
        || trimmed.starts_with("/home/")
        || trimmed.starts_with("/tmp/")
        || trimmed.starts_with("/var/")
        || trimmed.starts_with("/etc/")
        || trimmed.starts_with("/private/")
        || trimmed.starts_with("\\\\")
        || (trimmed.len() >= 3
            && trimmed.as_bytes()[0].is_ascii_alphabetic()
            && trimmed.as_bytes()[1] == b':'
            && matches!(trimmed.as_bytes()[2], b'\\' | b'/'))
    {
        return "[PATH]".into();
    }
    if trimmed.len() >= 24
        && trimmed.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'=' | b'.' | b'+' | b'/')
        })
        && trimmed.bytes().any(|b| b.is_ascii_digit())
        && trimmed.bytes().any(|b| b.is_ascii_alphabetic())
    {
        return "[REDACTED]".into();
    }
    token.to_owned()
}
