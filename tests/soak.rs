//! Continuous wall-clock app-model exercise. Includes the actual Rune layout
//! runtime and native video seeking. It does not measure physical scan-out.
#[path = "support/frame_time.rs"]
mod frame_time;
use paida::{
    canvas::Kind,
    studio::{Studio, view},
};
use rune::{Env, Runtime};
use serde_json::json;
use std::{
    fs::{self, File},
    io::Write,
    path::PathBuf,
    process::Command,
    thread::sleep,
    time::{Duration, Instant},
};

fn rss_kib() -> Option<u64> {
    let pid = std::process::id().to_string();
    let out = if cfg!(windows) {
        Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &format!("[long]((Get-Process -Id {pid}).WorkingSet64 / 1024)"),
            ])
            .output()
            .ok()?
    } else {
        Command::new("ps")
            .args(["-o", "rss=", "-p", &pid])
            .output()
            .ok()?
    };
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}
fn measure(values: &mut [u128]) -> serde_json::Value {
    values.sort_unstable();
    let at = |n: usize| values[((values.len() - 1) * n) / 100];
    json!({"p50":at(50),"p95":at(95),"p99":at(99),"max":at(100),"n":values.len(),"gt50ms":values.iter().filter(|t|**t>50000).count()})
}
fn hit(rt: &mut Runtime<Studio>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1. / 60.);
}
fn project(path: Option<&std::path::Path>) -> Studio {
    let mut s = if let Some(dir) = path {
        drop(Studio::open_sample(dir.to_owned()).unwrap());
        Studio::open_project(dir.to_owned()).unwrap()
    } else {
        Studio::demo()
    };
    for i in 3..500_u64 {
        let x = if i < 22 {
            1200. + (i % 4) as f32 * 214.
        } else {
            150. + (i % 20) as f32 * 220.
        };
        let y = if i < 22 {
            76. + ((i - 3) / 4) as f32 * 165.
        } else {
            780. + ((i - 22) / 20) as f32 * 168.
        };
        let id = s.board.add(
            if i % 6 == 0 { Kind::Video } else { Kind::Image },
            [x, y],
            &format!("节点 {i}"),
        );
        let mut n = s.board.get(id).unwrap().clone();
        n.size = [188., 106.];
        if i % 6 == 0 {
            n.roll = s.board.get(3).unwrap().roll.clone();
        } else {
            n.image = s
                .board
                .get(if i % 2 == 0 { 1 } else { 2 })
                .unwrap()
                .image
                .clone();
        }
        s.board.put(n);
        s.board.connect(id - 1, id);
        if id.is_multiple_of(2) && id > 10 {
            s.board.connect(id - 10, id);
        }
    }
    s.board.view.zoom = 0.735;
    s
}

