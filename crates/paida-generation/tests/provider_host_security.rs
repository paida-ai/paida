//! Loopback security, isolation, redaction, no-retry, cancellation, duplicate
//! prevention, and receipt-binding tests for the JS provider host.
mod support;

use base64::{Engine, engine::general_purpose::STANDARD};
use paida_generation::{
    Capability, ErrorKind, Input, PluginSource, Receipt, ReceiptStatus, ReceiptStore,
    RequestExtras, generate_with, install_plugin, plugin_models, recover_receipt,
};
use serde_json::json;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use support::{EXAMPLE_JS, ReceiptsGuard, mock_server, setup_example_profile, write_secret_file};

#[test]
fn security_isolation_no_redirects_no_secret_echo_and_path_bounds() {
    let guard = ReceiptsGuard::new("security");
    let secret = "sk-synthetic-guard-778899";
    let key_file = write_secret_file(&guard.dir, "key.txt", secret);
    let redirect_hits = Arc::new(AtomicUsize::new(0));
    let dl_redir_hits = Arc::new(AtomicUsize::new(0));
    let base_holder = Arc::new(Mutex::new(String::new()));

    let redirect_hits_s = Arc::clone(&redirect_hits);
    let dl_redir_hits_s = Arc::clone(&dl_redir_hits);
    let base_holder_s = Arc::clone(&base_holder);

    let (url, stop_srv) = mock_server(move |_, req| {
        let base = base_holder_s.lock().unwrap().clone();
        match req.target.as_str() {
            "/api/v1/models" if req.method == "GET" => {
                redirect_hits_s.fetch_add(1, Ordering::SeqCst);
                (
                    302,
                    "text/plain",
                    vec![("Location", "/api/v1/other".into())],
                    b"redir".to_vec(),
                )
            }
            "/api/v1/other" => panic!("redirect must never be followed"),
            "/api/v1/assets/redir.png" if req.method == "GET" => {
                dl_redir_hits_s.fetch_add(1, Ordering::SeqCst);
                (
                    302,
                    "text/plain",
                    vec![("Location", "/api/v1/other".into())],
                    b"redir".to_vec(),
                )
            }
            "/api/v1/images/generations" if req.method == "POST" => {
                let body_text = String::from_utf8_lossy(&req.body);
                let body = if body_text.contains("dl-redir") {
                    json!({
                        "status": "succeeded",
                        "url": format!("{base}/api/v1/assets/redir.png")
                    })
                } else if body_text.contains("dl-escape") {
                    json!({
                        "status": "succeeded",
                        "url": format!("{base}/api/v1/%2e%2e/secret.png")
                    })
                } else {
                    json!({
                        "status": "succeeded",
                        "note": "sk-synthetic-guard-778899",
                        "base64": "QQ=="
                    })
                };
                (
                    200,
                    "application/json",
                    vec![],
                    serde_json::to_vec(&body).unwrap(),
                )
            }
            "/api/v1/videos/generations" if req.method == "POST" => (
                401,
                "application/json",
                vec![],
                br#"{"error":{"message":"bad key sk-synthetic-guard-778899"}}"#.to_vec(),
            ),
            _ => (
                404,
                "application/json",
                vec![],
                br#"{"error":"nf"}"#.to_vec(),
            ),
        }
    });
    *base_holder.lock().unwrap() = url.clone();

    let p = setup_example_profile("plug-sec", &format!("{url}/api/v1"), Some(key_file));
    let stop = AtomicBool::new(false);

    // 1. Redirect rejected on models GET.
    let err = plugin_models(&p, None, &stop).unwrap_err();
    assert!(err.contains("重定向"), "unexpected error: {err}");
    assert_eq!(redirect_hits.load(Ordering::SeqCst), 1);

    // 2. Echoed secret in 2xx JSON blocked before JS parse.
    let err = generate_with(
        &p,
        Input {
            capability: Capability::Image,
            prompt: "echo".into(),
            dimensions: None,
            seconds: None,
            seed: None,
            images: vec![],
            mask: None,
        },
        Some(&RequestExtras {
            model_override: Some("generic-image-v1".into()),
            ..Default::default()
        }),
        &stop,
        &|_| {},
    )
    .unwrap_err();
    assert_eq!(err.code, "secret_echoed");
    assert!(!err.message.contains(secret));

    // 3. Redirect and encoded traversal rejected on result download.
    let err = generate_with(
        &p,
        Input {
            capability: Capability::Image,
            prompt: "dl-redir".into(),
            dimensions: None,
            seconds: None,
            seed: None,
            images: vec![],
            mask: None,
        },
        Some(&RequestExtras {
            model_override: Some("generic-image-v1".into()),
            ..Default::default()
        }),
        &stop,
        &|_| {},
    )
    .unwrap_err();
    assert_eq!(err.code, "download_failed");
    assert_eq!(dl_redir_hits.load(Ordering::SeqCst), 1);

    let err = generate_with(
        &p,
        Input {
            capability: Capability::Image,
            prompt: "dl-escape".into(),
            dimensions: None,
            seconds: None,
            seed: None,
            images: vec![],
            mask: None,
        },
        Some(&RequestExtras {
            model_override: Some("generic-image-v1".into()),
            ..Default::default()
        }),
        &stop,
        &|_| {},
    )
    .unwrap_err();
    assert_eq!(err.code, "download_failed");

    // 4. Echoed secret in 401 error body is redacted.
    let err = generate_with(
        &p,
        Input {
            capability: Capability::Video,
            prompt: "hi".into(),
            dimensions: None,
            seconds: Some(5),
            seed: None,
            images: vec![],
            mask: None,
        },
        Some(&RequestExtras {
            model_override: Some("generic-video-v1".into()),
            ..Default::default()
        }),
        &stop,
        &|_| {},
    )
    .unwrap_err();
    assert_eq!(err.status, Some(401));
    assert!(!err.message.contains(secret));

    // 5. Spy script verifies JS never receives headers/auth/base_url/raw media,
    // relative path escapes fail, and untrusted foreign CDN is rejected.
    let spy_js = r#"
    globalThis.paida = {
      apiVersion: 1,
      id: "spy",
      name: "Spy",
      models: [{ id: "m1", modality: "image", capabilities: ["image"] }],
      modelsRequest() { return { path: "../escape", method: "GET" }; },
      parseModels() { return []; },
      parameters() { return {}; },
      estimate() { return null; },
      submit(input) {
        var keys = Object.keys(input);
        for (var i = 0; i < keys.length; i++) {
          var k = keys[i].toLowerCase();
          if (k.indexOf("auth") >= 0 || k.indexOf("secret") >= 0 || k.indexOf("header") >= 0 || k.indexOf("url") >= 0 || k.indexOf("path") >= 0) {
            throw new Error("leak");
          }
        }
        return { path: "gen", method: "POST", body: { model: input.model, prompt: input.prompt } };
      },
      poll() { return { path: "tasks/1", method: "GET" }; },
      parse() { return { state: "succeeded", url: "https://untrusted.example.invalid/out.png" }; }
    };
    "#;
    let mut spy = install_plugin(spy_js.into(), "spy-1".into()).unwrap();
    spy.base_url = format!("{url}/api/v1");
    assert!(plugin_models(&spy, None, &stop).is_err());

    let (spy_url, stop_spy) = mock_server(move |_, req| {
        assert_eq!(req.target, "/api/v1/gen");
        (
            200,
            "application/json",
            vec![],
            br#"{"status":"succeeded"}"#.to_vec(),
        )
    });
    spy.base_url = format!("{spy_url}/api/v1");
    let err = generate_with(
        &spy,
        Input {
            capability: Capability::Image,
            prompt: "hi".into(),
            dimensions: None,
            seconds: None,
            seed: None,
            images: vec![],
            mask: None,
        },
        None,
        &stop,
        &|_| {},
    )
    .unwrap_err();
    assert_eq!(err.code, "download_failed");

    stop_spy.store(true, Ordering::Release);
    stop_srv.store(true, Ordering::Release);
}

