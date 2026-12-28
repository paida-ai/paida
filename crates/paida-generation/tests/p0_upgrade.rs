//! Phase-09 P0 verification: multi-model metadata, presets, redaction,
//! Rejected/Unknown classification, idempotency, receipts, recovery & secrets.
use paida_generation::{
    AudioControl, Capability, Credential, CredentialStatus, Dimensions, Driver, ErrorKind,
    GenParams, Input, ModelEntry, ModelModality, ModelSource, PROVIDER_PRESETS, Profile, Receipt,
    ReceiptStatus, ReceiptStore, ReconcileIntent, RequestExtras, Settings, apply_preset,
    classify_network_error, endpoint_hint, generate_with, idempotency_key, probe_catalog,
    probe_hint, reconcile_params, recover_receipt, redact_error_body, sha256_hex,
    validate_inputs_with, validate_profile,
};
use serde_json::json;
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

fn unique_tmp(name: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("paida-gen-{name}-{}-{nanos}", std::process::id()))
}

fn mock_server<F>(handler: F) -> (String, thread::JoinHandle<()>)
where
    F: Fn(usize, &str, &str) -> (u16, &'static str, Vec<(&'static str, String)>, Vec<u8>)
        + Send
        + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    listener.set_nonblocking(false).unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let handle = thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut s = stream;
            let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                match s.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        buf.extend_from_slice(&chunk[..n]);
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            let head = String::from_utf8_lossy(&buf[..pos]).to_string();
                            let cl = head
                                .lines()
                                .find_map(|l| {
                                    let (k, v) = l.split_once(':')?;
                                    k.eq_ignore_ascii_case("content-length")
                                        .then(|| v.trim().parse::<usize>().ok())
                                        .flatten()
                                })
                                .unwrap_or(0);
                            if buf.len() >= pos + 4 + cl {
                                break;
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            if buf.is_empty() {
                continue;
            }
            let raw = String::from_utf8_lossy(&buf);
            let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
            let idx = count.fetch_add(1, Ordering::SeqCst);
            let (status, ctype, headers, payload) = handler(idx, head, body);
            let reason = match status {
                200 => "OK",
                400 => "Bad Request",
                401 => "Unauthorized",
                402 => "Payment Required",
                403 => "Forbidden",
                404 => "Not Found",
                408 => "Request Timeout",
                409 => "Conflict",
                429 => "Too Many Requests",
                500 => "Internal Server Error",
                503 => "Service Unavailable",
                _ => "Status",
            };
            let mut resp = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n",
                payload.len()
            );
            for (k, v) in headers {
                resp.push_str(&format!("{k}: {v}\r\n"));
            }
            resp.push_str("\r\n");
            let _ = s.write_all(resp.as_bytes());
            let _ = s.write_all(&payload);
            let _ = s.flush();
        }
    });
    (format!("http://{addr}"), handle)
}

