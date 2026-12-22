//! Device preference for the isolated review only.
use super::*;
pub use paida_ui::appearance::{Elevation, dark, dim, native, render};
use std::path::PathBuf;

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
