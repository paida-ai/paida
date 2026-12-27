use super::{fixtures::*, support::*};
use paida_generation::*;
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

static STOP: AtomicBool = AtomicBool::new(false);

struct Fixture {
    guard: ReceiptsGuard,
    profile: Profile,
    log: Arc<Mutex<Vec<CapturedReq>>>,
    halt: Arc<AtomicBool>,
    fail_view: Arc<AtomicBool>,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.halt.store(true, Ordering::Release);
    }
}
impl Fixture {
    fn new(wf: WorkflowPreset) -> Self {
        let guard = ReceiptsGuard::new("typed-flow");
        let log = Arc::new(Mutex::new(Vec::<CapturedReq>::new()));
        let calls = Arc::clone(&log);
        let output = wf.workflow.as_ref().unwrap().output_node.clone().unwrap();
        let fail_view = Arc::new(AtomicBool::new(false));
        let fail = Arc::clone(&fail_view);
        let (url, halt) = mock_server(move |index, r| {
            calls.lock().unwrap().push(r.clone());
            let value = match (r.method.as_str(), r.target.as_str()) {
                ("POST", "/api/upload/image") => {
                    let body = String::from_utf8_lossy(&r.body);
                    let ext = if body.contains(".mp4\"") {
                        "mp4"
                    } else if body.contains(".wav\"") {
                        "wav"
                    } else {
                        "png"
                    };
                    json!({"name":format!("asset-{index}.{ext}"),"subfolder":"inputs","type":"input"})
                }
                ("POST", "/api/prompt") => json!({"prompt_id":"job1"}),
                ("GET", "/api/history/job1") => json!({"job1":{
                    "status":{"status_str":"success","completed":true},
                    "outputs":{
                        output.clone():{"gifs":[{"filename":"take.mp4","type":"output"}]},
                        "111":{"images":[{"filename":"poster.png","type":"output"}]}
                    }
                }}),
                ("GET", path) if path.starts_with("/api/view?filename=take.mp4") => {
                    if fail.load(Ordering::SeqCst) {
                        return (500, "application/json", vec![], b"{}".to_vec());
                    }
                    return (200, "video/mp4", vec![], b"recognized video".to_vec());
                }
                _ => return (400, "application/json", vec![], b"{}".to_vec()),
            };
            (
                200,
                "application/json",
                vec![],
                value.to_string().into_bytes(),
            )
        });
        let mut profile = profile(wf);
        profile.base_url = format!("{url}/api");
        Self {
            guard,
            profile,
            log,
            halt,
            fail_view,
        }
    }
    fn submit(
        &self,
        input: Input,
        extras: &RequestExtras,
    ) -> std::result::Result<Vec<u8>, GenError> {
        generate_with(&self.profile, input, Some(extras), &STOP, &|_| {})
    }
    fn graph(&self) -> Value {
        let log = self.log.lock().unwrap();
        let body = &log.iter().find(|r| r.target == "/api/prompt").unwrap().body;
        serde_json::from_slice::<Value>(body).unwrap()["prompt"].clone()
    }
    fn receipt(&self) -> Receipt {
        ReceiptStore::load(&self.guard.path)
            .get("studio-local", "job1")
            .unwrap()
            .clone()
    }
}

