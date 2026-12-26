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
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
struct Sandbox(PathBuf);
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn reel(case: &str) -> bool {
    matches!(case, "tram-a" | "tram-b")
}

fn fixture(root: &Path, case: &str) {
    let mut project = Studio::open_sample(root.to_path_buf()).unwrap();
    if reel(case) || case == "audition" {
        // Use the production importer and preview path for the two original
        // H3 exports. Only the provider metadata atom has been removed.
        let mut node = project.board.get(3).unwrap().clone();
        node.size = [576., 336.];
        node.roll = Default::default();
        let both = ["tram-a", "tram-b"];
        let files: &[&str] = if case == "audition" {
            &both
        } else {
            std::slice::from_ref(&case)
        };
        for (slot, name) in files.iter().enumerate() {
            let src = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/studio11")
                .join(format!("{name}.mp4"));
            let file = Path::new(MEDIA).join(format!("{name}.mp4"));
            fs::copy(src, root.join(&file)).unwrap();
            let clip = paida::media::inspect_video(root, file, slot as u64 + 1).unwrap();
            assert_eq!([clip.width, clip.height], [768, 448]);
            assert!((clip.duration - 124. / 24.).abs() < 0.001);
            node.roll.receive(clip);
        }
        project.board.put(node);
        if std::env::var_os("PAIDA_COLOR_FRACTIONAL").is_some() {
            let zoom = if case == "tram-b" {
                569.1289 / 576.
            } else {
                530.4 / 576.
            };
            project.board.view.zoom_at([1132., 650.], zoom);
        }
        project.flush().unwrap();
        return;
    }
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

const ALL_CASES: [&str; 14] = [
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
    "tram-a",
    "tram-b",
];

fn code_hex(code: Option<i32>) -> Option<String> {
    code.map(|c| format!("0x{:08X}", c as u32))
}

fn stderr_tail(text: &str, max_lines: usize) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].iter().map(|s| (*s).to_owned()).collect()
}

fn selected_cases(raw: Option<&str>) -> Vec<&'static str> {
    let Some(spec) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return ALL_CASES.to_vec();
    };
    let cases: Vec<&'static str> = spec
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|name| {
            ALL_CASES
                .iter()
                .copied()
                .find(|&known| known == name)
                .unwrap_or_else(|| panic!("unknown PAIDA_COLOR_CASES entry: {name}"))
        })
        .collect();
    assert!(!cases.is_empty(), "PAIDA_COLOR_CASES selected no cases");
    cases
}

