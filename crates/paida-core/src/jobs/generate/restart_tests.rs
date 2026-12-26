//! Exit the owner process after the provider accepted a real loopback POST but
//! before the session thread can poll progress. No shared device state.
use super::*;
use crate::generation::{Capability, Catalogue, Credential, Driver, Profile, Settings};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

const MODE: &str = "PAIDA_TEST_JOB_EXIT";
const KEY: &str = "PAIDA_TEST_JOB_EXIT_KEY";

#[test]
fn accepted_job_survives_exit_without_a_ui_tick_and_never_guesses_a_match() {
    let name = thread::current().name().unwrap().to_owned();
    if let Ok(mode) = std::env::var(MODE) {
        let path = journal::task_journal_path().unwrap();
        let base = path.parent().unwrap();
        assert!(base.starts_with(std::env::temp_dir()));
        if mode.starts_with("submit") {
            submit_then_exit(base, mode != "submit");
        } else {
            verify_restart(base, mode == "reopen");
        }
        return;
    }
    let base = std::env::temp_dir().join(format!("paida-accepted-exit-{}", uid()));
    fs::create_dir(&base).unwrap();
    for scenario in [
        "submit-between-writes",
        "submit",
        "submit-missing",
        "submit-account",
        "submit-duplicate",
    ] {
        let base = base.join(scenario);
        fs::create_dir(&base).unwrap();
        let reopen = if matches!(scenario, "submit-between-writes" | "submit") {
            "reopen"
        } else {
            "unconfirmed"
        };
        for mode in [scenario, reopen] {
            let result = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", &name, "--nocapture"])
                .env(MODE, mode)
                .env(KEY, "synthetic-test-only")
                .env("PAIDA_TASK_JOURNAL_PATH", base.join("tasks.json"))
                .env("PAIDA_RECEIPTS_PATH", base.join("receipts.json"))
                .env("PAIDA_DIALOGUE_DB", base.join("empty.sqlite"))
                .env("PAIDA_GENERATION_CONFIG", base.join("fixture.json"))
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&result.stdout);
            assert!(
                result.status.success()
                    && (mode.starts_with("submit") || stdout.contains("1 passed")),
                "{mode}: {stdout}\n{}",
                String::from_utf8_lossy(&result.stderr),
            );
            if mode == scenario && mode != "submit" {
                let files = markers(&base);
                assert_eq!(files.len(), 1);
                let mark = fs::read_to_string(&files[0]).unwrap();
                assert_eq!(mark.len(), 64);
                assert!(mark.bytes().all(|b| b.is_ascii_hexdigit()));
                let path = base.join("receipts.json");
                let mut store = ReceiptStore::load(&path);
                match mode {
                    "submit-missing" => fs::remove_file(&files[0]).unwrap(),
                    "submit-account" => {
                        store.receipts[0].account_hash = "different".into();
                        store.save(&path).unwrap();
                    }
                    "submit-duplicate" => {
                        store.receipts.push(store.receipts[0].clone());
                        store.save(&path).unwrap();
                    }
                    _ => {}
                }
            } else {
                assert!(markers(&base).is_empty(), "left a marker after {mode}");
            }
        }
    }
    fs::remove_dir_all(base).unwrap();
}

fn markers(base: &Path) -> Vec<std::path::PathBuf> {
    fs::read_dir(base)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|ext| ext == "pending"))
        .collect()
}