#[test]
fn real_multipart_types_optional_pruning_and_scalar_binding_share_a_single_dispatch() {
    let f = Fixture::new(multi());
    let mut input = plain_input(Capability::ReferenceToVideo);
    input.images = vec![png()];
    input.seconds = Some(10);
    let extra = RequestExtras {
        videos: vec![mp4(24, 3, false)],
        audios: vec![wav()],
        ..Default::default()
    };
    assert_eq!(f.submit(input, &extra).unwrap(), b"recognized video");
    let graph = f.graph();
    assert_eq!(graph["90"]["inputs"]["image"], "inputs/asset-0.png");
    assert_eq!(graph["18"]["inputs"]["video"], "inputs/asset-1.mp4");
    assert_eq!(graph["11"]["inputs"]["audio"], "inputs/asset-2.wav");
    assert_eq!(graph["4"]["inputs"]["value"], "shot {{untrusted}}");
    assert_eq!(graph["8"]["inputs"]["seed"], 31);
    assert_eq!(graph["7"]["inputs"]["steps"], 8);
    assert_eq!(graph["8"]["inputs"]["strength"], 0.6);
    assert_eq!(graph["8"]["inputs"]["quality"], "fast");
    let h3 = &graph["6"]["inputs"];
    assert_eq!(h3["width"], 1280);
    assert_eq!(h3["height"], 736);
    assert_eq!(h3["length"], 243);
    assert_eq!(h3["ref_images.ref_image_0"], json!(["90", 0]));
    assert!(h3.get("ref_images.ref_image_1").is_none());
    assert_eq!(h3["ref_videos.ref_video_0"], json!(["18", 0]));
    assert_eq!(h3["ref_audios.ref_audio_0"], json!(["11", 0]));
    for id in ["19", "101", "102"] {
        assert!(graph.get(id).is_none());
    }
    for unused in [
        "unused",
        "sample1",
        "sample2",
        "ignored sample",
        "_meta",
        "variant_id",
    ] {
        assert!(!graph.to_string().contains(unused));
    }
    let log = f.log.lock().unwrap();
    assert_eq!(log.len(), 7);
    let socket = &log[3];
    assert_eq!(socket.method, "GET");
    assert!(socket.target.starts_with("/api/ws?clientId=paida-"));
    assert!(header_value(&socket.headers, "Idempotency-Key").is_none());
    let post: Value = serde_json::from_slice(&log[4].body).unwrap();
    assert_eq!(
        socket.target,
        format!("/api/ws?clientId={}", post["client_id"].as_str().unwrap())
    );
    for (r, (mime, raw)) in log.iter().zip([
        ("image/png", png()),
        ("video/mp4", mp4(24, 3, false)),
        ("audio/wav", wav()),
    ]) {
        let body = String::from_utf8_lossy(&r.body);
        assert!(body.contains("name=\"image\"") && body.contains(mime));
        assert!(r.body.windows(raw.len()).any(|w| w == raw.as_slice()));
    }
    let keys = log
        .iter()
        .filter(|r| r.method == "POST")
        .map(|r| header_value(&r.headers, "Idempotency-Key").unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(keys.len(), 4);
    assert_eq!(
        header_value(&log[4].headers, "Idempotency-Key").unwrap(),
        f.receipt().idempotency_key
    );
}

#[test]
fn independent_audio_reference_removes_images_and_video_without_dummy_files() {
    let f = Fixture::new(multi());
    let input = plain_input(Capability::ReferenceToVideo);
    f.submit(
        input,
        &RequestExtras {
            audios: vec![wav()],
            ..Default::default()
        },
    )
    .unwrap();
    let graph = f.graph();
    let args = &graph["6"]["inputs"];
    assert!(args.get("ref_images.ref_image_0").is_none());
    assert!(args.get("ref_videos.ref_video_0").is_none());
    assert!(args.get("ref_audios.ref_audio_0").is_some());
    assert_eq!(graph["11"]["inputs"]["audio"], "inputs/asset-0.wav");
    assert_eq!(f.log.lock().unwrap().len(), 5);
}

#[test]
fn distinct_tail_file_and_exact_final_frame_for_both_input_conventions() {
    for separate in [true, false] {
        let f = Fixture::new(anchors());
        let mut input = plain_input(Capability::FirstLastFrame);
        input.images = vec![png()];
        if !separate {
            input.images.push(png());
        }
        let extras = RequestExtras {
            last_frame: separate.then(png),
            ..Default::default()
        };
        f.submit(input, &extras).unwrap();
        let graph = f.graph();
        assert_eq!(graph["4"]["inputs"]["image"], "inputs/asset-0.png");
        assert_eq!(graph["2"]["inputs"]["image"], "inputs/asset-1.png");
        assert_eq!(graph["3"]["inputs"]["frame_idx"], 0);
        assert_eq!(graph["5"]["inputs"]["frame_idx"], 123);
        assert_eq!(f.log.lock().unwrap().len(), 6);
    }
}

#[test]
fn rejected_media_fails_before_uploading_anything() {
    let f = Fixture::new(multi());
    for bad in [
        RequestExtras {
            audios: vec![vec![]],
            ..Default::default()
        },
        RequestExtras {
            audios: vec![b"not audio".to_vec()],
            ..Default::default()
        },
        RequestExtras {
            videos: vec![mp4(24, 2, true)],
            ..Default::default()
        },
        RequestExtras {
            videos: vec![mp4(30, 2, false)],
            ..Default::default()
        },
        RequestExtras {
            flow: Some(WorkflowSelection {
                variant_id: "wrong".into(),
                ..Default::default()
            }),
            ..Default::default()
        },
    ] {
        let mut input = plain_input(Capability::ReferenceToVideo);
        input.images = vec![png()];
        assert!(f.submit(input, &bad).is_err());
    }
    let mut input = plain_input(Capability::ReferenceToVideo);
    input.images = vec![png(), b"not png".to_vec()];
    assert!(f.submit(input, &RequestExtras::default()).is_err());
    assert!(f.log.lock().unwrap().is_empty());
}

#[test]
fn interrupted_view_is_recovered_by_get_only_after_replacing_default() {
    let mut f = Fixture::new(multi());
    f.fail_view.store(true, Ordering::SeqCst);
    let input = || {
        let mut job = plain_input(Capability::ReferenceToVideo);
        job.images = vec![png()];
        job
    };
    let extra = RequestExtras::default();
    assert_eq!(
        f.submit(input(), &extra).unwrap_err().code,
        "download_failed"
    );
    let receipt = f.receipt();
    assert_ne!(receipt.status, ReceiptStatus::Succeeded);
    assert_eq!(
        f.submit(input(), &extra).unwrap_err().code,
        "duplicate_pending_task"
    );
    let mut newer = f.profile.workflows[0].next_version();
    f.profile.workflows[0].enabled = false;
    f.profile.workflows[0].default = false;
    let wf = newer.workflow.as_mut().unwrap();
    let graph = wf.graph.as_object_mut().unwrap();
    let video = graph.remove("99").unwrap();
    graph.insert("80".into(), video);
    wf.output_node = Some("80".into());
    f.profile.workflows.push(newer);
    let before = f.log.lock().unwrap().len();
    f.fail_view.store(false, Ordering::SeqCst);
    let restored =
        recover_receipt_for_capability(&f.profile, &receipt, Capability::ReferenceToVideo, &STOP)
            .unwrap();
    assert_eq!(restored.unwrap(), b"recognized video");
    let log = f.log.lock().unwrap();
    assert_eq!(log.iter().filter(|r| r.target == "/api/prompt").count(), 1);
    assert!(log[before..].iter().all(|r| r.method == "GET"));
    assert_eq!(log[before].target, "/api/history/job1");
    assert_eq!(f.receipt().status, ReceiptStatus::Succeeded);
}

#[test]
fn dependency_probe_is_get_only_scoped_and_redacted() {
    let capture = Arc::new(Mutex::new(vec![]));
    let logs = Arc::clone(&capture);
    let (base, stop) = mock_server(move |_, r| {
        logs.lock().unwrap().push(r.clone());
        (
            200,
            "application/json",
            vec![],
            json!({"UNETLoader":{"input":{"required":{"unet_name":[["private_weights"]]}}}})
                .to_string()
                .into_bytes(),
        )
    });
    let mut p = profile(multi());
    p.base_url = format!("{base}/api");
    let issues = flow::check_dependencies(&p, &p.workflows[0]).unwrap();
    assert!(issues.iter().any(|m| m.contains("unet_name")));
    assert!(!issues.join("").contains("private_weights"));
    p.base_url = format!("{base}?token=not-allowed");
    assert!(flow::check_dependencies(&p, &p.workflows[0]).is_err());
    let log = capture.lock().unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].target, "/api/object_info");
    assert_eq!(log[0].method, "GET");
    assert!(log[0].body.is_empty());
    stop.store(true, Ordering::Release);
}

