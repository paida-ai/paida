//! Logical points. Canvas world coordinates and media times are deliberately separate.
pub mod space {
    pub const HAIR: f32 = 1.;
    pub const XXS: f32 = 4.;
    pub const XS: f32 = 8.;
    pub const SM: f32 = 12.;
    pub const MD: f32 = 16.;
    pub const LG: f32 = 20.;
    pub const XL: f32 = 24.;
    pub const XXL: f32 = 32.;
}
pub mod radius {
    pub const CHIP: f32 = 5.;
    pub const SMALL: f32 = 6.;
    pub const ELEMENT: f32 = 8.;
    pub const CONTROL: f32 = 10.;
    pub const MENU: f32 = 12.;
    pub const TILE: f32 = 16.;
    pub const PANEL: f32 = 20.;
    pub const WINDOW: f32 = 24.;
}
pub mod font {
    pub const DETAIL: f32 = 10.;
    pub const MICRO: f32 = 11.;
    pub const CAPTION: f32 = 12.;
    pub const BODY: f32 = 13.;
    pub const CONTROL: f32 = 14.;
    pub const SECTION: f32 = 16.;
    pub const TITLE: f32 = 18.;
    pub const NAV: f32 = 13.5;
    pub const LEAD: f32 = 15.;
    pub const BRAND: f32 = 19.;
    pub const HERO: f32 = 27.;
    pub const PAGE: f32 = 24.;
    pub const NORMAL: f32 = 410.;
    pub const MEDIUM: f32 = 520.;
    pub const BOLD: f32 = 620.;
}
pub mod metrics {
    pub const TITLE_BAR: f32 = 44.;
    pub const HOME_MAX: f32 = 1430.;
    pub const HOME_THRESHOLD: f32 = 1080.;
    pub const HOME_COMPACT: f32 = 210.;
    pub const STUDIO_RAIL: f32 = 56.;
    pub const STUDIO_HEAD: f32 = 64.;
    pub const DOCK: [f32; 2] = [123., 36.];
    pub const HIT: f32 = 32.;
    pub const ROW: f32 = 36.;
    pub const COMMAND: f32 = 40.;
    pub const PROMPT_LINE: f32 = super::font::LEAD * 1.25;
    pub const TOOL_ICON: f32 = 18.;
    pub const CANVAS_TOOLS: f32 = 48.;
    pub const VIEW_CONTROLS_BREAKPOINT: f32 = 780.;
    pub const VIEW_CONTROLS: [f32; 2] = [320., 38.];
    pub const VIEW_CONTROLS_COMPACT: [f32; 2] = [122., 102.];
    pub const ASSET_PANEL: f32 = 320.;
    pub const AGENT: f32 = 411.;
    /// Floating director panel, independent of the legacy pinned demo width.
    pub const DIRECTOR: [f32; 2] = [400., 640.];
    pub const DIRECTOR_MIN: [f32; 2] = [324., 360.];
    pub const DIRECTOR_MAX: [f32; 2] = [680., 960.];
    pub const DIRECTOR_HEADER: f32 = 56.;
    pub const DIRECTOR_EDGE: f32 = 8.;
    pub const PRODUCTION_DRAWER: f32 = 340.;
    pub const PRODUCTION_START: f32 = 744.;
    pub const PRODUCTION_DOCK: [f32; 2] = [206., 44.];
    pub const TAB_SPACING: f32 = 6.;
    pub const TAB_MIN: f32 = 90.;
    pub const TAB_NATURAL: f32 = 135.;
    pub const TAB_MAX: f32 = 246.;
    pub const PROJECT_MENU: f32 = 200.;
    pub const PROJECT_LIST: f32 = 240.;
    pub const RENAME_WIDTH: f32 = 456.;
    pub const RENAME_COMPACT: f32 = 216.;
    pub const RENAME_FULL: f32 = 250.;
    pub const COVER_ASPECT: f32 = 16. / 9.;
    pub const HOME_RAIL: f32 = 260.;
    pub const RAIL_SMALL: f32 = 64.;
}
pub mod duration {
    pub const TOOL: f32 = 0.16;
    pub const GRIP: f32 = 0.14;
    pub const HOVER: f32 = 0.226;
    pub const TOOLTIP: f32 = 0.114;
    pub const WAIT: f64 = 0.32;
    pub const MENU: f32 = 0.137;
    pub const HANDOFF: f64 = 0.135;
    pub const SUBMENU: f64 = 0.071;
    pub const BRANCH: f64 = 0.126;
    pub const PANEL: f32 = 0.245;
    pub const RAIL: f32 = 0.255;
    pub const DIALOG: f32 = 0.185;
    pub const LOADING_NOTICE: std::time::Duration = std::time::Duration::from_millis(150);
    pub const QUICK_HINT: f64 = 0.022;
    pub const FRAME: std::time::Duration = std::time::Duration::from_millis(12);
    pub const PRESS_SCALE: f32 = 0.974;
}
#[derive(Clone, Copy)]
pub struct Shadow {
    pub offset: f32,
    pub blur: f32,
    pub night: f32,
    pub day: f32,
}
pub const POPOVER_SHADOW: Shadow = Shadow {
    offset: 8.,
    blur: 26.,
    night: 0.36,
    day: 0.13,
};
pub const WINDOW_SHADOW: Shadow = Shadow {
    offset: 16.,
    blur: 58.,
    night: 0.5,
    day: 0.18,
};
pub const HINT_SHADOW: Shadow = Shadow {
    offset: 6.,
    blur: 20.,
    night: 0.42,
    day: 0.18,
};
pub const BUTTON_SHADOW: Shadow = Shadow {
    offset: 4.,
    blur: 16.,
    night: 0.19,
    day: 0.07,
};
