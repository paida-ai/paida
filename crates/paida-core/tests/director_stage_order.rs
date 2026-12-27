//! Capture actual, loopback-only chat payloads. The director must not move
//! the last pose ahead of an opening photographed later in the same session.
use paida_core::{
    Session,
    canvas::Id,
    conversations::Delivery,
    director::SendTurn,
    generation::{
        Capability, Catalogue, Credential, Driver, ModelEntry, ModelModality, Profile, Settings,
        TextModel,
        chat::{ChatImage, ChatProtocol},
    },
    project::uid,
    stage::StageCaptureOptions,
    stage3d::{AnimChannel, Interpolation, StageOp},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::Command,
    thread,
    time::{Duration, Instant},
};

#[test]
fn retaken_opening_stays_first_on_all_three_chat_wires() {
    // Isolate credentials, project and store in the child without changing
    // the parent process environment or reading the user's device settings.
    if let Some(path) = std::env::var_os("PAIDA_SHOT_TEST_ROOT") {
        let mut session = Session::open(PathBuf::from(path).join("office")).unwrap();
        verify(&mut session);
        return;
    }
    let dir = std::env::temp_dir().join(format!("paida-shot-test-{}", uid()));
    fs::create_dir(&dir).unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "retaken_opening_stays_first_on_all_three_chat_wires",
            "--nocapture",
        ])
        .env("PAIDA_SHOT_TEST_ROOT", &dir)
        .env("PAIDA_NO_KEYCHAIN", "1")
        .env("PAIDA_CHAT_SHOT_TEST_KEY", "shot-loopback-key")
        .env("PAIDA_DIALOGUE_DB", dir.join("device/chat.sqlite"))
        .env("PAIDA_GENERATION_CONFIG", dir.join("device/unused.json"))
        .env("PAIDA_TASK_JOURNAL_PATH", dir.join("device/tasks.json"))
        .env("PAIDA_RECEIPTS_PATH", dir.join("device/receipts.json"))
        .env("NO_PROXY", "127.0.0.1")
        .env("no_proxy", "127.0.0.1")
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn catalogue(socket: &TcpListener, protocol: ChatProtocol) -> Catalogue {
    let mut p = Profile::new(Driver::Openai, "test-shot-order".into());
    p.name = "本地顺序检查".into();
    p.base_url = format!("http://{}", socket.local_addr().unwrap());
    p.credential = Some(Credential::Env("PAIDA_CHAT_SHOT_TEST_KEY".into()));
    p.model = "test-vision".into();
    p.capabilities = vec![Capability::Chat];
    p.timeout_seconds = 10;
    let mut model = ModelEntry::new(p.model.clone(), ModelModality::Text);
    model.text_model = Some(TextModel {
        protocol,
        supports_vision: true,
        supports_tools: true,
        context_window: Some(32_768),
        max_output_tokens: Some(1024),
        advanced: None,
    });
    p.models = vec![model];
    Catalogue::new(Settings {
        version: 1,
        defaults: [(Capability::Chat, p.id.clone())].into(),
        services: vec![p],
    })
    .unwrap()
}

