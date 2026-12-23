//! Engine-independent contract, DTOs, limits, and safety validators for
//! Paida native creative provider v1 plugins.
//!
//! This crate contains no JS engine, network client, credentials, or app
//! dependencies. Host runtimes execute untrusted scripts against this contract
//! and execute validated request plans in the host network layer.
#![forbid(unsafe_code)]

mod types;
mod validate;

pub use types::{
    HttpMethod, Manifest, ParseKind, PlanPlaceholders, Quote, RequestPlan, TaskResult, TaskState,
};
pub use validate::{
    build_parse_input, parse_bounded_json, parse_models_list, parse_parameters, parse_quote,
    parse_request_plan, parse_task_state, serialize_input, validate_hook_name, validate_json_depth,
    validate_optional_text, validate_provider_id, validate_provider_name, validate_relative_path,
    validate_sha256_hex, validate_source, validate_task_id, with_task_id,
};

use std::time::Duration;

pub type Result<T> = std::result::Result<T, String>;

/// Supported script `globalThis.paida.apiVersion` value.
pub const API_VERSION: u32 = 1;

/// Semantic version of the machine-readable [`CONTRACT_JSON`] specification.
pub const CONTRACT_VERSION: &str = "1.0.0";

/// Machine-readable contract description matching this crate's public API.
pub const CONTRACT_JSON: &str = include_str!("../contract.json");

pub const MAX_SOURCE_BYTES: usize = 128 * 1024;
pub const MAX_INPUT_BYTES: usize = 512 * 1024;
pub const MAX_OUTPUT_BYTES: usize = 512 * 1024;
pub const MAX_JSON_DEPTH: usize = 32;
pub const MAX_MODELS: usize = 256;
pub const MAX_QUERY_ENTRIES: usize = 32;
pub const MAX_PATH_BYTES: usize = 512;
pub const MAX_RUNTIME_MEMORY_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_STACK_BYTES: usize = 256 * 1024;
pub const MAX_EXECUTION_TIME: Duration = Duration::from_millis(500);

/// Known non-hook properties on `globalThis.paida`.
pub const KNOWN_MANIFEST_KEYS: [&str; 6] = [
    "apiVersion",
    "id",
    "name",
    "version",
    "description",
    "models",
];

/// Every hook name recognized by Paida native provider v1.
pub const ALLOWED_HOOKS: [&str; 8] = [
    "modelsRequest",
    "parseModels",
    "parameters",
    "estimate",
    "submit",
    "poll",
    "parse",
    "cancel",
];

/// Hooks required for a full installable provider script (`cancel` is optional).
pub const REQUIRED_HOOKS: [&str; 7] = [
    "modelsRequest",
    "parseModels",
    "parameters",
    "estimate",
    "submit",
    "poll",
    "parse",
];

/// Query keys rejected from provider request plans (case-insensitive).
pub const FORBIDDEN_QUERY_KEYS: &[&str] = &[
    "api_key",
    "api-key",
    "apikey",
    "key",
    "x_api_key",
    "x-api-key",
    "x-goog-api-key",
    "token",
    "access_token",
    "access-token",
    "auth_token",
    "auth-token",
    "id_token",
    "id-token",
    "refresh_token",
    "refresh-token",
    "auth",
    "authorization",
    "bearer",
    "secret",
    "secret_key",
    "secret-key",
    "client_secret",
    "client-secret",
    "private_key",
    "private-key",
    "password",
    "passwd",
    "pwd",
    "credential",
    "credentials",
    "cookie",
    "set-cookie",
    "session",
    "session_id",
    "session-id",
    "signature",
    "sig",
    "x-amz-signature",
    "x-amz-credential",
    "x-amz-security-token",
    "redirect",
    "redirect_uri",
    "redirect_url",
    "callback",
    "callback_url",
    "webhook",
    "next",
    "url",
    "endpoint",
    "base_url",
    "host",
    "proxy",
    "headers",
    "header",
];

/// Query key suffixes rejected from provider request plans (case-insensitive).
pub const FORBIDDEN_QUERY_SUFFIXES: &[&str] = &[
    "_api_key",
    "-api-key",
    "_apikey",
    "-apikey",
    "_token",
    "-token",
    "_secret",
    "-secret",
    "_password",
    "-password",
    "_credential",
    "-credential",
    "_sig",
    "-sig",
    "_signature",
    "-signature",
];

/// Top-level request body keys rejected to prevent transport/auth overrides.
pub const FORBIDDEN_BODY_TOP_KEYS: &[&str] = &[
    "headers",
    "header",
    "authorization",
    "api_key",
    "api-key",
    "apikey",
    "x-api-key",
    "x_api_key",
    "x-goog-api-key",
    "access_token",
    "access-token",
    "refresh_token",
    "refresh-token",
    "id_token",
    "id-token",
    "auth_token",
    "auth-token",
    "bearer",
    "token",
    "secret",
    "secret_key",
    "secret-key",
    "client_secret",
    "client-secret",
    "private_key",
    "private-key",
    "password",
    "passwd",
    "pwd",
    "credential",
    "credentials",
    "cookie",
    "set-cookie",
    "redirect",
    "redirects",
    "follow_redirects",
    "proxy",
    "base_url",
    "endpoint",
    "url",
    "host",
    "timeout",
];

/// Credential-bearing object keys rejected at any nesting depth inside `body`.
pub const FORBIDDEN_BODY_SECRET_KEYS: &[&str] = &[
    "authorization",
    "api_key",
    "api-key",
    "apikey",
    "x-api-key",
    "x_api_key",
    "x-goog-api-key",
    "access_token",
    "access-token",
    "refresh_token",
    "refresh-token",
    "id_token",
    "id-token",
    "auth_token",
    "auth-token",
    "client_secret",
    "client-secret",
    "private_key",
    "private-key",
    "secret_key",
    "secret-key",
    "password",
    "passwd",
    "credential",
    "credentials",
    "cookie",
    "set-cookie",
];
