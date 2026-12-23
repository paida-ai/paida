//! Run with a real desktop display. The defocused gray/color regions must
//! stay fixed while a black patch turns white to prove the video is live.
#[path = "support/pixel_reference.rs"]
mod pixel_reference;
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
    let mut project = Studio::open_sample(root.to_path_buf()).unwrap();
    if case == "generated" {
        // Keep both real model takes, their preview files, audio and node UI.
        return;
    }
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
    if matches!(case, "bt709" | "srgb" | "full" | "legacy") {
        filter.push_str(",scale=512:288:in_color_matrix=bt601:out_color_matrix=bt709:out_range=");
        filter.push_str(if full { "pc" } else { "tv" });
    } else if case == "hd709" {
        filter.push_str(",scale=1280:720:in_color_matrix=bt601:out_color_matrix=bt709");
    } else if matches!(case, "hd" | "hd601") {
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
    if matches!(
        case,
        "bt709" | "srgb" | "full" | "legacy" | "hd601" | "hd709"
    ) {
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
            if case == "hd601" {
                "smpte170m"
            } else {
                "bt709"
            },
            "-color_range",
            if full { "pc" } else { "tv" },
        ]);
    }
    let status = command.arg(root.join(&rel)).status().unwrap();
    assert!(status.success());
    let clip = paida::media::inspect_video(root, rel, 1).unwrap();
    if case == "legacy" {
        fs::remove_file(root.join(&clip.file).with_extension("preview.mp4")).unwrap();
        // Simulate the previous build, which decoded the cover via the JPEG matrix.
        fs::remove_file(root.join(clip.poster())).unwrap();
        let input = root.join(&clip.file);
        let status = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(&input)
            .args([
                "-frames:v",
                "1",
                "-vf",
                "scale=768:432:in_color_matrix=bt601:out_color_matrix=bt601",
                "-q:v",
                "2",
                "-update",
                "1",
            ])
            .arg(input.with_extension("jpg"))
            .status()
            .unwrap();
        assert!(status.success());
    }
    let preview = root.join(&clip.file).with_extension("preview.mp4");
    assert_eq!(
        preview.is_file(),
        matches!(case, "proxy" | "full" | "bt709" | "srgb" | "hd601"),
        "unexpected test input for {case}"
    );
    let roll = &mut project.board.nodes.get_mut(&3).unwrap().roll;
    *roll = Default::default();
    roll.receive(clip);
    project.flush().unwrap();
}