fn request_body(stream: &TcpStream) -> Value {
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut reader = BufReader::new(stream);
    let mut length = None;
    loop {
        let mut line = String::new();
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        if let Some((name, val)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = Some(val.trim().parse::<usize>().unwrap());
        }
    }
    let count = length.unwrap();
    assert!(count < 1024 * 1024);
    let mut bytes = vec![0; count];
    reader.read_exact(&mut bytes).unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn answer(stream: &mut TcpStream, protocol: ChatProtocol) {
    let value=match protocol {
        ChatProtocol::ChatCompletions=>json!({"choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}]}),
        ChatProtocol::Responses=>json!({"status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"ok"}]}]}),
        ChatProtocol::AnthropicMessages=>json!({"type":"message","role":"assistant","content":[{"type":"text","text":"ok"}],"stop_reason":"end_turn"}),
    }.to_string();
    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{value}",value.len()).unwrap();
    stream.flush().unwrap();
}

fn send(
    s: &mut Session,
    protocol: ChatProtocol,
    ids: &[Id],
    prompt: &str,
    include_images: bool,
) -> Value {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    socket.set_nonblocking(true).unwrap();
    s.services = catalogue(&socket, protocol);
    let mut turn = SendTurn {
        thread_id: None,
        service: None,
        model: None,
        prompt: prompt.into(),
        references: ids.to_vec(),
        include_images,
        tools: true,
        reasoning_level: None,
        confirm: false,
    };
    assert!(s.director_send(turn.clone()).is_err());
    assert!(!s.director_busy());
    assert!(socket.accept().is_err());
    turn.confirm = true;
    let thread_id = s.director_send(turn).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut stream = loop {
        if let Ok((stream, _)) = socket.accept() {
            break stream;
        }
        s.director_tick();
        assert!(
            s.director_busy() && Instant::now() < deadline,
            "no loopback chat request"
        );
        thread::sleep(Duration::from_millis(3));
    };
    let payload = request_body(&stream);
    answer(&mut stream, protocol);
    drop(stream);
    while s.director_busy() {
        s.director_tick();
        assert!(Instant::now() < deadline, "chat did not finish");
        thread::sleep(Duration::from_millis(3));
    }
    s.director_tick();
    s.director_open(thread_id).unwrap();
    let thread = s.director_current().unwrap();
    assert_eq!(thread.messages.last().unwrap().state, Delivery::Complete);
    assert_eq!(thread.messages.last().unwrap().text, "ok");
    assert_eq!(s.jobs.receipts().count(), 0);
    assert!(
        socket.accept().is_err(),
        "unexpected retry or media request"
    );
    let body = payload.to_string();
    for secret in [
        "shot-loopback-key",
        "episodes/ep01/",
        "stage-shot-",
        "stage-depth-",
        "private-stage-title",
    ] {
        assert!(!body.contains(secret), "leaked {secret}");
    }
    let messages = if protocol == ChatProtocol::Responses {
        &payload["input"]
    } else {
        &payload["messages"]
    };
    messages.as_array().unwrap().last().unwrap()["content"].clone()
}

fn data(content: &Value) -> Vec<Value> {
    let text = content
        .as_str()
        .or_else(|| content[0]["text"].as_str())
        .unwrap();
    let body = text
        .split_once("```json\n")
        .unwrap()
        .1
        .split_once("\n```")
        .unwrap()
        .0;
    serde_json::from_str::<Value>(body).unwrap()["references"]
        .as_array()
        .unwrap()
        .clone()
}

fn check_parts(s: &Session, content: &Value, expected: &[Id], numbered: bool) {
    let refs = data(content);
    let nodes = refs
        .iter()
        .map(|v| v["node_id"].as_u64().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        nodes, expected,
        "DATA and the explicit reference order diverged"
    );
    let parts = content.as_array().unwrap();
    assert_eq!(parts.len(), 1 + expected.len());
    let stored = &s.director_current().unwrap().messages[0].refs;
    assert_eq!(
        stored.iter().map(|r| r.node_id).collect::<Vec<_>>(),
        expected
    );
    for (idx, id) in expected.iter().enumerate() {
        let part = &parts[idx + 1];
        let image = match part["type"].as_str().unwrap() {
            "image_url" => part["image_url"]["url"]
                .as_str()
                .unwrap()
                .strip_prefix("data:image/png;base64,")
                .unwrap(),
            "input_image" => part["image_url"]
                .as_str()
                .unwrap()
                .strip_prefix("data:image/png;base64,")
                .unwrap(),
            "image" => part["source"]["data"].as_str().unwrap(),
            _ => panic!("unexpected image block"),
        };
        let bytes = fs::read(s.root.join(s.node(*id).unwrap().image.as_ref().unwrap())).unwrap();
        let wanted = serde_json::to_value(ChatImage::png(bytes)).unwrap();
        assert!(
            wanted["bytes"] == image,
            "incorrect PNG at position {} for node {id}",
            idx + 1
        );
        assert_eq!(refs[idx]["image_attached"], true);
        assert_eq!(refs[idx]["version"], stored[idx].version);
        if numbered {
            assert_eq!(refs[idx]["image_number"], idx + 1);
        } else {
            assert!(refs[idx].get("image_number").is_none());
        }
    }
}

fn verify(s: &mut Session) {
    let owner = s
        .stage_create([0., 0.], Some("Office"), Some("office"))
        .unwrap();
    let keys =
        [(0, [0.0, 1.5, 4.3]), (24, [0.4, 1.7, 2.8])].map(|(frame, value)| StageOp::SetKeyframe {
            entity_id: "cam-1".into(),
            channel: AnimChannel::Position,
            frame,
            value,
            interp: Interpolation::Bezier,
        });
    s.stage_apply(owner, &keys, false).unwrap();
    let capture = |s: &mut Session, frame| {
        s.stage_capture(
            owner,
            StageCaptureOptions {
                camera_id: Some("cam-1".into()),
                frame,
                width: Some(192),
                height: Some(128),
                include_depth: true,
                ..Default::default()
            },
        )
        .unwrap()
    };
    let end = capture(s, 24);
    let late = end.created_nodes[0];
    let depth = end.depth_nodes[0];
    let early = capture(s, 0).created_nodes[0];
    assert!(early > late);
    let pixels = |id| fs::read(s.root.join(s.node(id).unwrap().image.as_ref().unwrap())).unwrap();
    assert!(pixels(early) != pixels(late));
    s.create(
        paida_core::canvas::Kind::Text,
        [700., 0.],
        "unrelated",
        "private-stage-title",
    )
    .unwrap();
    let ids = [early, late];
    let prompt = s.stage_guide_plan(owner, &ids).unwrap().instruction;
    assert!(prompt.contains("「全能参考」"));
    assert!(prompt.contains("按点选顺序绑定机位照片"));
    let meta = send(s, ChatProtocol::ChatCompletions, &ids, &prompt, false);
    assert!(!meta.to_string().contains("data:image/"));
    let mut versions = BTreeMap::new();
    for reference in data(&meta) {
        assert_eq!(reference["image_attached"], false);
        assert!(reference.get("image_number").is_none());
        versions.insert(
            reference["node_id"].as_u64().unwrap(),
            reference["version"].clone(),
        );
    }
    for protocol in [
        ChatProtocol::ChatCompletions,
        ChatProtocol::Responses,
        ChatProtocol::AnthropicMessages,
    ] {
        let body = send(s, protocol, &ids, &prompt, true);
        check_parts(s, &body, &ids, true);
        for item in data(&body) {
            assert_eq!(
                versions[&item["node_id"].as_u64().unwrap()],
                item["version"]
            );
        }
    }
    let mixed = send(
        s,
        ChatProtocol::ChatCompletions,
        &[early, depth, late],
        "对照深度",
        true,
    );
    check_parts(s, &mixed, &[late, depth, early], false);
}
