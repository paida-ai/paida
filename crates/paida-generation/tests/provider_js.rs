//! Integration tests for Paida's restricted native provider v1 JS engine.
use paida_generation::{
    ModelEntry, ModelModality,
    provider_js::{
        self, ALLOWED_HOOKS, HttpMethod, MAX_INPUT_BYTES, MAX_JSON_DEPTH, MAX_MODELS,
        MAX_OUTPUT_BYTES, MAX_QUERY_ENTRIES, MAX_SOURCE_BYTES, ParseKind, REQUIRED_HOOKS,
        TaskResult, TaskState,
    },
    sha256_hex,
};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const EXAMPLE_JS: &str = include_str!("../../../plugins/creative-provider/provider.js");

fn minimal_script(body: &str) -> String {
    format!(
        r#"globalThis.paida = {{
            apiVersion: 1,
            id: "test-provider",
            name: "Test Provider",
            models: [],
            {body}
        }};"#
    )
}

#[test]
fn example_script_inspects_with_all_modalities_and_pinned_digest() {
    let manifest = provider_js::inspect(EXAMPLE_JS).unwrap();
    assert_eq!(manifest.api_version, 1);
    assert_eq!(manifest.id, "paida-generic-demo");
    assert_eq!(manifest.name, "Generic Provider v1 Example");
    assert_eq!(manifest.version.as_deref(), Some("1.0.0"));
    assert!(manifest.description.is_some());
    assert!(manifest.missing_required_hooks().is_empty());
    assert_eq!(manifest.hooks, ALLOWED_HOOKS.map(String::from));
    assert_eq!(manifest.sha256, provider_js::compute_sha256(EXAMPLE_JS));

    let ids: Vec<&str> = manifest
        .models
        .iter()
        .filter_map(|m| m.get("id").and_then(Value::as_str))
        .collect();
    assert_eq!(
        ids,
        vec![
            "generic-image-v1",
            "generic-video-v1",
            "generic-speech-v1",
            "generic-sfx-v1",
            "generic-music-v1",
        ]
    );
    let speech = &manifest.models[2];
    assert_eq!(speech["modality"], "audio");
    assert_eq!(speech["capabilities"], json!(["speech"]));
    assert!(speech["voices"].as_array().unwrap().len() >= 3);
    let video = &manifest.models[1];
    assert_eq!(video["modality"], "video");
    assert!(!video["video_profiles"].as_array().unwrap().is_empty());

    let pinned = provider_js::inspect_pinned(EXAMPLE_JS, &manifest.sha256).unwrap();
    assert_eq!(pinned, manifest);
}

#[test]
fn digest_pinning_rejects_tampering_before_execution() {
    let digest = provider_js::compute_sha256(EXAMPLE_JS);
    let tampered = format!("{EXAMPLE_JS}\n ");
    let stop = AtomicBool::new(false);
    assert!(provider_js::verify_sha256(&tampered, &digest).is_err());
    assert!(provider_js::verify_sha256(EXAMPLE_JS, &digest.to_ascii_uppercase()).is_err());
    assert!(provider_js::verify_sha256(EXAMPLE_JS, "not-hex").is_err());
    assert!(provider_js::inspect_pinned(&tampered, &digest).is_err());
    assert!(
        provider_js::invoke_pinned(&tampered, &digest, "modelsRequest", &json!({}), &stop).is_err()
    );

    // Tampered infinite-loop source must be rejected immediately by digest check.
    let loop_src = minimal_script("submit() { while (true) {} }");
    let start = Instant::now();
    assert!(provider_js::invoke_pinned(&loop_src, &digest, "submit", &json!({}), &stop).is_err());
    assert!(start.elapsed() < Duration::from_millis(100));
}

