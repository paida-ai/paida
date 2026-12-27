//! Exercise the actual native approval and enqueue path only against a
//! temporary local ComfyUI-shaped listener. Reject /prompt before a remote
//! task ID exists, so this test leaves no resumable or billable operation.
use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
};

pub(super) fn request(stream: &mut TcpStream) -> (String, Vec<u8>) {
    // Some platforms inherit O_NONBLOCK from the listening socket.
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(25)))
        .unwrap();
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    reader.read_line(&mut first).unwrap();
    let mut pieces = first.split_whitespace();
    let method = pieces.next().unwrap();
    let path = pieces.next().unwrap();
    let mut length = None;
    let mut upgrade = false;
    for item in reader.by_ref().lines() {
        let line = item.unwrap();
        if line.is_empty() {
            break;
        }
        if line.eq_ignore_ascii_case("upgrade: websocket") {
            upgrade = true;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = Some(value.trim().parse::<usize>().unwrap());
        }
    }
    if method == "GET" {
        assert_eq!(length.unwrap_or(0), 0);
        if let Some(nonce) = path.strip_prefix("/ws?clientId=paida-") {
            assert!(upgrade);
            assert_eq!(nonce.len(), 32);
            assert!(nonce.bytes().all(|b| b.is_ascii_hexdigit()));
            return ("/ws".into(), Vec::new());
        }
        assert!(!upgrade);
        return (path.into(), Vec::new());
    }
    assert_eq!(method, "POST");
    let size = length.unwrap();
    assert!((1..4 * 1024 * 1024).contains(&size));
    let mut data = vec![0; size];
    reader.read_exact(&mut data).unwrap();
    (path.to_owned(), data)
}

pub(super) fn respond(mut stream: TcpStream, status: &str, payload: serde_json::Value) {
    let body = serde_json::to_vec(&payload).unwrap();
    write!(stream,"HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n",body.len()).unwrap();
    stream.write_all(&body).unwrap();
}

