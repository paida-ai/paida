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
    pub slot: FrameSlot,
    pub rendered: usize,
}

/// A native surface key is an allocation address. It can be reused after
/// closing a player, including when two projects use the same node numbers.
#[derive(Default)]
pub(super) struct FrameSlot {
    key: usize,
    frame: Option<u64>,
    pub pixels: Option<Pixels>,
    fallback: bool,
}

impl FrameSlot {
    pub fn replace(&mut self, key: usize) {
        *self = Self {
            key,
            ..Self::default()
        };
    }

    // A seek may reopen the decoder on Windows. Keep the last picture of
    // this take until the exact seek completes instead of flashing its poster.
    pub fn seek(&mut self, key: usize) {
        let last = self.pixels.take();
        self.replace(key);
        self.pixels = last;
    }

    pub fn belongs_to(&self, key: usize) -> bool {
        self.key == key
    }

    pub fn enabled(&self) -> bool {
        !self.fallback
    }
}

// The CPU bridge, like Rune's own compositor, must follow the driver's
// timeline. Sending Display during a scripted run starts a real-time
// decoder even when the process has never entered a native event loop.
fn surface_clock(seconds: f64) -> Clock {
    if rune::media::video::playback_enabled() {
        Clock::Display(Instant::now())
    } else {
        Clock::Virtual(seconds)
    }
}

impl Raster {
    pub fn create(waker: Waker) -> Option<Self> {
        requested().then(|| Self {
            wake: Wake::new(waker),
            slot: FrameSlot::default(),
            rendered: 0,
        })
    }
    pub fn update(&mut self, active: Option<&Player>, tx: &mut Tx) -> bool {
        let key = active.map_or(0, |p| p.surface().key());
        let slot = &mut self.slot;
        if !slot.belongs_to(key) {
            slot.replace(key);
        }
        let Some(p) = active else { return false };
        if !slot.enabled() {
            return false;
        }
        let surface = p.surface();
        self.wake.take_visible();
        if let Some(info) = surface.pull_video(surface_clock(tx.clock()), &self.wake, None)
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
        if slot.frame == Some(f.id) {
            return false;
        }
        if f.orient == Orient::UP
            && let Some(bytes) = f.bytes()
            && let Some(data) = rgba(bytes)
        {
            slot.frame = Some(f.id);
            slot.pixels = Some(Pixels::from_rgba(bytes.width, bytes.height, data));
            self.rendered += 1;
        } else {
            // HDR, rotated video, decoded GPU planes or a different upload
            // layout still belong to Rune's normal surface compositor.
            slot.pixels = None;
            slot.fallback = true;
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
    #[test]
    fn seek_keeps_only_this_take_and_new_players_never_reuse_previous_pixels() {
        let mut slot = FrameSlot {
            key: 45,
            frame: Some(1),
            pixels: Some(Pixels::from_rgba(1, 1, vec![28, 32, 41, 255])),
            fallback: false,
        };
        slot.seek(92);
        assert!(!slot.belongs_to(45));
        assert!(slot.belongs_to(92));
        assert!(slot.pixels.is_some());
        assert!(
            slot.frame.is_none(),
            "the new surface can restart its frame counter"
        );
        slot.replace(92);
        assert!(slot.pixels.is_none(), "address reuse across takes");
        slot.fallback = true;
        slot.replace(105);
        assert!(slot.enabled());
    }

    #[test]
    fn headless_surface_advances_on_script_time_and_pauses_on_the_picture() {
        let movie =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/window.mp4");
        let player = Player::file(movie);
        player.seek(0.5);
        player.preload();
        player.play();
        let wake = Wake::new(Arc::new(|| {}));
        let sample = |seconds: f64| {
            let surface = player.surface();
            surface.pull_video(surface_clock(seconds), &wake, None);
            let pts = player.presented_time().expect("decoded a picture");
            crate::video::cfr_frame(pts, 24)
        };
        assert_eq!(sample(3.), 12);
        assert_eq!(sample(3.75), 30);
        player.pause();
        assert_eq!(sample(9.), 30);
        player.seek(0.25);
        assert_eq!(sample(9.), 6);
    }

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