#[test]
fn sha256_and_presets_and_multimodel_compatibility() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    // Verify all 11 static presets carry zero credentials.
    let ids: Vec<_> = PROVIDER_PRESETS.iter().map(|p| p.id).collect();
    for required in [
        "openai",
        "deepseek",
        "gemini",
        "openrouter",
        "ark",
        "new-api",
        "fal",
        "wavespeed",
        "runway",
        "comfyui",
        "tela",
    ] {
        assert!(ids.contains(&required), "missing preset {required}");
        let p = apply_preset(required, format!("p-{required}")).unwrap();
        assert!(p.credential.is_none());
        if p.driver != Driver::Comfyui {
            validate_profile(&p).unwrap_or_else(|e| {
                // DeepSeek/OpenAI presets intentionally omit model until user sets one.
                assert!(
                    e.contains("模型"),
                    "unexpected preset error for {required}: {e}"
                );
            });
        }
    }

    // Legacy single-model profile falls back cleanly via effective_models().
    let mut legacy = Profile::new(Driver::Openai, "legacy".into());
    legacy.name = "旧版服务".into();
    legacy.base_url = "https://api.example.com/v1".into();
    legacy.model = "legacy-edit-model".into();
    legacy.capabilities = vec![Capability::Image];
    let eff = legacy.effective_models();
    assert_eq!(eff.len(), 1);
    assert_eq!(eff[0].id, "legacy-edit-model");
    // Must NEVER guess Edit permission from model name containing "edit"!
    assert_eq!(eff[0].capabilities, vec![Capability::Image]);
    assert!(validate_inputs_with(&legacy, Capability::Edit, "x", 1, None, None, None).is_err());

    // Multi-model declaration with explicit 0 veto & AudioControl::Toggle.
    let mut multi = legacy.clone();
    multi.capabilities = vec![Capability::Video, Capability::FirstLastFrame];
    let model = ModelEntry {
        id: "vid-pro".into(),
        label: "视频增强版".into(),
        enabled: true,
        modality: ModelModality::Video,
        source: ModelSource::Manual,
        capabilities: vec![Capability::Video, Capability::FirstLastFrame],
        audio_control: AudioControl::Toggle,
        aspect_ratios: vec!["16:9".into(), "9:16".into()],
        resolutions: vec!["720p".into(), "1080p".into()],
        image_profiles: vec![],
        edit_profiles: vec![],
        durations: vec![5, 10],
        max_input_images: Some(2),
        max_input_videos: Some(0),
        unlisted: true,
        text_model: None,
        voices: vec![],
        tela: None,
        video_profiles: vec![],
    };
    multi.models = vec![model.clone()];
    validate_profile(&multi).unwrap();
    let summary = serde_json::to_string(&multi.summary()).unwrap();
    assert!(!summary.contains("api.example.com"));
    assert!(summary.contains("vid-pro"));

    // Restore never mutates old params; Select converges to declared options.
    let old = GenParams {
        capability: Capability::Edit,
        aspect_ratio: Some("21:9".into()),
        resolution: Some("4K".into()),
        dimensions: Some(Dimensions {
            width: 2048,
            height: 864,
        }),
        seconds: Some(7),
        generate_audio: Some(true),
        count: 9,
    };
    assert_eq!(
        reconcile_params(&old, &model, ReconcileIntent::Restore),
        old
    );
    let sel = reconcile_params(&old, &model, ReconcileIntent::Select);
    assert_eq!(sel.capability, Capability::Video);
    assert_eq!(sel.aspect_ratio.as_deref(), Some("16:9"));
    assert_eq!(sel.resolution.as_deref(), Some("720p"));
    assert_eq!(sel.seconds, Some(5));
    assert_eq!(sel.generate_audio, Some(true));
    assert_eq!(sel.count, 8);

    // Non-Toggle audio clears generate_audio and rejects it on preflight.
    let mut no_audio = model.clone();
    no_audio.audio_control = AudioControl::AlwaysOn;
    let sel2 = reconcile_params(&sel, &no_audio, ReconcileIntent::Select);
    assert_eq!(sel2.generate_audio, None);
    let mut p_no_audio = multi.clone();
    p_no_audio.models = vec![no_audio];
    let bad_extras = RequestExtras {
        model_override: Some("vid-pro".into()),
        generate_audio: Some(true),
        ..Default::default()
    };
    assert!(
        validate_inputs_with(
            &p_no_audio,
            Capability::Video,
            "rain",
            0,
            None,
            Some(5),
            Some(&bad_extras)
        )
        .is_err()
    );
}

