//! Integration tests for headless audio planning, generation, idempotency,
//! cancellation, drift rejection, JS pricing quotes, and persistence.
use paida_core::{
    Session,
    audio::{AudioCapability, AudioOptions, NORMALIZED_SAMPLE_RATE},
    canvas::Kind,
    generation::{
        Capability, Catalogue, Credential, Driver, ModelEntry, ModelModality, Profile, Settings,
        install_plugin,
    },
    media,
    project::{MEDIA, uid},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct IsolatedEnv {
    base: PathBuf,
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl IsolatedEnv {
    fn new(tag: &str) -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let base = std::env::temp_dir().join(format!("paida-audio-jobs-{tag}-{}", uid()));
        fs::create_dir_all(&base).unwrap();
        unsafe {
            std::env::set_var("PAIDA_TASK_JOURNAL_PATH", base.join("tasks.json"));
            std::env::set_var("PAIDA_RECEIPTS_PATH", base.join("receipts.json"));
            std::env::set_var("PAIDA_MOCK_AUDIO_KEY", "mock-audio-key-placeholder-01");
        }
        Self {
            base,
            _guard: guard,
        }
    }

    fn open_project(&self, name: &str) -> (PathBuf, Session) {
        let dir = self.base.join(name);
        let session = Session::open(dir.clone()).unwrap();
        (dir, session)
    }
}

impl Drop for IsolatedEnv {
    fn drop(&mut self) {
        unsafe {
            std::env::remove_var("PAIDA_TASK_JOURNAL_PATH");
            std::env::remove_var("PAIDA_RECEIPTS_PATH");
            std::env::remove_var("PAIDA_MOCK_AUDIO_KEY");
        }
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn synth_wav(dir: &Path, name: &str, seconds: f32) -> Vec<u8> {
    let out = dir.join(name);
    let filter = format!("sine=frequency=440:duration={seconds}");
    media::capture(
        Command::new(media::binary("ffmpeg"))
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                &filter,
                "-ac",
                "1",
                "-ar",
                "24000",
                "-c:a",
                "pcm_s16le",
                "-y",
            ])
            .arg(&out),
    )
    .unwrap();
    fs::read(&out).unwrap()
}

fn wait_task(session: &mut Session, task_id: u64) -> paida_core::jobs::Receipt {
    let start = Instant::now();
    loop {
        session.collect_media();
        let receipt = session.jobs.receipt(task_id).unwrap().clone();
        if !matches!(receipt.status, "running" | "stopping") {
            return receipt;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "task timed out");
        thread::sleep(Duration::from_millis(15));
    }
}

fn media_entries(root: &Path) -> Vec<String> {
    let dir = root.join(MEDIA);
    if !dir.is_dir() {
        return vec![];
    }
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn spawn_mock<F>(handler: F) -> String
where
    F: Fn(&str, &str) -> (u16, &'static str, Vec<u8>) + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let handler = Arc::new(handler);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let h = handler.clone();
            thread::spawn(move || {
                let mut s = stream;
                let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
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
                    return;
                }
                let raw = String::from_utf8_lossy(&buf);
                let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
                let (status, ctype, payload) = h(head, body);
                let reason = match status {
                    200 => "OK",
                    202 => "Accepted",
                    400 => "Bad Request",
                    404 => "Not Found",
                    503 => "Service Unavailable",
                    _ => "Status",
                };
                let resp = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = s.write_all(resp.as_bytes());
                let _ = s.write_all(&payload);
                let _ = s.flush();
            });
        }
    });
    format!("http://{addr}")
}

fn openai_speech_profile(base_url: String) -> Profile {
    let mut profile = Profile::new(Driver::Openai, "tts-openai".into());
    profile.name = "Mock Speech".into();
    profile.base_url = base_url;
    profile.model = "tts-1".into();
    profile.capabilities = vec![Capability::Speech];
    profile.credential = Some(Credential::Env("PAIDA_MOCK_AUDIO_KEY".into()));
    let mut entry = ModelEntry::new("tts-1".into(), ModelModality::Audio);
    entry.capabilities = vec![Capability::Speech];
    entry.voices = vec!["alloy".into(), "nova".into()];
    profile.models = vec![entry];
    profile
}