fn readback(case: &str) -> Value {
    let dir = std::env::temp_dir().join(format!("paida-color-{}", project::uid()));
    fs::create_dir(&dir).unwrap();
    let temp = Sandbox(dir);
    let report = temp.0.join("card.json");
    let stderr_path = temp.0.join("stderr.log");
    let root = report.with_extension("project");
    fixture(&root, case);
    let input = root.join(MEDIA).join("swatches.mp4");
    let originals = (case == "legacy").then(|| {
        (
            fs::read(&input).unwrap(),
            fs::read(input.with_extension("jpg")).unwrap(),
        )
    });
    let stderr_file = File::create(&stderr_path).unwrap();
    let marks = std::env::var_os("RUNE_MARKS").unwrap_or_else(|| "1".into());
    let mut app = Command::new(
        std::env::var_os("PAIDA_TEST_EXE").unwrap_or_else(|| env!("CARGO_BIN_EXE_paida").into()),
    )
    .env(
        "PAIDA_COLOR_CHECK",
        if matches!(case, "hover" | "audition") {
            case
        } else {
            "1"
        },
    )
    .env("PAIDA_SMOKE_REPORT", &report)
    .env("RUNE_MARKS", marks)
    .stderr(Stdio::from(stderr_file))
    .spawn()
    .unwrap();
    let started = Instant::now();
    let mut timed_out = false;
    while app.try_wait().unwrap().is_none() {
        if started.elapsed() > Duration::from_secs(95) {
            timed_out = true;
            let _ = app.kill();
            break;
        }
        sleep(Duration::from_millis(80));
    }
    let status = app.wait().unwrap();
    let stderr_bytes = fs::read(&stderr_path).unwrap_or_default();
    let stderr_text = String::from_utf8_lossy(&stderr_bytes);
    if !stderr_text.is_empty() {
        eprint!("{stderr_text}");
    }
    let bytes = fs::read(&report).unwrap_or_default();
    if timed_out || !status.success() || bytes.is_empty() {
        // Record exit status, unsigned hex NTSTATUS/exit code, stderr tail,
        // and sample availability separately so a process failure cannot be
        // mistaken for a measured pixel mismatch.
        let code = status.code();
        let hex = code_hex(code);
        let details = serde_json::json!({
            "case": case,
            "timed_out": timed_out,
            "exit": status.to_string(),
            "code": code,
            "code_hex": hex,
            "report_bytes": bytes.len(),
            "report": serde_json::from_slice::<Value>(&bytes).ok(),
            "stderr_tail": stderr_tail(&stderr_text, 64),
        });
        if let Some(dir) = std::env::var_os("PAIDA_EVIDENCE") {
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                PathBuf::from(dir).join(format!("readback-exit-{case}.json")),
                serde_json::to_vec_pretty(&details).unwrap(),
            )
            .unwrap();
        }
        if timed_out {
            panic!("{case}: readback timed out");
        }
        panic!(
            "{case}: readback process {status} (code_hex={hex:?}), {} report bytes",
            bytes.len()
        );
    }
    let mut result: Value = serde_json::from_slice(&bytes).unwrap();
    if let Some(path) = std::env::var_os("PAIDA_EVIDENCE") {
        let raw = PathBuf::from(path).join("readbacks");
        fs::create_dir_all(&raw).unwrap();
        let backend =
            std::env::var("RUNE_UNIX_BACKEND").unwrap_or_else(|_| std::env::consts::OS.into());
        fs::write(raw.join(format!("{backend}-{case}.json")), &bytes).unwrap();
    }
    if case == "audition" {
        if result["error"].is_null() {
            let measured = pixel_reference::audition(&root.join(MEDIA), &result["inspection"]);
            result["source_frames"] = measured;
        }
    } else if case != "generated" && !reel(case) {
        result["master"] = serde_json::json!(master_swatches(&input, case));
    } else if result["error"].is_null() {
        let measured = if reel(case) {
            let video = root.join(MEDIA).join(format!("{case}.preview.mp4"));
            pixel_reference::measure::<768, 448>(&video, &result["inspection"])
        } else {
            let video = root.join("samples/window.preview.mp4");
            pixel_reference::measure::<512, 288>(&video, &result["inspection"])
        };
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

// A failed child or an incomplete readback must fail the suite without
// suppressing later, independent fixtures. The child diagnostics and panic
// hook still run. Never use a partial set of pixels for the color comparison.
fn complete_sample(
    name: &'static str,
    failures: &mut Vec<&'static str>,
    capture: impl FnOnce() -> Value + std::panic::UnwindSafe,
) -> Option<Value> {
    match std::panic::catch_unwind(capture) {
        Ok(value) if value.get("error").is_some_and(Value::is_null) => return Some(value),
        Ok(value) => eprintln!("{name}: incomplete readback: {}", value["error"]),
        Err(_) => eprintln!("{name}: readback failed, retaining diagnostics"),
    }
    failures.push(name);
    None
}

#[test]
fn incomplete_readbacks_remain_failures_while_later_samples_run() {
    let mut failures = Vec::new();
    let mut tested = Vec::new();
    for case in ["timeout", "exit", "empty", "next"] {
        let sample = complete_sample(case, &mut failures, || match case {
            "timeout" => serde_json::json!({"error": "timed out", "inspection": {"samples": []}}),
            "exit" => panic!("simulated failed child"),
            "empty" => serde_json::json!({}),
            _ => serde_json::json!({"error": null}),
        });
        if sample.is_some() {
            tested.push(case);
        }
    }
    assert_eq!(failures, ["timeout", "exit", "empty"]);
    assert_eq!(tested, ["next"]);
}

#[test]
#[ignore = "requires a native display and local FFmpeg tools"]
fn poster_first_video_frame_and_running_video_agree() {
    let filter = std::env::var("PAIDA_COLOR_CASES").ok();
    let mut failures = vec![];
    for case in selected_cases(filter.as_deref()) {
        let Some(result) = complete_sample(case, &mut failures, || readback(case)) else {
            continue;
        };
        assert_eq!(
            result["inspection"]["previewed"],
            case == "hover",
            "{case}: playback mode"
        );
        if std::env::var_os("PAIDA_TEST_REQUIRE_CPU").is_some() {
            assert!(
                result["inspection"]["cpu_pictures"].as_u64().unwrap_or(0) >= 1,
                "{case}: no decoded software pictures reached the canvas"
            );
        }
        let rows = result["inspection"]["samples"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        let rgb = |r: usize, i: usize, j: usize| rows[r]["rgb"][i][j].as_u64().unwrap() as i32;
        let opening = result["inspection"]["opening"].as_array().unwrap();
        let generated = case == "generated" || reel(case);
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
                || rows[1]["pts"].as_f64() != Some(0.0)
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
    // One continuous client process goes A → B → A without adopting B.
    // A seek and two opposite frame steps must show the intended pixels.
    if filter.as_deref().is_none_or(|s| s.trim().is_empty()) {
        let result = readback("audition");
        assert!(result["error"].is_null(), "audition: {}", result["error"]);
        assert_eq!(result["inspection"]["main_take"], 1);
        let rows = result["source_frames"].as_array().unwrap();
        assert_eq!(rows.len(), 9);
        for (i, row) in rows.iter().enumerate() {
            assert_eq!(row["take"], [1, 2, 1][i / 3]);
            assert_eq!(row["frame"], [24, 25, 24][i % 3]);
            assert!(row["max"].as_u64().unwrap() <= 12, "{row}");
            let mean = row["mean"].as_f64().unwrap();
            assert!(
                mean <= 2. && mean < row["other_mean"].as_f64().unwrap(),
                "{row}"
            );
            if std::env::var_os("PAIDA_TEST_REQUIRE_CPU").is_some() {
                assert!(row["cpu_pictures"].as_u64().unwrap_or(0) > 0, "{row}");
            }
        }
        println!("AUDITION verified 9 source pictures across A → B → A");
    }
    assert!(failures.is_empty(), "failed playback checks: {failures:?}");
}

#[test]
fn readback_diagnostics_format_hex_and_tail_lines() {
    assert_eq!(code_hex(Some(-1073741819)), Some("0xC0000005".into()));
    assert_eq!(code_hex(Some(-1073740791)), Some("0xC0000409".into()));
    assert_eq!(code_hex(Some(1)), Some("0x00000001".into()));
    assert_eq!(code_hex(None), None);
    assert_eq!(stderr_tail("a\nb\nc\nd\n", 2), vec!["c", "d"]);
    assert_eq!(selected_cases(None).len(), 14);
    assert_eq!(selected_cases(Some("proxy")), vec!["proxy"]);
    assert_eq!(selected_cases(Some("gray, proxy")), vec!["gray", "proxy"]);
}
