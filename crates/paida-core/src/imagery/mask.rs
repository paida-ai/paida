//! Normalized source coordinates, independent of window size, zoom and DPI.
use crate::{canvas::Point, session::Result};
use image::{GrayImage, Luma, RgbaImage};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize, JsonSchema, Debug)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    /// Ordered (x,y) pairs in [0,1] relative to the original image.
    pub points: Vec<Point>,
    /// Diameter as a fraction of the shorter edge, in (0,1].
    pub diameter: f32,
    #[serde(default)]
    pub erase: bool,
}

pub fn validate(strokes: &[Stroke]) -> Result<()> {
    if strokes.len() > 1024 || strokes.iter().map(|s| s.points.len()).sum::<usize>() > 50000 {
        return Err("笔划过多，请分次处理".into());
    }
    for s in strokes {
        if s.points.is_empty()
            || !(0.0 < s.diameter && s.diameter <= 1.)
            || s.points.iter().flatten().any(|v| !(0.0..=1.).contains(v))
        {
            return Err("蒙版坐标或笔刷直径无效".into());
        }
    }
    Ok(())
}

/// Scan-convert a capsule, including both end caps, to avoid holes when a
/// tablet sends sparse motion events. Work is proportional to the covered area.
pub fn line(mask: &mut GrayImage, a: Point, b: Point, diameter: f32, erase: bool) {
    let (w, h) = mask.dimensions();
    let (ax, ay) = (a[0] * w as f32 - 0.5, a[1] * h as f32 - 0.5);
    let (bx, by) = (b[0] * w as f32 - 0.5, b[1] * h as f32 - 0.5);
    let r = (diameter * 0.5 * w.min(h) as f32).max(0.75);
    let (dx, dy) = (bx - ax, by - ay);
    let value = if erase { 0 } else { 255 };
    let lo = (ay.min(by) - r).ceil().max(0.) as u32;
    let hi = (ay.max(by) + r).floor().min(h as f32 - 1.) as u32;
    let len = dx.hypot(dy);
    for y in lo..=hi {
        let yy = y as f32;
        let mut left = w as f32;
        let mut right = -1f32;
        for (x0, y0) in [(ax, ay), (bx, by)] {
            let d = r * r - (yy - y0) * (yy - y0);
            if d >= 0. {
                let d = d.sqrt();
                left = left.min(x0 - d);
                right = right.max(x0 + d);
            }
        }
        if len > 1e-5 {
            let (mut first, mut last) = (0f32, w as f32 - 1.);
            // Intersect the horizontal scanline with a rotated rectangle.
            let mut clip = |k: f32, offset: f32, lower: f32, upper: f32| {
                if k.abs() < 1e-6 {
                    if offset < lower || offset > upper {
                        first = 1.;
                        last = 0.;
                    }
                } else {
                    let p = (lower - offset) / k + ax;
                    let q = (upper - offset) / k + ax;
                    first = first.max(p.min(q));
                    last = last.min(p.max(q));
                }
            };
            clip(dx, (yy - ay) * dy, 0., len * len);
            clip(-dy, (yy - ay) * dx, -r * len, r * len);
            if first <= last {
                left = left.min(first);
                right = right.max(last);
            }
        }
        let l = left.ceil().max(0.);
        let u = right.floor().min(w as f32 - 1.);
        if l <= u {
            let start = (y * w) as usize;
            mask.as_mut()[start + l as usize..=start + u as usize].fill(value);
        }
    }
}
pub fn paint(mask: &mut GrayImage, s: &Stroke) {
    let mut a = s.points[0];
    for &b in &s.points {
        line(mask, a, b, s.diameter, s.erase);
        a = b;
    }
}

pub fn render(w: u32, h: u32, strokes: &[Stroke], mut initial: GrayImage) -> Result<GrayImage> {
    validate(strokes)?;
    if initial.dimensions() != (w, h) {
        return Err("蒙版尺寸必须与原图一致".into());
    }
    let mut budget = 800_000_000f64;
    for stroke in strokes {
        let r = f64::from(stroke.diameter) * f64::from(w.min(h));
        let mut a = stroke.points[0];
        for &b in &stroke.points {
            let len = ((b[0] - a[0]) * w as f32).hypot((b[1] - a[1]) * h as f32);
            budget -= (r + 1.) * (r + 1. + f64::from(len));
            if budget < 0. {
                return Err("蒙版过于复杂，请减少笔划或缩小笔刷".into());
            }
            line(&mut initial, a, b, stroke.diameter, stroke.erase);
            a = b;
        }
    }
    if initial.as_raw().iter().all(|v| *v == 0) {
        return Err("请先涂抹要修改的区域".into());
    }
    Ok(initial)
}

pub fn bounds(mask: &GrayImage) -> Result<[u32; 4]> {
    let (w, h) = mask.dimensions();
    let (mut x0, mut x1, mut y0, mut y1) = (w, 0, h, 0);
    for (x, y, p) in mask.enumerate_pixels() {
        if p[0] > 0 {
            x0 = x0.min(x);
            x1 = x1.max(x + 1);
            y0 = y0.min(y);
            y1 = y1.max(y + 1);
        }
    }
    if x1 == 0 {
        return Err("请先涂抹要修改的区域".into());
    }
    Ok([x0, y0, x1 - x0, y1 - y0])
}

pub fn tint(rgb: [u8; 3], color: [u8; 3], amount: f32) -> [u8; 3] {
    let luma = |[r, g, b]: [u8; 3]| (r as f32 * 0.299 + g as f32 * 0.587 + b as f32 * 0.114) / 255.;
    let bright = luma(rgb);
    let base = luma(color).clamp(0.05, 0.95);
    std::array::from_fn(|i| {
        let c = color[i] as f32;
        let goal = if bright <= base {
            c * bright / base
        } else {
            c + (255. - c) * (bright - base) / (1. - base)
        };
        (rgb[i] as f32 * (1. - amount) + goal * amount)
            .round()
            .clamp(0., 255.) as u8
    })
}

/// Always composite in the original dimensions. Even models that edit the
/// whole frame cannot change hidden pixels, original alpha, or the master.
pub fn composite(
    image: &mut RgbaImage,
    mask: &GrayImage,
    patch: &RgbaImage,
    x: u32,
    y: u32,
    amount: f32,
) {
    for (dx, dy, p) in patch.enumerate_pixels() {
        let old = image.get_pixel_mut(x + dx, y + dy);
        let Luma([m]) = *mask.get_pixel(x + dx, y + dy);
        if m == 0 {
            continue;
        }
        let a = amount * m as f32 / 255.;
        for i in 0..3 {
            old[i] = (old[i] as f32 * (1. - a) + p[i] as f32 * a).round() as u8;
        }
    }
}

/// Soften only inside the painted boundary. A blur by itself would leak into
/// unselected pixels. Narrow strokes retain a visible effect at their centre.
pub fn feather(mask: &GrayImage) -> GrayImage {
    let sigma = (mask.width().min(mask.height()) as f32 * 0.012).clamp(1., 16.);
    let mut blend = image::imageops::fast_blur(mask, sigma);
    let high = blend.as_raw().iter().copied().max().unwrap_or(0).max(1) as f32;
    for (m, alpha) in mask.pixels().zip(blend.pixels_mut()) {
        let t = ((alpha[0] as f32 / high - 0.44) / 0.53).clamp(0., 1.);
        alpha[0] = (m[0] as f32 * t * t * (3. - 2. * t)).round() as u8;
    }
    blend
}