#[test]
#[ignore = "set PAIDA_SOAK_SECONDS for an extended validation run"]
fn run_repeated_interaction_sequence() {
    let seconds = std::env::var("PAIDA_SOAK_SECONDS")
        .unwrap_or_else(|_| "8".into())
        .parse::<u64>()
        .unwrap();
    assert!((1..=14400).contains(&seconds));
    let path = std::env::var_os("PAIDA_EVIDENCE")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    fs::create_dir_all(&path).unwrap();
    let mut report =
        File::create(path.join(format!("soak-{}.jsonl", std::env::consts::OS))).unwrap();
    // Keep the original isolated graph benchmark. The workspace pass adds
    // production chrome, saves and a reopen check on a separate test project.
    let production = std::env::var_os("PAIDA_SOAK_WORKSPACE").is_some();
    let temp = production
        .then(|| std::env::temp_dir().join(format!("paida-soak-{}", paida::project::uid())));
    let mut rt = Runtime::new(
        project(temp.as_deref()),
        view,
        (1440., 900.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    if production {
        assert!(rt.find("current-project").is_some());
    }
    let view_at_start = rt.state.board.view;
    let t0 = Instant::now();
    let mut loops = 0u64;
    let mut trace = frame_time::Trace::from_environment(t0);
    let mut input = Vec::new();
    let mut release = Vec::new();
    let mut report_index = 0u64;
    let mut presented = 0;
    let commands = std::env::var_os("PAIDA_SOAK_COMMANDS").is_some();
    let mut updates = 0_u64;
    while t0.elapsed() < Duration::from_secs(seconds) || loops == 0 {
        let cycle = Instant::now();
        for sign in [1., -1.] {
            let (x, y) = rt.find("node-body-1").expect("actor");
            rt.pointer_down(x, y);
            rt.frame(0.);
            for j in 1..=24 {
                let mark = trace.stamp();
                let now = Instant::now();
                if commands && j % 6 == 0 {
                    // Replay model progress (four updates per drag) through the
                    // exact same command decoder used by MCP and HTTP.
                    let request = paida_service::dispatch::Request::parse(
                        paida_service::Access {
                            write: true,
                            ..Default::default()
                        },
                        "node_update",
                        json!({"node_id":5,"title":format!("准备候选 · {}%",(updates%4+1)*25)}),
                    )
                    .unwrap();
                    paida_service::dispatch::execute(&mut rt.state.session, request).unwrap();
                    rt.invalidate();
                    updates += 1;
                }
                rt.pointer_move(x + sign * j as f32 * 1.6, y + sign * j as f32 * 0.3);
                let point = trace.point();
                rt.frame(1. / 60.);
                input.push(now.elapsed().as_micros());
                trace.end(
                    if commands && j % 6 == 0 {
                        "drag-and-update"
                    } else {
                        "drag"
                    },
                    mark,
                    point,
                    t0,
                );
                sleep(Duration::from_millis(8));
            }
            let mark = trace.stamp();
            let now = Instant::now();
            rt.pointer_up(x + sign * 38.4, y + sign * 7.2);
            let point = trace.point();
            rt.frame(1. / 60.);
            release.push(now.elapsed().as_micros());
            trace.end("release", mark, point, t0);
            let (x, y) = (21., 812.);
            rt.pointer_down(x, y);
            rt.frame(0.);
            for j in 1..=24 {
                let mark = trace.stamp();
                let now = Instant::now();
                rt.pointer_move(x + sign * j as f32 * 0.62, y - sign * j as f32);
                let point = trace.point();
                rt.frame(1. / 60.);
                input.push(now.elapsed().as_micros());
                trace.end("pan", mark, point, t0);
                sleep(Duration::from_millis(8));
            }
            rt.pointer_up(x + sign * 14.88, y - sign * 24.);
            rt.frame(1. / 60.);
        }
        hit(&mut rt, "zoom-in");
        hit(&mut rt, "zoom-out");
        hit(&mut rt, "play-3");
        for _ in 0..6 {
            rt.frame(1. / 12.);
        }
        assert!(
            rt.state.shown_time().is_some_and(|pts| pts > 0.),
            "first candidate did not advance on loop {loops}: {:?} {:?} {:?}",
            rt.state.deck.active(),
            rt.state.playback_state(),
            rt.state.shown_time()
        );
        hit(&mut rt, "expand-3");
        hit(&mut rt, "collapse");
        hit(&mut rt, "open-history-3");
        hit(&mut rt, "play-3-2");
        for _ in 0..6 {
            rt.frame(1. / 12.);
        }
        assert!(
            rt.state.shown_time().is_some_and(|pts| pts > 0.),
            "alternate did not advance on loop {loops}: {:?} {:?} {:?}",
            rt.state.deck.active(),
            rt.state.playback_state(),
            rt.state.shown_time()
        );
        presented += 2;
        hit(&mut rt, "close-history");
        assert_eq!(rt.state.deck.active(), None);
        assert_eq!(rt.state.board.get(3).unwrap().roll.main().unwrap().id, 1);
        loops += 1;
        if production {
            // Arm the 280 ms debounce before the idle pause, trigger the
            // background writer during idle, and wait for it to finish before
            // the next timed drag/pan loop so self-inflicted fsync does not
            // overlap measured frame samples.
            rt.state.session.storage_tick();
            let debounce = Duration::from_millis(300);
            let remaining = Duration::from_secs(3).saturating_sub(cycle.elapsed());
            if remaining > debounce {
                sleep(debounce);
                rt.state.session.storage_tick();
                sleep(Duration::from_secs(3).saturating_sub(cycle.elapsed()));
            } else {
                sleep(remaining);
                rt.state.session.save_soon();
            }
            if rt.state.session.storage.project.is_some() {
                while rt.state.session.is_saving() {
                    rt.state.session.storage_tick();
                    if rt.state.session.is_saving() {
                        sleep(Duration::from_millis(5));
                    }
                }
            }
            assert!(rt.state.storage.error.is_none());
        } else {
            // A short idle interval is part of the same repeatable editing loop.
            sleep(Duration::from_secs(3).saturating_sub(cycle.elapsed()));
        }
        let elapsed = t0.elapsed().as_secs();
        if elapsed / 60 > report_index || elapsed >= seconds {
            // `input` and `release` measure wall-clock elapsed time (including
            // scheduler waits). Emit explicit `*_wall_us` fields and keep
            // `input_cpu_us` / `release_cpu_us` as legacy aliases; actual
            // thread CPU time is reported separately in `timing.thread_cpu_us`.
            let input_wall = measure(&mut input);
            let release_wall = measure(&mut release);
            let mut row = json!({
                "workspace": production,
                "command_updates": updates,
                "s": elapsed,
                "loops": loops,
                "presented_clips": presented,
                "rss_kib": rss_kib(),
                "nodes": rt.state.board.nodes.len(),
                "visible": rt.state.board.visible([1440., 900.]).len(),
                "active": rt.state.deck.active().is_some(),
                "input_wall_us": input_wall,
                "release_wall_us": release_wall,
                "input_cpu_us": input_wall,
                "release_cpu_us": release_wall,
            });
            trace.report(&mut row);
            println!("SOAK {row}");
            writeln!(report, "{row}").unwrap();
            report.flush().unwrap();
            report_index = elapsed / 60;
            input.clear();
            release.clear();
        }
    }
    assert!((rt.state.board.view.zoom - view_at_start.zoom).abs() < 0.001);
    assert_eq!(rt.state.board.nodes.len(), 500);
    if let Some(path) = temp {
        rt.state.flush().unwrap();
        let saved = rt.state.board.to_json().unwrap();
        drop(rt);
        let reopened = Studio::open_project(path.clone()).unwrap();
        assert_eq!(reopened.board.to_json().unwrap(), saved);
        drop(reopened);
        fs::remove_dir_all(path).unwrap();
    }
}

#[test]
fn frame_time_records_wall_cpu_and_os_counters_on_slow_sample() {
    let origin = Instant::now();
    let mut trace = frame_time::Trace::active_for_test(origin);
    let start = trace.stamp();
    let mid = trace.point();
    sleep(Duration::from_millis(60));
    trace.end("synthetic", start, mid, origin);
    let mut row = json!({});
    trace.report(&mut row);
    let timing = &row["timing"];
    assert_eq!(timing["timer_late_threshold_ms"], 10);
    assert!(timing["wall_us"]["max"].as_u64().unwrap() >= 50_000);
    assert_eq!(timing["wall_us"], timing["elapsed_us"]);
    let slow = timing["over_50_ms"].as_array().unwrap();
    assert_eq!(slow.len(), 1);
    let entry = &slow[0];
    assert_eq!(entry["operation"], "synthetic");
    assert_eq!(entry["wall_us"], entry["elapsed_us"]);
    if cfg!(target_os = "macos") {
        assert!(timing["thread_cpu_us"]["n"].as_u64().unwrap() == 1);
        assert!(entry["thread_cpu_us"].is_u64());
        assert!(entry["voluntary_csw"].is_u64());
        assert!(entry["involuntary_csw"].is_u64());
        assert!(entry["minor_faults"].is_u64());
        assert!(entry["major_faults"].is_u64());
        assert!(entry["thread_user_us"].is_u64());
        assert!(entry["thread_sys_us"].is_u64());
        assert!(entry["thread_suspend_count"].is_i64());
        assert!(entry["thread_flags"].is_i64());
    }
}
