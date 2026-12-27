//! Recover exactly the same asset as the initial ComfyUI execution.
mod support;

use paida_generation::{
    Capability, Driver, Input, ModelEntry, ModelModality, Profile, Receipt, ReceiptStore, Workflow,
    generate_with, recover_receipt, recover_receipt_for_capability,
};
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use support::{ReceiptsGuard, mock_server};

static STOP: AtomicBool = AtomicBool::new(false);

struct Fixture {
    guard: ReceiptsGuard,
    profile: Profile,
    requests: Arc<Mutex<Vec<String>>>,
    shutdown: Arc<AtomicBool>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
    }
}

impl Fixture {
    fn new(capability: Capability, outputs: Value) -> Self {
        let guard = ReceiptsGuard::new("comfy-recovery");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let observed = Arc::clone(&requests);
        let (base, shutdown) = mock_server(move |_, req| {
            observed
                .lock()
                .unwrap()
                .push(format!("{} {}", req.method, req.target));
            let (mime, response) = match (req.method.as_str(), req.target.as_str()) {
                ("POST", "/prompt") => ("application/json", br#"{"prompt_id":"take-2"}"#.to_vec()),
                ("GET", "/history/take-2") if outputs.is_null() => {
                    ("image/png", b"untrusted-poster".to_vec())
                }
                ("GET", "/history/take-2") => (
                    "application/json",
                    serde_json::to_vec(&json!({
                        "take-2": {"status": {"completed": true}, "outputs": outputs}
                    }))
                    .unwrap(),
                ),
                ("GET", path) if path.starts_with("/view?") => {
                    let name = path
                        .split("filename=")
                        .nth(1)
                        .unwrap()
                        .split('&')
                        .next()
                        .unwrap();
                    let mime = if name.ends_with(".png") {
                        "image/png"
                    } else {
                        "video/mp4"
                    };
                    (mime, name.as_bytes().to_vec())
                }
                _ => return (400, "application/json", vec![], b"{}".to_vec()),
            };
            (200, mime, vec![], response)
        });
        let mut profile = Profile::new(Driver::Comfyui, "comfy-local".into());
        profile.name = "Offline fixture".into();
        profile.base_url = base;
        profile.capabilities = vec![capability];
        profile.poll_ms = 100;
        profile.workflow = Some(
            Workflow::import(json!({
                "1": {"class_type":"CLIPTextEncode","inputs":{"text":"{{prompt}}"}},
                "2": {"class_type":"SaveImage","inputs":{}},
                "3": {"class_type":"SaveVideo","inputs":{}}
            }))
            .unwrap(),
        );
        Self {
            guard,
            profile,
            requests,
            shutdown,
        }
    }

    fn execute(&self, capability: Capability) -> Result<Vec<u8>, String> {
        generate_with(
            &self.profile,
            Input {
                capability,
                prompt: "A single shot".into(),
                dimensions: None,
                seconds: None,
                seed: Some(42),
                images: Vec::new(),
                mask: None,
            },
            None,
            &STOP,
            &|_| {},
        )
        .map_err(|e| format!("{}: {}", e.code, e.message))
    }

    /// One optional upgrade during generation. Recovery must stay GET-only,
    /// with no second upgrade, even after the service refused the first.
    fn calls_after_handshake(&self) -> Vec<String> {
        let calls = self.requests.lock().unwrap();
        assert!(calls[0].starts_with("GET /ws?clientId=paida-"));
        assert_eq!(calls.iter().filter(|s| s.starts_with("GET /ws")).count(), 1);
        calls[1..].to_vec()
    }

    fn receipt(&self) -> Receipt {
        ReceiptStore::load(&self.guard.path)
            .get(&self.profile.id, "take-2")
            .unwrap()
            .clone()
    }

    fn reconcile(&self, capability: Capability) -> Result<Option<Vec<u8>>, String> {
        recover_receipt_for_capability(&self.profile, &self.receipt(), capability, &STOP)
            .map_err(|e| e.code)
    }
}

fn mixed_outputs() -> Value {
    json!({
        "2": {"images": [{"filename": "poster.png"}]},
        "3": {"gifs": [{"filename": "clip.mp4"}]}
    })
}

#[test]
fn binary_history_is_not_a_recovered_video() {
    let fixture = Fixture::new(Capability::Video, Value::Null);
    assert!(
        fixture
            .execute(Capability::Video)
            .unwrap_err()
            .starts_with("invalid_json:")
    );
    assert_eq!(
        fixture.reconcile(Capability::Video).unwrap_err(),
        "invalid_json"
    );
    let calls = fixture.calls_after_handshake();
    assert_eq!(
        calls,
        ["POST /prompt", "GET /history/take-2", "GET /history/take-2"]
    );
}

#[test]
fn video_recovery_ignores_the_poster_on_another_output_node() {
    let fixture = Fixture::new(Capability::Video, mixed_outputs());
    let live = fixture.execute(Capability::Video).unwrap();
    assert_eq!(live, b"clip.mp4");
    let recovered = recover_receipt(&fixture.profile, &fixture.receipt(), &STOP).unwrap();
    assert_eq!(recovered, Some(live));
    let calls = fixture.calls_after_handshake();
    assert_eq!(calls.len(), 5);
    assert_eq!(calls[0], "POST /prompt");
    assert_eq!(calls[1], "GET /history/take-2");
    assert!(calls[2].starts_with("GET /view?filename=clip.mp4&"));
    assert_eq!(calls[1..3], calls[3..]);
}

#[test]
fn explicit_kind_resolves_mixed_workflows_even_on_the_same_node() {
    let mut fixture = Fixture::new(
        Capability::Video,
        json!({
            "3": {"images": [{"filename": "poster.png"}, {"filename": "take.WEBM"}]}
        }),
    );
    fixture.profile.capabilities.push(Capability::Image);
    let live = fixture.execute(Capability::Video).unwrap();
    assert_eq!(live, b"take.WEBM");
    assert_eq!(fixture.reconcile(Capability::Video), Ok(Some(live)));
    let err = recover_receipt(&fixture.profile, &fixture.receipt(), &STOP).unwrap_err();
    assert_eq!(err.code, "multiple_outputs");
    let calls = fixture.calls_after_handshake();
    assert_eq!(calls.len(), 6);
    assert_eq!(calls[1..3], calls[3..5]);
    assert_eq!(calls[5], "GET /history/take-2");
    assert!(!calls.iter().any(|r| r.contains("poster.png")));
}

#[test]
fn mixed_service_respects_the_declared_image_model() {
    let mut fixture = Fixture::new(Capability::Image, mixed_outputs());
    fixture.profile.capabilities.push(Capability::Video);
    fixture.profile.model = "image".into();
    let mut image = ModelEntry::new("image".into(), ModelModality::Image);
    image.capabilities = vec![Capability::Image];
    let mut video = ModelEntry::new("video".into(), ModelModality::Video);
    video.capabilities = vec![Capability::Video];
    fixture.profile.models = vec![image, video];
    let live = fixture.execute(Capability::Image).unwrap();
    assert_eq!(live, b"poster.png");
    assert_eq!(fixture.reconcile(Capability::Image), Ok(Some(live.clone())));
    let recovered = recover_receipt(&fixture.profile, &fixture.receipt(), &STOP).unwrap();
    assert_eq!(recovered, Some(live));
    let err = fixture.reconcile(Capability::Video).unwrap_err();
    assert_eq!(err, "unsupported_capability");
    let calls = fixture.calls_after_handshake();
    assert_eq!(calls.len(), 7);
    assert_eq!(calls[1..3], calls[3..5]);
    assert_eq!(calls[1..3], calls[5..]);
    assert!(!calls.iter().any(|r| r.contains("clip.mp4")));
}

#[test]
fn legacy_mixed_services_can_recover_a_single_unambiguous_output() {
    for (capability, name) in [
        (Capability::Image, "poster.png"),
        (Capability::Video, "clip.mp4"),
    ] {
        let mut fixture = Fixture::new(capability, json!({"3": {"images": [{"filename": name}]}}));
        fixture.profile.capabilities = vec![Capability::Image, Capability::Video];
        let live = fixture.execute(capability).unwrap();
        assert_eq!(live, name.as_bytes());
        let recovered = recover_receipt(&fixture.profile, &fixture.receipt(), &STOP).unwrap();
        assert_eq!(recovered, Some(live));
    }
}

#[test]
fn multiple_video_nodes_are_never_guessed_and_explicit_pins_are_honored() {
    let mut fixture = Fixture::new(
        Capability::Video,
        json!({
            "2": {"videos": [{"filename": "a.mp4"}]},
            "3": {"gifs": [{"filename": "b.mp4"}]}
        }),
    );
    assert!(
        fixture
            .execute(Capability::Video)
            .unwrap_err()
            .starts_with("multiple_outputs:")
    );
    assert_eq!(
        fixture.reconcile(Capability::Video).unwrap_err(),
        "multiple_outputs"
    );
    assert_eq!(fixture.calls_after_handshake().len(), 3);
    fixture.profile.workflow.as_mut().unwrap().output_node = Some("3".into());
    assert_eq!(
        fixture.reconcile(Capability::Video),
        Ok(Some(b"b.mp4".to_vec()))
    );
    let calls = fixture.calls_after_handshake();
    assert_eq!(calls.len(), 5);
    assert!(calls[4].starts_with("GET /view?filename=b.mp4&"));
    assert_eq!(calls.iter().filter(|r| r.starts_with("POST ")).count(), 1);
}

#[test]
fn a_video_request_never_downloads_a_poster_as_the_movie() {
    let fixture = Fixture::new(
        Capability::Video,
        json!({
            "2": {"images": [{"filename": "poster.png"}]}
        }),
    );
    assert!(
        fixture
            .execute(Capability::Video)
            .unwrap_err()
            .starts_with("no_matching_output:")
    );
    assert_eq!(
        fixture.reconcile(Capability::Video).unwrap_err(),
        "no_matching_output"
    );
    let calls = fixture.calls_after_handshake();
    assert_eq!(
        calls,
        ["POST /prompt", "GET /history/take-2", "GET /history/take-2"]
    );
}
