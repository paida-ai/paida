//! Original 05 concept frames for the welcome screens. They never appear
//! in a user's assets or in a request to a generation service.
use rune::{El, Image, ImageCache, PixelsWrap, el};
use std::cell::OnceCell;

pub const FRAMES: &[u8] = include_bytes!("art/frames.png");
pub const TOOLS: &[u8] = include_bytes!("art/devkit.png");

#[derive(Default)]
pub struct Atlas([OnceCell<Image>; 2]);
impl Atlas {
    pub fn photo(
        &self,
        cache: &ImageCache,
        index: usize,
        size: [f32; 2],
        radius: f32,
        snapshot: bool,
    ) -> El {
        let sheet = usize::from(index >= 9);
        let image =
            self.0[sheet].get_or_init(|| cache.load(if sheet == 0 { FRAMES } else { TOOLS }));
        if snapshot {
            let _ = image.wait();
        }
        let [w, h] = size;
        let (iw, ih) = (1672., 941.);
        let (cw, ch) = (iw / 3., ih / 3.);
        let scale = (w / (cw - 7.)).max(h / (ch - 7.));
        let x = w * 0.5 - ((index % 3) as f32 + 0.5) * cw * scale;
        let y = h * 0.5 - ((index % 9 / 3) as f32 + 0.5) * ch * scale;
        el().size(w, h)
            .clip_rounded(radius)
            .radius(radius)
            .pixels_wrap(
                image.pixels(),
                [x, y, iw * scale, ih * scale],
                PixelsWrap::Extend,
            )
    }
}
