//! Isolate repeated view changes from media opens. Each case runs in its
//! own test process. Nothing in the desktop application calls malloc_trim.
#[path = "support/retention.rs"]
mod retention;
#[path = "support/soak_scene.rs"]
mod soak_scene;

use paida::studio::{Studio, view};
use rune::{Env, PointerButton, Runtime};
use serde_json::json;
use std::{
    fs::File,
    io::Write,
    path::PathBuf,
    thread::sleep,
    time::{Duration, Instant},
};

/// Verify the actual mapped objects, not just the requested library search
/// path. Only the count, never absolute local file names, enters evidence.
fn private_library_count(mode: &str, round: u64) -> Option<usize> {
    let folder = PathBuf::from(std::env::var_os("PAIDA_VERIFY_MEDIA_ROOT")?);
    if mode == "canvas" || round == 0 {
        return None;
    }
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
    let mut names = std::collections::BTreeSet::new();
    for line in maps.lines() {
        let Some((_, file)) = line.split_once('/') else {
            continue;
        };
        let path = PathBuf::from("/").join(file);
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if [
            "libgst",
            "libavcodec",
            "libavformat",
            "libavutil",
            "libswscale",
            "libswresample",
        ]
        .iter()
        .any(|kind| name.starts_with(kind))
        {
            assert!(path.starts_with(&folder), "system fallback: {name}");
            names.insert(name.to_owned());
        }
    }
    for required in [
        "libgstreamer-1.0.so.",
        "libgstapp-1.0.so.",
        "libgstlibav.so",
        "libavcodec.so.",
    ] {
        assert!(
            names.iter().any(|lib| lib.starts_with(required)),
            "missing {required}"
        );
    }
    Some(names.len())
}

fn motion(rt: &mut Runtime<Studio>) {
    for sign in [1., -1.] {
        for (button, x, y, dx, dy) in [
            {
                let (x, y) = rt.find("node-body-1").expect("actor");
                (PointerButton::Primary, x, y, sign * 1.6, sign * 0.3)
            },
            (PointerButton::Middle, 21., 812., sign * 0.62, -sign),
        ] {
            rt.button_down(x, y, button);
            rt.frame(0.);
            for step in 1..=24 {
                rt.pointer_move(x + dx * step as f32, y + dy * step as f32);
                rt.frame(1. / 60.);
                sleep(Duration::from_millis(8));
            }
            rt.button_up(x + 24. * dx, y + 24. * dy, button);
            rt.frame(1. / 60.);
        }
    }
    soak_scene::zoom_round_trip(rt, false);
    assert!(rt.state.deck.active().is_none());
}

#[test]
#[ignore = "run each case in a new process with its own evidence directory"]
fn retained_objects() {
    let mode = std::env::var("PAIDA_RETENTION").expect("choose canvas, playback or mixed");
    assert!(matches!(mode.as_str(), "canvas" | "playback" | "mixed"));
    let rounds = std::env::var("PAIDA_RETENTION_ROUNDS")
        .map_or(Ok(620), |s| s.parse::<u64>())
        .unwrap();
    assert!((1..=1240).contains(&rounds));
    let dest = PathBuf::from(std::env::var_os("PAIDA_EVIDENCE").expect("choose empty directory"));
    std::fs::create_dir_all(&dest).unwrap();
    let mut report = File::create_new(dest.join("retention.jsonl")).unwrap();
    let origin = Instant::now();
    let mut record = |stage: &str, round: u64, trimmed: Option<bool>| {
        let data = retention::sample();
        let line = json!({
            "stage":stage, "mode":mode,"round":round,"clock_s":origin.elapsed().as_secs_f64(),
            "memory":data,"allocator_trim":trimmed,
            "private_media_libraries":private_library_count(&mode,round),
            "arena_limit":std::env::var("MALLOC_ARENA_MAX").ok(),
            "opens":if mode=="canvas"{0}else{round*2},
            "movements":if mode=="playback"{0}else{round*96},
        });
        writeln!(report, "{line}").unwrap();
        report.flush().unwrap();
        println!("RETENTION {line}");
    };
    record("before", 0, None);
    let mut rt = Runtime::new(
        soak_scene::project(None),
        view,
        (1440., 900.),
        Env::new(true, 1.),
    );
    rt.frame(0.);
    let start = rt.state.board.view;
    record("loaded", 0, None);
    for n in 1..=rounds {
        let tick = Instant::now();
        if mode != "playback" {
            motion(&mut rt);
        }
        if mode != "canvas" {
            soak_scene::switch_takes(&mut rt, n);
        }
        assert_eq!(rt.state.board.nodes.len(), 500);
        assert!(rt.state.deck.active().is_none());
        assert!((rt.state.board.view.zoom - start.zoom).abs() < 0.001);
        sleep(Duration::from_secs(3).saturating_sub(tick.elapsed()));
        if n == 1 || n % 20 == 0 || n == rounds {
            record("idle", n, None);
        }
    }
    // Never run allocator diagnostics during the timed workload.
    record("trim_live", rounds, Some(retention::trim_for_diagnostics()));
    drop(rt);
    sleep(Duration::from_secs(2));
    record("dropped", rounds, None);
    record(
        "trim_released",
        rounds,
        Some(retention::trim_for_diagnostics()),
    );
}
