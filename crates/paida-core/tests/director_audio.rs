//! Tests verifying Director referencing of `Kind::Audio` nodes passes safe
//! textual metadata only (never audio bytes, paths, or provider provenance),
//! including mixed audio + image opt-in and staleness fingerprinting.
use image::{ImageFormat, Rgba, RgbaImage};
use paida_core::{
    Session,
    audio::{AudioAsset, AudioCapability, AudioOrigin},
    canvas::Kind,
    director::SendTurn,
    generation::{
        Capability, Catalogue, Credential, Driver, ModelEntry, ModelModality, Profile, Settings,
        TextModel, chat::ChatProtocol,
    },
    project::{MEDIA, uid},
};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

static ENV_LOCK: Mutex<()> = Mutex::new(());

struct TestEnv {
    base: PathBuf,
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl TestEnv {
    fn new(tag: &str) -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let base = std::env::temp_dir().join(format!("paida-dir-audio-{tag}-{}", uid()));
        fs::create_dir_all(&base).unwrap();
        unsafe {
            std::env::set_var("PAIDA_DIALOGUE_DB", base.join("dialogue.db"));
            std::env::set_var("PAIDA_DIR_AUDIO_KEY", "mock-director-audio-key-01");
        }
        Self {
            base,
            _guard: guard,
        }
    }

    fn open_session(&self, name: &str) -> Session {
        Session::open(self.base.join(name)).unwrap()
    }
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        unsafe {
            std::env::remove_var("PAIDA_DIALOGUE_DB");
            std::env::remove_var("PAIDA_DIR_AUDIO_KEY");
        }
        let _ = fs::remove_dir_all(&self.base);
    }
}

struct CapturedRequest {
    body: Value,
}

struct MockChat {
    base_url: String,
    captured: Arc<Mutex<Vec<CapturedRequest>>>,
}

impl MockChat {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let captured = Arc::new(Mutex::new(Vec::new()));
        let captured_c = captured.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let captured = captured_c.clone();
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
                                        let body: Value =
                                            serde_json::from_slice(&buf[pos + 4..pos + 4 + cl])
                                                .unwrap_or(Value::Null);
                                        captured.lock().unwrap().push(CapturedRequest { body });
                                        break;
                                    }
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    let sse = concat!(
                        "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"收到元数据\"}}]}\n\n",
                        "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
                        "data: [DONE]\n\n",
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                        sse.len()
                    );
                    let _ = s.write_all(resp.as_bytes());
                    let _ = s.flush();
                });
            }
        });
        Self {
            base_url: format!("http://{addr}"),
            captured,
        }
    }

    fn requests(&self) -> Vec<Value> {
        self.captured
            .lock()
            .unwrap()
            .iter()
            .map(|r| r.body.clone())
            .collect()
    }
}

fn vision_chat_catalogue(base_url: &str) -> Catalogue {
    let mut profile = Profile::new(Driver::Openai, "chat-vision".into());
    profile.name = "Director Vision Mock".into();
    profile.base_url = base_url.to_owned();
    profile.model = "director-v1".into();
    profile.capabilities = vec![Capability::Chat];
    profile.credential = Some(Credential::Env("PAIDA_DIR_AUDIO_KEY".into()));
    let mut model = ModelEntry::new("director-v1".into(), ModelModality::Text);
    model.capabilities = vec![Capability::Chat];
    model.text_model = Some(TextModel {
        protocol: ChatProtocol::ChatCompletions,
        supports_tools: false,
        supports_vision: true,
        context_window: Some(32_000),
        max_output_tokens: Some(1024),
        advanced: None,
    });
    profile.models = vec![model];
    let mut defaults = BTreeMap::new();
    defaults.insert(Capability::Chat, "chat-vision".into());
    Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults,
    })
    .unwrap()
}

fn write_png(root: &Path, rel: &str) {
    let full = root.join(rel);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    let img = RgbaImage::from_pixel(32, 32, Rgba([40, 120, 210, 255]));
    let mut bytes = Vec::new();
    img.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .unwrap();
    fs::write(full, bytes).unwrap();
}

fn write_wav_marker(root: &Path, rel: &str) {
    let full = root.join(rel);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    let mut data = b"RIFFxxxxWAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00".to_vec();
    data.extend_from_slice(b"AUDIO_RAW_MARKER_SHOULD_NEVER_LEAVE_DEVICE");
    fs::write(full, data).unwrap();
}

fn wait_idle(session: &mut Session) {
    let start = Instant::now();
    while session.director_busy() {
        session.director_tick();
        assert!(start.elapsed() < Duration::from_secs(10));
        thread::sleep(Duration::from_millis(5));
    }
    session.director_tick();
}

fn send(prompt: &str, refs: Vec<u64>, include_images: bool) -> SendTurn {
    SendTurn {
        thread_id: None,
        service: None,
        model: None,
        prompt: prompt.into(),
        references: refs,
        include_images,
        tools: false,
        reasoning_level: None,
        confirm: true,
    }
}

