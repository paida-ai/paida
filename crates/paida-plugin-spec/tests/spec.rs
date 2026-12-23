//! Contract consistency and engine-independent safety validation tests.
use paida_plugin_spec::{
    ALLOWED_HOOKS, API_VERSION, CONTRACT_JSON, CONTRACT_VERSION, FORBIDDEN_BODY_SECRET_KEYS,
    FORBIDDEN_BODY_TOP_KEYS, FORBIDDEN_QUERY_KEYS, FORBIDDEN_QUERY_SUFFIXES, HttpMethod,
    KNOWN_MANIFEST_KEYS, MAX_EXECUTION_TIME, MAX_INPUT_BYTES, MAX_JSON_DEPTH, MAX_MODELS,
    MAX_OUTPUT_BYTES, MAX_PATH_BYTES, MAX_QUERY_ENTRIES, MAX_RUNTIME_MEMORY_BYTES,
    MAX_SOURCE_BYTES, MAX_STACK_BYTES, Manifest, ParseKind, REQUIRED_HOOKS, TaskResult, TaskState,
    parse_models_list, parse_quote, parse_request_plan, parse_task_state, validate_provider_id,
    validate_relative_path, validate_sha256_hex, validate_task_id,
};
use serde_json::{Value, json};

fn str_array(val: &Value) -> Vec<&str> {
    val.as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect()
}

#[test]
fn contract_json_matches_rust_constants() {
    let contract: Value = serde_json::from_str(CONTRACT_JSON).unwrap();
    assert_eq!(contract["contractVersion"], CONTRACT_VERSION);
    assert_eq!(contract["apiVersion"], API_VERSION);

    let limits = &contract["limits"];
    assert_eq!(limits["maxSourceBytes"], MAX_SOURCE_BYTES);
    assert_eq!(limits["maxInputBytes"], MAX_INPUT_BYTES);
    assert_eq!(limits["maxOutputBytes"], MAX_OUTPUT_BYTES);
    assert_eq!(limits["maxJsonDepth"], MAX_JSON_DEPTH);
    assert_eq!(limits["maxModels"], MAX_MODELS);
    assert_eq!(limits["maxQueryEntries"], MAX_QUERY_ENTRIES);
    assert_eq!(limits["maxPathBytes"], MAX_PATH_BYTES);
    assert_eq!(limits["maxRuntimeMemoryBytes"], MAX_RUNTIME_MEMORY_BYTES);
    assert_eq!(limits["maxStackBytes"], MAX_STACK_BYTES);
    assert_eq!(
        limits["maxExecutionTimeMs"],
        MAX_EXECUTION_TIME.as_millis() as u64
    );

    assert_eq!(str_array(&contract["hooks"]["allowed"]), ALLOWED_HOOKS);
    assert_eq!(str_array(&contract["hooks"]["required"]), REQUIRED_HOOKS);
    assert_eq!(str_array(&contract["hooks"]["optional"]), ["cancel"]);
    assert_eq!(str_array(&contract["hooks"]["nullable"]), ["estimate"]);
    assert_eq!(
        str_array(&contract["manifest"]["knownKeys"]),
        KNOWN_MANIFEST_KEYS
    );

    assert_eq!(
        str_array(&contract["requestPlan"]["forbiddenQueryKeys"]),
        FORBIDDEN_QUERY_KEYS
    );
    assert_eq!(
        str_array(&contract["requestPlan"]["forbiddenQuerySuffixes"]),
        FORBIDDEN_QUERY_SUFFIXES
    );
    assert_eq!(
        str_array(&contract["requestPlan"]["forbiddenBodyTopKeys"]),
        FORBIDDEN_BODY_TOP_KEYS
    );
    assert_eq!(
        str_array(&contract["requestPlan"]["forbiddenBodySecretKeys"]),
        FORBIDDEN_BODY_SECRET_KEYS
    );
}