fn speech_opts(
    service: Option<&str>,
    model: Option<&str>,
    voice: Option<&str>,
    request_id: Option<&str>,
) -> AudioOptions {
    AudioOptions {
        service: service.map(str::to_owned),
        model: model.map(str::to_owned),
        capability: AudioCapability::Speech,
        voice: voice.map(str::to_owned),
        seconds: None,
        request_id: request_id.map(str::to_owned),
    }
}

fn audio_plugin_profile(base_url: String) -> Profile {
    let script = r#"globalThis.paida = {
      apiVersion: 1,
      id: "audio-plugin-demo",
      name: "Audio Plugin Demo",
      models: [
        {
          id: "music-v1",
          label: "Music V1",
          modality: "audio",
          capabilities: ["music"],
          durations: [2, 5]
        },
        {
          id: "sfx-v1",
          label: "SFX V1",
          modality: "audio",
          capabilities: ["sound_effect"],
          durations: [1, 3]
        }
      ],
      modelsRequest() { return { path: "models", method: "GET" }; },
      parseModels(input) { return input.data.items || []; },
      parameters(input) {
        if ("prompt" in input || "images" in input || "image_count" in input || "has_mask" in input || "references" in input) {
          throw new TypeError("forbidden data passed to parameters");
        }
        return {
          model: input.model,
          capability: input.capability,
          durations: input.model === "music-v1" ? [2, 5] : [1, 3]
        };
      },
      estimate(input) {
        if ("prompt" in input || "images" in input || "image_count" in input || "has_mask" in input || "references" in input) {
          throw new TypeError("forbidden data passed to estimate");
        }
        var secs = input.seconds || 2;
        return { amount: secs * 0.05, unit: "USD", detail: "local metadata estimate" };
      },
      submit(input) {
        return {
          path: "audio/jobs",
          method: "POST",
          body: {
            model: input.model,
            capability: input.capability,
            prompt: input.prompt,
            seconds: input.seconds || 2
          }
        };
      },
      poll(input) {
        return { path: "audio/jobs/" + input.taskId, method: "GET" };
      },
      parse(input) {
        if (input.data.status === "succeeded") {
          return { state: "succeeded", base64: input.data.audio_base64 };
        }
        if (input.data.status === "failed") {
          return { state: "failed" };
        }
        return { state: "pending", taskId: input.data.id, progress: input.data.progress || 20 };
      }
    };"#;
    let mut profile = install_plugin(script.to_owned(), "plug-audio".into()).unwrap();
    profile.base_url = base_url;
    profile.poll_ms = 50;
    profile.credential = Some(Credential::Env("PAIDA_MOCK_AUDIO_KEY".into()));
    profile
}

fn catalogue_with(profiles: Vec<Profile>, defaults: Vec<(Capability, &str)>) -> Catalogue {
    let mut map = BTreeMap::new();
    for (cap, id) in defaults {
        map.insert(cap, id.to_owned());
    }
    Catalogue::new(Settings {
        version: 1,
        services: profiles,
        defaults: map,
    })
    .unwrap()
}

