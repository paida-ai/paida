//! Compare actual motion with the pictures available between the request
//! and the readback. The poster and first picture always use frame zero.
use serde_json::{Value, json};
use std::{path::Path, process::Command};

// Compare the opening two seconds of 24fps SD limited-range 4:2:0 previews.
// The 512×288 sample and 768×448 ComfyUI masters use their native dimensions.
// Decode its original planes so the host's swscale version or SIMD path
// cannot choose a different chroma interpolation at a high-contrast edge.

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

fn pixel<const W: usize, const H: usize>(frame: &[u8], u: f64, v: f64, rgb_first: bool) -> [u8; 3] {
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

fn reference<const W: usize, const H: usize>(
    path: &Path,
    w: usize,
    h: usize,
    rgb_first: bool,
) -> Vec<Vec<[u8; 3]>> {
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
    let frame_bytes = W * H * 3 / 2;
    assert_eq!(clip.stdout.len(), 48 * frame_bytes);
    clip.stdout
        .chunks_exact(frame_bytes)
        .map(|frame| {
            let mut colors = Vec::with_capacity(16);
            for y in [78, 202] {
                for x in (36..576).step_by(72) {
                    let u = ((x * w / 576) as f64 + 0.5) / w as f64;
                    let v = ((y * h / 324) as f64 + 0.5) / h as f64;
                    colors.push(pixel::<W, H>(frame, u, v, rgb_first));
                }
            }
            colors
        })
        .collect()
}

/// The desktop readback and the decoder run independently. The *first*
/// post-preroll request can be issued at the exact end timestamp of the
/// pending zero-frame readback. A slow compositor can still return the
/// zero-frame picture on that boundary. Check that single, contiguous
/// duplicate against frame zero, never against a later moving picture.
///
/// This is deliberately exact. All 17 RGB triplets (including the motion
/// marker), dimensions and color description must agree, and a distinct
/// later picture must already have been observed. No extra frame tolerance,
/// no nearest-frame search outside the normal window, no skipped samples.
fn held_boundary(samples: &[Value], opening: &[Value]) -> Option<usize> {
    let first = samples.get(1)?;
    let later = samples.get(2)?;
    let edge = first["readback_pts"].as_f64()?;
    if first["pts"].as_f64() != Some(0.)
        || first["preroll"] != true
        || edge <= 0.
        || edge >= 0.8
        || first["rgb"].as_array()?.len() != 17
        || first["color"].is_null()
        || later["pts"].as_f64()? < 0.8
        || later["rgb"] == first["rgb"]
    {
        return None;
    }
    let (idx, picture) = opening
        .iter()
        .enumerate()
        .find(|(_, v)| v["pts"].as_f64().is_some_and(|pts| pts > 0.))?;
    let readback = picture["readback_pts"].as_f64()?;
    if picture["preroll"] != false
        || picture["pts"].as_f64() != Some(edge)
        || readback < edge
        || readback >= 0.8
        || picture["size"] != first["size"]
        || picture["color"] != first["color"]
        || picture["rgb"] != first["rgb"]
    {
        return None;
    }
    // Once the decoder has moved on, never excuse a frozen or repeated
    // picture by calling it part of the preroll.
    if opening[idx + 1..]
        .iter()
        .any(|v| v["pts"].as_f64().is_some_and(|at| at > edge) && v["rgb"] == first["rgb"])
    {
        return None;
    }
    Some(samples.len() + idx)
}

pub fn measure<const W: usize, const H: usize>(path: &Path, inspection: &Value) -> Vec<Value> {
    let samples = inspection["samples"].as_array().unwrap();
    let opening = inspection["opening"].as_array().unwrap();
    let held = held_boundary(samples, opening);
    let size = &samples[0]["size"];
    let movie = reference::<W, H>(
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
            let retained=held==Some(index);
            let still = index < 2 || sample["preroll"] == true || sample["pts"].is_null()||retained;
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
            json!({"from":from,"to":to,"frame":n,"max":peak,"mean":f64::from(sum)/48., "held_at_handoff":retained,"request_pts":sample["pts"],"readback_pts":sample["readback_pts"]})
        })
        .collect()
}

#[test]
fn startup_boundary_accepts_only_one_exact_initial_picture() {
    let zero = json!({"preroll":true,"color":"video","pts":0.0,"readback_pts":2./24.,"rgb":vec![[8,16,32];17],"size":[576,336]});
    let mut later = zero.clone();
    later["pts"] = json!(1.0);
    later["preroll"] = json!(false);
    later["rgb"][0] = json!([200, 180, 160]);
    let mut sample = zero.clone();
    sample["pts"] = zero["readback_pts"].clone();
    sample["readback_pts"] = json!(0.25);
    sample["preroll"] = json!(false);
    let samples = vec![zero.clone(), zero.clone(), later.clone()];
    let check = |v: Value| held_boundary(&samples, &[v]);
    assert_eq!(check(sample.clone()), Some(3));
    for at in 0..17 {
        let mut off = sample.clone();
        off["rgb"][at][2] = json!(31);
        assert_eq!(check(off), None, "changed pixel {at}");
    }
    for (key, value) in [
        ("pts", json!(3. / 24.)),
        ("color", json!("different")),
        ("size", json!([512, 288])),
        ("readback_pts", json!(1.0)),
    ] {
        let mut changed = sample.clone();
        changed[key] = value;
        assert_eq!(check(changed), None);
    }
    let mut stalled = sample.clone();
    stalled["pts"] = json!(0.25);
    assert_eq!(held_boundary(&samples, &[sample.clone(), stalled]), None);
    assert_eq!(held_boundary(&samples, &[later, sample.clone()]), None);
    assert_eq!(
        held_boundary(&[zero.clone(), zero.clone(), zero], &[sample]),
        None
    );
}
