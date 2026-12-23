//! Shared 05 geometry and masthead artwork for the launcher.
use crate::{paint::*, tokens::*};
use rune::{El, Shape, canvas, el};

pub struct Layout {
    pub scale: f32,
    pub y: f32,
    pub ph: f32,
    pub pw: f32,
    pub fx: f32,
    pub prompt_w: f32,
    pub skills_y: f32,
    pub tools_y: f32,
    pub th: f32,
    pub history_y: f32,
}
impl Layout {
    pub fn new(w: f32, h: f32) -> Self {
        let scale = ((h - 645.) / 243.).clamp(0., 1.);
        let y = 102. + 44. * scale;
        let ph = 152. + 60. * scale;
        let pw = (w * 0.578).clamp(530., 750.).min(w - 68.);
        let fx = (w - pw) * 0.5;
        let prompt_w = pw * 0.79;
        let skills_y = y + ph + 12. + 22. * scale;
        let tools_y = skills_y + 51. + 17. * scale;
        let th = 144. + 52. * scale;
        let history_y = tools_y + th + 13. + 27. * scale;

        Self {
            scale,
            y,
            ph,
            pw,
            fx,
            prompt_w,
            skills_y,
            tools_y,
            th,
            history_y,
        }
    }
}
pub fn audio_hint(x: f32, y: f32) -> El {
    let mut sound = rect(x, y, 143., 45., 5., SURF).layer_opacity(0.24);
    for i in 0..41 {
        let a = i as f32;
        let h = (a * 0.39).cos().abs() * (a * 1.31).sin().abs() * 21. + 3.;
        sound = sound.child(rect(9. + a * 3., 22. - h * 0.5, 1.5, h, 1., TIMELINE[1]))
    }
    sound
}

pub fn folder_illustration() -> El {
    let mut ill = el().size(71., 62.);
    for i in (0..3).rev() {
        let path = Shape::new().fill_svg(
            "M7 9Q8 4 12 4H21L26 10H47Q51 10 50 14L44 45Q43 48 40 48H5Q0 48 1 44Z",
            c(if i == 0 {
                art::FOLDER_DARK
            } else {
                art::FOLDER_SHEEN
            }),
        );
        ill = ill.child(
            canvas(path.view_box(51., 50.))
                .size(51., 50.)
                .absolute(i as f32 * 8., i as f32 * 5.)
                .layer_opacity(if i == 0 { 0.93 } else { 0.54 }),
        );
    }
    ill.child(
        box_at(4., 18., 42., 29.)
            .gradient(
                c(art::FOLDER_SHEEN).alpha(0.08),
                c(art::FOLDER_LIGHT).alpha(0.77),
            )
            .radius(radius::CHIP),
    )
}