#[test]
fn audio_plan_metadata_privacy_plugin_quote_and_mismatched_providers() {
    let env = IsolatedEnv::new("plan");
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_c = hits.clone();
    let mock_url = spawn_mock(move |_, _| {
        hits_c.fetch_add(1, Ordering::SeqCst);
        (500, "application/json", br#"{}"#.to_vec())
    });

    let (_, mut s) = env.open_project("proj");
    let mut disabled = openai_speech_profile(mock_url.clone());
    disabled.id = "tts-off".into();
    disabled.enabled = false;
    let mut img_only = Profile::new(Driver::Openai, "img-svc".into());
    img_only.name = "Img".into();
    img_only.base_url = mock_url.clone();
    img_only.model = "img-1".into();
    img_only.capabilities = vec![Capability::Image];
    let mut multi_no_default = openai_speech_profile(mock_url.clone());
    multi_no_default.id = "tts-multi".into();
    multi_no_default.model = String::new();
    let mut m2 = ModelEntry::new("tts-2".into(), ModelModality::Audio);
    m2.capabilities = vec![Capability::Speech];
    multi_no_default.models.push(m2);
    let mut custom_audio = Profile::new(Driver::Custom, "cust-audio".into());
    custom_audio.name = "Custom".into();
    custom_audio.base_url = mock_url.clone();
    custom_audio.model = "cust-1".into();
    custom_audio.capabilities = vec![Capability::Speech];
    custom_audio.http = Some(paida_core::generation::HttpMapping::simple("audio"));

    s.services = catalogue_with(
        vec![
            openai_speech_profile(mock_url.clone()),
            audio_plugin_profile(mock_url.clone()),
            disabled,
            img_only,
            multi_no_default,
            custom_audio,
        ],
        vec![
            (Capability::Speech, "tts-openai"),
            (Capability::Music, "plug-audio"),
            (Capability::SoundEffect, "plug-audio"),
        ],
    );

    let secret_text_node = s
        .create(Kind::Text, [0., 0.], "私密备注", "PRIVATE_NOTE_DO_NOT_SEND")
        .unwrap();
    let img_node = s.create(Kind::Image, [0., 200.], "参考图", "").unwrap();
    let audio_node = s.create(Kind::Audio, [320., 0.], "旁白", "").unwrap();
    s.link(secret_text_node, audio_node, true).unwrap();
    s.link(img_node, audio_node, true).unwrap();

    // OpenAI Speech plan succeeds with no network and allowlisted metadata.
    let plan = s
        .audio_plan(
            audio_node,
            "你好拍嗒",
            &speech_opts(None, None, Some("nova"), Some("plan-req-1")),
        )
        .unwrap();
    assert_eq!(plan["service_id"], "tts-openai");
    assert_eq!(plan["model"], "tts-1");
    assert_eq!(plan["capability"], "speech");
    assert_eq!(plan["voice"], "nova");
    assert_eq!(plan["voices"], json!(["alloy", "nova"]));
    assert_eq!(plan["sends_media"], false);
    assert_eq!(plan["reference_ids"], json!([secret_text_node, img_node]));
    assert!(plan["estimate"].is_null());
    assert_eq!(plan["confirmation_required"], false);
    let plan_raw = plan.to_string();
    assert!(!plan_raw.contains(&mock_url));
    assert!(!plan_raw.contains("mock-audio-key-placeholder-01"));
    assert!(!plan_raw.contains("PRIVATE_NOTE_DO_NOT_SEND"));

    // Plugin Music plan invokes metadata-only estimate hook (no prompt/media sent).
    let music_plan = s
        .audio_plan(
            audio_node,
            "warm ambient chord",
            &AudioOptions {
                service: Some("plug-audio".into()),
                model: Some("music-v1".into()),
                capability: AudioCapability::Music,
                voice: None,
                seconds: Some(5),
                request_id: None,
            },
        )
        .unwrap();
    assert_eq!(music_plan["model"], "music-v1");
    assert_eq!(music_plan["estimate"]["amount"], 0.25);
    assert_eq!(music_plan["estimate"]["unit"], "USD");
    assert_eq!(music_plan["limits"]["durations"], json!([2, 5]));
    assert_eq!(music_plan["limits"]["seconds_allowed"], true);
    assert!(!music_plan.to_string().contains("apiVersion"));

    // Negative cases: mismatched node/provider/model/voice/duration/prompt/request_id.
    assert!(
        s.audio_plan(img_node, "hello", &speech_opts(None, None, None, None),)
            .is_err()
    );
    let bad_opts = [
        ("missing svc", speech_opts(Some("nope"), None, None, None)),
        (
            "disabled svc",
            speech_opts(Some("tts-off"), None, None, None),
        ),
        (
            "img-only svc",
            speech_opts(Some("img-svc"), None, None, None),
        ),
        (
            "custom driver",
            speech_opts(Some("cust-audio"), None, None, None),
        ),
        (
            "ambiguous multi",
            speech_opts(Some("tts-multi"), None, None, None),
        ),
        (
            "wrong model",
            speech_opts(Some("tts-openai"), Some("unknown"), None, None),
        ),
        (
            "bad voice",
            speech_opts(Some("tts-openai"), Some("tts-1"), Some("bad-voice"), None),
        ),
        ("bad req id", speech_opts(None, None, None, Some("  "))),
        (
            "openai seconds",
            AudioOptions {
                service: Some("tts-openai".into()),
                model: None,
                capability: AudioCapability::Speech,
                voice: None,
                seconds: Some(3),
                request_id: None,
            },
        ),
        (
            "openai music",
            AudioOptions {
                service: Some("tts-openai".into()),
                model: None,
                capability: AudioCapability::Music,
                voice: None,
                seconds: None,
                request_id: None,
            },
        ),
        (
            "plugin bad dur",
            AudioOptions {
                service: Some("plug-audio".into()),
                model: Some("music-v1".into()),
                capability: AudioCapability::Music,
                voice: None,
                seconds: Some(7),
                request_id: None,
            },
        ),
    ];
    for (label, opts) in bad_opts {
        assert!(
            s.audio_plan(audio_node, "hello", &opts).is_err(),
            "{label} should fail"
        );
    }
    assert!(
        s.audio_plan(audio_node, "   ", &speech_opts(None, None, None, None))
            .is_err()
    );
    assert!(
        s.start_audio(
            audio_node,
            "hello",
            speech_opts(None, None, None, None),
            false
        )
        .is_err()
    );
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

#[test]
fn openai_speech_roundtrip_no_overwrite_idempotency_undo_and_reopen() {
    let env = IsolatedEnv::new("openai");
    let wav = Arc::new(synth_wav(&env.base, "speech.wav", 0.35));
    let wav_c = wav.clone();
    let seen = Arc::new(Mutex::new(Vec::<(String, Value, Option<String>)>::new()));
    let seen_c = seen.clone();
    let mock_url = spawn_mock(move |head, body| {
        let line = head.lines().next().unwrap_or("").to_owned();
        if line.starts_with("POST /audio/speech ") {
            let idem = head.lines().find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.eq_ignore_ascii_case("idempotency-key")
                    .then(|| v.trim().to_owned())
            });
            let parsed: Value = serde_json::from_str(body).unwrap();
            seen_c.lock().unwrap().push((line, parsed, idem));
            (200, "audio/wav", wav_c.as_ref().clone())
        } else {
            (404, "application/json", br#"{}"#.to_vec())
        }
    });

    let (dir, mut s) = env.open_project("proj");
    s.services = catalogue_with(
        vec![openai_speech_profile(mock_url.clone())],
        vec![(Capability::Speech, "tts-openai")],
    );
    let note = s
        .create(Kind::Text, [0., 0.], "剧本", "PRIVATE_SCRIPT_SENTINEL")
        .unwrap();
    let node = s.create(Kind::Audio, [320., 0.], "配音", "").unwrap();
    s.link(note, node, true).unwrap();

    let t1 = s
        .start_audio(
            node,
            "你好世界",
            speech_opts(None, Some("tts-1"), Some("alloy"), Some("req-fixed-1")),
            true,
        )
        .unwrap();
    // Duplicate in-flight with same request_id is blocked.
    assert!(
        s.start_audio(
            node,
            "你好世界",
            speech_opts(None, Some("tts-1"), Some("alloy"), Some("req-fixed-1")),
            true,
        )
        .is_err()
    );
    let r1 = wait_task(&mut s, t1);
    assert_eq!(r1.status, "completed", "{}", r1.message);
    assert_eq!(r1.node_id, Some(node));
    assert_eq!(r1.kind, Some("speech"));
    assert_eq!(r1.service_id.as_deref(), Some("tts-openai"));
    assert_eq!(r1.model_id.as_deref(), Some("tts-1"));
    assert!(s.list_tasks(true, false).iter().any(|r| r.task_id == t1));

    let first_asset = s.node(node).unwrap().audio.clone().unwrap();
    assert_eq!(first_asset.sample_rate, Some(NORMALIZED_SAMPLE_RATE));
    assert_eq!(first_asset.capability, Some(AudioCapability::Speech));
    let origin = first_asset.generation.as_ref().unwrap();
    assert_eq!(origin.service_id, "tts-openai");
    assert_eq!(origin.model.as_deref(), Some("tts-1"));
    assert_eq!(origin.capability, AudioCapability::Speech);
    assert_eq!(origin.references, vec![note]);
    assert_eq!(origin.seed, None);

    // Outgoing HTTP payload contained ONLY selected textual prompt + model + voice.
    {
        let calls = seen.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            json!({"model": "tts-1", "input": "你好世界", "voice": "alloy"})
        );
        assert!(calls[0].2.as_deref().is_some_and(|k| !k.is_empty()));
        assert!(!calls[0].1.to_string().contains("PRIVATE_SCRIPT_SENTINEL"));
    }

    // Reusing completed request_id (same or different params) must NOT re-submit.
    assert!(
        s.start_audio(
            node,
            "你好世界",
            speech_opts(None, Some("tts-1"), Some("alloy"), Some("req-fixed-1")),
            true,
        )
        .is_err()
    );
    assert!(
        s.start_audio(
            node,
            "不同文本",
            speech_opts(None, Some("tts-1"), Some("alloy"), Some("req-fixed-1")),
            true,
        )
        .is_err()
    );
    assert_eq!(seen.lock().unwrap().len(), 1);

    // Second generation on occupied node preserves original and creates linked sibling.
    let t2 = s
        .start_audio(
            node,
            "第二段",
            speech_opts(None, Some("tts-1"), Some("nova"), None),
            true,
        )
        .unwrap();
    let r2 = wait_task(&mut s, t2);
    assert_eq!(r2.status, "completed", "{}", r2.message);
    let sibling = r2.node_id.unwrap();
    assert_ne!(sibling, node);
    assert_eq!(s.node(node).unwrap().audio.as_ref(), Some(&first_asset));
    assert_eq!(s.board.inputs(sibling), vec![note, node]);
    assert_eq!(seen.lock().unwrap().len(), 2);

    // Undo removes only the second node.
    assert!(s.undo());
    assert!(s.node(sibling).is_err());
    assert_eq!(s.node(node).unwrap().audio.as_ref(), Some(&first_asset));
    assert!(s.redo());
    assert!(s.node(sibling).is_ok());

    s.flush().unwrap();
    drop(s);

    // Reopen after moving folder: relative WAV survives AND request_id stays blocked.
    let moved = env.base.join("moved-proj");
    fs::rename(&dir, &moved).unwrap();
    let mut reopened = Session::open(moved.clone()).unwrap();
    reopened.services = catalogue_with(
        vec![openai_speech_profile(mock_url)],
        vec![(Capability::Speech, "tts-openai")],
    );
    assert!(
        moved
            .join(&reopened.node(node).unwrap().audio.as_ref().unwrap().file)
            .is_file()
    );
    assert!(
        moved
            .join(&reopened.node(sibling).unwrap().audio.as_ref().unwrap().file)
            .is_file()
    );
    assert!(
        reopened
            .start_audio(
                node,
                "你好世界",
                speech_opts(None, Some("tts-1"), Some("alloy"), Some("req-fixed-1")),
                true,
            )
            .is_err()
    );
    assert_eq!(seen.lock().unwrap().len(), 2);
}

