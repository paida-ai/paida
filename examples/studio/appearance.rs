//! Platform adapter for the sole visual preference that persists in this study.
//! Test and recording binaries do not touch the user's preferences.
use super::*;
use std::cell::Cell;
use std::path::PathBuf;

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
fn file() -> Option<PathBuf> {
    if cfg!(any(test, feature = "verify")) {
        return None;
    }
    let root = {
        #[cfg(target_os = "macos")]
        {
            PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support")
        }
        #[cfg(target_os = "windows")]
        {
            PathBuf::from(std::env::var_os("APPDATA")?)
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .or_else(|| std::env::var_os("HOME").map(|v| PathBuf::from(v).join(".config")))?
        }
    };
    Some(root.join("ai.paida.studio.review05").join("appearance"))
}
pub fn load() -> Appearance {
    file()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map_or(Appearance::System, |v| Appearance::parse(&v))
}
pub fn native(theme: Appearance) -> ColorScheme {
    match theme {
        Appearance::System => ColorScheme::System,
        Appearance::Day => ColorScheme::Light,
        Appearance::Night => ColorScheme::Dark,
    }
}
impl Desk {
    pub fn theme(&mut self, theme: Appearance, tx: &mut Tx) {
        self.appearance = theme;
        tx.set_color_scheme(native(theme));
        self.motion.forget();
        if let Some(p) = file()
            && let Some(parent) = p.parent()
            && std::fs::create_dir_all(parent)
                .and_then(|_| std::fs::write(&p, theme.key()))
                .is_err()
        {
            self.alert("已切换外观，未能保存到本机");
        }
        tx.instant();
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
