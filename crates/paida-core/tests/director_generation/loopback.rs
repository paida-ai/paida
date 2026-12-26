//! Real HTTP transports on an ephemeral loopback address. No external service
//! discovery, credentials or downloads are needed for these proposals.
use paida_core::generation::{
    Capability, Catalogue, Credential, Driver, ModelEntry, ModelModality, Profile, Settings,
    TextModel, chat::ChatProtocol, install_plugin,
};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

pub const SECRET_ENV: &str = "PAIDA_STAGE_GENERATION_TEST_KEY";
const PROVIDER: &str = include_str!("../../../../plugins/creative-provider/provider.js");

#[derive(Default)]
struct Log {
    replies: VecDeque<Value>,
    chats: Vec<Value>,
    media: Vec<(String, Value)>,
}

pub struct Server {
    base_url: String,
    log: Arc<Mutex<Log>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Server {
    pub fn start(png: Vec<u8>, mp4: Vec<u8>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let state = Arc::new(Mutex::new(Log::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let log = Arc::clone(&state);
        let finished = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !finished.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        socket.set_nonblocking(false).unwrap();
                        socket
                            .set_read_timeout(Some(Duration::from_secs(15)))
                            .unwrap();
                        socket
                            .set_write_timeout(Some(Duration::from_secs(15)))
                            .unwrap();
                        let (method, path, body) = request(&socket);
                        assert_eq!(method, "POST");
                        if path.ends_with("/chat/completions") {
                            let proposal = {
                                let mut log = log.lock().unwrap();
                                log.chats.push(body);
                                log.replies.pop_front().expect("unexpected director call")
                            };
                            reply(&mut socket, "text/event-stream", sse(proposal).as_bytes());
                        } else {
                            let (mime, bytes) = match path.as_str() {
                                "/api/v1/images/edits" => ("image/png", &png),
                                "/v1/videos" => ("video/mp4", &mp4),
                                _ => panic!("unexpected media endpoint {path}"),
                            };
                            log.lock().unwrap().media.push((path, body));
                            reply(&mut socket, mime, bytes);
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(3));
                    }
                    Err(error) => panic!("loopback failure: {error}"),
                }
            }
        });
        Self {
            base_url: format!("http://{address}"),
            log: state,
            stop,
            handle: Some(handle),
        }
    }

    pub fn catalogue(&self) -> Catalogue {
        let mut chat = Profile::new(Driver::Openai, "chat".into());
        chat.name = "导演测试".into();
        chat.base_url = self.base_url.clone();
        chat.capabilities = vec![Capability::Chat];
        chat.credential = Some(Credential::Env(SECRET_ENV.into()));
        chat.model = "writer-v1".into();
        let mut model = ModelEntry::new(chat.model.clone(), ModelModality::Text);
        model.text_model = Some(TextModel {
            protocol: ChatProtocol::ChatCompletions,
            supports_vision: false,
            supports_tools: true,
            context_window: Some(32_768),
            max_output_tokens: Some(1024),
            advanced: None,
        });
        chat.models = vec![model];
        let mut image = install_plugin(PROVIDER.into(), "illustration".into()).unwrap();
        image.base_url = format!("{}/api/v1", self.base_url);
        image.credential = Some(Credential::Env(SECRET_ENV.into()));
        let mut video = Profile::new(Driver::Tela, "motion".into());
        video.name = "视频测试".into();
        video.base_url = self.base_url.clone();
        video.model = "motion-v1".into();
        video.capabilities = vec![
            Capability::Video,
            Capability::ImageToVideo,
            Capability::FirstLastFrame,
        ];
        video.credential = Some(Credential::Env(SECRET_ENV.into()));
        Catalogue::new(Settings {
            version: 1,
            services: vec![chat, image, video],
            defaults: [
                (Capability::Chat, "chat".into()),
                (Capability::Edit, "illustration".into()),
                (Capability::ImageToVideo, "motion".into()),
                (Capability::FirstLastFrame, "motion".into()),
            ]
            .into(),
        })
        .unwrap()
    }

    pub fn propose(&self, proposals: &[(&str, &Value)]) {
        let calls = proposals
            .iter()
            .enumerate()
            .map(|(index, (id, args))| {
                json!({
                    "index":index, "id":id, "type":"function",
                    "function":{"name":"propose_generation", "arguments":args.to_string()}
                })
            })
            .collect();
        self.log
            .lock()
            .unwrap()
            .replies
            .push_back(Value::Array(calls));
    }

    pub fn count(&self) -> (usize, usize) {
        let log = self.log.lock().unwrap();
        (log.chats.len(), log.media.len())
    }

    pub fn verify_last_turn(&self) {
        let log = self.log.lock().unwrap();
        let turn = log.chats.last().unwrap();
        assert!(
            turn["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|tool| { tool["function"]["name"] == "propose_generation" })
        );
        let wire = turn.to_string();
        assert!(!wire.contains("data:image/") && !wire.contains("data:video/"));
        assert!(!wire.contains("library/models/"));
        assert!(!wire.contains(".mp4") && !wire.contains(".glb"));
    }

    pub fn media(&self, index: usize) -> (String, Value) {
        self.log.lock().unwrap().media[index].clone()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let result = self.handle.take().unwrap().join();
        if !thread::panicking() {
            result.unwrap();
        }
    }
}

fn request(socket: &TcpStream) -> (String, String, Value) {
    let mut reader = BufReader::new(socket);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let mut start = line.split_ascii_whitespace();
    let method = start.next().unwrap().to_owned();
    let path = start.next().unwrap().to_owned();
    let mut length = None;
    loop {
        line.clear();
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        let (key, value) = line.split_once(':').unwrap();
        if key.eq_ignore_ascii_case("content-length") {
            length = Some(value.trim().parse::<usize>().unwrap());
        }
    }
    let len = length.expect("loopback expects a bounded JSON request");
    assert!((1..=8 * 1024 * 1024).contains(&len));
    let mut bytes = vec![0; len];
    reader.read_exact(&mut bytes).unwrap();
    (method, path, serde_json::from_slice(&bytes).unwrap())
}

fn reply(socket: &mut TcpStream, mime: &str, body: &[u8]) {
    write!(
        socket,
        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    ).unwrap();
    socket.write_all(body).unwrap();
}

fn sse(proposals: Value) -> String {
    let chunk = json!({"choices":[{"index":0, "delta":{"tool_calls":proposals}}]});
    let finish = json!({"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]});
    format!("data: {chunk}\n\ndata: {finish}\n\ndata: [DONE]\n\n")
}
