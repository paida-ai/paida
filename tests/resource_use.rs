//! Isolate the Linux decoder's lifetime from canvas editing. Run each
//! condition in a new process, with the same number of virtual-clock frames.
#![cfg(target_os = "linux")]

use rune::{Env, Player, Runtime, SurfaceFit, el};
use serde_json::json;
use std::{fs, path::Path, thread::sleep, time::Duration};

fn snapshot(mode: &str, count: u32) {
    // Give the decoder's workers time to stop. Reading the fd directory
    // itself costs one descriptor, consistently in every sample.
    sleep(Duration::from_millis(300));
    let status = fs::read_to_string("/proc/self/status").unwrap();
    let value = |key: &str| {
        status
            .lines()
            .find(|l| l.starts_with(key))
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse::<u64>()
            .unwrap()
    };
    println!(
        "RESOURCE {}",
        json!({
            "mode":mode, "cycles":count, "rss_kib":value("VmRSS:"),
            "anonymous_kib":value("RssAnon:"), "threads":value("Threads:"),
            "descriptors":fs::read_dir("/proc/self/fd").unwrap().count()
        })
    );
}

#[test]
#[ignore = "Linux virtual player teardown measurement"]
fn close_and_reopen_a_single_movie_surface() {
    let mode = std::env::var("PAIDA_RESOURCE_MODE").unwrap_or_else(|_| "decoder".into());
    assert!(matches!(mode.as_str(), "idle" | "decoder" | "pair"));
    let media = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples");
    let mut runtime = Runtime::new(
        None::<Player>,
        |current, _| {
            let surface = el().size(512., 288.);
            if let Some(player) = current {
                surface.video(player, SurfaceFit::Fit)
            } else {
                surface
            }
        },
        (512., 288.),
        Env::new(true, 1.),
    );
    runtime.frame(0.);
    snapshot(&mode, 0);
    let mut pair: [Option<Player>; 2] = [None, None];
    for i in 1..=1200 {
        if mode != "idle" {
            let file = if i % 2 == 1 {
                "window.preview.mp4"
            } else {
                "turn.preview.mp4"
            };
            let p = if mode == "pair" {
                let slot = &mut pair[(i % 2) as usize];
                let current = slot.get_or_insert_with(|| Player::file(media.join(file)));
                if i > 2 {
                    current.seek(0.);
                }
                current.clone()
            } else {
                Player::file(media.join(file))
            };
            p.play();
            runtime.state = Some(p);
            runtime.invalidate();
        }
        for _ in 0..6 {
            runtime.frame(1. / 12.);
        }
        if let Some(p) = runtime.state.take() {
            assert!(
                p.presented_time().is_some_and(|v| v > 0.),
                "cycle {i} {:?}",
                p.state()
            );
            p.pause();
            runtime.invalidate();
        }
        runtime.frame(0.);
        if i == 10 || i % 100 == 0 {
            snapshot(&mode, i);
        }
    }
    drop(pair);
    snapshot("released", 1200);
}