#[test]
fn error_body_redaction_and_hints_and_credential_status() {
    let mut huge = b"{\"error\":{\"code\":\"bad_key\",\"message\":\"failed Bearer sk-secret1234567890abcdef https://leak.example.com/tok /Users/alice/secret.key mytoken9988\"}}".to_vec();
    huge.resize(12000, b'x');
    let (code, msg) = redact_error_body(&huge, Some("mytoken9988"));
    assert_eq!(code.as_deref(), Some("bad_key"));
    for secret in [
        "sk-secret1234567890abcdef",
        "leak.example.com",
        "/Users/alice/secret.key",
        "mytoken9988",
    ] {
        assert!(!msg.contains(secret), "leaked {secret} in {msg}");
    }

    assert_eq!(
        classify_network_error("connection refused").0,
        "connection_refused"
    );
    assert_eq!(
        classify_network_error("failed to lookup address").0,
        "dns_not_found"
    );
    assert_eq!(classify_network_error("operation timed out").0, "timeout");
    assert_eq!(classify_network_error("tls handshake eof").0, "tls_error");
    assert_eq!(classify_network_error("invalid URL").0, "invalid_url");
    assert_eq!(
        classify_network_error("broken pipe").0,
        "network_unreachable"
    );

    assert!(
        endpoint_hint(
            Driver::Openai,
            "https://api.example.com/v1/chat/completions"
        )
        .is_some()
    );
    assert!(endpoint_hint(Driver::Openai, "https://api.example.com").is_some());
    assert!(endpoint_hint(Driver::Openai, "http://127.0.0.1:8188/api").is_some());
    assert!(endpoint_hint(Driver::Openai, "https://api.example.com/v1").is_none());
    assert!(probe_hint(401).contains("鉴权"));
    assert!(probe_hint(402).contains("额度"));
    assert!(probe_hint(403).contains("权限"));
    assert!(probe_hint(404).contains("/v1"));
    assert!(probe_hint(429).contains("限流"));

    // Credential status distinguishes missing env, missing/corrupt file, and unavailable keychain.
    assert_eq!(
        Credential::Env("PAIDA_DEFINITELY_UNSET_KEY_999".into()).status(),
        CredentialStatus::MissingEnv
    );
    let tmp = unique_tmp("cred");
    fs::create_dir_all(&tmp).unwrap();
    let missing = tmp.join("nope.key");
    assert_eq!(
        Credential::File(missing).status(),
        CredentialStatus::MissingFile
    );
    let empty = tmp.join("empty.key");
    fs::write(&empty, "   \n").unwrap();
    assert_eq!(
        Credential::File(empty).status(),
        CredentialStatus::CredentialUnreadable
    );
    #[cfg(not(feature = "desktop-keys"))]
    assert_eq!(
        Credential::Keychain("abc-123".into()).status(),
        CredentialStatus::KeychainUnavailable
    );
    let _ = fs::remove_dir_all(tmp);

    // Settings version=1 deserialization stays backward-compatible.
    let s: Settings =
        serde_json::from_value(json!({"version":1,"services":[],"defaults":{}})).unwrap();
    s.validate().unwrap();
}