#[test]
fn ambiguity_cancellation_and_deleted_or_changed_nodes_leave_no_corrupt_state() {
    let env = IsolatedEnv::new("guards");
    let wav = Arc::new(synth_wav(&env.base, "guard.wav", 0.3));
    let wav_c = wav.clone();
    let mode = Arc::new(AtomicUsize::new(0)); // 0=503, 1=400, 2=slow wav
    let mode_c = mode.clone();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_c = hits.clone();
    let release = Arc::new(AtomicBool::new(false));
    let rel_c = release.clone();
    let entered = Arc::new(AtomicBool::new(false));
    let ent_c = entered.clone();
    let mock_url = spawn_mock(move |head, _| {
        if !head.starts_with("POST /audio/speech ") {
            return (404, "application/json", br#"{}"#.to_vec());
        }
        hits_c.fetch_add(1, Ordering::SeqCst);
        match mode_c.load(Ordering::Acquire) {
            0 => (503, "application/json", br#"{"error":"down"}"#.to_vec()),
            1 => (
                400,
                "application/json",
                br#"{"error":"bad_input"}"#.to_vec(),
            ),
            _ => {
                ent_c.store(true, Ordering::Release);
                let start = Instant::now();
                while !rel_c.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(4) {
                    thread::sleep(Duration::from_millis(10));
                }
                (200, "audio/wav", wav_c.as_ref().clone())
            }
        }
    });

    let (dir, mut s) = env.open_project("proj");
    s.services = catalogue_with(
        vec![openai_speech_profile(mock_url.clone())],
        vec![(Capability::Speech, "tts-openai")],
    );
    let n1 = s.create(Kind::Audio, [0., 0.], "A", "initial").unwrap();
    let n2 = s.create(Kind::Audio, [400., 0.], "B", "initial").unwrap();

    // 1. Ambiguous 503 -> needs_reconciliation, blocks resubmit even with request_id=None.
    mode.store(0, Ordering::Release);
    let t_amb = s
        .start_audio(n1, "ambiguous", speech_opts(None, None, None, None), true)
        .unwrap();
    let r_amb = wait_task(&mut s, t_amb);
    assert_eq!(r_amb.status, "needs_reconciliation", "{}", r_amb.message);
    assert!(!r_amb.recoverable);
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    assert!(
        s.start_audio(n1, "ambiguous", speech_opts(None, None, None, None), true)
            .is_err()
    );
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    // 2. Definitive 400 -> failed (not ambiguous), fresh explicit resubmit allowed.
    mode.store(1, Ordering::Release);
    let t_bad = s
        .start_audio(n1, "reject-me", speech_opts(None, None, None, None), true)
        .unwrap();
    let r_bad = wait_task(&mut s, t_bad);
    assert_eq!(r_bad.status, "failed", "{}", r_bad.message);
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    let t_retry = s
        .start_audio(n1, "reject-me", speech_opts(None, None, None, None), true)
        .unwrap();
    assert_eq!(wait_task(&mut s, t_retry).status, "failed");
    assert_eq!(hits.load(Ordering::SeqCst), 3);

    // 3. Cancel in-flight request -> no audio attached, ambiguous key blocked.
    mode.store(2, Ordering::Release);
    entered.store(false, Ordering::Release);
    release.store(false, Ordering::Release);
    let t_cancel = s
        .start_audio(n1, "slow-cancel", speech_opts(None, None, None, None), true)
        .unwrap();
    let start = Instant::now();
    while !entered.load(Ordering::Acquire) {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(10));
    }
    assert!(s.jobs.cancel(t_cancel));
    release.store(true, Ordering::Release);
    let r_cancel = wait_task(&mut s, t_cancel);
    assert_eq!(
        r_cancel.status, "needs_reconciliation",
        "{}",
        r_cancel.message
    );
    assert!(s.node(n1).unwrap().audio.is_none());
    assert!(
        s.start_audio(n1, "slow-cancel", speech_opts(None, None, None, None), true)
            .is_err()
    );

    // 4. Delete node while worker is running -> result NOT applied, no orphan WAV.
    entered.store(false, Ordering::Release);
    release.store(false, Ordering::Release);
    let t_del = s
        .start_audio(
            n1,
            "deleted-target",
            speech_opts(None, None, None, None),
            true,
        )
        .unwrap();
    let start = Instant::now();
    while !entered.load(Ordering::Acquire) {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(10));
    }
    s.delete(&[n1]).unwrap();
    release.store(true, Ordering::Release);
    let r_del = wait_task(&mut s, t_del);
    assert_eq!(r_del.status, "needs_reconciliation", "{}", r_del.message);
    assert!(r_del.message.contains("已删除"));

    // 5. Modify target node prompt while worker is running -> result NOT applied.
    entered.store(false, Ordering::Release);
    release.store(false, Ordering::Release);
    let t_chg = s
        .start_audio(
            n2,
            "changed-target",
            speech_opts(None, None, None, None),
            true,
        )
        .unwrap();
    let start = Instant::now();
    while !entered.load(Ordering::Acquire) {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(10));
    }
    s.edit_text(n2, None, Some("edited-while-running".into()))
        .unwrap();
    release.store(true, Ordering::Release);
    let r_chg = wait_task(&mut s, t_chg);
    assert_eq!(r_chg.status, "needs_reconciliation", "{}", r_chg.message);
    assert!(r_chg.message.contains("已变更"));
    assert!(s.node(n2).unwrap().audio.is_none());
    assert!(media_entries(&dir).is_empty(), "{:?}", media_entries(&dir));

    // Reopen preserves ambiguity block on "ambiguous".
    s.flush().unwrap();
    drop(s);
    let mut reopened = Session::open(dir).unwrap();
    reopened.services = catalogue_with(
        vec![openai_speech_profile(mock_url)],
        vec![(Capability::Speech, "tts-openai")],
    );
    let before = hits.load(Ordering::SeqCst);
    assert!(
        reopened
            .start_audio(n1, "ambiguous", speech_opts(None, None, None, None), true)
            .is_err()
    );
    assert_eq!(hits.load(Ordering::SeqCst), before);
}

