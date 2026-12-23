//! Shared loopback mock server and receipt-isolation helpers for provider host tests.
#![allow(dead_code)]
use paida_generation::{Credential, Profile, install_plugin, validate_profile};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

pub const EXAMPLE_JS: &str = include_str!("../../../../plugins/creative-provider/provider.js");

fn env_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

pub fn temp_dir(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("paida-provider-host-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

pub struct ReceiptsGuard {
    pub dir: PathBuf,
    pub path: PathBuf,
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl ReceiptsGuard {
    pub fn new(name: &str) -> Self {
        let lock = env_lock()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let dir = temp_dir(name);
        let path = dir.join("receipts.json");
        unsafe {
            std::env::set_var("PAIDA_RECEIPTS_PATH", &path);
        }
        Self {
            dir,
            path,
            _lock: lock,
        }
    }
}

impl Drop for ReceiptsGuard {
    fn drop(&mut self) {
        unsafe {
            std::env::remove_var("PAIDA_RECEIPTS_PATH");
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

pub fn write_secret_file(dir: &PathBuf, name: &str, value: &str) -> PathBuf {
    let p = dir.join(name);
    fs::write(&p, value).unwrap();
    p
}

#[derive(Clone)]
pub struct CapturedReq {
    pub method: String,
    pub target: String,
    pub headers: String,
    pub body: Vec<u8>,
}

pub fn mock_server<F>(handler: F) -> (String, Arc<AtomicBool>)
where
    F: Fn(usize, &CapturedReq) -> (u16, &'static str, Vec<(&'static str, String)>, Vec<u8>)
        + Send
        + Sync
        + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop);
    let handler = Arc::new(handler);
    listener.set_nonblocking(true).unwrap();
    thread::spawn(move || {
        let mut idx = 0usize;
        while !stop_clone.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false).unwrap();
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    let header_end = loop {
                        match stream.read(&mut chunk) {
                            Ok(0) | Err(_) => break None,
                            Ok(n) => {
                                buf.extend_from_slice(&chunk[..n]);
                                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                    break Some(pos + 4);
                                }
                            }
                        }
                    };
                    let Some(end) = header_end else {
                        continue;
                    };
                    let head = String::from_utf8_lossy(&buf[..end]).into_owned();
                    let first_line = head.lines().next().unwrap_or("");
                    let mut parts = first_line.split_whitespace();
                    let method = parts.next().unwrap_or("").to_owned();
                    let target = parts.next().unwrap_or("").to_owned();
                    let content_len = head
                        .lines()
                        .find_map(|line| {
                            let (k, v) = line.split_once(':')?;
                            k.eq_ignore_ascii_case("content-length")
                                .then(|| v.trim().parse::<usize>().ok())
                                .flatten()
                        })
                        .unwrap_or(0);
                    while buf.len() < end + content_len {
                        match stream.read(&mut chunk) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        }
                    }
                    let body_end = (end + content_len).min(buf.len());
                    let req = CapturedReq {
                        method,
                        target,
                        headers: head,
                        body: buf[end..body_end].to_vec(),
                    };
                    let (status, ctype, extra_headers, body) = handler(idx, &req);
                    idx += 1;
                    let reason = match status {
                        200 => "OK",
                        302 => "Found",
                        400 => "Bad Request",
                        401 => "Unauthorized",
                        500 => "Internal Server Error",
                        _ => "Status",
                    };
                    let mut resp = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n",
                        body.len()
                    );
                    for (k, v) in extra_headers {
                        resp.push_str(&format!("{k}: {v}\r\n"));
                    }
                    resp.push_str("\r\n");
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.write_all(&body);
                    let _ = stream.flush();
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });
    (format!("http://{addr}"), stop)
}

pub fn header_value<'a>(headers: &'a str, name: &str) -> Option<&'a str> {
    headers.lines().find_map(|line| {
        let (k, v) = line.split_once(':')?;
        k.eq_ignore_ascii_case(name).then(|| v.trim())
    })
}

pub fn setup_example_profile(id: &str, base_url: &str, key_path: Option<PathBuf>) -> Profile {
    let mut p = install_plugin(EXAMPLE_JS.to_owned(), id.to_owned()).unwrap();
    p.base_url = base_url.to_owned();
    p.poll_ms = 50;
    p.timeout_seconds = 10;
    if let Some(path) = key_path {
        p.credential = Some(Credential::File(path));
    }
    validate_profile(&p).unwrap();
    p
}