#[test]
fn optional_preview_never_sends_and_one_canvas_click_dispatches_media_once() {
    use serde_json::json;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut p = profile();
    let source = p
        .workflows
        .iter_mut()
        .find(|m| m.capability == Capability::ReferenceToVideo)
        .unwrap();
    source
        .parameters
        .iter_mut()
        .find(|field| field.key == "steps")
        .unwrap()
        .default = json!(11);
    source
        .parameters
        .iter_mut()
        .find(|v| v.key == "seed")
        .unwrap()
        .default = json!(347);
    source.validate().unwrap();
    p.base_url = format!("http://{}", listener.local_addr().unwrap());
    let (tmp, mut rt, first, _, target) = canvas::scene((1370., 932.), false);
    rt.state.session.services = fixtures::catalogue(p);
    let (movie, sound) = canvas::attach_av(&tmp, &mut rt, target);
    for id in [first, movie, sound] {
        click(&mut rt, &format!("ref-{id}"));
    }
    assert!(
        rt.state
            .draft
            .input
            .text
            .contains(&format!("@视频[{movie}]"))
    );
    assert!(
        rt.state
            .draft
            .input
            .text
            .contains(&format!("@音频[{sound}]"))
    );
    click(&mut rt, "node-params-trigger");
    click(&mut rt, "node-generation-options");
    let start = Instant::now();
    while rt.state.gen_ui.review.as_ref().unwrap().waiting()
        && start.elapsed() < Duration::from_secs(35)
    {
        rt.frame(0.1 + start.elapsed().as_secs_f64());
        std::thread::sleep(Duration::from_millis(12));
    }
    let r = rt.state.gen_ui.review.as_ref().unwrap();
    assert_eq!(r.uploads, [first]);
    assert_eq!(r.binding.videos, [movie]);
    assert_eq!(r.binding.audios, [sound]);
    let cache = r.plan_cache.as_ref().unwrap();
    assert_eq!(cache.plan_error, None);
    assert_eq!(r.request_seed(&rt.state.session.services), None);
    let seed = cache.workflow.as_ref().unwrap().seed.unwrap();
    assert_eq!(seed, 347);
    assert!(listener.accept().is_err(), "preview must remain local");
    // A slow headless layout pass may run for several seconds on busy CI.
    // The local server must be able to respond independently of the renderer.
    use std::sync::atomic::{AtomicBool, Ordering};
    let done = Arc::new(AtomicBool::new(false));
    let completed = done.clone();
    let server = std::thread::spawn(move || {
        let mut uploaded = Vec::new();
        let mut prompts = 0;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(35) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let (path, data) = request(&mut stream);
                    match path.as_str() {
                        "/ws" => {
                            assert_eq!(uploaded, ["png", "mp4", "wav"]);
                            assert_eq!(prompts, 0);
                            // A proxy without WebSocket support must not affect
                            // the approved HTTP request or cause a retry.
                            respond(stream, "404 Not Found", json!({}));
                        }
                        "/upload/image" => {
                            let part = String::from_utf8_lossy(&data[..data.len().min(512)]);
                            let ext = if part.contains("video/mp4") {
                                assert!(!data.windows(4).any(|b| b == b"soun"));
                                "mp4"
                            } else if part.contains("audio/wav") {
                                assert!(data.windows(4).any(|b| b == b"WAVE"));
                                "wav"
                            } else {
                                assert!(part.contains("image/png"));
                                "png"
                            };
                            uploaded.push(ext);
                            respond(
                                stream,
                                "200 OK",
                                json!({"type":"input","name":format!("take.{ext}"),"subfolder":"dry"}),
                            );
                        }
                        "/prompt" => {
                            prompts += 1;
                            let payload: serde_json::Value = serde_json::from_slice(&data).unwrap();
                            let graph = &payload["prompt"];
                            assert_eq!(graph["10"]["inputs"]["image"], "dry/take.png");
                            assert!(graph.get("11").is_none());
                            assert_eq!(graph["12"]["inputs"]["video"], "dry/take.mp4");
                            assert_eq!(graph["13"]["inputs"]["audio"], "dry/take.wav");
                            assert_eq!(graph["20"]["inputs"]["length"], 124);
                            // The operator never handled this private model setting.
                            // The catalogue supplies it when composing the actual graph.
                            assert_eq!(graph["30"]["inputs"]["steps"], 11);
                            assert_eq!(graph["30"]["inputs"]["seed"], seed);
                            let prompt = graph["1"]["inputs"]["value"].as_str().unwrap();
                            for mention in ["<Picture 1>", "<Video 1>", "<Audio 1>"] {
                                assert!(prompt.contains(mention), "{prompt}");
                            }
                            respond(
                                stream,
                                "400 Bad Request",
                                json!({"error":"local fixture rejected"}),
                            );
                        }
                        _ => panic!("unexpected request {path}"),
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if completed.load(std::sync::atomic::Ordering::Acquire) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(12));
                }
                Err(e) => panic!("{e}"),
            }
        }
        (uploaded, prompts)
    });
    click(&mut rt, "back-canvas");
    assert!(rt.state.gen_ui.review.is_none());
    click(&mut rt, "generate");
    assert!(rt.state.gen_ui.review.is_none());
    if rt.state.checking_media(target) {
        rt.state.open_generation(target);
        assert!(rt.state.checking_media(target));
    }
    let start = Instant::now();
    while (rt.state.checking_media(target)
        || !rt.state.session.jobs.generating_all(target).is_empty())
        && start.elapsed() < Duration::from_secs(35)
    {
        rt.frame(1. + start.elapsed().as_secs_f64());
        std::thread::sleep(Duration::from_millis(25));
    }
    done.store(true, Ordering::Release);
    let (uploaded, prompts) = server.join().unwrap();
    assert_eq!(
        uploaded,
        ["png", "mp4", "wav"],
        "{}",
        rt.state.session.jobs.message
    );
    assert_eq!(prompts, 1);
    assert!(
        rt.state
            .session
            .jobs
            .latest_failed_generation(target)
            .is_some()
    );
}
