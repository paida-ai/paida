//! Compare an actual camera move with the decoded frames available between
//! the request and readback. A slow GPU can paint a later picture by the
//! time the pixels arrive. Never substitute a later picture for frame zero.
use serde_json::{Value, json};
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
};

fn reference(path: &Path, w: usize, h: usize) -> Vec<Vec<[u8; 3]>> {
    assert!(w > 0 && h > 0 && w * h <= 4096 * 4096);
    let filter = format!(
        "scale={w}:{h}:in_color_matrix=bt601:flags=bilinear+accurate_rnd+full_chroma_int,format=rgb24"
    );
    let mut child = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-vf",
            &filter,
            "-frames:v",
            "48",
            "-f",
            "rawvideo",
            "-",
        ])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stream = child.stdout.take().unwrap();
    let mut frame = vec![0; w * h * 3];
    let mut movie = vec![];
    for _ in 0..48 {
        stream.read_exact(&mut frame).unwrap();
        let mut colors = vec![];
        for y in [78, 202] {
            for x in (36..576).step_by(72) {
                let i = 3 * ((h * y / 324) * w + w * x / 576);
                colors.push(frame[i..i + 3].try_into().unwrap());
            }
        }
        movie.push(colors);
    }
    assert!(child.wait().unwrap().success());
    movie
}

pub fn measure(path: &Path, inspection: &Value) -> Vec<Value> {
    let samples = inspection["samples"].as_array().unwrap();
    let opening = inspection["opening"].as_array().unwrap();
    let size = &samples[0]["size"];
    let movie = reference(
        path,
        size[0].as_u64().unwrap() as usize,
        size[1].as_u64().unwrap() as usize,
    );
    samples
        .iter()
        .chain(opening)
        .enumerate()
        .map(|(index, sample)| {
            let start = sample["pts"].as_f64().unwrap_or(0.);
            let end = sample["readback_pts"].as_f64().unwrap_or(start).max(start);
            let still = index < 2 || sample["preroll"] == true || sample["pts"].is_null();
            let (from, to) = if still {
                (0, 0)
            } else {
                (
                    ((24. * start).round() as usize).min(47),
                    ((24. * end).ceil() as usize).min(47),
                )
            };
            let (sum, peak, n) = (from..=to)
                .map(|n| {
                    let mut sum = 0;
                    let mut peak = 0;
                    for (i, rgb) in movie[n].iter().enumerate() {
                        for (j, &value) in rgb.iter().enumerate() {
                            let diff = i32::from(value)
                                .abs_diff(sample["rgb"][i][j].as_i64().unwrap() as i32);
                            peak = peak.max(diff);
                            sum += diff;
                        }
                    }
                    (sum, peak, n)
                })
                .min()
                .unwrap();
            json!({"from":from,"to":to,"frame":n,"max":peak,"mean":f64::from(sum)/48.})
        })
        .collect()
}
