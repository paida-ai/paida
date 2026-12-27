//! Protocol & validation tests for FirstLastFrame and ReferenceToVideo across Tela and OpenAI drivers.
use base64::{Engine, engine::general_purpose::STANDARD};
use paida_generation::{
    Capability, Driver, Input, Profile, RequestExtras, generate_with, idempotency_key_with_extras,
    validate_inputs_with,
};
use serde_json::Value;
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex, atomic::AtomicBool},
    thread,
    time::Duration,
};

fn spawn_capture(
    reply: Vec<u8>,
    mime: &'static str,
) -> (String, Arc<Mutex<Vec<(String, String, Vec<u8>)>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    let log_bg = log.clone();
    thread::spawn(move || {
        let _ = listener.set_nonblocking(false);
        for stream in listener.incoming().take(4) {
            let Ok(mut s) = stream else { break };
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            let mut header_end = None;
            let mut content_len = 0usize;
            while let Ok(n) = s.read(&mut tmp) {
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if header_end.is_none()
                    && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    header_end = Some(pos + 4);
                    let head = String::from_utf8_lossy(&buf[..pos]);
                    for line in head.lines() {
                        if let Some((k, v)) = line.split_once(':')
                            && k.trim().eq_ignore_ascii_case("content-length")
                        {
                            content_len = v.trim().parse().unwrap_or(0);
                        }
                    }
                }
                if let Some(h) = header_end
                    && buf.len() >= h + content_len
                {
                    break;
                }
            }
            let h = header_end.unwrap_or(buf.len());
            let head = String::from_utf8_lossy(&buf[..h]).to_string();
            let path = head
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("")
                .to_owned();
            let body = buf[h..buf.len().min(h + content_len)].to_vec();
            log_bg.lock().unwrap().push((path, head, body));
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                reply.len()
            );
            let _ = s.write_all(resp.as_bytes());
            let _ = s.write_all(&reply);
            let _ = s.flush();
        }
    });
    (format!("http://{addr}"), log)
}

fn video_profile(driver: Driver, url: String) -> Profile {
    let mut p = Profile::new(driver, "vid-mode".into());
    p.name = "Video Mode Mock".into();
    p.base_url = url;
    p.model = "singularity-v3".into();
    p.capabilities = vec![
        Capability::Video,
        Capability::ImageToVideo,
        Capability::FirstLastFrame,
        Capability::ReferenceToVideo,
    ];
    p.poll_ms = 50;
    p
}

#[test]
fn tela_sends_first_and_last_frame_fields_for_first_last_frame() {
    let fake_mp4 = b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom".to_vec();
    let (url, log) = spawn_capture(fake_mp4, "video/mp4");
    let p = video_profile(Driver::Tela, url);
    let first = b"FIRST-PNG-BYTES".to_vec();
    let last = b"LAST-PNG-BYTES".to_vec();
    let stop = AtomicBool::new(false);

    // Path 1: single image + extras.last_frame
    let extras = RequestExtras {
        last_frame: Some(last.clone()),
        ..Default::default()
    };
    let out = generate_with(
        &p,
        Input {
            capability: Capability::FirstLastFrame,
            prompt: "smooth transition".into(),
            dimensions: None,
            seconds: Some(2),
            seed: Some(11),
            images: vec![first.clone()],
            mask: None,
        },
        Some(&extras),
        &stop,
        &|_| {},
    )
    .unwrap();
    assert!(!out.is_empty());

    // Path 2: two images in Input::images without extras.last_frame
    let out2 = generate_with(
        &p,
        Input {
            capability: Capability::FirstLastFrame,
            prompt: "smooth transition 2".into(),
            dimensions: None,
            seconds: Some(2),
            seed: Some(12),
            images: vec![first.clone(), last.clone()],
            mask: None,
        },
        None,
        &stop,
        &|_| {},
    )
    .unwrap();
    assert!(!out2.is_empty());

    let entries = log.lock().unwrap();
    assert_eq!(entries.len(), 2);
    let expected_first = format!("data:image/png;base64,{}", STANDARD.encode(&first));
    let expected_last = format!("data:image/png;base64,{}", STANDARD.encode(&last));
    for (path, _, body) in entries.iter() {
        assert_eq!(path, "/v1/videos");
        let v: Value = serde_json::from_slice(body).unwrap();
        assert_eq!(v["first_frame"], expected_first);
        assert_eq!(v["last_frame"], expected_last);
        assert!(v.get("refs").is_none());
        assert!(v.get("input_reference").is_none());
    }
}

