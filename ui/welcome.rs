//! Original canvas illustrations. Thumbnail content is supplied by the caller.
use crate::{paint::*, tokens::*};
use rune::{Color, El, LineCap, Pixels, Shape, SurfaceFit, canvas, el};
pub fn dot_field() -> Pixels {
    const W: usize = 1368;
    const H: usize = 1224;
    let mut bytes = vec![0; W * H * 4];
    for cy in (18..H).step_by(36) {
        for cx in (18..W).step_by(36) {
            let x = cx as f32 / W as f32 * 2. - 1.;
            let y = cy as f32 / H as f32 * 2. - 1.;
            let r = (x * x + y * y).sqrt();
            let light = (1. - r).max(0.);
            if light == 0. {
                continue;
            }
            let a = ((-x * 0.82 - y * 1.44) - 0.26).clamp(0., 1.);
            let b = (x * 0.99 - y * 0.36 + 0.34).clamp(0., 1.);
            let base = [
                (23. + 227. * a) as u8,
                (162. + 54. * a - 38. * b) as u8,
                (185. - 172. * a + 66. * b) as u8,
            ];
            let radius = 0.7 + 1.65 * light;
            for dy in -3..=3i32 {
                for dx in -3..=3i32 {
                    let d = (dx as f32 + 0.5).hypot(dy as f32 + 0.5);
                    let alpha = (radius + 0.54 - d).clamp(0., 1.) * light.sqrt() * 208.;
                    let offset = 4 * ((cy as i32 + dy) as usize * W + (cx as i32 + dx) as usize);
                    bytes[offset..offset + 4].copy_from_slice(&[
                        base[0],
                        base[1],
                        base[2],
                        alpha as u8,
                    ]);
                }
            }
        }
    }
    Pixels::from_rgba(W as u32, H as u32, bytes)
}
pub fn pointer() -> Pixels {
    // Analytic signed distance to a four-sided pointer, with a rounded white rim.
    let corners = [[4., 3.7], [24.5, 15.5], [14.7, 16.4], [8.2, 25.5]];
    let mut rgba = Vec::with_capacity(112 * 112 * 4);
    for y in 0..112 {
        for x in 0..112 {
            let p = x as f32 / 4.;
            let q = y as f32 / 4.;
            let mut inside = false;
            let mut distance = f32::MAX;
            for k in 0..4 {
                let [a, b] = corners[k];
                let [u, v] = corners[(k + 1) % 4];
                let dx = u - a;
                let dy = v - b;
                let t = (((p - a) * dx + (q - b) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
                distance = distance.min((p - a - t * dx).hypot(q - b - t * dy));
                if (q > b) != (q > v) && p < a + (q - b) * dx / dy {
                    inside = !inside
                }
            }
            if inside {
                distance = -distance
            }
            let alpha = ((1.95 - distance) * 4.).clamp(0., 1.) * 255.;
            let hot = (1. - (p - 4.).hypot(q - 3.) / 13.).clamp(0., 1.);
            let green = (1. - (p - 6.).hypot(q - 10.) / 10.).clamp(0., 1.);
            let amount = ((0.25 - distance) * 4.).clamp(0., 1.);
            let channels = [
                45. + 410. * hot,
                91. + 150. * green + 43. * hot,
                255. - 310. * hot,
            ];
            for channel in channels {
                rgba.push((255. + (channel.clamp(0., 255.) - 255.) * amount) as u8)
            }
            rgba.push(alpha as u8)
        }
    }
    Pixels::from_rgba(112, 112, rgba)
}
pub fn folder(t: f32, photo: impl Fn(usize, f32, f32, f32, f32, f32) -> El) -> El {
    let outline = Shape::new().fill_svg("M2 7Q2 4 5 4H14L18 8H30Q33 8 33 11V30H2Z", c(art::FOLDER));
    el().size(35., 35.)
        .child(
            canvas(outline.view_box(35., 35.))
                .size(35., 35.)
                .absolute(0., 0.),
        )
        .child(
            photo(15, 5. - 5. * t, 9. - 6. * t, 19., 19., 2.)
                .rotate(-0.15 - 0.19 * t)
                .border(0.55, c(ON_MEDIA)),
        )
        .child(
            photo(17, 11. + 4. * t, 11. - 4. * t, 20., 19., 2.)
                .rotate(0.10 + 0.16 * t)
                .border(0.55, c(ON_MEDIA)),
        )
        .child(
            rect(
                1.5 - 0.8 * t,
                24. - t,
                32. + 1.6 * t,
                8. + t,
                2.,
                art::FOLDER_EDGE,
            )
            .gradient(c(art::FOLDER_LIGHT), c(art::FOLDER_DARK)),
        )
}
pub fn links(t: f32, photo: impl Fn(usize, f32, f32, f32, f32, f32) -> El) -> El {
    let curve = Shape::new().stroke_svg(
        "M10 18H15C20 18 17 8 24 8M10 18H15C20 18 17 28 24 28",
        0.9,
        LineCap::Round,
        c(art::CONNECTOR),
    );
    el().size(36., 36.)
        .child(
            canvas(curve.view_box(36., 36.))
                .size(36., 36.)
                .absolute(0., 0.),
        )
        .child(
            photo(8, -3. * t, 7. - 1.8 * t, 14., 21., 3.)
                .rotate(0.06 * t)
                .border(0.7, c(ON_MEDIA)),
        )
        .child(
            photo(17, 21. + t, 1. - 3. * t, 14., 15., 3.)
                .rotate(-0.17 * t)
                .border(0.7, c(ON_MEDIA)),
        )
        .child(
            photo(10, 21. + 2. * t, 20. + t, 14., 15., 3.)
                .rotate(0.11 * t)
                .border(0.7, c(ON_MEDIA)),
        )
}
pub fn mouse(cursor: &Pixels, t: f32, size: f32) -> El {
    let dx = if t == 0. {
        0.
    } else {
        (1. - (t * 3.6).min(1.)).powi(2) * 11.
    };
    let mut pointer = el().size(50., 50.).key("double-click-cue");
    if t > 0. {
        for (j, begin) in [0.27, 0.51].into_iter().enumerate() {
            let q = (t - begin) / 0.69;
            if !(0.0..1.0).contains(&q) {
                continue;
            }
            let d = 9. + q * 32.;
            pointer = pointer.child(
                box_at(19. - d / 2., 18. - d / 2., d, d)
                    .key(format!("cue-{j}"))
                    .border(1.5, c(INK).alpha((1. - q) * 0.52))
                    .radius(d / 2.),
            );
        }
    }
    pointer.child(box_at(16. + dx, 14. + dx, size, size).pixels_fit(cursor, SurfaceFit::Fit))
}

pub fn card(
    base: El,
    i: usize,
    title: &str,
    foot: &str,
    face: El,
    t: f32,
    [cw, ch]: [f32; 2],
) -> El {
    let left = if cw > 195. { space::XL } else { 15. };
    base.radius(radius::TILE)
        .border(1., c(TILE_EDGE.mix(OUTLINE, t)))
        .fill(c(TILE.normal))
        .radial_gradient(
            [0.91, 0.5],
            [cw * 0.61, ch * 0.96],
            [
                (0., c([BLUE, art::SHIMMER, VIOLET][i % 3]).alpha(t * 0.082)),
                (1., Color::TRANSPARENT),
            ],
        )
        .scale(1. + 0.032 * t)
        .press_scale(duration::PRESS_SCALE)
        .child(
            face.scale(1. + 0.115 * t)
                .key(format!("tile-art-{i}"))
                .absolute(left - 1. - 1.2 * t, 17. - 2.7 * t),
        )
        .child(caption(title, font::CONTROL, font::MEDIUM, INK).absolute(left, ch - 61.))
        .child(txt(
            trim(foot, ((cw - 2. * left) / 12.) as usize),
            font::CAPTION,
            MUTED,
            left,
            ch - 37.,
        ))
}

pub fn grid_tiles() -> [Pixels; 2] {
    [false, true].map(|dark| {
        let color = GRID.resolve(dark).to_be_bytes();
        let mut px = vec![0; 40 * 40 * 4];
        for y in 18..22 {
            for x in 18..22 {
                let off = (y * 40 + x) * 4;
                px[off..off + 4].copy_from_slice(&[
                    color[1],
                    color[2],
                    color[3],
                    if x == 18 || x == 21 || y == 18 || y == 21 {
                        16
                    } else {
                        94
                    },
                ]);
            }
        }
        Pixels::from_rgba(40, 40, px)
    })
}

/// Small, hand-drawn scene for the launcher and the illustrated node icons.
/// Rendered from a few paths. It never loads, saves or suggests sample media.
pub fn landscape(daybreak: bool, w: f32, h: f32, r: f32) -> El {
    let [sky, horizon, light, far, near] = if daybreak {
        artwork::DAWN
    } else {
        artwork::LAKE
    };
    let mut view = el()
        .size(w, h)
        .radius(r)
        .clip_rounded(r)
        .gradient(c(sky), c(horizon));
    let sun = if daybreak {
        (0.63, 0.32, 0.24)
    } else {
        (0.35, 0.20, 0.16)
    };
    let size = h * sun.2;
    view = view.child(rect(w * sun.0, h * sun.1, size, size, size / 2., light));
    let hills = if daybreak {
        rune::Shape::new()
            .fill_svg("M0 61Q15 57 31 50Q36 48 40 50L51 53L74 42L81 44L89 42L107 51L119 48L147 35L160 38V90H0Z",c(far))
            .fill_svg("M0 39L15 44L30 56L44 60L62 70L79 72L92 68L117 63L135 52L150 53L160 47V90H0Z",c(near))
            .stroke_svg("M15 27Q32 22 50 25L41 26M102 28Q124 23 140 24",1.2,LineCap::Round,c(light).alpha(0.45))
    } else {
        rune::Shape::new()
            .fill_svg("M0 35L14 37L27 47L48 50L59 54L78 55L98 46L108 48L128 33L141 28L160 33V62H0Z",c(far))
            .fill_svg("M0 29L9 38L18 52L27 54L35 61L66 64L35 67L14 81L0 87ZM160 33L151 34L140 48L111 57L95 63L137 69L160 81Z",c(near))
            .fill_svg("M78 70Q88 72 94 69L91 73H81Z M85 69V62Q87 59 89 62V69Z",c(near))
            .stroke_svg("M58 66H70M57 70H66M60 73H69M54 79H73M83 76H90",1.,LineCap::Round,c(light).alpha(0.6))
    };
    view.child(
        canvas(hills.view_box(160., 90.))
            .size(w, h)
            .absolute(0., 0.),
    )
}