#[test]
fn audio_references_send_safe_metadata_only_and_mix_cleanly_with_images() {
    let env = TestEnv::new("metadata");
    let server = MockChat::start();
    let mut session = env.open_session("proj");
    session.services = vision_chat_catalogue(&server.base_url);

    let img_rel = format!("{MEDIA}/frame.png");
    let wav_rel = format!("{MEDIA}/voice.wav");
    write_png(&session.root, &img_rel);
    write_wav_marker(&session.root, &wav_rel);

    let img_id = session
        .create(Kind::Image, [0., 0.], "主角帧", "雨夜站台")
        .unwrap();
    session.board.nodes.get_mut(&img_id).unwrap().image = Some(PathBuf::from(&img_rel));

    let empty_audio_id = session
        .create(Kind::Audio, [120., 0.], "空白音频", "预留音效")
        .unwrap();

    let audio_id = session
        .create(Kind::Audio, [240., 0.], "雨声旁白", "低沉叙述")
        .unwrap();
    let mut asset = AudioAsset::new(11, PathBuf::from(&wav_rel), 4_250, vec![12, 240, 88]);
    asset.sample_rate = Some(44_100);
    asset.channels = Some(1);
    asset.capability = Some(AudioCapability::Speech);
    asset.prompt = Some("轻声朗读开场白".into());
    asset.generation = Some(AudioOrigin {
        service_id: "SECRET_AUDIO_SVC".into(),
        model: Some("SECRET_AUDIO_MODEL".into()),
        capability: AudioCapability::Speech,
        references: vec![],
        seed: Some(77),
    });
    session.board.nodes.get_mut(&audio_id).unwrap().audio = Some(asset);

    // 1. Metadata-only turn referencing empty + populated audio.
    let tid = session
        .director_send(send(
            "检查音频时长与提示",
            vec![audio_id, empty_audio_id],
            false,
        ))
        .unwrap();
    wait_idle(&mut session);
    let saved_refs = &session.director_current().unwrap().messages[0].refs;
    assert_eq!(saved_refs.len(), 2);
    assert_eq!(saved_refs[0].kind, "audio");
    assert!(saved_refs[0].version.starts_with("sha256:"));
    let fp_first = saved_refs[1].version.clone();

    // 2. Mixed audio + image with include_images=true attaches image ONLY, no audio bytes.
    let mut mixed = send("结合画面与旁白设计分镜", vec![audio_id, img_id], true);
    mixed.thread_id = Some(tid);
    session.director_send(mixed).unwrap();
    wait_idle(&mut session);

    // 3. Replacing the audio asset changes the version fingerprint hash.
    let mut next_asset = AudioAsset::new(22, PathBuf::from(&wav_rel), 9_000, vec![50, 90]);
    next_asset.capability = Some(AudioCapability::Music);
    session.board.nodes.get_mut(&audio_id).unwrap().audio = Some(next_asset);
    let mut after_change = send("确认新版时长", vec![audio_id], false);
    after_change.thread_id = Some(tid);
    session.director_send(after_change).unwrap();
    wait_idle(&mut session);
    let fp_second = &session.director_current().unwrap().messages[4].refs[0].version;
    assert_ne!(&fp_first, fp_second);

    let reqs = server.requests();
    assert_eq!(reqs.len(), 3);
    let first_body = serde_json::to_string(&reqs[0]).unwrap();
    let mixed_body = serde_json::to_string(&reqs[1]).unwrap();
    for body in [&first_body, &mixed_body] {
        assert!(body.contains("雨声旁白"));
        assert!(body.contains("4250"));
        assert!(body.contains("低沉叙述"));
        assert!(body.contains("轻声朗读开场白"));
        assert!(body.contains("sha256:"));
        assert!(
            body.contains("\\\"audio_attached\\\": false")
                || body.contains("\"audio_attached\":false")
        );
        assert!(!body.contains("AUDIO_RAW_MARKER"));
        assert!(!body.contains("UklGR"));
        assert!(!body.contains("RIFF"));
        assert!(!body.contains("SECRET_AUDIO_SVC"));
        assert!(!body.contains("SECRET_AUDIO_MODEL"));
        assert!(!body.contains("voice.wav"));
        assert!(!body.contains("episodes/ep01/assets"));
        assert!(!body.contains(session.root.to_str().unwrap()));
    }
    assert_eq!(first_body.matches("data:image/").count(), 0);
    assert_eq!(mixed_body.matches("data:image/").count(), 1);
}

#[test]
fn audio_reference_rejects_traversal_and_symlink_paths() {
    let env = TestEnv::new("reject");
    let server = MockChat::start();
    let mut session = env.open_session("proj");
    session.services = vision_chat_catalogue(&server.base_url);

    let bad_id = session.create(Kind::Audio, [0., 0.], "越界", "").unwrap();
    session.board.nodes.get_mut(&bad_id).unwrap().audio = Some(AudioAsset::new(
        1,
        PathBuf::from("../secret.wav"),
        1000,
        vec![10],
    ));
    assert!(
        session
            .director_send(send("读音频", vec![bad_id], false))
            .is_err()
    );

    #[cfg(unix)]
    {
        let external = env.base.join("outside.wav");
        fs::write(&external, b"RIFFoutside").unwrap();
        let rel = format!("{MEDIA}/sym.wav");
        let link_path = session.root.join(&rel);
        fs::create_dir_all(link_path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&external, &link_path).unwrap();
        let sym_id = session
            .create(Kind::Audio, [0., 0.], "符号链接", "")
            .unwrap();
        session.board.nodes.get_mut(&sym_id).unwrap().audio =
            Some(AudioAsset::new(2, PathBuf::from(&rel), 1000, vec![10]));
        assert!(
            session
                .director_send(send("读音频", vec![sym_id], false))
                .is_err()
        );
    }

    assert!(server.requests().is_empty());
}