#[test]
fn mock_http_covers_idempotency_error_classes_receipt_recovery_and_probe() {
    let receipts_file = unique_tmp("receipts").join("receipts.json");
    unsafe {
        std::env::set_var("PAIDA_RECEIPTS_PATH", &receipts_file);
    }

    // 1. Definite rejection (400) -> ErrorKind::Rejected (retry allowed).
    let (base400, _) = mock_server(|_, _, _| {
        (
            400,
            "application/json",
            vec![],
            br#"{"error":{"code":"invalid_prompt","message":"bad prompt"}}"#.to_vec(),
        )
    });
    let mut p = Profile::new(Driver::Openai, "m400".into());
    p.name = "M400".into();
    p.base_url = base400;
    p.model = "img-1".into();
    p.capabilities = vec![Capability::Image];
    p.poll_ms = 50;
    let err = generate_with(
        &p,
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
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Rejected);
    assert!(err.can_retry());

    // 2. Ambiguous statuses (408, 409, 429, 500) -> ErrorKind::Unknown (never auto-resend!).
    for code in [408u16, 409, 429, 500] {
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_c = hits.clone();
        let (url, _) = mock_server(move |_, _, _| {
            hits_c.fetch_add(1, Ordering::SeqCst);
            (
                code,
                "application/json",
                vec![],
                br#"{"error":"busy"}"#.to_vec(),
            )
        });
        let mut pm = p.clone();
        pm.base_url = url;
        let err = generate_with(
            &pm,
            Input {
                capability: Capability::Image,
                prompt: "rain".into(),
                dimensions: None,
                seconds: None,
                seed: None,
                images: vec![],
                mask: None,
            },
            None,
            &AtomicBool::new(false),
            &|_| {},
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Unknown, "status {code}");
        assert!(!err.can_retry());
        assert_eq!(
            hits.load(Ordering::SeqCst),
            1,
            "must NOT auto-retry POST for {code}"
        );
    }

    // 3. Video job: verify Idempotency-Key sent, receipt saved before polling,
    //    3 transient 503s mark needs_reconciliation without resending POST,
    //    and single GET recover_receipt fetches completed media.
    let post_hits = Arc::new(AtomicUsize::new(0));
    let seen_idem = Arc::new(std::sync::Mutex::new(String::new()));
    let post_c = post_hits.clone();
    let idem_c = seen_idem.clone();
    let (vurl, _) = mock_server(move |_, head, _| {
        let first_line = head.lines().next().unwrap_or("");
        if first_line.starts_with("POST /v1/videos") {
            post_c.fetch_add(1, Ordering::SeqCst);
            for line in head.lines() {
                if let Some((k, v)) = line.split_once(':')
                    && k.eq_ignore_ascii_case("idempotency-key")
                {
                    *idem_c.lock().unwrap() = v.trim().to_owned();
                }
            }
            (
                200,
                "application/json",
                vec![],
                br#"{"id":"job_123","status":"queued"}"#.to_vec(),
            )
        } else if first_line.starts_with("GET /v1/videos/job_123 ") {
            (
                503,
                "application/json",
                vec![("Retry-After", "1".into())],
                br#"{"error":"down"}"#.to_vec(),
            )
        } else if first_line.starts_with("GET /v1/models") {
            (
                200,
                "application/json",
                vec![],
                br#"{"data":[{"id":"vid-1","owned_by":"studio"}]}"#.to_vec(),
            )
        } else {
            (404, "application/json", vec![], br#"{}"#.to_vec())
        }
    });
    let mut vp = Profile::new(Driver::Openai, "vid-svc".into());
    vp.name = "Video".into();
    vp.base_url = vurl;
    vp.model = "vid-1".into();
    vp.capabilities = vec![Capability::Video];
    vp.poll_ms = 50;
    let idem = idempotency_key(
        "vid-svc",
        "vid-1",
        Capability::Video,
        "shot",
        None,
        Some(5),
        None,
        &[],
    );
    let extras = RequestExtras {
        idempotency_key: Some(idem.clone()),
        ..Default::default()
    };
    let err = generate_with(
        &vp,
        Input {
            capability: Capability::Video,
            prompt: "shot".into(),
            dimensions: None,
            seconds: Some(5),
            seed: None,
            images: vec![],
            mask: None,
        },
        Some(&extras),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Unknown);
    assert_eq!(err.code, "needs_reconciliation");
    assert_eq!(post_hits.load(Ordering::SeqCst), 1);
    assert_eq!(*seen_idem.lock().unwrap(), idem);

    let store = ReceiptStore::load(&receipts_file);
    let rec: &Receipt = store.get("vid-svc", "job_123").unwrap();
    assert_eq!(rec.status, ReceiptStatus::NeedsReconciliation);
    assert!(rec.needs_reconciliation);
    let raw_receipts = fs::read_to_string(&receipts_file).unwrap();
    assert!(!raw_receipts.contains("http://"));
    assert!(!raw_receipts.contains("shot"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&receipts_file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    // Probe catalog finds the model.
    let probe_res = probe_catalog(&vp, None).unwrap();
    assert_eq!(probe_res.models.len(), 1);
    assert_eq!(probe_res.models[0].id, "vid-1");

    // Read-only recovery GET fetches completed video without ever sending POST.
    let (rurl, _) = mock_server(|_, head, _| {
        let first_line = head.lines().next().unwrap_or("");
        assert!(
            first_line.starts_with("GET "),
            "recovery must never POST: {first_line}"
        );
        if first_line.starts_with("GET /v1/videos/job_123/content") {
            (200, "video/mp4", vec![], b"FAKE_MP4_BYTES".to_vec())
        } else {
            (
                200,
                "application/json",
                vec![],
                br#"{"id":"job_123","status":"succeeded"}"#.to_vec(),
            )
        }
    });
    let mut rec2 = rec.clone();
    rec2.account_hash = paida_generation::account_hash(&rurl, "Authorization", "none");
    let mut rp = vp.clone();
    rp.base_url = rurl;
    let recovered = recover_receipt(&rp, &rec2, &AtomicBool::new(false))
        .unwrap()
        .unwrap();
    assert_eq!(recovered, b"FAKE_MP4_BYTES");
    let after = ReceiptStore::load(&receipts_file);
    assert_eq!(
        after.get("vid-svc", "job_123").unwrap().status,
        ReceiptStatus::Succeeded
    );

    // Inline media recovery on OpenAI/Tela must extract b64_json without hitting /content.
    let (inline_url, _) = mock_server(|_, head, _| {
        let first_line = head.lines().next().unwrap_or("");
        assert!(
            first_line.starts_with("GET /v1/videos/job_inline "),
            "unexpected {first_line}"
        );
        (
            200,
            "application/json",
            vec![],
            br#"{"id":"job_inline","status":"succeeded","b64_json":"SU5MSU5F"}"#.to_vec(),
        )
    });
    let mut ip = vp.clone();
    ip.base_url = inline_url.clone();
    let irec = Receipt {
        external_id: "job_inline".into(),
        account_hash: paida_generation::account_hash(&inline_url, "Authorization", "none"),
        ..rec.clone()
    };
    assert_eq!(
        recover_receipt(&ip, &irec, &AtomicBool::new(false))
            .unwrap()
            .unwrap(),
        b"INLINE"
    );

    // Custom driver recovery uses poll_path, status, completed, and result_base64 (no POST).
    let (curl, _) = mock_server(|_, head, _| {
        let first_line = head.lines().next().unwrap_or("");
        assert!(
            first_line.starts_with("GET /jobs/c_42 "),
            "unexpected {first_line}"
        );
        (
            200,
            "application/json",
            vec![],
            br#"{"data":{"state":"ready","b64":"Q1VTVE9N"}}"#.to_vec(),
        )
    });
    let mut cp = Profile::new(Driver::Custom, "custom-rec".into());
    cp.name = "Custom".into();
    cp.base_url = curl.clone();
    cp.capabilities = vec![Capability::Video];
    cp.http = Some(
        serde_json::from_value(json!({
            "submit_path": "/jobs",
            "poll_path": "/jobs/{id}",
            "status": "/data/state",
            "completed": ["ready"],
            "result_base64": "/data/b64",
            "body": {"prompt": "{{prompt}}"}
        }))
        .unwrap(),
    );
    let crec = Receipt {
        external_id: "c_42".into(),
        service_id: "custom-rec".into(),
        driver: Driver::Custom,
        account_hash: paida_generation::account_hash(&curl, "Authorization", "none"),
        ..rec.clone()
    };
    assert_eq!(
        recover_receipt(&cp, &crec, &AtomicBool::new(false))
            .unwrap()
            .unwrap(),
        b"CUSTOM"
    );

    // ComfyUI driver recovery uses /history/{id} and /view (no POST).
    let (furl, _) = mock_server(|_, head, _| {
        let first_line = head.lines().next().unwrap_or("");
        assert!(
            first_line.starts_with("GET "),
            "comfy recovery must never POST: {first_line}"
        );
        if first_line.starts_with("GET /view?") {
            (200, "image/png", vec![], b"COMFY_PNG".to_vec())
        } else {
            (
                200,
                "application/json",
                vec![],
                br#"{"p_7":{"status":{"status_str":"success","completed":true},"outputs":{"9":{"images":[{"filename":"out.png","subfolder":"","type":"output"}]}}}}"#.to_vec(),
            )
        }
    });
    let mut fp = Profile::new(Driver::Comfyui, "comfy-rec".into());
    fp.name = "Comfy".into();
    fp.base_url = furl.clone();
    fp.capabilities = vec![Capability::Image];
    fp.workflow = Some(
        paida_generation::Workflow::import(json!({
            "6": {"class_type": "CLIPTextEncode", "inputs": {"text": "x"}}
        }))
        .unwrap(),
    );
    let frec = Receipt {
        external_id: "p_7".into(),
        service_id: "comfy-rec".into(),
        driver: Driver::Comfyui,
        account_hash: paida_generation::account_hash(&furl, "Authorization", "none"),
        ..rec.clone()
    };
    assert_eq!(
        recover_receipt(&fp, &frec, &AtomicBool::new(false))
            .unwrap()
            .unwrap(),
        b"COMFY_PNG"
    );

    let _ = fs::remove_dir_all(receipts_file.parent().unwrap());
}
