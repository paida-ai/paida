//! CPU composition of Rune decoder frames for the software-preview feature.
//! Windows packages also select this on verified software-only DXGI hosts.
use rune::native_surface::{ByteFrame, Clock, Format, Matrix, Orient, Transfer};
use rune::{Pixels, Player, Tx, Waker, live::Wake};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) fn requested() -> bool {
    cfg!(any(target_os = "windows", target_os = "linux"))
        && std::env::var("PAIDA_CPU_PREVIEW").is_ok_and(|v| v == "1")
}

pub(super) struct Raster {
    wake: Arc<Wake>,
    key: usize,
    frame: Option<u64>,
    pub pixels: Option<Pixels>,
    fallback: bool,
    pub rendered: usize,
}
impl Raster {
    pub fn create(waker: Waker) -> Option<Self> {
        requested().then(|| Self {
            wake: Wake::new(waker),
            key: 0,
            frame: None,
            pixels: None,
            fallback: false,
            rendered: 0,
        })
    }
    pub fn enabled(&self) -> bool {
        !self.fallback
    }
    pub fn update(&mut self, active: Option<&Player>, tx: &mut Tx) -> bool {
        let key = active.map_or(0, |p| p.surface().key());
        if self.key != key {
            self.key = key;
            self.frame = None;
            self.pixels = None;
            self.fallback = false;
        }
        let Some(p) = active else { return false };
        if self.fallback {
            return false;
        }
        let surface = p.surface();
        self.wake.take_visible();
        if let Some(info) = surface.pull_video(Clock::Display(Instant::now()), &self.wake, None)
            && info.active
        {
            let interval = info.due.map_or(Duration::from_millis(12), |due| {
                due.saturating_duration_since(Instant::now())
            });
            tx.wake_after(interval.clamp(Duration::from_millis(4), Duration::from_millis(25)));
        }
        let Some(f) = surface.latest() else {
            return false;
        };
        if self.frame == Some(f.id) {
            return false;
        }
        if f.orient == Orient::UP
            && let Some(bytes) = f.bytes()
            && let Some(data) = rgba(bytes)
        {
            self.frame = Some(f.id);
            self.pixels = Some(Pixels::from_rgba(bytes.width, bytes.height, data));
            self.rendered += 1;
        } else {
            // HDR, rotated video, decoded GPU planes or a different upload
            // layout still belong to Rune's normal surface compositor.
            self.pixels = None;
            self.fallback = true;
        }
        true
    }
}

/// Convert only tightly packed SDR byte frames. Never guess a plane stride.
fn rgba(f: &ByteFrame) -> Option<Vec<u8>> {
    let (w, h) = (f.width as usize, f.height as usize);
    if w == 0
        || h == 0
        || w > 4096
        || h > 4096
        || !matches!(f.color.transfer, Transfer::Srgb | Transfer::Bt709)
    {
        return None;
    }
    let [primary, uv] = &f.planes;
    let len = w * h;
    if matches!(f.format, Format::Bgra | Format::Bgrx | Format::Rgbx) {
        if primary.len() != len * 4 || !uv.is_empty() {
            return None;
        }
        let mut out = primary.clone();
        for pixel in out.as_chunks_mut::<4>().0 {
            if f.format != Format::Rgbx {
                pixel.swap(0, 2);
            }
            if f.format != Format::Bgra {
                pixel[3] = 255;
            }
        }
        return Some(out);
    }
    if primary.len() != len || uv.len() != len / 2 || !(w | h).is_multiple_of(2) {
        return None;
    }
    // 8-bit fixed-point BT.601 and BT.709 coefficients for video/full range.
    let (bias, scale, rv, gu, gv, bu) = match (f.format, f.color.matrix) {
        (Format::Nv12Video, Matrix::Bt601) => (16, 298, 409, -100, -208, 516),
        (Format::Nv12Video, Matrix::Bt709) => (16, 298, 459, -55, -136, 541),
        (Format::Nv12Full, Matrix::Bt601) => (0, 256, 359, -88, -183, 454),
        (Format::Nv12Full, Matrix::Bt709) => (0, 256, 403, -48, -120, 475),
        _ => return None,
    };
    let channel = |n: i32| ((n + 128) >> 8).clamp(0, 255) as u8;
    let mut out = vec![255; len * 4];
    for (y, row) in out.chunks_exact_mut(4 * w).enumerate() {
        let luma = &primary[y * w..(y + 1) * w];
        let chroma = &uv[y / 2 * w..(y / 2 + 1) * w];
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let lum = (i32::from(luma[x]) - bias) * scale;
            let u = i32::from(chroma[x & !1]) - 128;
            let v = i32::from(chroma[x | 1]) - 128;
            pixel[0] = channel(lum + rv * v);
            pixel[1] = channel(lum + gu * u + gv * v);
            pixel[2] = channel(lum + bu * u);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::native_surface::ColorInfo;
    fn sample() -> ByteFrame {
        ByteFrame::new(
            2,
            2,
            Format::Nv12Video,
            ColorInfo {
                matrix: Matrix::Bt601,
                ..Default::default()
            },
            [vec![16, 235, 81, 145], vec![128, 128]],
        )
    }
    #[test]
    fn video_range_level_and_chroma_are_preserved() {
        let mut f = sample();
        let grey = rgba(&f).expect("limited range NV12");
        assert_eq!(&grey[..8], &[0, 0, 0, 255, 255, 255, 255, 255]);
        f.planes[1] = vec![90, 240];
        let [r, g, b, a] = rgba(&f).unwrap()[8..12] else {
            panic!()
        };
        assert!(r >= 250 && g <= 3 && b <= 3 && a == 255);
        f.format = Format::Bgra;
        f.planes = [[45, 59, 205, 255].repeat(4), vec![]];
        assert_eq!(&rgba(&f).unwrap()[..4], &[205, 59, 45, 255]);
    }
    #[test]
    fn reject_incomplete_or_hdr_payloads_instead_of_drawing_wrong_pixels() {
        let mut f = sample();
        f.color.transfer = Transfer::Pq;
        assert!(rgba(&f).is_none());
        f.color.transfer = Transfer::Srgb;
        f.planes[1].pop();
        assert!(rgba(&f).is_none());
    }
}
