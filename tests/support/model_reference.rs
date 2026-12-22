//! Compare actual motion with the pictures available between the request
//! and the readback. The poster and first picture always use frame zero.
use serde_json::{Value, json};
use std::{path::Path, process::Command};

// The fixed two-second window.preview.mp4 fixture is untagged SD 4:2:0.
// Decode its original planes so the host's swscale version or SIMD path
// cannot choose a different chroma interpolation at a high-contrast edge.
const W: usize = 512;
const H: usize = 288;
const FRAME_BYTES: usize = W * H * 3 / 2;

fn interpolate(w: usize, h: usize, u: f64, v: f64, at: impl Fn(usize, usize) -> u8) -> f64 {
    let x = u * w as f64 - 0.5;
    let y = v * h as f64 - 0.5;
    let (i, j) = (x.floor() as usize, y.floor() as usize);
    let s = x.fract();
    let t = y.fract();
    let line = |row| f64::from(at(i, row)) * (1. - s) + f64::from(at(i + 1, row)) * s;
    line(j) * (1. - t) + line(j + 1) * t
}

fn bt601(y: f64, cb: f64, cr: f64) -> [u8; 3] {
    let y = (y - 16.) * 255. / 219.;
    let u = (cb - 128.) * 255. / 224.;
    let v = (cr - 128.) * 255. / 224.;
    [
        y + 1.402 * v,
        y - 0.344136 * u - 0.714136 * v,
        y + 1.772 * u,
    ]
    .map(|value| value.round().clamp(0., 255.) as u8)
}

fn pixel(frame: &[u8], u: f64, v: f64, rgb_first: bool) -> [u8; 3] {
    let (y, uv) = frame.split_at(W * H);
    let (cb, cr) = uv.split_at(W * H / 4);
    if rgb_first {
        // The optional CPU painter receives an RGB image before resizing.
        return std::array::from_fn(|channel| {
            interpolate(W, H, u, v, |x, row| {
                let chroma = row / 2 * (W / 2) + x / 2;
                bt601(
                    f64::from(y[row * W + x]),
                    f64::from(cb[chroma]),
                    f64::from(cr[chroma]),
                )[channel]
            })
            .round() as u8
        });
    }
    // The normal video surface filters each plane at its own resolution.
    let sample = |data: &[u8], w, h| interpolate(w, h, u, v, |x, row| data[row * w + x]);
    bt601(
        sample(y, W, H),
        sample(cb, W / 2, H / 2),
        sample(cr, W / 2, H / 2),
    )
}

fn reference(path: &Path, w: usize, h: usize, rgb_first: bool) -> Vec<Vec<[u8; 3]>> {
    assert!(w >= 160 && h >= 90);
    let clip = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-pix_fmt",
            "yuv420p",
            "-frames:v",
            "48",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .unwrap();
    assert!(
        clip.status.success(),
        "{}",
        String::from_utf8_lossy(&clip.stderr)
    );
    assert_eq!(clip.stdout.len(), 48 * FRAME_BYTES);
    clip.stdout
        .as_chunks::<FRAME_BYTES>()
        .0
        .iter()
        .map(|frame| {
            let mut colors = Vec::with_capacity(16);
            for y in [78, 202] {
                for x in (36..576).step_by(72) {
                    let u = ((x * w / 576) as f64 + 0.5) / w as f64;
                    let v = ((y * h / 324) as f64 + 0.5) / h as f64;
                    colors.push(pixel(frame, u, v, rgb_first));
                }
            }
            colors
        })
        .collect()
}

pub fn measure(path: &Path, inspection: &Value) -> Vec<Value> {
    let samples = inspection["samples"].as_array().unwrap();
    let opening = inspection["opening"].as_array().unwrap();
    let size = &samples[0]["size"];
    let movie = reference(
        path,
        size[0].as_u64().unwrap() as usize,
        size[1].as_u64().unwrap() as usize,
        inspection["cpu_pictures"].as_u64().is_some_and(|n| n > 0),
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
