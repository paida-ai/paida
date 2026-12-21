//! Native GUI exercise. It gets a fresh, empty report path and a real display.
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

#[test]
#[ignore = "uses a real window; run under a display server"]
fn presented_video_keeps_advancing_in_a_native_window() {
    let path = std::env::temp_dir().join(format!("paida-{}-smoke.json", std::process::id()));
    assert!(!path.exists());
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
            "{}-{}.json",
            std::env::consts::OS,
            std::env::var("RUNE_UNIX_BACKEND").unwrap_or_default()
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
}
