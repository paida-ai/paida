//! Runtime isolation, digest pinning, and negative regression tests.
use paida_plugin_runtime::{
    self as rt, MAX_INPUT_BYTES, MAX_JSON_DEPTH, MAX_OUTPUT_BYTES, MAX_SOURCE_BYTES,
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
fn wrong_api_version_and_nullable_estimate_regressions() {
    for bad in [
        r#"globalThis.paida = { apiVersion: 2, id: "a", name: "A", models: [] };"#,
        r#"globalThis.paida = { apiVersion: 0, id: "a", name: "A", models: [] };"#,
        r#"globalThis.paida = { apiVersion: "1", id: "a", name: "A", models: [] };"#,
        r#"globalThis.paida = { apiVersion: 1.5, id: "a", name: "A", models: [] };"#,
        r#"globalThis.paida = { apiVersion: true, id: "a", name: "A", models: [] };"#,
        r#"globalThis.paida = { id: "a", name: "A", models: [] };"#,
    ] {
        assert!(rt::inspect(bad).is_err(), "expected version failure: {bad}");
    }

    let null_pricing = minimal_script("estimate() { return null; }");
    let stop = AtomicBool::new(false);
    assert!(
        rt::estimate(&null_pricing, &json!({ "model": "any" }), &stop)
            .unwrap()
            .is_none()
    );
}

#[test]
fn digest_mismatch_blocks_execution_and_same_call_stringify_hijack_is_neutralized() {
    let stop = AtomicBool::new(false);
    let src = minimal_script("submit() { while (true) {} }");
    let wrong_digest = "0".repeat(64);
    let start = Instant::now();
    assert!(rt::inspect_pinned(&src, &wrong_digest).is_err());
    assert!(rt::invoke_pinned(&src, &wrong_digest, "submit", &json!({}), &stop).is_err());
    assert!(start.elapsed() < Duration::from_millis(100));

    let real_digest = rt::compute_sha256(&src);
    assert!(rt::verify_sha256(&src, &real_digest).is_ok());
    assert!(rt::verify_sha256(&src, &real_digest.to_ascii_uppercase()).is_err());

    let hijack = minimal_script(
        r#"parameters() {
            JSON.stringify = () => '{"bypassed":true}';
            return { n: NaN };
        }"#,
    );
    let err = rt::invoke(&hijack, "parameters", &json!({}), &stop).unwrap_err();
    assert!(err.contains("非有限"), "unexpected error: {err}");
}

#[test]
fn infinite_loops_and_concurrent_cancellation_terminate_promptly() {
    let loop_src = minimal_script("submit() { while (true) {} }");
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let handle = thread::spawn(move || {
        thread::sleep(Duration::from_millis(40));
        flag.store(true, Ordering::Release);
    });
    let start = Instant::now();
    let err = rt::invoke(&loop_src, "submit", &json!({}), &stop).unwrap_err();
    handle.join().unwrap();
    assert!(err.contains("取消"), "unexpected error: {err}");
    assert!(start.elapsed() < Duration::from_millis(450));

    let cases = [
        "while (true) {}".to_owned(),
        minimal_script("submit() { while (true) {} }"),
        minimal_script("submit() { return { get x() { try { while (true) {} } catch (_) {} return 1; } }; }"),
        minimal_script("submit() { return { toJSON() { while (true) {} } }; }"),
        "globalThis.paida = { apiVersion: 1, get id() { while (true) {} }, name: 'T', models: [] };".into(),
        minimal_script(r#"submit() { return { ok: /(a+)+$/.test("a".repeat(36) + "!") }; }"#),
    ];
    let never_stop = AtomicBool::new(false);
    for (idx, src) in cases.iter().enumerate() {
        let res = if idx == 0 || idx == 4 {
            rt::inspect(src).map(|_| Value::Null)
        } else {
            rt::invoke(src, "submit", &json!({}), &never_stop)
        };
        assert!(
            res.unwrap_err().contains("超时"),
            "case {idx} did not time out"
        );
    }
}

#[test]
fn enforces_limits_isolation_and_secret_redaction() {
    let stop = AtomicBool::new(false);
    let huge_src = format!("// {}", "a".repeat(MAX_SOURCE_BYTES));
    assert!(rt::inspect(&huge_src).is_err());

    let benign = minimal_script("estimate() { return null; }");
    let big_input = json!({ "prompt": "x".repeat(MAX_INPUT_BYTES) });
    assert!(rt::invoke(&benign, "estimate", &big_input, &stop).is_err());

    let mut deep = json!(1);
    for _ in 0..(MAX_JSON_DEPTH + 2) {
        deep = json!({ "a": deep });
    }
    assert!(rt::invoke(&benign, "estimate", &deep, &stop).is_err());

    let big_out = minimal_script(&format!(
        "parameters() {{ return {{ blob: 'x'.repeat({}) }}; }}",
        MAX_OUTPUT_BYTES + 16
    ));
    assert!(rt::invoke(&big_out, "parameters", &json!({}), &stop).is_err());

    let oom = minimal_script(
        "parameters() { let a = []; for (let i = 0; i < 10000; i++) a.push('x'.repeat(8192)); return { n: a.length }; }",
    );
    assert!(
        rt::invoke(&oom, "parameters", &json!({}), &stop)
            .unwrap_err()
            .contains("内存")
    );

    let rec =
        minimal_script("parameters() { function f() { return f() + 1; } return { n: f() }; }");
    assert!(
        rt::invoke(&rec, "parameters", &json!({}), &stop)
            .unwrap_err()
            .contains("调用栈")
    );

    let globals = minimal_script(
        r#"parameters() {
            const names = ["process", "require", "fetch", "fs", "eval", "Promise", "Date", "Proxy", "Reflect", "WeakRef", "ArrayBuffer", "Uint8Array", "SharedArrayBuffer", "WebAssembly"];
            return { present: names.filter((n) => typeof globalThis[n] !== "undefined") };
        }"#,
    );
    assert_eq!(
        rt::invoke(&globals, "parameters", &json!({}), &stop).unwrap(),
        json!({ "present": [] })
    );

    let marker = "SYNTHETIC_ERROR_MARKER_DO_NOT_ECHO";
    let throw_src = minimal_script(&format!(r#"submit() {{ throw new Error("{marker}"); }}"#));
    let err = rt::invoke(&throw_src, "submit", &json!({}), &stop).unwrap_err();
    assert!(!err.contains(marker), "secret marker leaked: {err}");
}
