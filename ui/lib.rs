//! Shared Rune components. Independent of projects, providers and transports.
pub mod appearance;
pub mod controls;
pub mod dialog;
pub mod glyph;
mod hints;
pub mod illustrations;
pub mod landing;
pub mod menu;
pub mod motion;
pub mod paint;
pub mod provider_logo;
pub mod scenes;
pub mod splitter;
pub mod tabs;
pub mod tokens;
pub mod welcome;
pub use hints::{Hints, hint, palette};

/// Each window owns its transient state. Controls have no access to an
/// application, project, transport or process-wide command registry.
pub trait Window: 'static {
    fn hints(&mut self) -> &mut Hints;
    fn before_action(&mut self) {}
}

/// Both applications use the same native title bar and text rasterization.
/// Keep surface selection with the host so media diagnostics can opt into CPU.
pub fn desktop<S: 'static>(app: rune::App<S>) -> rune::App<S> {
    app.titlebar(rune::Titlebar::new(tokens::metrics::TITLE_BAR))
        .color_scheme(rune::ColorScheme::System)
        .font_smoothing(rune::FontSmoothing::Off)
}
