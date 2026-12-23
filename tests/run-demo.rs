//! Native GUI exercise. It gets a fresh, empty report path and a real display.
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

/// Same generated footage, upscaled only for a decoder/load check. Keep this
/// separate from the original short-shot path and quality comparisons.
fn prepare_long_take(dir: std::path::PathBuf) {
    let mut demo = paida::studio::Studio::open_sample(dir.clone()).unwrap();
    let relative = Path::new(paida::project::MEDIA).join("motion-1080p.mp4");
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-stream_loop", "3", "-i"])
        .arg(dir.join("samples/window.mp4"))
        .args([
            "-t",
            "8",
            "-vf",
            "scale=1920:1080",
            "-r",
            "24",
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libx264",
            "-bf",
            "0",
            "-g",
            "12",
            "-crf",
            "20",
            "-threads",
            "2",
            "-preset",
            "veryfast",
            "-c:a",
            "aac",
            "-movflags",
            "+faststart",
            "-y",
        ])
        .arg(dir.join(&relative))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let clip = paida::media::inspect_video(&dir, relative, 1).unwrap();
    assert_eq!([clip.width, clip.height], [1920, 1080]);
    let roll = &mut demo.board.nodes.get_mut(&3).unwrap().roll;
    let other = roll.clip(2).unwrap().clone();
    *roll = Default::default();
    roll.receive(clip);
    roll.receive(other);
    demo.flush().unwrap();
}

#[test]
#[ignore = "uses a real window; run under a display server"]
fn presented_video_keeps_advancing_in_a_native_window() {
    let hd = std::env::var_os("PAIDA_HD_TEST").is_some();
    let path = std::env::temp_dir().join(format!("paida-{}-smoke.json", paida::project::uid()));
    assert!(!path.exists());
    if hd {
        prepare_long_take(path.with_extension("project"));
    }
    let mut child = Command::new(
        std::env::var_os("PAIDA_TEST_EXE").unwrap_or_else(|| env!("CARGO_BIN_EXE_paida").into()),
    )
    .env("PAIDA_SMOKE_REPORT", &path)
    .stdout(Stdio::inherit())
    .stderr(Stdio::inherit())
    .spawn()
    .unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(120) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("player did not finish the visual probe");
        }
        sleep(Duration::from_millis(80));
    }
    assert!(child.wait().unwrap().success());
    let report = fs::read_to_string(&path).expect("native test produced a report");
    println!("PAIDA WINDOW {report}");
    fs::remove_file(&path).unwrap();
    assert!(
        path.with_extension("project")
            .join("samples/window.mp4")
            .is_file()
    );
    fs::remove_dir_all(path.with_extension("project")).unwrap();
    let result: serde_json::Value = serde_json::from_str(&report).unwrap();
    if let Ok(dir) = std::env::var("PAIDA_EVIDENCE") {
        let name = format!(
            "{}-{}{}.json",
            std::env::consts::OS,
            std::env::var("RUNE_UNIX_BACKEND").unwrap_or_else(|_| "native".into()),
            if hd { "-1080p" } else { "" }
        );
        fs::create_dir_all(&dir).unwrap();
        fs::write(Path::new(&dir).join(name), &report).unwrap();
    }
    assert!(result["error"].is_null());
    assert!(
        result["shots"]
            .as_array()
            .unwrap()
            .iter()
            .all(|shot| shot["expanded"] == true)
    );
    for shot in result["shots"].as_array().unwrap() {
        if std::env::var("PAIDA_CPU_PREVIEW").is_ok_and(|v| v == "1")
            || std::env::var_os("PAIDA_TEST_REQUIRE_CPU").is_some()
        {
            assert!(
                shot["cpu_pictures"].as_u64().unwrap_or(0) >= 4,
                "CPU comparison requires actual decoded images"
            );
        }
        assert!(
            shot["frames"].as_u64().unwrap() >= 4,
            "at least four actual presentation timestamps"
        );
        assert!(
            shot["furthest_s"].as_f64().unwrap() > 1.2,
            "video must really advance"
        );
    }
    assert_eq!(result["shots"].as_array().unwrap().len(), 2);
    assert_eq!(result["shots"][0]["audio"], true);
    assert_eq!(result["shots"][1]["audio"], false);
    if hd {
        let v = &result["inspection"];
        assert_eq!(v["source"], serde_json::json!([1920, 1080]));
        assert_eq!(v["muted"], true);
        assert_eq!(v["unmuted"], true);
        assert_eq!(v["seek_frame"], 72, "requested 3s at 24fps");
        assert_eq!(v["next_frame"], 73, "one frame forward while paused");
        assert!(v["paused_ms"].as_f64().unwrap() >= 120.);
        assert!(result["shots"][0]["furthest_s"].as_f64().unwrap() > 4.);
    }
}