#[test]
fn plugin_music_async_generation_and_readonly_recovery() {
    let env = IsolatedEnv::new("plugin");
    let wav = synth_wav(&env.base, "music.wav", 0.35);
    let b64 = Arc::new(encode_base64(&wav));
    let b64_c = b64.clone();
    let posts = Arc::new(AtomicUsize::new(0));
    let posts_c = posts.clone();
    let phase = Arc::new(AtomicUsize::new(0)); // 0=503 on poll, 1=succeeded
    let phase_c = phase.clone();
    let mock_url = spawn_mock(move |head, body| {
        let line = head.lines().next().unwrap_or("");
        if line.starts_with("POST /audio/jobs ") {
            posts_c.fetch_add(1, Ordering::SeqCst);
            assert!(body.contains("music-v1"));
            (
                202,
                "application/json",
                br#"{"id":"aud_job_1","status":"pending","progress":15}"#.to_vec(),
            )
        } else if line.starts_with("GET /audio/jobs/aud_job_1 ") {
            if phase_c.load(Ordering::Acquire) == 0 {
                (503, "application/json", br#"{"error":"temp"}"#.to_vec())
            } else {
                let json = format!(
                    r#"{{"id":"aud_job_1","status":"succeeded","audio_base64":"{}"}}"#,
                    b64_c.as_str()
                );
                (200, "application/json", json.into_bytes())
            }
        } else {
            (404, "application/json", br#"{}"#.to_vec())
        }
    });

    let (dir, mut s) = env.open_project("proj");
    s.services = catalogue_with(
        vec![audio_plugin_profile(mock_url.clone())],
        vec![
            (Capability::Music, "plug-audio"),
            (Capability::SoundEffect, "plug-audio"),
        ],
    );
    let node = s.create(Kind::Audio, [0., 0.], "音乐", "").unwrap();
    let task = s
        .start_audio(
            node,
            "night piano loop",
            AudioOptions {
                service: Some("plug-audio".into()),
                model: Some("music-v1".into()),
                capability: AudioCapability::Music,
                voice: None,
                seconds: Some(2),
                request_id: Some("music-req-1".into()),
            },
            true,
        )
        .unwrap();
    let receipt = wait_task(&mut s, task);
    assert_eq!(
        receipt.status, "needs_reconciliation",
        "{}",
        receipt.message
    );
    assert!(receipt.recoverable);
    assert_eq!(receipt.external_id.as_deref(), Some("aud_job_1"));
    assert_eq!(posts.load(Ordering::SeqCst), 1);

    // Reopen and reconcile via GET only (zero additional POSTs).
    s.flush().unwrap();
    drop(s);
    phase.store(1, Ordering::Release);
    let mut reopened = Session::open(dir).unwrap();
    reopened.services = catalogue_with(
        vec![audio_plugin_profile(mock_url)],
        vec![(Capability::Music, "plug-audio")],
    );
    let rec_task = reopened.reconcile_task(task, false).unwrap();
    let rec = wait_task(&mut reopened, rec_task);
    assert_eq!(rec.status, "completed", "{}", rec.message);
    assert_eq!(posts.load(Ordering::SeqCst), 1);
    let asset = reopened.node(node).unwrap().audio.as_ref().unwrap();
    assert_eq!(asset.capability, Some(AudioCapability::Music));
    assert_eq!(
        asset.generation.as_ref().unwrap().model.as_deref(),
        Some("music-v1")
    );
}
