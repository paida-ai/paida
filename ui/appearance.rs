//! Palette resolution is scoped to one render. The host chooses where to store preferences.
use crate::tokens::{Appearance, SHADE, Shadow, Swatch};
use rune::{Color, ColorScheme, El};
use std::cell::Cell;

thread_local! {
    static RENDER_DARK: Cell<bool> = const { Cell::new(true) };
}
struct Restore(bool);
impl Drop for Restore {
    fn drop(&mut self) {
        RENDER_DARK.set(self.0);
    }
}
/// Limit resolution to this render, including any nested window renders.
pub fn render<T>(dark: bool, f: impl FnOnce() -> T) -> T {
    let _guard = Restore(RENDER_DARK.replace(dark));
    f()
}
pub fn dark() -> bool {
    RENDER_DARK.get()
}
pub fn color(tone: Swatch) -> Color {
    Color::srgb(tone.resolve(dark()))
}
pub fn dim(night: f32, day: f32) -> f32 {
    if dark() { night } else { day }
}
pub trait Elevation {
    fn elevation(self, shadow: Shadow) -> Self;
}
impl Elevation for El {
    fn elevation(self, shadow: Shadow) -> Self {
        self.shadow(
            shadow.offset,
            shadow.blur,
            color(SHADE).alpha(dim(shadow.night, shadow.day)),
        )
    }
}

pub fn native(theme: Appearance) -> ColorScheme {
    match theme {
        Appearance::System => ColorScheme::System,
        Appearance::Day => ColorScheme::Light,
        Appearance::Night => ColorScheme::Dark,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_windows_do_not_share_a_render_palette() {
        render(true, || {
            assert!(dark());
            render(false, || assert!(!dark()));
            assert!(dark());
        });
    }
}
