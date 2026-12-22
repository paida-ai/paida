//! Run with a real desktop display. The defocused gray/color regions must
//! stay fixed while a black patch turns white to prove the video is live.
use paida::{
    project::{self, MEDIA},
    studio::Studio,
};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    thread::sleep,
    time::{Duration, Instant},
};
struct Sandbox(PathBuf);
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fixture(root: &Path, case: &str) {
    let mut project = Studio::open_project(root.to_path_buf()).unwrap();
    let rel = Path::new(MEDIA).join("swatches.mp4");
    let colors = [
        "181818", "404040", "606060", "808080", "a0a0a0", "c0c0c0", "e0e0e0", "f8f8f8", "bb5533",
        "4d9b57", "3c62a0", "387c79", "dfa679", "8d3c6c", "8a8fc2", "dec44b",
    ];
    let mut filter = String::from("color=c=gray:s=512x288:r=24:d=2");
    if case != "gray" {
        for (i, c) in colors.iter().enumerate() {
            filter.push_str(&format!(
                ",drawbox=x={}:y={}:w=64:h=144:c=0x{c}:t=fill",
                64 * (i % 8),
                144 * (i / 8)
            ));
        }
    }
    filter.push_str(",drawbox=x=224:y=112:w=64:h=36:c=black:t=fill,drawbox=x=224:y=112:w=64:h=36:c=white:t=fill:enable='gte(t,0.5)'");
    let full = case == "full";
    let mut command = Command::new("ffmpeg");
    if matches!(case, "bt709" | "srgb" | "full") {
        filter.push_str(",scale=512:288:in_color_matrix=bt601:out_color_matrix=bt709:out_range=");
        filter.push_str(if full { "pc" } else { "tv" });
    } else if case == "hd" {
        filter.push_str(",scale=1280:720");
    }
    command.args([
        "-nostdin",
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        &filter,
        "-c:v",
        "libx264",
        "-g",
        "12",
        "-bf",
        if case == "proxy" { "2" } else { "0" },
        "-crf",
        "16",
        "-pix_fmt",
        if full { "yuvj420p" } else { "yuv420p" },
    ]);
    if matches!(case, "bt709" | "srgb" | "full") {
        command.args([
            "-color_trc",
            if case == "srgb" {
                "iec61966-2-1"
            } else {
                "bt709"
            },
            "-color_primaries",
            "bt709",
            "-colorspace",
            "bt709",
            "-color_range",
            if full { "pc" } else { "tv" },
        ]);
    }
    let status = command.arg(root.join(&rel)).status().unwrap();
    assert!(status.success());
    let clip = paida::media::inspect_video(root, rel, 1).unwrap();
    let roll = &mut project.board.nodes.get_mut(&3).unwrap().roll;
    *roll = Default::default();
    roll.receive(clip);
    project.flush().unwrap();
}

fn readback(case: &str) -> Value {
    let dir = std::env::temp_dir().join(format!("paida-color-{}", project::uid()));
    fs::create_dir(&dir).unwrap();
    let temp = Sandbox(dir);
    let report = temp.0.join("card.json");
    fixture(&report.with_extension("project"), case);
    let mut app = Command::new(
        std::env::var_os("PAIDA_TEST_EXE").unwrap_or_else(|| env!("CARGO_BIN_EXE_paida").into()),
    )
    .env("PAIDA_COLOR_CHECK", "1")
    .env("PAIDA_SMOKE_REPORT", &report)
    .spawn()
    .unwrap();
    let started = Instant::now();
    while app.try_wait().unwrap().is_none() {
        if started.elapsed() > Duration::from_secs(95) {
            let _ = app.kill();
            let _ = app.wait();
            panic!("{case}: readback timed out");
        }
        sleep(Duration::from_millis(80));
    }
    assert!(app.wait().unwrap().success());
    let raw = fs::read(report).unwrap();
    if let Some(folder) = std::env::var_os("PAIDA_EVIDENCE") {
        let name =
            std::env::var("RUNE_UNIX_BACKEND").unwrap_or_else(|_| std::env::consts::OS.into());
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            Path::new(&folder).join(format!("handoff-{name}-{case}.json")),
            &raw,
        )
        .unwrap();
    }
    serde_json::from_slice(&raw).unwrap()
}
#[test]
#[ignore = "requires a native display and local FFmpeg tools"]
fn poster_first_video_frame_and_running_video_agree() {
    let mut failures = vec![];
    for case in ["gray", "color", "bt709", "srgb", "full", "hd", "proxy"] {
        let result = readback(case);
        assert!(result["error"].is_null(), "{case}: {result}");
        let rows = result["inspection"]["samples"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        let rgb = |r: usize, i: usize, j: usize| rows[r]["rgb"][i][j].as_u64().unwrap() as i32;
        let mut peak = 0;
        let mut sum = 0;
        for i in 0..16 {
            for j in 0..3 {
                for r in 1..=2 {
                    let diff = (rgb(r, i, j) - rgb(0, i, j)).abs();
                    peak = peak.max(diff);
                    sum += diff;
                }
            }
        }
        let gray = [rgb(0, 3, 1), rgb(1, 3, 1), rgb(2, 3, 1)];
        let marker = [rgb(0, 16, 1), rgb(1, 16, 1), rgb(2, 16, 1)];
        let mean = f64::from(sum) / 96.;
        println!(
            "COLOR {case} gray={gray:?} marker={marker:?} max={peak} mean={mean:.2} {}",
            rows[2]["color"]
        );
        if peak > 3
            || mean > 1.25
            || marker[0] > 10
            || marker[2] < 240
            || rows[1]["pts"].is_null()
            || rows[2]["pts"].as_f64().unwrap_or_default() < 0.8
            || (case == "gray" && gray.iter().any(|&v| (v - 128).abs() > 1))
        {
            failures.push(case);
        }
    }
    assert!(failures.is_empty(), "poster / frame mismatch: {failures:?}");
}
