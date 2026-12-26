//! Shared loopback mock, isolated env, synthetic media, and assertion helpers
//! for `media_plan` end-to-end integration tests.
use base64::{Engine, engine::general_purpose::STANDARD};
use paida_core::{
    Session,
    generation::{Credential, Profile, install_plugin},
    media,
    project::uid,
};
use paida_service::{
    Access,
    dispatch::{self, Request},
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub const EXAMPLE_JS: &str = include_str!("../../../../plugins/creative-provider/provider.js");
pub const SYNTHETIC_SECRET: &str = "tok-synth-plan-test-0001";
pub const SECRET_ENV: &str = "PAIDA_MEDIA_PLAN_TEST_KEY";

static ENV_LOCK: Mutex<()> = Mutex::new(());

pub struct IsolatedEnv {
    pub base: PathBuf,
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl IsolatedEnv {
    pub fn new(tag: &str) -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let base = std::env::temp_dir().join(format!("paida-media-plan-{tag}-{}", uid()));
        fs::create_dir_all(&base).unwrap();
        unsafe {
            std::env::set_var("PAIDA_TASK_JOURNAL_PATH", base.join("tasks.json"));
            std::env::set_var("PAIDA_RECEIPTS_PATH", base.join("receipts.json"));
            std::env::set_var(SECRET_ENV, SYNTHETIC_SECRET);
        }
        Self {
            base,
            _guard: guard,
        }
    }
}

impl Drop for IsolatedEnv {
    fn drop(&mut self) {
        unsafe {
            std::env::remove_var("PAIDA_TASK_JOURNAL_PATH");
            std::env::remove_var("PAIDA_RECEIPTS_PATH");
            std::env::remove_var(SECRET_ENV);
        }
        let _ = fs::remove_dir_all(&self.base);
    }
}

pub fn gen_access() -> Access {
    Access {
        write: true,
        allow_generation: true,
        ..Default::default()
    }
}

pub fn full_access() -> Access {
    Access {
        write: true,
        read_media: true,
        allow_generation: true,
        allow_director: true,
        allow_copy: true,
        desktop: true,
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in bytes {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 12);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_in = Vec::with_capacity(data.len() + 4);
    crc_in.extend_from_slice(kind);
    crc_in.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_in).to_be_bytes());
    out
}

/// Synthesizes a valid solid-color 32x32 RGBA PNG without extra crate deps.
pub fn solid_png(rgba: [u8; 4]) -> Vec<u8> {
    let (w, h) = (32u32, 32u32);
    let mut raw = Vec::with_capacity((w as usize * 4 + 1) * h as usize);
    for _ in 0..h {
        raw.push(0);
        for _ in 0..w {
            raw.extend_from_slice(&rgba);
        }
    }
    let len = u16::try_from(raw.len()).unwrap();
    let mut zlib = Vec::with_capacity(raw.len() + 11);
    zlib.extend_from_slice(&[0x78, 0x01, 0x01]);
    zlib.extend_from_slice(&len.to_le_bytes());
    zlib.extend_from_slice(&(!len).to_le_bytes());
    zlib.extend_from_slice(&raw);
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);

    let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    png.extend_from_slice(&png_chunk(b"IHDR", &ihdr));
    png.extend_from_slice(&png_chunk(b"IDAT", &zlib));
    png.extend_from_slice(&png_chunk(b"IEND", &[]));
    png
}

pub fn synth_mp4(dir: &Path, name: &str) -> Vec<u8> {
    let out = dir.join(name);
    media::capture(
        Command::new(media::binary("ffmpeg"))
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=blue:s=320x180:d=0.25",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-movflags",
                "+faststart",
                "-y",
            ])
            .arg(&out),
    )
    .unwrap();
    fs::read(&out).unwrap()
}

pub struct MockServer {
    pub url: String,
    stop: Arc<AtomicBool>,
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

pub fn spawn_mock<F>(handler: F) -> MockServer
where
    F: Fn(&str, &str, &[u8]) -> (u16, &'static str, Vec<u8>) + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_bg = stop.clone();
    let handler = Arc::new(handler);
    thread::spawn(move || {
        while !stop_bg.load(Ordering::Acquire) {
            let Ok((mut stream, _)) = listener.accept() else {
                thread::sleep(Duration::from_millis(10));
                continue;
            };
            let h = handler.clone();
            thread::spawn(move || {
                // Only accept() polls the stop flag. On some platforms the accepted
                // socket inherits nonblocking mode, even with a read timeout.
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut buf = Vec::new();
                let mut chunk = [0u8; 8192];
                loop {
                    match stream.read(&mut chunk) {
                        Ok(0) => return,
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
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(_) => return,
                    }
                }
                let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
                    return;
                };
                let head = String::from_utf8_lossy(&buf[..pos]);
                let first = head.lines().next().unwrap_or("");
                let mut parts = first.split_whitespace();
                let method = parts.next().unwrap_or("");
                let target = parts.next().unwrap_or("");
                let (status, ctype, payload) = h(method, target, &buf[pos + 4..]);
                let resp = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.write_all(&payload);
                let _ = stream.flush();
            });
        }
    });
    MockServer {
        url: format!("http://{addr}"),
        stop,
    }
}

pub fn call(
    session: &mut Session,
    access: Access,
    name: &str,
    args: Value,
) -> Result<Value, String> {
    dispatch::execute(session, Request::parse(access, name, args)?)
}

pub fn wait_task(session: &mut Session, task_id: u64) -> Value {
    let start = Instant::now();
    loop {
        session.collect_media();
        let receipt = call(
            session,
            Access::default(),
            "task_get",
            json!({"task_id": task_id}),
        )
        .unwrap();
        let status = receipt["status"].as_str().unwrap();
        if !matches!(status, "running" | "stopping") {
            return receipt;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "timeout: {receipt}"
        );
        thread::sleep(Duration::from_millis(15));
    }
}

pub fn import_png(session: &mut Session, png: &[u8]) -> u64 {
    let tid = call(
        session,
        full_access(),
        "media_import",
        json!({"extension": "png", "data_base64": STANDARD.encode(png)}),
    )
    .unwrap()["task_id"]
        .as_u64()
        .unwrap();
    let done = wait_task(session, tid);
    assert_eq!(done["status"], "completed", "{done}");
    done["node_id"].as_u64().unwrap()
}

pub fn plugin_profile(id: &str, base_url: &str) -> Profile {
    let mut p = install_plugin(EXAMPLE_JS.to_owned(), id.into()).unwrap();
    p.base_url = format!("{base_url}/api/v1");
    p.credential = Some(Credential::Env(SECRET_ENV.into()));
    p.poll_ms = 50;
    p
}

pub fn assert_no_leaks(plan: &Value, profile: &Profile, base_url: &str, prompt: &str, dir: &Path) {
    let blob = plan.to_string();
    assert!(!blob.contains(SYNTHETIC_SECRET), "leaked secret: {blob}");
    assert!(!blob.contains(base_url), "leaked base_url: {blob}");
    assert!(!blob.contains("globalThis.paida"), "leaked JS source");
    assert!(
        !blob.contains(
            profile
                .plugin
                .as_ref()
                .map(|p| p.sha256.as_str())
                .unwrap_or("___NO_SHA___")
        ),
        "leaked plugin sha256"
    );
    assert!(!blob.contains(prompt), "leaked prompt text: {blob}");
    assert!(
        !blob.contains(&dir.to_string_lossy().to_string()),
        "leaked local path: {blob}"
    );
}
