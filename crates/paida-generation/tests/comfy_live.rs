//! Real loopback HTTP + WebSocket handshakes. Do not depend on a provider, clock-based
//! animation, media runtime, account or network outside this process.
mod support;

use paida_generation::{
    Capability, Credential, Driver, Input, Profile, Progress, ReceiptStatus, ReceiptStore,
    Workflow, generate_with,
};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use support::{ReceiptsGuard, header_value, write_secret_file};
use tokio_tungstenite::tungstenite::{
    Message, WebSocket, accept_hdr,
    handshake::server::{Request, Response},
};

const TOKEN: &str = "local-example-only";
const BASE: &str = "/studio/api";
const LIMIT: Duration = Duration::from_secs(9);

struct Remote {
    listener: TcpListener,
    events: mpsc::Receiver<Progress>,
    stop: Arc<AtomicBool>,
}

impl Remote {
    fn accept(&self) -> TcpStream {
        let limit = Instant::now() + LIMIT;
        loop {
            if let Ok((s, _)) = self.listener.accept() {
                s.set_nonblocking(false).unwrap();
                s.set_read_timeout(Some(LIMIT)).unwrap();
                s.set_write_timeout(Some(LIMIT)).unwrap();
                return s;
            }
            assert!(Instant::now() < limit, "request did not arrive");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn stream(&self) -> (WebSocket<TcpStream>, String) {
        let mut cid = String::new();
        let socket = accept_hdr(self.accept(), |r: &Request, response: Response| {
            assert_eq!(r.uri().path(), "/studio/api/ws");
            assert_eq!(r.headers()["X-Test-Access"], TOKEN);
            assert!(!r.headers().contains_key("Idempotency-Key"));
            cid = r
                .uri()
                .query()
                .unwrap()
                .strip_prefix("clientId=")
                .unwrap()
                .to_owned();
            assert_eq!(cid.len(), 38);
            assert!(
                cid.strip_prefix("paida-")
                    .unwrap()
                    .bytes()
                    .all(|c| c.is_ascii_hexdigit())
            );
            Ok(response)
        })
        .unwrap();
        (socket, cid)
    }

    fn http(&self, prefix: &str) -> (TcpStream, Vec<u8>) {
        let mut conn = BufReader::new(self.accept());
        let mut header = String::new();
        while !header.ends_with("\r\n\r\n") {
            assert!(conn.read_line(&mut header).unwrap() != 0);
            assert!(header.len() < 16384);
        }
        assert!(
            header.starts_with(prefix),
            "unexpected {}",
            header.lines().next().unwrap()
        );
        assert_eq!(header_value(&header, "X-Test-Access"), Some(TOKEN));
        assert!(!header.lines().next().unwrap().contains(TOKEN));
        let len = header_value(&header, "Content-Length")
            .unwrap_or("0")
            .parse()
            .unwrap();
        let mut body = vec![0; len];
        conn.read_exact(&mut body).unwrap();
        (conn.into_inner(), body)
    }

    fn submit(&self, client_id: Option<&str>) {
        let (s, body) = self.http("POST /studio/api/prompt ");
        let request: Value = serde_json::from_slice(&body).unwrap();
        if let Some(cid) = client_id {
            assert_eq!(request["client_id"], cid);
        }
        assert_eq!(
            request["prompt"]["4"]["inputs"]["text"],
            "A distant station"
        );
        respond(s, json!({"prompt_id":"live-job"}));
    }

    fn result(&self) {
        let (s, _) = self.http("GET /studio/api/history/live-job ");
        respond(
            s,
            json!({"live-job":{
                "status":{"completed":true,"status_str":"success"},
                "outputs":{"10":{"images":[{"filename":"render.png","type":"output"}]}}
            }}),
        );
        let (mut s, _) = self.http("GET /studio/api/view?filename=render.png");
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 5\r\nConnection: close\r\n\r\nimage").unwrap();
    }

    fn await_stage(&self, text: &str) {
        let limit = Instant::now() + LIMIT;
        let mut seen = vec![];
        loop {
            let event = self
                .events
                .recv_timeout(limit.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|_| panic!("missing {text}, have {seen:?}"));
            if event.stage == text {
                return;
            }
            seen.push(event.stage);
        }
    }
}

fn respond(mut s: TcpStream, payload: Value) {
    let body = payload.to_string();
    write!(s,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
}

fn emit(s: &mut WebSocket<TcpStream>, kind: &str, fields: Value) {
    let mut data = fields;
    data.as_object_mut()
        .unwrap()
        .entry("prompt_id")
        .or_insert(json!("live-job"));
    s.send(Message::text(json!({"type":kind,"data":data}).to_string()))
        .unwrap();
}

fn run(
    poll_ms: u64,
    outcome: ReceiptStatus,
    server: impl FnOnce(&Remote) + Send + 'static,
) -> Vec<(String, Option<u8>)> {
    let guard = ReceiptsGuard::new("live-ws");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut profile = Profile::new(Driver::Comfyui, "one".into());
    profile.name = "Comfy loopback".into();
    profile.base_url = format!("http://{}{BASE}/", listener.local_addr().unwrap());
    profile.auth_header = "X-Test-Access".into();
    profile.credential = Some(Credential::File(write_secret_file(
        &guard.dir, "access", TOKEN,
    )));
    profile.capabilities = vec![Capability::Image];
    profile.timeout_seconds = 12;
    profile.poll_ms = poll_ms;
    profile.workflow = Some(
        Workflow::import(json!({
            "4":{"class_type":"CLIPTextEncode","inputs":{"text":"{{prompt}}"}},
            "8":{"class_type":"KSampler","inputs":{}},
            "9":{"class_type":"VAEDecode","inputs":{}},
            "10":{"class_type":"SaveImage","inputs":{}}
        }))
        .unwrap(),
    );
    let (tx, events) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let other = Remote {
        listener,
        events,
        stop: Arc::clone(&stop),
    };
    let mock = thread::spawn(move || server(&other));
    let log = Mutex::new(Vec::new());
    let result = generate_with(
        &profile,
        Input {
            capability: Capability::Image,
            prompt: "A distant station".into(),
            seed: Some(42),
            dimensions: None,
            seconds: None,
            images: vec![],
            mask: None,
        },
        None,
        &stop,
        &|event| {
            log.lock().unwrap().push(event.clone());
            let _ = tx.send(event);
        },
    );
    mock.join().unwrap();
    let stored = ReceiptStore::load(&guard.path);
    let receipt = stored.get("one", "live-job").unwrap();
    assert_eq!(receipt.status, outcome);
    match outcome {
        ReceiptStatus::Succeeded => assert_eq!(result.unwrap(), b"image"),
        ReceiptStatus::Failed => assert_eq!(result.unwrap_err().code, "remote_failed"),
        ReceiptStatus::NeedsReconciliation => {
            assert_eq!(result.unwrap_err().code, "cancelled_after_submit")
        }
        _ => unreachable!(),
    }
    let events = log.into_inner().unwrap();
    let start = events.iter().position(|p| p.stage == "服务已接收").unwrap();
    assert!(
        events[start..]
            .iter()
            .all(|e| e.external_id.as_deref() == Some("live-job"))
    );
    assert!(
        events
            .iter()
            .all(|e| !e.stage.contains(TOKEN) && !e.stage.contains("private"))
    );
    events.into_iter().map(|e| (e.stage, e.percent)).collect()
}

#[test]
fn prompt_scoped_steps_and_state_reach_the_observer_while_http_is_pending() {
    let log = run(100, ReceiptStatus::Succeeded, |host| {
        let (mut ws, cid) = host.stream();
        host.submit(Some(&cid));
        let (slow, _) = host.http("GET /studio/api/history/live-job ");
        ws.send(Message::Binary(vec![0, 1, 2, 3].into())).unwrap();
        ws.send(Message::text("not json")).unwrap();
        emit(
            &mut ws,
            "progress",
            json!({"prompt_id":"other","node":"8","value":6,"max":9} ),
        );
        emit(&mut ws, "execution_success", json!({"prompt_id":"other"}));
        emit(
            &mut ws,
            "executing",
            json!({"node":"4","node_title":"private"}),
        );
        host.await_stage("编码提示词");
        emit(&mut ws, "progress", json!({"node":"8","value":2,"max":9}));
        host.await_stage("采样 2/9 步");
        for _ in 0..30 {
            emit(&mut ws, "progress", json!({"node":"8","value":2,"max":9}));
        }
        emit(
            &mut ws,
            "progress_state",
            json!({"nodes":{
                "4":{"state":"finished","value":1,"max":1},
                "8":{"state":"running","value":5.0,"max":9.0}
            }}),
        );
        host.await_stage("采样 5/9 步");
        emit(&mut ws, "executing", json!({"node":"9"}));
        host.await_stage("解码画面");
        emit(&mut ws, "execution_success", json!({}));
        host.await_stage("核对任务状态");
        respond(slow, json!({}));
        host.result();
    });
    let pct: Vec<_> = log.iter().filter_map(|e| e.1).collect();
    assert_eq!(pct, [22, 56]);
    assert!(log.contains(&("解码画面".into(), None)));
    assert!(log.contains(&("取回素材".into(), None)));
}

#[test]
fn reconnect_reuses_client_id_never_resends_and_terminal_event_wakes_history() {
    let log = run(60000, ReceiptStatus::Succeeded, |host| {
        let (mut ws, cid) = host.stream();
        host.submit(Some(&cid));
        emit(&mut ws, "progress", json!({"node":"8","value":1,"max":4}));
        host.await_stage("采样 1/4 步");
        ws.close(None).unwrap();
        drop(ws);
        let (mut ws, again) = host.stream();
        assert_eq!(cid, again);
        emit(&mut ws, "progress", json!({"node":"8","value":3,"max":4}));
        host.await_stage("采样 3/4 步");
        emit(&mut ws, "executing", json!({"node":null}));
        // The WS signal arrived before /history was readable.
        let (early, _) = host.http("GET /studio/api/history/live-job ");
        respond(early, json!({}));
        host.result();
    });
    assert_eq!(log.iter().filter_map(|e| e.1).collect::<Vec<_>>(), [25, 75]);
    assert!(log.iter().any(|e| e.0 == "重连进度中"));
}

#[test]
fn socket_error_text_never_leaks_or_determines_the_actual_outcome() {
    let log = run(60000, ReceiptStatus::Failed, |host| {
        let (mut ws, cid) = host.stream();
        host.submit(Some(&cid));
        emit(
            &mut ws,
            "execution_error",
            json!({"exception_message":"private error"}),
        );
        let (s, _) = host.http("GET /studio/api/history/live-job ");
        respond(
            s,
            json!({"live-job":{"status":{"completed":false,"status_str":"error"}}}),
        );
    });
    assert!(log.iter().all(|e| e.1.is_none()));
}

#[test]
fn a_redirect_never_receives_credentials_and_unsupported_ws_still_reports_queued() {
    let log = run(3400, ReceiptStatus::Succeeded, |host| {
        let (mut s, _) = host.http("GET /studio/api/ws?clientId=paida-");
        let other = TcpListener::bind("127.0.0.1:0").unwrap();
        other.set_nonblocking(true).unwrap();
        write!(s,"HTTP/1.1 302 Found\r\nLocation: ws://{}/foreign\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",other.local_addr().unwrap()).unwrap();
        drop(s);
        host.submit(None);
        let (s, _) = host.http("GET /studio/api/jobs/live-job ");
        respond(s, json!({"id":"live-job","status":"pending"}));
        host.await_stage("排队中");
        host.result();
        assert!(other.accept().is_err());
    });
    assert!(log.iter().all(|e| e.1.is_none()));
}

#[test]
fn stalled_history_body_is_bounded_after_completion_and_only_the_get_is_retried() {
    let log = run(90, ReceiptStatus::Succeeded, |host| {
        let (mut ws, cid) = host.stream();
        host.submit(Some(&cid));
        let (mut slow, _) = host.http("GET /studio/api/history/live-job ");
        slow.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 4096\r\n\r\n{",
        )
        .unwrap();
        emit(&mut ws, "execution_success", json!({}));
        host.await_stage("核对任务状态");
        host.result();
        drop(slow);
    });
    assert!(log.iter().all(|e| e.1.is_none()));
}

#[test]
fn a_proxy_without_websockets_can_wake_a_long_history_interval() {
    let log = run(60000, ReceiptStatus::Succeeded, |host| {
        let (mut s, _) = host.http("GET /studio/api/ws?clientId=paida-");
        s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .unwrap();
        drop(s);
        host.submit(None);
        host.await_stage("等待服务结果");
        let (s, _) = host.http("GET /studio/api/jobs/live-job ");
        respond(s, json!({"id":"live-job","status":"completed"}));
        host.await_stage("核对任务状态");
        host.result();
    });
    assert!(log.iter().all(|e| e.1.is_none()));
}

#[test]
fn cancellation_while_listening_only_targets_the_accepted_job() {
    let log = run(60000, ReceiptStatus::NeedsReconciliation, |host| {
        let (mut ws, cid) = host.stream();
        host.submit(Some(&cid));
        emit(&mut ws, "progress", json!({"node":"8","value":3,"max":8}));
        host.await_stage("采样 3/8 步");
        host.stop.store(true, Ordering::Release);
        let (s, _) = host.http("POST /studio/api/jobs/live-job/cancel ");
        respond(s, json!({}));
    });
    assert_eq!(log.iter().filter_map(|e| e.1).collect::<Vec<_>>(), [38]);
}
