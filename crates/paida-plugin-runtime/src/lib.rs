//! Restricted, data-only Paida native provider v1 QuickJS runtime.
//!
//! Scripts run inside a fresh QuickJS runtime and minimal context per call with
//! no HTTP, filesystem, environment, timers, promises, module loaders, eval
//! intrinsic, host callbacks, credentials, or cross-call state. All request
//! execution and credentialed downloads remain in the host network layer.
mod sandbox;

pub use paida_plugin_spec::{
    ALLOWED_HOOKS, API_VERSION, CONTRACT_JSON, CONTRACT_VERSION, HttpMethod, MAX_EXECUTION_TIME,
    MAX_INPUT_BYTES, MAX_JSON_DEPTH, MAX_MODELS, MAX_OUTPUT_BYTES, MAX_PATH_BYTES,
    MAX_QUERY_ENTRIES, MAX_RUNTIME_MEMORY_BYTES, MAX_SOURCE_BYTES, MAX_STACK_BYTES, Manifest,
    ParseKind, PlanPlaceholders, Quote, REQUIRED_HOOKS, RequestPlan, Result, TaskResult, TaskState,
    parse_models_list, parse_parameters, parse_quote, parse_request_plan, parse_task_state,
    validate_relative_path, validate_task_id,
};

use paida_plugin_spec::{build_parse_input, validate_sha256_hex, with_task_id};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fmt::Write, sync::atomic::AtomicBool};

/// Computes the lowercase SHA-256 hex digest of the exact UTF-8 script source.
pub fn compute_sha256(source: &str) -> String {
    let digest = Sha256::digest(source.as_bytes());
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// Verifies `source` against an exact 64-char lowercase hex SHA-256 digest.
pub fn verify_sha256(source: &str, expected_hex: &str) -> Result<()> {
    validate_sha256_hex(expected_hex)?;
    let actual = compute_sha256(source);
    let mut diff = 0u8;
    for (a, b) in actual.bytes().zip(expected_hex.bytes()) {
        diff |= a ^ b;
    }
    if diff != 0 {
        return Err("插件脚本摘要不一致，已拒绝执行".into());
    }
    Ok(())
}

/// Inspects a provider v1 script in an isolated sandbox and returns its manifest.
pub fn inspect(source: &str) -> Result<Manifest> {
    let stop = AtomicBool::new(false);
    sandbox::run_inspect(source, &stop)
}

/// Verifies the pinned SHA-256 digest before inspecting `source`.
pub fn inspect_pinned(source: &str, expected_sha256: &str) -> Result<Manifest> {
    verify_sha256(source, expected_sha256)?;
    inspect(source)
}

/// Invokes one allowed hook on `globalThis.paida` in a fresh isolated sandbox.
pub fn invoke(source: &str, hook: &str, input: &Value, stop: &AtomicBool) -> Result<Value> {
    sandbox::run_invoke(source, hook, input, stop)
}

/// Verifies the pinned SHA-256 digest before invoking `hook`.
pub fn invoke_pinned(
    source: &str,
    expected_sha256: &str,
    hook: &str,
    input: &Value,
    stop: &AtomicBool,
) -> Result<Value> {
    verify_sha256(source, expected_sha256)?;
    invoke(source, hook, input, stop)
}

/// Runs `modelsRequest` and validates the returned relative GET [`RequestPlan`].
pub fn models_request(source: &str, input: &Value, stop: &AtomicBool) -> Result<RequestPlan> {
    let raw = invoke(source, "modelsRequest", input, stop)?;
    parse_request_plan(&raw, HttpMethod::Get)
}

/// Runs `parseModels` with `{ "data": data }` and validates the returned model array.
pub fn parse_models(source: &str, data: &Value, stop: &AtomicBool) -> Result<Vec<Value>> {
    let payload = serde_json::json!({ "data": data });
    let raw = invoke(source, "parseModels", &payload, stop)?;
    parse_models_list(&raw)
}

/// Runs `parameters` and validates that narrowed metadata is a bounded JSON object.
pub fn parameters(source: &str, input: &Value, stop: &AtomicBool) -> Result<Value> {
    let raw = invoke(source, "parameters", input, stop)?;
    parse_parameters(&raw)
}

/// Runs `estimate` and validates the returned [`Quote`] or `null`.
pub fn estimate(source: &str, input: &Value, stop: &AtomicBool) -> Result<Option<Quote>> {
    let raw = invoke(source, "estimate", input, stop)?;
    parse_quote(&raw)
}

/// Runs `submit` and validates the returned relative POST [`RequestPlan`].
pub fn submit(source: &str, input: &Value, stop: &AtomicBool) -> Result<RequestPlan> {
    let raw = invoke(source, "submit", input, stop)?;
    parse_request_plan(&raw, HttpMethod::Post)
}

/// Runs `poll` with `taskId` injected and validates the returned GET [`RequestPlan`].
pub fn poll(source: &str, task_id: &str, input: &Value, stop: &AtomicBool) -> Result<RequestPlan> {
    let payload = with_task_id(task_id, input)?;
    let raw = invoke(source, "poll", &payload, stop)?;
    parse_request_plan(&raw, HttpMethod::Get)
}

/// Runs `parse` with `{ "data", "kind", "taskId"? }` and validates the returned [`TaskState`].
pub fn parse(
    source: &str,
    data: &Value,
    kind: ParseKind,
    task_id: Option<&str>,
    stop: &AtomicBool,
) -> Result<TaskState> {
    let payload = build_parse_input(data, kind, task_id)?;
    let raw = invoke(source, "parse", &payload, stop)?;
    parse_task_state(&raw)
}

/// Runs optional `cancel` with `taskId` injected and validates the returned DELETE [`RequestPlan`].
pub fn cancel(
    source: &str,
    task_id: &str,
    input: &Value,
    stop: &AtomicBool,
) -> Result<RequestPlan> {
    let payload = with_task_id(task_id, input)?;
    let raw = invoke(source, "cancel", &payload, stop)?;
    parse_request_plan(&raw, HttpMethod::Delete)
}
