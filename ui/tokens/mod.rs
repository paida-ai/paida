//! Paida visual vocabulary. No Rune, platform, model or project dependencies.
//! Each semantic color carries both appearances. Only the renderer resolves it.
pub mod artwork;
pub mod drama;
mod variants;
pub use variants::*;
#[path = "metrics.rs"]
mod sizing;
pub use sizing::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Appearance {
    #[default]
    System,
    Day,
    Night,
}
impl Appearance {
    pub const fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Self::Night => true,
            Self::Day => false,
            Self::System => system_dark,
        }
    }
    pub const fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Day => "day",
            Self::Night => "night",
        }
    }
    pub fn parse(v: &str) -> Self {
        match v.trim() {
            "night" => Self::Night,
            "day" => Self::Day,
            _ => Self::System,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Swatch {
    night: u32,
    day: u32,
}
impl Swatch {
    const fn pair(night: u32, day: u32) -> Self {
        Self { night, day }
    }
    const fn fixed(rgb: u32) -> Self {
        Self::pair(rgb, rgb)
    }
    pub const fn resolve(self, dark: bool) -> u32 {
        if dark { self.night } else { self.day }
    }
    pub fn mix(self, other: Self, n: f32) -> Self {
        let mix = |a: u32, b: u32| {
            let chan = |shift: u32| {
                let x = ((a >> shift) & 255) as f32;
                let y = ((b >> shift) & 255) as f32;
                (x + (y - x) * n.clamp(0., 1.)).round() as u32
            };
            (chan(16) << 16) | (chan(8) << 8) | chan(0)
        };
        Self::pair(mix(self.night, other.night), mix(self.day, other.day))
    }
}

// Window chrome, work areas and elevations.
pub const BG: Swatch = Swatch::pair(0x131313, 0xf7f8fa);
pub const CANVAS: Swatch = Swatch::pair(0x0f0f0f, 0xf2f2f2);
pub const NAV: Swatch = Swatch::pair(0x181818, 0xffffff);
pub const STRIP: Swatch = Swatch::pair(0x171717, 0xffffff);
pub const ROLLOVER: Swatch = Swatch::pair(0x2d2d2d, 0xe8e8e8);
pub const SURF: Swatch = Swatch::pair(0x1d1d1f, 0xffffff);
pub const PANEL: Swatch = Swatch::pair(0x191919, 0xffffff);
pub const PANEL_QUIET: Swatch = Swatch::pair(0x1b1b1c, 0xf0f1f4);
pub const PANEL_SIDE: Swatch = Swatch::pair(0x101010, 0xf2f2f2);
pub const PAPER: Swatch = Swatch::pair(0x28282a, 0xe7e9ed);
pub const INPUT: Swatch = Swatch::pair(0x131314, 0xf7f7f7);
pub const MENU: Swatch = Swatch::pair(0x222222, 0xffffff);
pub const CARD: Swatch = Swatch::pair(0x202022, 0xf1f2f5);
pub const LAYER: Swatch = Swatch::pair(0x242426, 0xededed);
pub const HOVER: Swatch = Swatch::pair(0x343436, 0xf1f1f1);
pub const HOVER_SOFT: Swatch = Swatch::pair(0x2c2c2e, 0xe9eaed);
pub const SELECTED: Swatch = Swatch::pair(0x38383b, 0xe7e7e7);
pub const SLOT: Swatch = Swatch::pair(0x303033, 0xdfe1e6);
pub const PRESSED: Swatch = Swatch::pair(0x444446, 0xd2d4db);
pub const OUTLINE: Swatch = Swatch::pair(0x37373a, 0xcbced4);
pub const EDGE: Swatch = Swatch::pair(0x2b2b2d, 0xe1e2e5);
pub const EDGE_SOFT: Swatch = Swatch::pair(0x252526, 0xe6e7eb);
pub const EDGE_STRONG: Swatch = Swatch::pair(0x4b4b50, 0xb9bdc6);
pub const WIRE: Swatch = Swatch::pair(0x919197, 0x767677);
pub const CANVAS_CARD: Swatch = Swatch::pair(0x161616, 0xffffff);
pub const CANVAS_RING: Swatch = Swatch::pair(0xb6b6b6, 0x61656d);
pub const CANVAS_PORT: Swatch = Swatch::pair(0x1a1a1a, 0xffffff);
pub const PROMPT_CARD: Swatch = Swatch::pair(0x1a1a1a, 0xffffff);
pub const WIRE_FLOW: Swatch = Swatch::pair(0x00a4ff, 0x0076bf);
pub const WIRE_GLEAM: Swatch = Swatch::pair(0xffdc68, 0xa2670b);
pub const GRID: Swatch = Swatch::pair(0xacafb8, 0x585e67);
pub const STICKY: Swatch = Swatch::pair(0x43391d, 0xffefba);
pub const NOTE_INK: Swatch = Swatch::pair(0xffde94, 0x604b1d);

// Project library and local title editor.
pub const NAME_DIALOG: Swatch = Swatch::pair(0x2d2d2d, 0xffffff);
pub const NAME_ENTRY: Swatch = Swatch::pair(0x3d3d3d, 0xf2f2f2);
pub const PROJECT_EMPTY: Swatch = Swatch::pair(0x232323, 0xedeff1);
pub const PROJECT_HOVER: Swatch = Swatch::pair(0x252525, 0xe9eaec);
pub const PROJECT_DOT: Swatch = Swatch::pair(0x383838, 0xdedede);
pub const FAVORITE_INK: Swatch = Swatch::pair(0xffca59, 0xa46100);
pub const MEDIA_FAVORITE: Swatch = Swatch::fixed(0xffd25a);

pub const HOME_HEADER: Swatch = Swatch::pair(0x131313, 0xebedef);
pub const HOME_SHEET: Swatch = Swatch::pair(0x212121, 0xffffff);
pub const HOME_INPUT: Swatch = Swatch::pair(0x1c1c1d, 0xffffff);
pub const HOME_CARD: Swatch = Swatch::pair(0x1a1a1b, 0xffffff);
pub const HOME_ICON: Swatch = Swatch::pair(0x242426, 0xf7f7f7);
pub const RAIL_ACTIVE: Swatch = Swatch::pair(0x282829, 0xf2f2f2);
pub const TILE_EDGE: Swatch = Swatch::pair(0x252526, 0xf0f0f0);
pub const HAIRLINE: Swatch = Swatch::pair(0x303030, 0xe5e5e5);
pub const CANVAS_GLASS: Swatch = Swatch::pair(0x101011, 0xf4f4f4);
pub const GLASS_TINT: Swatch = Swatch::pair(0x0f0f0f, 0xfcfcfc);
pub const GLASS_HOVER: Swatch = Swatch::pair(0x38383b, 0xededed);
pub const DARK_TEXT: Swatch = Swatch::pair(0xf0f0f0, 0x121212);
// Content on adaptive surfaces.
pub const INK: Swatch = Swatch::pair(0xf7f7f7, 0x101010);
pub const SECONDARY: Swatch = Swatch::pair(0xd6d6d9, 0x383a40);
pub const LESS: Swatch = Swatch::pair(0xb7b7bb, 0x606060);
pub const MUTED: Swatch = Swatch::pair(0x98989e, 0x676767);
pub const SUBTLE: Swatch = Swatch::pair(0x89898e, 0x72757e);
pub const DIM: Swatch = Swatch::pair(0x717176, 0x808590);
pub const DISABLED: Swatch = Swatch::pair(0x626266, 0xa0a4af);
pub const PLACEHOLDER: Swatch = Swatch::pair(0x8b8b90, 0x70747c);
pub const ON_PRIMARY: Swatch = Swatch::pair(0x101011, 0xffffff);
pub const EMPHASIS_HOVER: Swatch = Swatch::pair(0xdddddf, 0x36383f);
pub const BLUE: Swatch = Swatch::pair(0x65caff, 0x0069ad);
pub const LINK: Swatch = Swatch::pair(0x91ccfb, 0x185e93);
pub const SKY: Swatch = Swatch::pair(0xd5ecff, 0x174873);
pub const BRAND: Swatch = Swatch::pair(0x009dff, 0x0075bf);
pub const FOCUS: Swatch = Swatch::pair(0x569dd0, 0x2979c2);
pub const SELECTION: Swatch = Swatch::pair(0x275370, 0xb6deff);
/// Text-only upstream material is distinct from an image preview.
pub const TEXT_REF: Swatch = Swatch::pair(0x647da2, 0xdbe7f8);
pub const TEXT_REF_INK: Swatch = Swatch::pair(0xf6fbff, 0x294569);
pub const ACCENT_SOFT: Swatch = Swatch::pair(0x253748, 0xdfeefe);
pub const ACCENT_ACTIVE: Swatch = Swatch::pair(0x394959, 0xcce5ff);
pub const SUCCESS: Swatch = Swatch::pair(0x8ad9b4, 0x177754);
pub const SUCCESS_BG: Swatch = Swatch::pair(0x1d383c, 0xdff4e9);
pub const WARNING: Swatch = Swatch::pair(0xf2c27e, 0x955513);
pub const WARNING_BG: Swatch = Swatch::pair(0x493619, 0xfff0d6);
pub const DANGER: Swatch = Swatch::pair(0xff9787, 0xb73234);
pub const DANGER_BG: Swatch = Swatch::pair(0x53373d, 0xffe8e8);
pub const CONNECTOR: Swatch = Swatch::pair(0x565861, 0xa0a2ad);
pub const VIOLET: Swatch = Swatch::pair(0xb9abff, 0x6543cc);

// Content on media never follows the surrounding appearance.
pub const MEDIA: Swatch = Swatch::fixed(0x0c0c0f);
pub const MEDIA_TILE: Swatch = Swatch::fixed(0x17191c);
pub const MEDIA_BUTTON: Swatch = Swatch::fixed(0x35393e);
pub const MEDIA_ACTIVE: Swatch = Swatch::fixed(0x86defa);
pub const MEDIA_WARNING: Swatch = Swatch::fixed(0xffba9a);
pub const MEDIA_DIM: Swatch = Swatch::fixed(0xb7bac2);
pub const ON_MEDIA: Swatch = Swatch::fixed(0xffffff);
pub const ON_MEDIA_SECONDARY: Swatch = Swatch::fixed(0xe1e2e5);
pub const SCRIM: Swatch = Swatch::fixed(0x050508);
pub const SHADE: Swatch = Swatch::fixed(0x000000);
pub const HINT_BG: Swatch = Swatch::pair(0x373737, 0x25262a);
pub const HINT_LABEL: Swatch = Swatch::fixed(0xf9f9f9);
pub const TAGS: [Swatch; 5] = [
    Swatch::pair(0x42cbbb, 0x008b80),
    Swatch::pair(0x6085ec, 0x4866d9),
    Swatch::pair(0xb088fc, 0x885bda),
    Swatch::pair(0xff8b45, 0xd96c1f),
    Swatch::pair(0xf3cf4d, 0xd1a20d),
];
pub const TIMELINE: [Swatch; 4] = [
    Swatch::pair(0x5688a6, 0x346988),
    Swatch::pair(0x75899b, 0x59687f),
    Swatch::pair(0x729397, 0x306769),
    Swatch::pair(0x7898a8, 0x496680),
];

// Illustration pigment is not control state. It is never mapped by luminance.
pub mod art {
    use super::Swatch;
    pub const FOLDER_SHEEN: Swatch = Swatch::fixed(0xa6e8ff);
    pub const SHIMMER: Swatch = Swatch::fixed(0x409fee);
    pub const MARK: Swatch = Swatch::pair(0x69e2dc, 0x19b5b0);
    pub const MARK_TOP: Swatch = Swatch::pair(0xaaf8f4, 0x31d1c8);
    pub const MARK_INK: Swatch = Swatch::fixed(0x162d33);
    pub const FOLDER: Swatch = Swatch::pair(0x559fdd, 0x4797d9);
    pub const FOLDER_LIGHT: Swatch = Swatch::fixed(0xc8e3ff);
    pub const FOLDER_DARK: Swatch = Swatch::fixed(0x8cb5df);
    pub const FOLDER_EDGE: Swatch = Swatch::fixed(0x91b8de);
    pub const CONNECTOR: Swatch = Swatch::pair(0xe3ecff, 0x697583);
}

// Built-in provider vector marks. Adaptive day/night pairs keep monochrome and
// colored marks legible on both PANEL and CARD surfaces.
pub mod providers {
    use super::Swatch;
    pub const OPENAI: Swatch = Swatch::pair(0xf5f5f7, 0x111111);
    pub const ANTHROPIC: Swatch = Swatch::pair(0xf0ece3, 0x191817);
    pub const DEEPSEEK: Swatch = Swatch::pair(0x6985ff, 0x4d6bfe);
    pub const BIGMODEL_DEEP: Swatch = Swatch::pair(0x4b74ef, 0x2556d3);
    pub const BIGMODEL_LIGHT: Swatch = Swatch::pair(0x96a6fa, 0x7c8cf2);
    pub const ARK_BLUE: Swatch = Swatch::pair(0x3b82f6, 0x1664ff);
    pub const ARK_CYAN: Swatch = Swatch::pair(0x38e2ff, 0x00b8e6);
    pub const OPENROUTER: Swatch = Swatch::pair(0xc8ff2e, 0x5b46e5);
    pub const GEMINI_BLUE: Swatch = Swatch::pair(0x69b4ff, 0x1a73e8);
    pub const GEMINI_VIOLET: Swatch = Swatch::pair(0xb28dff, 0x7b42f6);
    pub const OLLAMA: Swatch = Swatch::pair(0xf4f4f6, 0x161618);
    pub const NEWAPI_TEAL: Swatch = Swatch::pair(0x34d399, 0x0d9488);
    pub const NEWAPI_MINT: Swatch = Swatch::pair(0x99f6e4, 0x2dd4bf);
    pub const FAL: Swatch = Swatch::pair(0xc084fc, 0x7c3aed);
    pub const WAVESPEED_BLUE: Swatch = Swatch::pair(0x38bdf8, 0x0284c7);
    pub const WAVESPEED_CYAN: Swatch = Swatch::pair(0x67e8f9, 0x06b6d4);
    pub const RUNWAY: Swatch = Swatch::pair(0xf4f4f6, 0x121214);
    pub const COMFY_BLUE: Swatch = Swatch::pair(0x60a5fa, 0x2563eb);
    pub const COMFY_AMBER: Swatch = Swatch::pair(0xfbbf24, 0xd97706);
    pub const TELA_TEAL: Swatch = Swatch::pair(0x2dd4bf, 0x0f766e);
    pub const TELA_SKY: Swatch = Swatch::pair(0x7dd3fc, 0x0284c7);
}
#[cfg(test)]
mod tests;