#[test]
fn example_script_runs_complete_catalog_pricing_and_task_lifecycle() {
    let stop = AtomicBool::new(false);

    // 1. modelsRequest + parseModels
    let list_plan =
        provider_js::models_request(EXAMPLE_JS, &json!({ "modality": "audio" }), &stop).unwrap();
    assert_eq!(list_plan.method, HttpMethod::Get);
    assert_eq!(list_plan.path, "models");
    assert_eq!(
        list_plan.query.get("modality").map(String::as_str),
        Some("audio")
    );
    assert!(list_plan.body.is_none());

    let catalog = provider_js::parse_models(
        EXAMPLE_JS,
        &json!({
            "data": [
                { "id": "cat-img", "modality": "image", "capabilities": ["image"] },
                { "id": "cat-missing-caps", "modality": "image" },
                { "id": "cat-tts", "modality": "audio", "capabilities": ["speech"], "voices": ["v1"] }
            ]
        }),
        &stop,
    )
    .unwrap();
    assert_eq!(catalog.len(), 2);
    assert_eq!(catalog[0]["id"], "cat-img");
    assert_eq!(catalog[0]["source"], "catalog");
    assert_eq!(catalog[1]["voices"], json!(["v1"]));

    // 2. parameters narrowing
    let vid_params = provider_js::parameters(
        EXAMPLE_JS,
        &json!({
            "model": "generic-video-v1",
            "capability": "first_last_frame",
            "seconds": 5,
            "resolution": "1080p"
        }),
        &stop,
    )
    .unwrap();
    assert_eq!(vid_params["max_input_images"], 2);
    assert_eq!(vid_params["aspect_ratios"], json!(["16:9", "9:16"]));
    assert_eq!(vid_params["supports_audio_toggle"], true);

    let speech_params = provider_js::parameters(
        EXAMPLE_JS,
        &json!({ "model": "generic-speech-v1", "capability": "speech" }),
        &stop,
    )
    .unwrap();
    assert!(
        speech_params["voices"]
            .as_array()
            .unwrap()
            .contains(&json!("bright_narrator"))
    );

    // 3. estimate pricing across all modalities + unknown model -> None
    let img_q = provider_js::estimate(
        EXAMPLE_JS,
        &json!({ "model": "generic-image-v1", "resolution": "2K", "count": 2 }),
        &stop,
    )
    .unwrap()
    .unwrap();
    assert!((img_q.amount - 0.12).abs() < 1e-6);
    assert_eq!(img_q.unit, "USD");

    let vid_q = provider_js::estimate(
        EXAMPLE_JS,
        &json!({ "model": "generic-video-v1", "seconds": 5, "resolution": "1080p", "generate_audio": true }),
        &stop,
    )
    .unwrap()
    .unwrap();
    assert!((vid_q.amount - 0.70).abs() < 1e-6);

    let speech_q = provider_js::estimate(
        EXAMPLE_JS,
        &json!({ "model": "generic-speech-v1", "capability": "speech", "prompt": "Hello world" }),
        &stop,
    )
    .unwrap()
    .unwrap();
    assert!(speech_q.amount > 0.0);

    let sfx_q = provider_js::estimate(
        EXAMPLE_JS,
        &json!({ "model": "generic-sfx-v1", "capability": "sound_effect", "seconds": 5 }),
        &stop,
    )
    .unwrap()
    .unwrap();
    assert!((sfx_q.amount - 0.02).abs() < 1e-6);

    let music_q = provider_js::estimate(
        EXAMPLE_JS,
        &json!({ "model": "generic-music-v1", "capability": "music", "seconds": 30 }),
        &stop,
    )
    .unwrap()
    .unwrap();
    assert!((music_q.amount - 0.15).abs() < 1e-6);

    assert!(
        provider_js::estimate(EXAMPLE_JS, &json!({ "model": "nonexistent" }), &stop)
            .unwrap()
            .is_none()
    );

    // 4. submit plans & placeholders
    let inpaint = provider_js::submit(
        EXAMPLE_JS,
        &json!({
            "model": "generic-image-v1",
            "capability": "inpaint",
            "prompt": "restore corner",
            "image_count": 2
        }),
        &stop,
    )
    .unwrap();
    assert_eq!(inpaint.method, HttpMethod::Post);
    assert_eq!(inpaint.path, "images/edits");
    let ph = inpaint.placeholders();
    assert_eq!(ph.images, vec![0, 1]);
    assert!(ph.mask);

    let flf = provider_js::submit(
        EXAMPLE_JS,
        &json!({
            "model": "generic-video-v1",
            "capability": "first_last_frame",
            "prompt": "slow pan",
            "seconds": 5,
            "resolution": "1080p",
            "generate_audio": true
        }),
        &stop,
    )
    .unwrap();
    assert_eq!(flf.path, "videos/generations");
    assert_eq!(flf.placeholders().images, vec![0, 1]);
    assert!(!flf.placeholders().mask);

    for (model, cap, expected_path) in [
        ("generic-speech-v1", "speech", "audio/speech"),
        ("generic-sfx-v1", "sound_effect", "audio/sound-effects"),
        ("generic-music-v1", "music", "audio/music"),
    ] {
        let p = provider_js::submit(
            EXAMPLE_JS,
            &json!({ "model": model, "capability": cap, "prompt": "synthetic" }),
            &stop,
        )
        .unwrap();
        assert_eq!(p.method, HttpMethod::Post);
        assert_eq!(p.path, expected_path);
    }

    // 5. submit parse -> poll -> progress -> succeeded (url + base64) -> failed -> cancel
    let submitted = provider_js::parse(
        EXAMPLE_JS,
        &json!({ "id": "job_001", "status": "queued" }),
        ParseKind::Submit,
        None,
        &stop,
    )
    .unwrap();
    assert_eq!(
        submitted,
        TaskState::Pending {
            task_id: "job_001".into(),
            progress: None,
        }
    );

    let poll_plan = provider_js::poll(EXAMPLE_JS, "job_001", &json!({}), &stop).unwrap();
    assert_eq!(poll_plan.method, HttpMethod::Get);
    assert_eq!(poll_plan.path, "tasks/job_001");

    let progressing = provider_js::parse(
        EXAMPLE_JS,
        &json!({ "task_id": "job_001", "status": "processing", "progress": 64 }),
        ParseKind::Poll,
        Some("job_001"),
        &stop,
    )
    .unwrap();
    assert_eq!(
        progressing,
        TaskState::Pending {
            task_id: "job_001".into(),
            progress: Some(64),
        }
    );

    let img_url = provider_js::parse(
        EXAMPLE_JS,
        &json!({ "status": "succeeded", "data": [{ "url": "https://cdn.example.invalid/img.png" }] }),
        ParseKind::Poll,
        Some("job_001"),
        &stop,
    )
    .unwrap();
    assert_eq!(
        img_url,
        TaskState::Succeeded(TaskResult::Url(
            "https://cdn.example.invalid/img.png".into()
        ))
    );

    let vid_url = provider_js::parse(
        EXAMPLE_JS,
        &json!({ "status": "completed", "video_url": "https://cdn.example.invalid/v.mp4" }),
        ParseKind::Poll,
        Some("job_001"),
        &stop,
    )
    .unwrap();
    assert_eq!(
        vid_url,
        TaskState::Succeeded(TaskResult::Url("https://cdn.example.invalid/v.mp4".into()))
    );

    let speech_b64 = provider_js::parse(
        EXAMPLE_JS,
        &json!({ "status": "succeeded", "audio_base64": "AQIDBA==" }),
        ParseKind::Submit,
        None,
        &stop,
    )
    .unwrap();
    assert_eq!(
        speech_b64,
        TaskState::Succeeded(TaskResult::Base64("AQIDBA==".into()))
    );

    let sfx_url = provider_js::parse(
        EXAMPLE_JS,
        &json!({ "status": "done", "output": { "audio_url": "https://cdn.example.invalid/sfx.wav" } }),
        ParseKind::Poll,
        Some("job_002"),
        &stop,
    )
    .unwrap();
    assert_eq!(
        sfx_url,
        TaskState::Succeeded(TaskResult::Url(
            "https://cdn.example.invalid/sfx.wav".into()
        ))
    );

    let music_b64 = provider_js::parse(
        EXAMPLE_JS,
        &json!({ "status": "finished", "assets": [{ "base64": "SUQzAw==" }] }),
        ParseKind::Poll,
        Some("job_003"),
        &stop,
    )
    .unwrap();
    assert_eq!(
        music_b64,
        TaskState::Succeeded(TaskResult::Base64("SUQzAw==".into()))
    );

    let failed = provider_js::parse(
        EXAMPLE_JS,
        &json!({ "status": "failed", "error": "internal secret detail" }),
        ParseKind::Poll,
        Some("job_001"),
        &stop,
    )
    .unwrap();
    assert_eq!(failed, TaskState::Failed);

    let cancel_plan = provider_js::cancel(EXAMPLE_JS, "job_001", &json!({}), &stop).unwrap();
    assert_eq!(cancel_plan.method, HttpMethod::Delete);
    assert_eq!(cancel_plan.path, "tasks/job_001");
}

