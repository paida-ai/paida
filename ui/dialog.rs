//! Modal surface with a shared size policy, focus trap, dismissal and scrim.
use crate::{
    appearance::{self, Elevation},
    paint::*,
    tokens::*,
};
use rune::El;

pub struct Dialog {
    pub width: f32,
    pub height: f32,
    viewport: [f32; 2],
    progress: f32,
}

impl Dialog {
    pub fn settings(viewport: [f32; 2], progress: f32) -> Self {
        let [w, h] = viewport;
        let width = (w - if w < 1000. { space::XXL } else { 84. }).min(1192.);
        let height = (h - if h < 695. { 38. } else { 102. }).min(788.);
        Self::new(viewport, [width, height], progress)
    }

    pub fn new(viewport: [f32; 2], size: [f32; 2], progress: f32) -> Self {
        Self {
            width: size[0].min(viewport[0] - space::XL).max(0.),
            height: size[1].min(viewport[1] - space::XL).max(0.),
            viewport,
            progress: progress.clamp(0., 1.),
        }
    }

    pub fn surface(&self, key: &str, title: &str) -> El {
        let [w, h] = self.viewport;
        let x = (w - self.width) / 2.;
        let y = (h - self.height) / 2. + (1. - self.progress) * 13.;
        rect(x, y, self.width, self.height, radius::WINDOW, SURF)
            .key(key.to_owned())
            .role("dialog")
            .label(title.to_owned())
            .elevation(WINDOW_SHADOW)
            .clip_rounded(radius::WINDOW)
    }

    pub fn show<S: 'static>(
        &self,
        page: El,
        window: El,
        open: bool,
        dismiss: impl Fn(&mut S) + 'static,
    ) -> El {
        let [w, h] = self.viewport;
        let t = self.progress;
        let window = window
            .child(
                box_at(0., 0., self.width, self.height)
                    .border(space::HAIR, c(OUTLINE))
                    .radius(radius::WINDOW),
            )
            .layer_opacity(t)
            .scale(0.983 + 0.017 * t);
        let window = if open {
            window.modal(true, dismiss)
        } else {
            window.inert()
        };
        let curtain = box_at(0., 0., w, h).fill(c(SCRIM).alpha(appearance::dim(0.62, 0.29) * t));
        page.child(curtain).child(window)
    }
}