// Check the card against an independent decode of the master, before any
// preview conversion. A perfectly matched but incorrectly tinted pair fails.
fn master_swatches(input: &Path, case: &str) -> Vec<[u8; 3]> {
    let matrix = match case {
        "bt709" | "srgb" | "full" | "hd" | "hd709" | "legacy" => "bt709",
        _ => "bt601",
    };
    let filter = format!(
        "scale=512:288:in_color_matrix={matrix}:flags=accurate_rnd+full_chroma_int,format=rgb24"
    );
    let raw = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(input)
        .args([
            "-map",
            "0:v:0",
            "-vf",
            &filter,
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .unwrap();
    assert!(
        raw.status.success(),
        "{}",
        String::from_utf8_lossy(&raw.stderr)
    );
    assert_eq!(raw.stdout.len(), 512 * 288 * 3);
    (0..16)
        .map(|i| {
            let offset = 3 * ((if i < 8 { 69 } else { 180 }) * 512 + 32 + (i % 8) * 64);
            raw.stdout[offset..offset + 3].try_into().unwrap()
        })
        .collect()
}

fn readback(case: &str) -> Value {
    let dir = std::env::temp_dir().join(format!("paida-color-{}", project::uid()));
    fs::create_dir(&dir).unwrap();
    let temp = Sandbox(dir);
    let report = temp.0.join("card.json");
    let root = report.with_extension("project");
    fixture(&root, case);
    let input = root.join(MEDIA).join("swatches.mp4");
    let originals = (case == "legacy").then(|| {
        (
            fs::read(&input).unwrap(),
            fs::read(input.with_extension("jpg")).unwrap(),
        )
    });
    let mut app = Command::new(
        std::env::var_os("PAIDA_TEST_EXE").unwrap_or_else(|| env!("CARGO_BIN_EXE_paida").into()),
    )
    .env(
        "PAIDA_COLOR_CHECK",
        if case == "hover" { "hover" } else { "1" },
    )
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
    let status = app.wait().unwrap();
    let bytes = fs::read(&report).unwrap_or_default();
    if !status.success() || bytes.is_empty() {
        // Record exit status and sample availability separately so a process
        // failure cannot be mistaken for a measured pixel mismatch.
        let details = serde_json::json!({
            "case":case, "exit":status.to_string(), "code":status.code(),
            "report_bytes":bytes.len(), "report":serde_json::from_slice::<Value>(&bytes).ok(),
        });
        if let Some(dir) = std::env::var_os("PAIDA_EVIDENCE") {
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                PathBuf::from(dir).join(format!("readback-exit-{case}.json")),
                serde_json::to_vec_pretty(&details).unwrap(),
            )
            .unwrap();
        }
        panic!(
            "{case}: readback process {status}, {} report bytes",
            bytes.len()
        );
    }
    let mut result: Value = serde_json::from_slice(&bytes).unwrap();
    if case != "generated" {
        result["master"] = serde_json::json!(master_swatches(&input, case));
    } else if result["error"].is_null() {
        let video = root.join("samples/window.preview.mp4");
        let measured = pixel_reference::measure(&video, &result["inspection"]);
        result["source_frames"] = serde_json::json!(measured);
    }
    if let Some(folder) = std::env::var_os("PAIDA_EVIDENCE") {
        let name =
            std::env::var("RUNE_UNIX_BACKEND").unwrap_or_else(|_| std::env::consts::OS.into());
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            Path::new(&folder).join(format!("handoff-{name}-{case}.json")),
            serde_json::to_vec(&result).unwrap(),
        )
        .unwrap();
    }
    if let Some((video, cover)) = originals {
        assert_eq!(fs::read(&input).unwrap(), video);
        assert_eq!(fs::read(input.with_extension("jpg")).unwrap(), cover);
        assert!(
            input.with_extension("poster.png").is_file(),
            "no upgraded poster"
        );
    }
    result
}
#[test]
#[ignore = "requires a native display and local FFmpeg tools"]
fn poster_first_video_frame_and_running_video_agree() {
    let mut failures = vec![];
    for case in [
        "gray",
        "hover",
        "color",
        "bt709",
        "srgb",
        "full",
        "hd",
        "hd601",
        "hd709",
        "proxy",
        "legacy",
        "generated",
    ] {
        let result = readback(case);
        assert!(result["error"].is_null(), "{case}: {}", result["error"]);
        assert_eq!(
            result["inspection"]["previewed"],
            case == "hover",
            "{case}: playback mode"
        );
        let rows = result["inspection"]["samples"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        let rgb = |r: usize, i: usize, j: usize| rows[r]["rgb"][i][j].as_u64().unwrap() as i32;
        let opening = result["inspection"]["opening"].as_array().unwrap();
        let generated = case == "generated";
        let mut peak = 0;
        let mut sum = 0;
        let mut count = 0;
        let mut motion = 0;
        let references = result["source_frames"].as_array();
        for (index, sample) in rows[1..].iter().chain(opening).enumerate() {
            // Every model sample is checked. The poster and the first real
            // picture must match frame 0. Check later motion against the
            // corresponding source pictures instead of a stationary poster.
            let moving = references.is_some_and(|frames| frames[index + 1]["frame"] != 0);
            if !moving {
                count += 1;
            }
            for i in 0..16 {
                for j in 0..3 {
                    let value = sample["rgb"][i][j].as_u64().unwrap() as i32;
                    let diff = (value - rgb(0, i, j)).abs();
                    if moving {
                        motion = motion.max(diff);
                    } else {
                        peak = peak.max(diff);
                        sum += diff;
                    }
                }
            }
        }
        let gray = [rgb(0, 3, 1), rgb(1, 3, 1), rgb(2, 3, 1)];
        let marker = [rgb(0, 16, 1), rgb(1, 16, 1), rgb(2, 16, 1)];
        let mean = f64::from(sum) / (48 * count) as f64;
        println!(
            "COLOR {case} gray={gray:?} marker={marker:?} max={peak} mean={mean:.2} samples={count} {}",
            rows[2]["color"]
        );
        if generated {
            let frames = references.unwrap();
            assert_eq!(frames.len(), 3 + opening.len());
            assert_eq!(frames[0]["frame"], 0);
            assert_eq!(frames[1]["frame"], 0);
            let bad_source = frames
                .iter()
                .any(|row| row["max"].as_u64().unwrap() > 12 || row["mean"].as_f64().unwrap() > 2.);
            if bad_source {
                println!("SOURCE {frames:?}");
            }
            if bad_source
                || peak > 12
                || mean > 2.
                || motion < 12
                || rows[1]["pts"].as_f64().is_none_or(|pts| pts > 0.0)
                || rows[2]["pts"].as_f64().is_none_or(|pts| pts < 0.8)
            {
                failures.push(case);
            }
            continue;
        }
        let mut source_peak = 0;
        let mut source_sum = 0;
        for i in 0..16 {
            for j in 0..3 {
                let original = result["master"][i][j].as_i64().unwrap() as i32;
                let diff = (rgb(0, i, j) - original).abs();
                source_peak = source_peak.max(diff);
                source_sum += diff;
            }
        }
        let source_mean = f64::from(source_sum) / 48.;
        println!("MASTER {case} max={source_peak} mean={source_mean:.2}");
        if source_peak > 3
            || source_mean > 1.25
            || peak > 3
            || mean > 1.25
            || marker[0] > 10
            || marker[2] < 240
            || !rows[0]["pts"].is_null()
            || rows[1]["pts"].is_null()
            || rows[2]["pts"].as_f64().unwrap_or_default() < 0.8
            || (case == "gray" && gray.iter().any(|&v| (v - 128).abs() > 1))
        {
            failures.push(case);
        }
    }
    assert!(failures.is_empty(), "poster / frame mismatch: {failures:?}");
}