#[test]
fn cancellation_and_dead_loops_terminate_safely() {
    let pre_cancelled = AtomicBool::new(true);
    let err =
        provider_js::invoke(EXAMPLE_JS, "modelsRequest", &json!({}), &pre_cancelled).unwrap_err();
    assert!(err.contains("取消"), "unexpected error: {err}");

    // Concurrent cancellation interrupts a tight infinite loop promptly.
    let loop_src = minimal_script("submit() { while (true) {} }");
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let handle = thread::spawn(move || {
        thread::sleep(Duration::from_millis(40));
        flag.store(true, Ordering::Release);
    });
    let start = Instant::now();
    let err = provider_js::invoke(&loop_src, "submit", &json!({}), &stop).unwrap_err();
    handle.join().unwrap();
    assert!(err.contains("取消"), "unexpected error: {err}");
    assert!(start.elapsed() < Duration::from_millis(450));

    // Timeout catches dead loops in eval, hook, getter, toJSON, and regex backtracking.
    let cases = [
        "while (true) {}",
        &minimal_script("submit() { while (true) {} }"),
        &minimal_script("submit() { return { get x() { while (true) {} } }; }"),
        &minimal_script("submit() { return { toJSON() { while (true) {} } }; }"),
        "globalThis.paida = { apiVersion: 1, get id() { while (true) {} }, name: 'T', models: [] };",
        &minimal_script(r#"submit() { return { ok: /(a+)+$/.test("a".repeat(36) + "!") }; }"#),
    ];
    let never_stop = AtomicBool::new(false);
    for (idx, src) in cases.iter().enumerate() {
        let res = if idx == 0 || idx == 4 {
            provider_js::inspect(src).map(|_| Value::Null)
        } else {
            provider_js::invoke(src, "submit", &json!({}), &never_stop)
        };
        let err = res.unwrap_err();
        assert!(
            err.contains("超时"),
            "case {idx} expected timeout, got: {err}"
        );
    }
}

#[test]
fn enforces_size_depth_memory_stack_and_json_value_limits() {
    let stop = AtomicBool::new(false);

    // Source > 128 KiB
    let huge_src = format!("// {}", "a".repeat(MAX_SOURCE_BYTES));
    assert!(
        provider_js::inspect(&huge_src)
            .unwrap_err()
            .contains("128 KiB")
    );

    // Source with NUL byte
    assert!(
        provider_js::inspect("globalThis.paida = {};\0")
            .unwrap_err()
            .contains("空字符")
    );

    // Input > MAX_INPUT_BYTES
    let big_input = json!({ "prompt": "x".repeat(MAX_INPUT_BYTES) });
    assert!(
        provider_js::invoke(EXAMPLE_JS, "estimate", &big_input, &stop)
            .unwrap_err()
            .contains("输入超出")
    );

    // Input depth > MAX_JSON_DEPTH
    let mut deep = json!(1);
    for _ in 0..(MAX_JSON_DEPTH + 2) {
        deep = json!({ "a": deep });
    }
    assert!(
        provider_js::invoke(EXAMPLE_JS, "estimate", &deep, &stop)
            .unwrap_err()
            .contains("层级")
    );

    // Output > MAX_OUTPUT_BYTES
    let big_out = minimal_script(&format!(
        "parameters() {{ return {{ blob: 'x'.repeat({}) }}; }}",
        MAX_OUTPUT_BYTES + 16
    ));
    assert!(
        provider_js::invoke(&big_out, "parameters", &json!({}), &stop)
            .unwrap_err()
            .contains("输出超出")
    );

    // Output depth > MAX_JSON_DEPTH
    let deep_out = minimal_script(&format!(
        "parameters() {{ let v = 1; for (let i = 0; i < {}; i++) v = {{ a: v }}; return v; }}",
        MAX_JSON_DEPTH + 2
    ));
    assert!(
        provider_js::invoke(&deep_out, "parameters", &json!({}), &stop)
            .unwrap_err()
            .contains("层级")
    );

    // Memory limit
    let oom = minimal_script(
        "parameters() { let a = []; for (let i = 0; i < 10000; i++) a.push('x'.repeat(8192)); return { n: a.length }; }",
    );
    let oom_err = provider_js::invoke(&oom, "parameters", &json!({}), &stop).unwrap_err();
    assert!(
        oom_err.contains("内存"),
        "expected memory error, got: {oom_err}"
    );

    // Stack overflow
    let rec =
        minimal_script("parameters() { function f() { return f() + 1; } return { n: f() }; }");
    assert!(
        provider_js::invoke(&rec, "parameters", &json!({}), &stop)
            .unwrap_err()
            .contains("调用栈")
    );

    // Circular object, non-finite numbers, BigInt, undefined, function values
    let bad_returns = [
        (
            "parameters() { const o = {}; o.self = o; return o; }",
            "TypeError",
        ),
        ("parameters() { return { n: NaN }; }", "非有限"),
        ("parameters() { return { n: Infinity }; }", "非有限"),
        ("parameters() { return { n: -Infinity }; }", "非有限"),
        (
            "parameters() { return { toJSON() { return { n: NaN }; } }; }",
            "非有限",
        ),
        ("parameters() { return { b: 1n }; }", "不支持"),
        ("parameters() { return undefined; }", "JSON"),
        ("parameters() { return { f() {} }; }", "不支持"),
    ];
    for (body, expected) in bad_returns {
        let src = minimal_script(body);
        let err = provider_js::invoke(&src, "parameters", &json!({}), &stop).unwrap_err();
        assert!(
            err.contains(expected),
            "expected '{expected}' for {body}, got: {err}"
        );
    }
}

#[test]
fn isolates_invocations_and_blocks_host_capabilities_and_error_echoing() {
    let stop = AtomicBool::new(false);

    // Pollute globals and prototypes in invocation 1; verify invocation 2 is clean.
    let pollute = minimal_script(
        r#"parameters() {
            globalThis.leaked = "contaminated";
            Object.prototype.injected = "polluted";
            Array.prototype.injected = "polluted";
            JSON.stringify = () => '{"hijacked":true}';
            return { ok: true };
        }"#,
    );
    assert_eq!(
        provider_js::invoke(&pollute, "parameters", &json!({}), &stop).unwrap(),
        json!({ "ok": true })
    );

    let probe_clean = minimal_script(
        r#"parameters() {
            return {
                hasLeaked: "leaked" in globalThis,
                hasObjProto: "injected" in ({}),
                hasArrProto: "injected" in ([]),
                jsonWorks: JSON.stringify({ a: 1 }) === '{"a":1}'
            };
        }"#,
    );
    assert_eq!(
        provider_js::invoke(&probe_clean, "parameters", &json!({}), &stop).unwrap(),
        json!({
            "hasLeaked": false,
            "hasObjProto": false,
            "hasArrProto": false,
            "jsonWorks": true
        })
    );

    // Verify no OS, network, timer, promise, clock, proxy, or eval globals exist.
    let globals_probe = minimal_script(
        r#"parameters() {
            const names = [
                "process", "require", "fetch", "XMLHttpRequest", "WebSocket",
                "fs", "Deno", "Bun", "eval", "setTimeout", "setInterval",
                "Promise", "AsyncDisposableStack", "queueMicrotask",
                "Date", "performance", "Proxy", "WeakRef",
                "ArrayBuffer", "Uint8Array", "SharedArrayBuffer"
            ];
            const present = names.filter((n) => typeof globalThis[n] !== "undefined");
            let directEvalBlocked = false;
            try { eval("1 + 1"); } catch (_) { directEvalBlocked = true; }
            let indirectEvalBlocked = false;
            try { (0, eval)("1 + 1"); } catch (_) { indirectEvalBlocked = true; }
            let fnEvalBlocked = false;
            try { Function("return 1")(); } catch (_) { fnEvalBlocked = true; }
            let ctorEvalBlocked = false;
            try { (() => {}).constructor("return 1")(); } catch (_) { ctorEvalBlocked = true; }
            let genEvalBlocked = false;
            try { (function*(){}).constructor("yield 1"); } catch (_) { genEvalBlocked = true; }
            let asyncEvalBlocked = false;
            try { (async function(){}).constructor("return 1"); } catch (_) { asyncEvalBlocked = true; }
            let asyncGenEvalBlocked = false;
            try { (async function*(){}).constructor("yield 1"); } catch (_) { asyncGenEvalBlocked = true; }
            return {
                present,
                directEvalBlocked,
                indirectEvalBlocked,
                fnEvalBlocked,
                ctorEvalBlocked,
                genEvalBlocked,
                asyncEvalBlocked,
                asyncGenEvalBlocked
            };
        }"#,
    );
    assert_eq!(
        provider_js::invoke(&globals_probe, "parameters", &json!({}), &stop).unwrap(),
        json!({
            "present": [],
            "directEvalBlocked": true,
            "indirectEvalBlocked": true,
            "fnEvalBlocked": true,
            "ctorEvalBlocked": true,
            "genEvalBlocked": true,
            "asyncEvalBlocked": true,
            "asyncGenEvalBlocked": true
        })
    );

    // Dynamic import() and async hooks fail cleanly without draining promises or touching fs.
    let import_probe = minimal_script(r#"parameters() { return import("./secret.js"); }"#);
    assert!(
        provider_js::invoke(&import_probe, "parameters", &json!({}), &stop)
            .unwrap_err()
            .contains("不支持")
    );
    let async_ret = minimal_script("async parameters() { return { ok: true }; }");
    assert!(
        provider_js::invoke(&async_ret, "parameters", &json!({}), &stop)
            .unwrap_err()
            .contains("不支持")
    );
    let nested_promise = minimal_script(r#"parameters() { return { p: import("./secret.js") }; }"#);
    assert!(
        provider_js::invoke(&nested_promise, "parameters", &json!({}), &stop)
            .unwrap_err()
            .contains("不支持")
    );

    // Unknown hook name rejected in invoke and inspect.
    assert!(provider_js::invoke(EXAMPLE_JS, "fetch", &json!({}), &stop).is_err());
    let extra_fn = minimal_script("execute() { return 1; }");
    assert!(provider_js::inspect(&extra_fn).is_err());

    // Thrown secret strings and Error messages are never echoed.
    let secret = "MOCK_SENSITIVE_MARKER_98765";
    let throw_err = minimal_script(&format!(r#"submit() {{ throw new Error("{secret}"); }}"#));
    let err = provider_js::invoke(&throw_err, "submit", &json!({}), &stop).unwrap_err();
    assert!(!err.contains(secret), "secret leaked in error: {err}");
    let throw_str = minimal_script(&format!(r#"submit() {{ throw "{secret}"; }}"#));
    let err = provider_js::invoke(&throw_str, "submit", &json!({}), &stop).unwrap_err();
    assert!(!err.contains(secret), "secret leaked in error: {err}");
}

#[test]
fn rejects_unsafe_plans_queries_bodies_states_quotes_and_manifests() {
    // Unsafe paths
    for bad_path in [
        "",
        "/images/generations",
        "//evil.example/a",
        "https://evil.example/a",
        "http://127.0.0.1/a",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "C:\\windows\\system32",
        "~/secret",
        "user:pass@host/a",
        "models?api_key=abc",
        "models#frag",
        "a\\b",
        "../secret",
        "a/../b",
        "./models",
        "models/",
        "a//b",
        "%2e%2e/secret",
        "a%2fb",
        "models/a:b:c",
        "models/:bad",
        "models/a b",
    ] {
        assert!(
            provider_js::parse_request_plan(
                &json!({ "path": bad_path, "method": "GET" }),
                HttpMethod::Get
            )
            .is_err(),
            "path should be rejected: {bad_path}"
        );
    }

    // Wrong method & forbidden top-level plan fields
    assert!(
        provider_js::parse_request_plan(
            &json!({ "path": "models", "method": "POST" }),
            HttpMethod::Get
        )
        .is_err()
    );
    for extra in [
        "headers",
        "url",
        "baseUrl",
        "redirect",
        "credentials",
        "proxy",
        "timeout",
    ] {
        let mut plan = json!({ "path": "models", "method": "GET" });
        plan[extra] = json!("nope");
        assert!(
            provider_js::parse_request_plan(&plan, HttpMethod::Get).is_err(),
            "plan field {extra} should be rejected"
        );
    }

    // Unsafe query objects
    for bad_query in [
        json!({ "api_key": "abc" }),
        json!({ "token": "abc" }),
        json!({ "x-api-key": "abc" }),
        json!({ "custom_token": "abc" }),
        json!({ "redirect_uri": "https://evil.example" }),
        json!({ "page": 1 }),
        json!({ "nested": { "a": "b" } }),
        json!({ "callback": "https://evil.example" }),
        json!({ "next": "file:/etc/passwd" }),
        json!({ "filter": "Bearer abc" }),
        json!({ "filter": "https://evil.example/x" }),
    ] {
        assert!(
            provider_js::parse_request_plan(
                &json!({ "path": "models", "method": "GET", "query": bad_query }),
                HttpMethod::Get
            )
            .is_err(),
            "query should be rejected: {bad_query}"
        );
    }
    let mut big_query = serde_json::Map::new();
    for i in 0..=MAX_QUERY_ENTRIES {
        big_query.insert(format!("k{i}"), json!("v"));
    }
    assert!(
        provider_js::parse_request_plan(
            &json!({ "path": "models", "method": "GET", "query": big_query }),
            HttpMethod::Get
        )
        .is_err()
    );

    // Body on GET/DELETE, bad placeholders, forbidden override keys
    assert!(
        provider_js::parse_request_plan(
            &json!({ "path": "models", "method": "GET", "body": { "a": 1 } }),
            HttpMethod::Get
        )
        .is_err()
    );
    assert!(
        provider_js::parse_request_plan(
            &json!({ "path": "tasks/1", "method": "DELETE", "body": { "a": 1 } }),
            HttpMethod::Delete
        )
        .is_err()
    );
    for bad_body in [
        json!("not-object"),
        json!({ "headers": { "x-test": "1" } }),
        json!({ "authorization": "Bearer x" }),
        json!({ "api_key": "x" }),
        json!({ "redirect": true }),
        json!({ "base_url": "https://evil.example" }),
        json!({ "img": { "$image": -1 } }),
        json!({ "img": { "$image": "0" } }),
        json!({ "img": { "$image": 16 } }),
        json!({ "img": { "$image": 0, "extra": true } }),
        json!({ "mask": { "$mask": false } }),
        json!({ "x": { "$unknown": true } }),
    ] {
        assert!(
            provider_js::parse_request_plan(
                &json!({ "path": "images/edits", "method": "POST", "body": bad_body }),
                HttpMethod::Post
            )
            .is_err(),
            "body should be rejected: {bad_body}"
        );
    }

    // Invalid TaskState shapes
    for bad_state in [
        json!({ "state": "pending" }),
        json!({ "state": "pending", "taskId": "../evil" }),
        json!({ "state": "pending", "taskId": "a/b" }),
        json!({ "state": "pending", "taskId": "t1", "progress": 101 }),
        json!({ "state": "pending", "taskId": "t1", "progress": -1 }),
        json!({ "state": "pending", "taskId": "t1", "progress": 50.5 }),
        json!({ "state": "pending", "taskId": "t1", "extra": 1 }),
        json!({ "state": "succeeded" }),
        json!({ "state": "succeeded", "url": "https://cdn.example.invalid/a.png", "base64": "AQID" }),
        json!({ "state": "succeeded", "url": "file:///etc/passwd" }),
        json!({ "state": "succeeded", "url": "https://user:pw@cdn.example.invalid/a.png" }),
        json!({ "state": "succeeded", "url": "https://cdn.example.invalid/a.png#frag" }),
        json!({ "state": "succeeded", "base64": "not base64!!!" }),
        json!({ "state": "succeeded", "base64": "data:image/svg+xml;base64,PHN2Zz4=" }),
        json!({ "state": "failed", "message": "raw secret" }),
        json!({ "state": "unknown" }),
    ] {
        assert!(
            provider_js::parse_task_state(&bad_state).is_err(),
            "state should be rejected: {bad_state}"
        );
    }

    // Invalid Quote shapes
    for bad_quote in [
        json!({ "amount": -0.1, "unit": "USD" }),
        json!({ "amount": "0.1", "unit": "USD" }),
        json!({ "amount": 0.1, "unit": "" }),
        json!({ "amount": 0.1, "unit": "USD", "extra": 1 }),
        json!({ "amount": 0.1, "unit": "USD", "detail": "x".repeat(201) }),
        json!({ "amount": 1e9, "unit": "USD" }),
    ] {
        assert!(
            provider_js::parse_quote(&bad_quote).is_err(),
            "quote should be rejected: {bad_quote}"
        );
    }
    assert!(provider_js::parse_quote(&json!(null)).unwrap().is_none());

    // Invalid manifests
    let bad_manifests = [
        r#"globalThis.paida = { apiVersion: 2, id: "a", name: "A", models: [] };"#,
        r#"globalThis.paida = { apiVersion: 1, id: "bad/id", name: "A", models: [] };"#,
        r#"globalThis.paida = { apiVersion: 1, id: "a", name: "Line1\nLine2", models: [] };"#,
        r#"globalThis.paida = { apiVersion: 1, id: "a", name: "A", models: [{ id: "m" }, { id: "m" }] };"#,
        r#"globalThis.paida = { apiVersion: 1, id: "a", name: "A", models: ["not-obj"] };"#,
        r#"globalThis.paida = [];"#,
        r#"globalThis.other = {};"#,
    ];
    for src in bad_manifests {
        assert!(
            provider_js::inspect(src).is_err(),
            "manifest should be rejected: {src}"
        );
    }

    let too_many_models: Vec<Value> = (0..=MAX_MODELS)
        .map(|i| json!({ "id": format!("m{i}") }))
        .collect();
    assert!(provider_js::parse_models_list(&Value::Array(too_many_models)).is_err());

    // Missing required hooks reported cleanly
    let partial = minimal_script("submit() { return { path: 'x', method: 'POST' }; }");
    let m = provider_js::inspect(&partial).unwrap();
    assert_eq!(m.hooks, vec!["submit"]);
    assert_eq!(m.missing_required_hooks().len(), REQUIRED_HOOKS.len() - 1);
}

#[test]
fn example_models_deserialize_validate_and_match_wire_shape() {
    let manifest = provider_js::inspect(EXAMPLE_JS).unwrap();
    assert_eq!(manifest.sha256, sha256_hex(EXAMPLE_JS.as_bytes()));
    assert_eq!(manifest.models.len(), 5);

    for raw in &manifest.models {
        let entry: ModelEntry = serde_json::from_value(raw.clone())
            .unwrap_or_else(|e| panic!("model failed deserialize {raw}: {e}"));
        entry
            .validate()
            .unwrap_or_else(|e| panic!("model {} failed validate: {e}", entry.id));
        let wire = serde_json::to_value(&entry).unwrap();
        assert_eq!(
            &wire, raw,
            "model {} wire shape drifted from ModelEntry serialization",
            entry.id
        );
    }

    let stop = AtomicBool::new(false);
    let parsed =
        provider_js::parse_models(EXAMPLE_JS, &json!({ "models": manifest.models }), &stop)
            .unwrap();
    assert_eq!(parsed.len(), 5);
    for raw in &parsed {
        let entry: ModelEntry = serde_json::from_value(raw.clone()).unwrap();
        entry.validate().unwrap();
    }

    // Text and speech-only audio must still reject durations; timed audio bounds apply.
    let mut bad_text = ModelEntry::new("txt-dur".into(), ModelModality::Text);
    bad_text.durations = vec![5];
    assert!(bad_text.validate().is_err());

    let mut bad_speech = ModelEntry::new("tts-dur".into(), ModelModality::Audio);
    bad_speech.durations = vec![5];
    assert!(bad_speech.validate().is_err());

    let mut bad_sfx: ModelEntry = serde_json::from_value(manifest.models[3].clone()).unwrap();
    bad_sfx.durations = vec![0];
    assert!(bad_sfx.validate().is_err());
    bad_sfx.durations = vec![601];
    assert!(bad_sfx.validate().is_err());
}

#[test]
fn nullable_estimate_and_extra_negative_regressions() {
    let stop = AtomicBool::new(false);
    let no_pricing = minimal_script("estimate() { return null; }");
    assert!(
        provider_js::estimate(&no_pricing, &json!({ "model": "m1" }), &stop)
            .unwrap()
            .is_none()
    );

    for bad_ver in [
        r#"globalThis.paida = { apiVersion: 0, id: "a", name: "A", models: [] };"#,
        r#"globalThis.paida = { apiVersion: "1", id: "a", name: "A", models: [] };"#,
        r#"globalThis.paida = { apiVersion: 1.5, id: "a", name: "A", models: [] };"#,
        r#"globalThis.paida = { id: "a", name: "A", models: [] };"#,
    ] {
        assert!(provider_js::inspect(bad_ver).is_err(), "version: {bad_ver}");
    }

    for secret_query in [
        json!({ "api-key": "SYNTHETIC_MARKER" }),
        json!({ "x-goog-api-key": "SYNTHETIC_MARKER" }),
        json!({ "q": "Basic SYNTHETIC_MARKER" }),
    ] {
        assert!(
            provider_js::parse_request_plan(
                &json!({ "path": "models", "method": "GET", "query": secret_query }),
                HttpMethod::Get
            )
            .is_err()
        );
    }
    assert!(
        provider_js::parse_request_plan(
            &json!({
                "path": "images/generations",
                "method": "POST",
                "body": { "options": { "api_key": "SYNTHETIC_MARKER" } }
            }),
            HttpMethod::Post
        )
        .is_err()
    );
}