fn submit_then_exit(base: &Path, before_binding: bool) -> ! {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut profile = Profile::new(Driver::Tela, "mock".into());
    profile.name = "模拟视频服务".into();
    profile.base_url = format!("http://{}", listener.local_addr().unwrap());
    profile.model = "test-video".into();
    profile.capabilities = vec![Capability::Video];
    profile.credential = Some(Credential::Env(KEY.into()));
    profile.poll_ms = 50;
    let mut s = Session::open(base.join("project")).unwrap();
    s.services = Catalogue::new(Settings {
        version: 1,
        services: vec![profile],
        defaults: [(Capability::Video, "mock".into())].into(),
    })
    .unwrap();
    let node = s.create(Kind::Video, [0., 0.], "预演", "推镜").unwrap();
    s.flush().unwrap();
    let mut plan = s
        .plan(node, Kind::Video, "推镜", Default::default())
        .unwrap();
    // A reviewed text-to-video intent has a frozen, empty image list.
    plan.frozen = Some(Vec::new());
    let job = s.prepare_generation_job(plan).unwrap();
    job.reserve(&s).unwrap();
    // Identical service, model, time and request key. Neither this extra
    // reservation nor one in a different project owns the provider reply.
    for (which, dir) in [("ambiguous", "project"), ("foreign", "other")] {
        let mut waiting = job.entry(&s);
        waiting.task_id = uid();
        waiting.project_key = Some(project_key(&base.join(dir)));
        fs::write(base.join(which), waiting.task_id.to_string()).unwrap();
        journal::reserve(waiting).unwrap();
    }
    fs::write(base.join("accepted"), job.task.to_string()).unwrap();
    // Block the worker's update to tasks.json in the second crash case.
    // The provider receipt must already carry an unambiguous local association.
    let _lock = before_binding.then(|| {
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(base.join("tasks.json.lock"))
            .unwrap();
        file.lock().unwrap();
        file
    });
    job.launch(&mut s);
    let mut post = receive(&listener, "POST /v1/videos ");
    let body = br#"{"id":"accepted-at-provider","status":"queued"}"#;
    write!(post, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
    post.write_all(body).unwrap();
    drop(post);
    if before_binding {
        let until = Instant::now() + Duration::from_secs(15);
        while !base.join("receipts.json").exists() {
            assert!(Instant::now() < until, "no provider receipt");
            thread::sleep(Duration::from_millis(5));
        }
        std::process::exit(0);
    }
    // This GET proves accepted() returned. Intentionally skip Drop and
    // collect_media(), just as a killed process would.
    let _poll = receive(&listener, "GET /v1/videos/accepted-at-provider ");
    std::process::exit(0)
}

fn receive(listener: &TcpListener, start: &str) -> TcpStream {
    let until = Instant::now() + Duration::from_secs(15);
    let socket = loop {
        match listener.accept() {
            Ok((socket, _)) => break socket,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < until, "no request for {start}");
                thread::sleep(Duration::from_millis(5));
            }
            Err(e) => panic!("{e}"),
        }
    };
    socket.set_nonblocking(false).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(&socket);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert!(line.starts_with(start), "{line}");
    let mut length = 0;
    loop {
        line.clear();
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        let (name, value) = line.split_once(':').unwrap();
        if name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse::<usize>().unwrap();
        }
    }
    assert!(length < 32 * 1024);
    reader.read_exact(&mut vec![0; length]).unwrap();
    socket
}

fn verify_restart(base: &Path, bound: bool) {
    let s = Session::open(base.join("project")).unwrap();
    let id = |name: &str| {
        fs::read_to_string(base.join(name))
            .unwrap()
            .parse::<Id>()
            .unwrap()
    };
    let accepted = s.jobs.receipt(id("accepted")).unwrap();
    let ledger = journal::TaskJournal::load(&base.join("tasks.json"));
    let row = ledger.get(id("accepted")).unwrap();
    if bound {
        assert_eq!(accepted.status, "interrupted");
        assert!(accepted.recoverable);
        assert_eq!(
            accepted.external_id.as_deref(),
            Some("accepted-at-provider")
        );
        assert!(row.account_hash.is_some());
    } else {
        assert!(accepted.external_id.is_none());
        assert!(!accepted.recoverable);
        assert!(row.account_hash.is_none());
        assert!(accepted.message.contains("不能确认是否受理"));
    }
    let ambiguous = s.jobs.receipt(id("ambiguous")).unwrap();
    assert!(ambiguous.external_id.is_none());
    assert!(!ambiguous.recoverable);
    assert!(ambiguous.message.contains("切勿盲目重发"));
    let foreign = ledger.get(id("foreign")).unwrap();
    assert_eq!(foreign.status, "running");
    assert!(foreign.external_id.is_none());
    assert!(s.jobs.receipt(id("foreign")).is_none());
    assert!(!s.busy());
}
