//! Drawing primitives shared across the review, in window points.
use super::*;
use std::sync::Arc;

pub const BG: u32 = 0x131313;
pub const NAV: u32 = 0x181818;
pub const INK: u32 = 0xf7f7f7;
pub const LESS: u32 = 0xb7b7bb;
pub const MUTED: u32 = 0x919196;
pub const EDGE: u32 = 0x2b2b2d;
pub const BLUE: u32 = 0x65caff;
pub const SURF: u32 = 0x1d1d1f;
pub const PAPER: u32 = 0x28282a;
pub const BLACK: u32 = 0x101011;
pub fn c(hex: u32) -> Color {
    Color::srgb(hex)
}
pub fn box_at(x: f32, y: f32, w: f32, h: f32) -> El {
    el().size(w.max(0.), h.max(0.)).absolute(x, y)
}
pub fn rect(x: f32, y: f32, w: f32, h: f32, r: f32, tone: u32) -> El {
    box_at(x, y, w, h).fill(c(tone)).radius(r)
}
pub fn caption(v: impl Into<String>, size: f32, weight: f32, tone: u32) -> El {
    text(v.into())
        .font(TextStyle::new(size, weight))
        .color(c(tone))
}
pub fn label(v: impl Into<String>, size: f32, tone: u32) -> El {
    caption(v, size, 400., tone)
}
pub fn txt(v: impl Into<String>, size: f32, tone: u32, x: f32, y: f32) -> El {
    label(v, size, tone).absolute(x, y)
}
pub fn title(v: impl Into<String>, size: f32, x: f32, y: f32) -> El {
    caption(v, size, 630., INK).absolute(x, y)
}
pub fn center(v: impl Into<String>, size: f32, tone: u32, w: f32, h: f32) -> El {
    el().size(w, h).center().child(label(v, size, tone))
}
pub fn action(
    key: impl Into<String>,
    name: impl Into<String>,
    w: f32,
    h: f32,
    run: impl Fn(&mut Desk, &mut Tx) + 'static,
) -> El {
    el().size(w, h)
        .key(key.into())
        .cursor(Cursor::Pointer)
        .role("button")
        .label(name.into())
        .on_press(move |app: &mut Desk, tx: &mut Tx| {
            tx.instant();
            // AXPress may activate a control directly, without sending pointer motion.
            // A toolbar or player action must not leave a previous tab highlighted.
            app.tabs.over = None;
            app.toast = None;
            run(app, tx)
        })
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
    hit(key, name, w, h, run)
        .radius(8.)
        .hover(c(0x383839))
        .center()
        .help(name)
        .child(icon(ic, 18., INK))
}
pub fn btn(
    key: impl Into<String>,
    name: &str,
    w: f32,
    h: f32,
    main: bool,
    run: impl Fn(&mut Desk) + 'static,
) -> El {
    hit(key, name, w, h, run)
        .radius(8.)
        .center()
        .fill(c(if main { INK } else { PAPER }))
        .hover(c(if main { 0xdddddd } else { 0x333335 }))
        .child(caption(name, 13., 550., if main { BLACK } else { INK }))
}
pub fn select(
    key: impl Into<String>,
    name: &str,
    w: f32,
    h: f32,
    active: bool,
    run: impl Fn(&mut Desk) + 'static,
) -> El {
    hit(key, name, w, h, run)
        .center()
        .radius(h * 0.5)
        .fill(if active {
            c(0x29292a)
        } else {
            Color::TRANSPARENT
        })
        .hover(c(0x303032))
        .child(caption(
            name,
            13.,
            if active { 590. } else { 470. },
            if active { INK } else { LESS },
        ))
}
pub fn border(x: f32, y: f32, w: f32, h: f32) -> El {
    rect(x, y, w, h, 0., EDGE)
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
    let field = text_input(input, TextStyle::new(size, 400.))
        .key(key)
        .label(tip)
        .on_edit(get)
        .color(c(INK))
        .caret(c(BLUE), c(0x275370))
        .size(w, h)
        .placeholder(tip, c(0x828285));
    if h > 47. { field.wrap() } else { field }
}
pub fn mark(d: f32) -> El {
    let shape = Shape::new()
        .fill_svg("M3 10H30V24Q30 28 26 28H7Q3 28 3 24Z", c(0x69e2dc))
        .fill_svg("M3 8V7Q3 4 6 4L26 1Q29 1 29 4L30 6Z", c(0xaaf8f4))
        .fill_svg(
            "M13 14Q13 13 14 14L21 18Q22 19 21 20L14 24Q13 25 13 24Z",
            c(0x162d33),
        )
        .stroke_svg("M10 3L14 8M20 2L23 7", 2.2, LineCap::Round, c(NAV));
    canvas(shape.view_box(33., 31.)).size(d, d * 0.94)
}
pub fn trim(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_owned()
    } else {
        format!(
            "{}…",
            s.chars().take(n.saturating_sub(1)).collect::<String>()
        )
    }
}
pub struct Pictures {
    plates: Vec<Pixels>,
    pub cache: rune::ImageCache,
    pub local: Vec<local::Photo>,
    pub grid: Pixels,
    pub glow: Pixels,
    pub pointer: Pixels,
}
impl Pictures {
    pub fn new() -> Self {
        let images = rune::ImageCache::new(Arc::new(|| {}));
        let bytes: [&'static [u8]; 8] = [
            include_bytes!("art/frames.png"),
            include_bytes!("art/devkit.png"),
            include_bytes!("../../samples/window.poster.png"),
            include_bytes!("../../samples/turn.poster.png"),
            include_bytes!("../../samples/rain.jpg"),
            include_bytes!("../../samples/portrait.jpg"),
            include_bytes!("art/panorama.png"),
            include_bytes!("art/character.png"),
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
        let mut px = vec![0; 40 * 40 * 4];
        for y in 18..22 {
            for x in 18..22 {
                let off = (y * 40 + x) * 4;
                px[off..off + 4].copy_from_slice(&[
                    172,
                    175,
                    184,
                    if x == 18 || x == 21 || y == 18 || y == 21 {
                        16
                    } else {
                        94
                    },
                ]);
            }
        }
        Self {
            plates,
            cache: images,
            local: vec![],
            grid: Pixels::from_rgba(40, 40, px),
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
                .child(label("图片不可用", 12., MUTED));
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
    pub fn dots(&self, w: f32, h: f32, spacing: f32) -> El {
        el().size(w, h).pixels_wrap(
            &self.grid,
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