#[test]
fn dto_roundtrips_and_placeholders() {
    let manifest = Manifest {
        api_version: API_VERSION,
        id: "demo-provider".into(),
        name: "Demo".into(),
        version: Some("1.0.0".into()),
        description: None,
        models: vec![json!({ "id": "m1" })],
        hooks: REQUIRED_HOOKS.map(String::from).into(),
        sha256: "a".repeat(64),
    };
    assert!(manifest.missing_required_hooks().is_empty());
    assert!(manifest.has_hook("submit"));
    assert!(!manifest.has_hook("cancel"));

    let plan = parse_request_plan(
        &json!({
            "path": "images/edits",
            "method": "POST",
            "body": {
                "prompt": "restore corner",
                "max_tokens": 256,
                "images": [{ "$image": 1 }, { "$image": 0 }, { "$image": 1 }],
                "mask": { "$mask": true }
            }
        }),
        HttpMethod::Post,
    )
    .unwrap();
    let ph = plan.placeholders();
    assert_eq!(ph.images, vec![0, 1]);
    assert!(ph.mask);

    assert_eq!(ParseKind::Submit.as_str(), "submit");
    assert_eq!(ParseKind::Poll.as_str(), "poll");

    let states = [
        TaskState::Pending {
            task_id: "job_1".into(),
            progress: Some(42),
        },
        TaskState::Succeeded(TaskResult::Url("https://cdn.example.invalid/a.png".into())),
        TaskState::Succeeded(TaskResult::Base64("data:image/png;base64,AQID".into())),
        TaskState::Failed,
    ];
    for state in states {
        let wire = serde_json::to_value(&state).unwrap();
        let back: TaskState = serde_json::from_value(wire).unwrap();
        assert_eq!(back, state);
    }
    assert!(parse_quote(&json!(null)).unwrap().is_none());
}

#[test]
fn rejects_secret_bearing_configs_and_unsafe_values() {
    for bad_id in ["", ".", "..", "bad/id", "a".repeat(65).as_str()] {
        assert!(validate_provider_id(bad_id).is_err(), "id: {bad_id}");
    }
    for bad_task in ["", ".", "..", "../a", "a/b"] {
        assert!(validate_task_id(bad_task).is_err(), "task: {bad_task}");
    }
    for bad_hex in ["", "not-hex", &"A".repeat(64), &"a".repeat(63)] {
        assert!(validate_sha256_hex(bad_hex).is_err(), "hex: {bad_hex}");
    }
    assert!(validate_relative_path("models/item:predict").is_ok());
    assert!(validate_relative_path("models/item:a:b").is_err());

    for bad_query in [
        json!({ "api-key": "SYNTHETIC_MARKER" }),
        json!({ "x-goog-api-key": "SYNTHETIC_MARKER" }),
        json!({ "custom-token": "SYNTHETIC_MARKER" }),
        json!({ "client-secret": "SYNTHETIC_MARKER" }),
        json!({ "cookie": "SYNTHETIC_MARKER" }),
        json!({ "signed_sig": "SYNTHETIC_MARKER" }),
        json!({ "filter": "Basic SYNTHETIC_MARKER" }),
        json!({ "filter": "Bearer SYNTHETIC_MARKER" }),
        json!({ "next": "vbscript:msgbox(1)" }),
    ] {
        assert!(
            parse_request_plan(
                &json!({ "path": "models", "method": "GET", "query": bad_query }),
                HttpMethod::Get
            )
            .is_err(),
            "query should be rejected: {bad_query}"
        );
    }

    for bad_body in [
        json!({ "headers": { "x-test": "1" } }),
        json!({ "api-key": "SYNTHETIC_MARKER" }),
        json!({ "x-goog-api-key": "SYNTHETIC_MARKER" }),
        json!({ "timeout": 1 }),
        json!({ "options": { "api_key": "SYNTHETIC_MARKER" } }),
    ] {
        assert!(
            parse_request_plan(
                &json!({ "path": "images/generations", "method": "POST", "body": bad_body }),
                HttpMethod::Post
            )
            .is_err(),
            "body should be rejected: {bad_body}"
        );
    }

    // Non-credential nested field named `headers` (e.g. table data) remains allowed.
    assert!(
        parse_request_plan(
            &json!({ "path": "images/generations", "method": "POST", "body": { "nested": { "headers": ["a"] } } }),
            HttpMethod::Post
        )
        .is_ok()
    );

    for bad_nested_secret in [
        json!({ "options": { "authorization": "SYNTHETIC_MARKER" } }),
        json!({ "options": { "credentials": { "mode": "override" } } }),
        json!({ "options": { "cookie": "SYNTHETIC_MARKER" } }),
        json!({ "options": { "private_key": "SYNTHETIC_MARKER" } }),
    ] {
        assert!(
            parse_request_plan(
                &json!({ "path": "images/generations", "method": "POST", "body": bad_nested_secret }),
                HttpMethod::Post
            )
            .is_err(),
            "nested secret should be rejected: {bad_nested_secret}"
        );
    }

    for bad_data_url in [
        "data:image/svg+xml;base64,PHN2Zz4=",
        "data:image/html;base64,AQID",
        "data:image/png;charset=utf-8;base64,AQID",
        "data:image/xml;base64,AQID",
    ] {
        assert!(
            parse_task_state(&json!({ "state": "succeeded", "base64": bad_data_url })).is_err(),
            "data URL should be rejected: {bad_data_url}"
        );
    }

    let dup_models = json!([{ "id": "m1" }, { "id": "m1" }]);
    assert!(parse_models_list(&dup_models).is_err());
}