#[test]
fn typed_recovery_requires_original_immutable_version_model_capability_and_account() {
    let mut f = Fixture::new(multi());
    f.fail_view.store(true, Ordering::SeqCst);
    let mut input = plain_input(Capability::ReferenceToVideo);
    input.images.push(png());
    let extras = RequestExtras::default();
    let cap = input.capability;
    let plan = resolve_plan(&f.profile, cap, 1, None, None, &extras)
        .unwrap()
        .unwrap();
    assert!(f.submit(input, &extras).is_err());
    let receipt = f.receipt();
    f.profile.workflows[0].enabled = false;
    f.profile.workflows[0].default = false;
    let before = f.log.lock().unwrap().len();
    f.fail_view.store(false, Ordering::SeqCst);
    for field in ["model", "id", "version", "fingerprint", "capability"] {
        let mut changed = plan.clone();
        match field {
            "model" => changed.model_id = "another".into(),
            "id" => changed.selection.variant_id = "another".into(),
            "version" => changed.selection.version = 2,
            "fingerprint" => changed.fingerprint = "00".repeat(32),
            _ => changed.capability = Capability::FirstLastFrame,
        }
        assert_eq!(
            recover_receipt_for_workflow(&f.profile, &receipt, cap, &changed, &STOP)
                .unwrap_err()
                .code,
            "workflow_mismatch"
        );
    }
    let mut other = receipt.clone();
    other.account_hash = "another".into();
    assert_eq!(
        recover_receipt_for_workflow(&f.profile, &other, cap, &plan, &STOP)
            .unwrap_err()
            .code,
        "account_mismatch"
    );
    let mut edited = f.profile.clone();
    node(&mut edited.workflows[0], "8")["changed"] = json!(1);
    assert_eq!(
        recover_receipt_for_workflow(&edited, &receipt, cap, &plan, &STOP)
            .unwrap_err()
            .code,
        "workflow_mismatch"
    );
    assert_eq!(f.log.lock().unwrap().len(), before);
    assert!(!f.profile.supports(cap));
    let result = recover_receipt_for_workflow(&f.profile, &receipt, cap, &plan, &STOP).unwrap();
    assert_eq!(result.unwrap(), b"recognized video");
    let log = f.log.lock().unwrap();
    assert_eq!(log.len(), before + 2);
    assert!(log[before..].iter().all(|r| r.method == "GET"));
}