#[test]
fn tela_sends_refs_array_for_multi_image_reference_to_video() {
    let fake_mp4 = b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom".to_vec();
    let (url, log) = spawn_capture(fake_mp4, "video/mp4");
    let p = video_profile(Driver::Tela, url);
    let img1 = b"REF-ONE".to_vec();
    let img2 = b"REF-TWO".to_vec();
    let stop = AtomicBool::new(false);

    generate_with(
        &p,
        Input {
            capability: Capability::ReferenceToVideo,
            prompt: "<Picture 1> meets <Picture 2>".into(),
            dimensions: None,
            seconds: Some(2),
            seed: Some(13),
            images: vec![img1.clone(), img2.clone()],
            mask: None,
        },
        None,
        &stop,
        &|_| {},
    )
    .unwrap();

    let entries = log.lock().unwrap();
    assert_eq!(entries.len(), 1);
    let v: Value = serde_json::from_slice(&entries[0].2).unwrap();
    let refs = v["refs"].as_array().unwrap();
    assert_eq!(refs.len(), 2);
    assert_eq!(
        refs[0],
        format!("data:image/png;base64,{}", STANDARD.encode(&img1))
    );
    assert_eq!(
        refs[1],
        format!("data:image/png;base64,{}", STANDARD.encode(&img2))
    );
    assert!(v.get("first_frame").is_none());
    assert!(v.get("last_frame").is_none());
}

#[test]
fn renaming_reference_mode_preserves_its_wire_value_and_existing_receipts() {
    let cap = Capability::ReferenceToVideo;
    assert_eq!(cap.label(), "全能参考");
    assert_eq!(serde_json::to_value(cap).unwrap(), "reference_to_video");
    assert_eq!(Capability::ImageToVideo.label(), "图生视频");

    // A v1 job submitted by a previous desktop must not be sent again when
    // the user reopens it after the display name changes.
    let existing = idempotency_key_with_extras(
        "svc",
        "h3",
        cap,
        "回眸",
        None,
        Some(5),
        Some(42),
        &[b"photo".to_vec()],
        Some("16:9"),
        Some("448P"),
        Some(true),
    );
    assert_eq!(
        existing,
        "8a2ba74ced1eaa2d5b9a41919ab3bd0c4e7107475aeb8d5eadf9d0d793d81313"
    );
}

#[test]
fn validation_and_idempotency_enforce_first_last_frame_order() {
    let p = video_profile(Driver::Tela, "http://127.0.0.1:8765".into());
    let with_last = RequestExtras {
        last_frame: Some(vec![1, 2, 3]),
        ..Default::default()
    };
    assert!(
        validate_inputs_with(
            &p,
            Capability::FirstLastFrame,
            "transition",
            1,
            None,
            Some(2),
            Some(&with_last),
        )
        .is_ok()
    );
    assert!(
        validate_inputs_with(
            &p,
            Capability::FirstLastFrame,
            "transition",
            1,
            None,
            Some(2),
            None,
        )
        .is_err()
    );
    assert!(
        validate_inputs_with(
            &p,
            Capability::ImageToVideo,
            "motion",
            1,
            None,
            Some(2),
            Some(&with_last),
        )
        .is_err()
    );
    let ab = idempotency_key_with_extras(
        &p.id,
        &p.model,
        Capability::FirstLastFrame,
        "transition",
        None,
        Some(2),
        Some(1),
        &[b"A".to_vec(), b"B".to_vec()],
        None,
        None,
        None,
    );
    let ba = idempotency_key_with_extras(
        &p.id,
        &p.model,
        Capability::FirstLastFrame,
        "transition",
        None,
        Some(2),
        Some(1),
        &[b"B".to_vec(), b"A".to_vec()],
        None,
        None,
        None,
    );
    assert_ne!(ab, ba, "swapping start and end frames must change key");
}