#[test]
fn no_retry_on_ambiguous_post_stop_cancel_duplicate_guard_and_recovery_binding() {
    let guard = ReceiptsGuard::new("reliability");
    let secret = "sk-synthetic-rel-112233";
    let key_file = write_secret_file(&guard.dir, "key.txt", secret);
    let post_hits = Arc::new(AtomicUsize::new(0));
    let cancel_hits = Arc::new(AtomicUsize::new(0));
    let get_hits = Arc::new(AtomicUsize::new(0));
    let phase = Arc::new(AtomicUsize::new(0));

    let post_hits_s = Arc::clone(&post_hits);
    let cancel_hits_s = Arc::clone(&cancel_hits);
    let get_hits_s = Arc::clone(&get_hits);
    let phase_s = Arc::clone(&phase);

    let (url, stop_srv) =
        mock_server(
            move |_, req| match (req.method.as_str(), req.target.as_str()) {
                ("POST", "/api/v1/videos/generations") => {
                    post_hits_s.fetch_add(1, Ordering::SeqCst);
                    if phase_s.load(Ordering::SeqCst) == 0 {
                        (
                            500,
                            "application/json",
                            vec![],
                            br#"{"error":{"message":"server boom"}}"#.to_vec(),
                        )
                    } else {
                        (
                            200,
                            "application/json",
                            vec![],
                            br#"{"id":"job_rel_1","status":"queued"}"#.to_vec(),
                        )
                    }
                }
                ("DELETE", "/api/v1/tasks/job_rel_1") => {
                    cancel_hits_s.fetch_add(1, Ordering::SeqCst);
                    (200, "application/json", vec![], br#"{"ok":true}"#.to_vec())
                }
                ("GET", "/api/v1/tasks/job_rel_1") => {
                    get_hits_s.fetch_add(1, Ordering::SeqCst);
                    let p = phase_s.load(Ordering::SeqCst);
                    if p == 1 {
                        (
                            200,
                            "application/json",
                            vec![],
                            br#"{"id":"job_rel_1","status":"processing","progress":15}"#.to_vec(),
                        )
                    } else if p == 3 {
                        (
                            200,
                            "application/json",
                            vec![],
                            br#"{"id":"job_other_9","status":"processing","progress":50}"#.to_vec(),
                        )
                    } else {
                        let b64 = STANDARD.encode(b"RECOVERED_MP4");
                        let body = json!({
                            "id": "job_rel_1",
                            "status": "succeeded",
                            "base64": format!("data:video/mp4;base64,{b64}")
                        });
                        (
                            200,
                            "application/json",
                            vec![],
                            serde_json::to_vec(&body).unwrap(),
                        )
                    }
                }
                _ => (
                    404,
                    "application/json",
                    vec![],
                    br#"{"error":"nf"}"#.to_vec(),
                ),
            },
        );

    let p = setup_example_profile("plug-rel", &format!("{url}/api/v1"), Some(key_file));

    // 1. Ambiguous 500 on POST -> Unknown, strictly 1 POST (no auto retry).
    let err = generate_with(
        &p,
        Input {
            capability: Capability::Video,
            prompt: "boom".into(),
            dimensions: None,
            seconds: Some(5),
            seed: None,
            images: vec![],
            mask: None,
        },
        Some(&RequestExtras {
            model_override: Some("generic-video-v1".into()),
            idempotency_key: Some("idem-ambig".into()),
            ..Default::default()
        }),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Unknown);
    assert_eq!(post_hits.load(Ordering::SeqCst), 1);

    // 2. Submit succeeds, stop fires during poll -> DELETE cancel sent, NeedsReconciliation saved.
    phase.store(1, Ordering::SeqCst);
    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_obs = Arc::clone(&stop_flag);
    let err = generate_with(
        &p,
        Input {
            capability: Capability::Video,
            prompt: "waves".into(),
            dimensions: None,
            seconds: Some(5),
            seed: None,
            images: vec![],
            mask: None,
        },
        Some(&RequestExtras {
            model_override: Some("generic-video-v1".into()),
            idempotency_key: Some("idem-rel-1".into()),
            ..Default::default()
        }),
        &stop_flag,
        &move |ev| {
            if ev.external_id.as_deref() == Some("job_rel_1") {
                stop_obs.store(true, Ordering::Release);
            }
        },
    )
    .unwrap_err();
    assert_eq!(err.code, "cancelled_after_submit");
    assert_eq!(post_hits.load(Ordering::SeqCst), 2);
    assert_eq!(cancel_hits.load(Ordering::SeqCst), 1);

    let rec: Receipt = ReceiptStore::load(&guard.path)
        .get("plug-rel", "job_rel_1")
        .unwrap()
        .clone();
    assert_eq!(rec.status, ReceiptStatus::NeedsReconciliation);

    // 3. Re-calling generate_with with same idempotency_key refuses duplicate POST.
    let dup_err = generate_with(
        &p,
        Input {
            capability: Capability::Video,
            prompt: "waves".into(),
            dimensions: None,
            seconds: Some(5),
            seed: None,
            images: vec![],
            mask: None,
        },
        Some(&RequestExtras {
            model_override: Some("generic-video-v1".into()),
            idempotency_key: Some("idem-rel-1".into()),
            ..Default::default()
        }),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap_err();
    assert_eq!(dup_err.code, "duplicate_pending_task");
    assert_eq!(post_hits.load(Ordering::SeqCst), 2);

    // 4. Updating plugin script digest blocks both duplicate generate_with and recover_receipt.
    let updated_js = format!("{EXAMPLE_JS}\n// updated");
    let mut p_updated = p.clone();
    p_updated.plugin = Some(PluginSource::new(updated_js).unwrap());
    let mismatch_gen = generate_with(
        &p_updated,
        Input {
            capability: Capability::Video,
            prompt: "waves".into(),
            dimensions: None,
            seconds: Some(5),
            seed: None,
            images: vec![],
            mask: None,
        },
        Some(&RequestExtras {
            model_override: Some("generic-video-v1".into()),
            idempotency_key: Some("idem-rel-1".into()),
            ..Default::default()
        }),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap_err();
    assert_eq!(mismatch_gen.code, "task_binding_mismatch");
    let gets_before = get_hits.load(Ordering::SeqCst);
    assert_eq!(
        recover_receipt(&p_updated, &rec, &AtomicBool::new(false))
            .unwrap_err()
            .code,
        "account_mismatch"
    );
    assert_eq!(get_hits.load(Ordering::SeqCst), gets_before);

    // Disabled/service_mismatch/model_mismatch blocked before any network GET.
    let mut p_disabled = p.clone();
    p_disabled.enabled = false;
    assert_eq!(
        recover_receipt(&p_disabled, &rec, &AtomicBool::new(false))
            .unwrap_err()
            .code,
        "service_disabled"
    );
    let mut rec_other_model = rec.clone();
    rec_other_model.model = "other-model".into();
    assert_eq!(
        recover_receipt(&p, &rec_other_model, &AtomicBool::new(false))
            .unwrap_err()
            .code,
        "model_mismatch"
    );
    assert_eq!(get_hits.load(Ordering::SeqCst), gets_before);

    // 5. Switched task ID during recovery GET is rejected.
    phase.store(3, Ordering::SeqCst);
    assert_eq!(
        recover_receipt(&p, &rec, &AtomicBool::new(false))
            .unwrap_err()
            .code,
        "task_id_changed"
    );

    // 6. Original profile recovers via read-only GET (0 extra POSTs).
    phase.store(2, Ordering::SeqCst);
    let bytes = recover_receipt(&p, &rec, &AtomicBool::new(false))
        .unwrap()
        .unwrap();
    assert_eq!(bytes, b"RECOVERED_MP4");
    assert_eq!(post_hits.load(Ordering::SeqCst), 2);
    assert_eq!(
        ReceiptStore::load(&guard.path)
            .get("plug-rel", "job_rel_1")
            .unwrap()
            .status,
        ReceiptStatus::Succeeded
    );

    stop_srv.store(true, Ordering::Release);
}
