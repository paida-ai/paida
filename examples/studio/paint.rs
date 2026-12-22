//! Bind the shared controls to the review's Desk and keep review-only images here.
use super::*;
use paida_ui::controls::{self, Style};
pub use paida_ui::paint::*;
use std::sync::Arc;

pub fn action(
    key: impl Into<String>,
    name: impl Into<String>,
    w: f32,
    h: f32,
    run: impl Fn(&mut Desk, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let name = name.into();
    let control = controls::action::<Desk>(&key, &name, w, h, run);
    if w <= 48. && h <= 48. && !key.starts_with("canvas-") && !key.starts_with("close-") {
        motion::hint(control, &key, &name)
    } else {
        control
    }
}
pub fn hit(
    key: impl Into<String>,
    name: impl Into<String>,
    w: f32,
    h: f32,
    run: impl Fn(&mut Desk) + 'static,
) -> El {
    action(key, name, w, h, move |s, _| run(s))
}

pub fn tool(
    key: impl Into<String>,
    ic: &str,
    name: &str,
    w: f32,
    h: f32,
    run: impl Fn(&mut Desk) + 'static,
) -> El {
    controls::tool(key, ic, name, w, h, Style::Plain, move |s, _| run(s))
}
pub fn media_tool(
    key: impl Into<String>,
    ic: &str,
    name: &str,
    w: f32,
    h: f32,
    run: impl Fn(&mut Desk) + 'static,
) -> El {
    controls::tool(key, ic, name, w, h, Style::Media, move |s, _| run(s))
}
pub fn btn(
    key: impl Into<String>,
    name: &str,
    w: f32,
    h: f32,
    main: bool,
    run: impl Fn(&mut Desk) + 'static,
) -> El {
    controls::button(key, name, w, h, main, true, move |s, _| run(s))
}
pub fn select(
    key: impl Into<String>,
    name: &str,
    w: f32,
    h: f32,
    active: bool,
    run: impl Fn(&mut Desk) + 'static,
) -> El {
    controls::select(key, name, w, h, active, move |s, _| run(s))
}
pub fn edit(
    key: &'static str,
    input: &TextEdit,
    get: fn(&mut Desk) -> &mut TextEdit,
    tip: &'static str,
    w: f32,
    h: f32,
    size: f32,
) -> El {
    controls::edit(key, input, get, tip, w, h, size)
}
pub struct Pictures {
    plates: Vec<Pixels>,
    pub cache: rune::ImageCache,
    pub local: Vec<local::Photo>,
    grid: [Pixels; 2],
    pub glow: Pixels,
    pub pointer: Pixels,
}
impl Pictures {
    pub fn new() -> Self {
        let images = rune::ImageCache::new(Arc::new(|| {}));
        let bytes: [&'static [u8]; 7] = [
            include_bytes!("art/frames.png"),
            include_bytes!("art/devkit.png"),
            include_bytes!("../../samples/window.poster.png"),
            include_bytes!("../../samples/turn.poster.png"),
            include_bytes!("../../samples/rain.jpg"),
            include_bytes!("../../samples/portrait.jpg"),
            include_bytes!("art/panorama.png"),
        ];
        // Schedule all decodes before waiting so the worker pool can overlap them.
        let batch = bytes.map(|source| images.load(source));
        let mut plates = vec![];
        for image in &batch[..2] {
            image.wait().expect("桌面评审图集");
            let (w, h, p) = image.pixels().to_rgba().expect("示例图集");
            let (tw, th) = (w / 3 - 6, h / 3 - 6);
            for i in 0..9 {
                let mut out = Vec::with_capacity((4 * tw * th) as usize);
                let x = i % 3 * w / 3 + 3;
                let y = i / 3 * h / 3 + 3;
                for row in y..y + th {
                    let offset = ((row * w + x) * 4) as usize;
                    out.extend_from_slice(&p[offset..offset + tw as usize * 4]);
                }
                plates.push(Pixels::from_rgba(tw, th, out));
            }
        }
        for image in &batch[2..] {
            image.wait().expect("桌面评审样片");
            plates.push(image.pixels().clone());
        }
        let grid = paida_ui::welcome::grid_tiles();
        Self {
            plates,
            cache: images,
            local: vec![],
            grid,
            glow: start::dot_field(),
            pointer: start::pointer(),
        }
    }
    pub fn photo(&self, i: usize, w: f32, h: f32, r: f32) -> El {
        let photo = i.checked_sub(local::START).and_then(|k| self.local.get(k));
        if photo.is_some_and(|v| v.image.error().is_some()) {
            return el()
                .size(w, h)
                .fill(c(PAPER))
                .radius(r)
                .center()
                .child(label("图片不可用", font::CAPTION, MUTED));
        }
        let pixels = self
            .plates
            .get(i)
            .or_else(|| photo.map(|v| v.image.pixels()));
        if let Some(pic) = pixels {
            el().size(w, h)
                .radius(r)
                .clip_rounded(r)
                .pixels_fit(pic, SurfaceFit::Fill)
        } else {
            el().size(w, h)
                .radius(r)
                .center()
                .fill(c(PAPER))
                .child(icon(if i == 98 { "text" } else { "image" }, 18., LESS))
        }
    }
    pub fn grid(&self) -> &Pixels {
        &self.grid[usize::from(appearance::dark())]
    }
    pub fn dots(&self, w: f32, h: f32, spacing: f32) -> El {
        el().size(w, h).pixels_wrap(
            self.grid(),
            [0., 0., spacing, spacing],
            rune::PixelsWrap::Repeat,
        )
    }
}
impl Desk {
    pub fn img(&self, i: usize, x: f32, y: f32, w: f32, h: f32, r: f32) -> El {
        self.pics.photo(i, w, h, r).absolute(x, y)
    }
}