#[test]
fn stale_profile_output_must_not_be_substituted_for_the_reviewed_node() {
    let f = Fixture::new(multi());
    let cap = Capability::ReferenceToVideo;
    let args = RequestExtras::default();
    let plan = resolve_plan(&f.profile, cap, 1, None, None, &args)
        .unwrap()
        .unwrap();
    let mut input = plain_input(cap);
    input.images.push(png());
    f.submit(input, &args).unwrap();
    let mut profile = f.profile.clone();
    let wf = profile.workflows[0].workflow.as_mut().unwrap();
    wf.graph["80"] = wf.graph["99"].clone();
    wf.output_node = Some("80".into());
    let count = f.log.lock().unwrap().len();
    assert_eq!(
        recover_receipt_for_workflow(&profile, &f.receipt(), cap, &plan, &STOP)
            .unwrap_err()
            .code,
        "workflow_mismatch"
    );
    assert_eq!(f.log.lock().unwrap().len(), count);
}

#[test]
fn a_new_connection_can_be_probed_but_cannot_execute_until_a_model_is_enabled() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let capture = Arc::clone(&log);
    let (base, stop) = mock_server(move |_, r| {
        capture
            .lock()
            .unwrap()
            .push((r.method.clone(), r.target.clone()));
        (200, "application/json", vec![], b"{}".to_vec())
    });
    let mut p = Profile::new(Driver::Comfyui, "unconfigured".into());
    p.base_url = format!("{base}/api");
    p.name = "Test service".into();
    p.capabilities.clear();
    probe(&p, None).unwrap();
    let result = generate_with(&p, plain_input(Capability::Image), None, &STOP, &|_| {});
    assert!(result.is_err());
    stop.store(true, Ordering::Release);
    assert_eq!(
        *log.lock().unwrap(),
        [("GET".into(), "/api/system_stats".into())]
    );
}

#[test]
fn a_forged_private_parameter_fails_before_uploading_the_first_file() {
    let f = Fixture::new(multi());
    let mut pin = f.profile.workflows[0].selection();
    pin.overrides.insert("strength".into(), json!(0.9));
    let mut input = plain_input(Capability::ReferenceToVideo);
    input.images = vec![png()];
    let result = f.submit(
        input,
        &RequestExtras {
            flow: Some(pin),
            ..Default::default()
        },
    );
    assert!(result.is_err());
    assert!(f.log.lock().unwrap().is_empty());
}
