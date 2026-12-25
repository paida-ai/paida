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
    pub fn node(width: f32, height: f32) -> f32 {
        (width.min(height) * 0.044).clamp(0.5, MENU)
    }
    pub const MARQUEE: f32 = 3.;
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
    pub const TEXT_PICKER_WIDTH: f32 = 280.;
    pub const TEXT_REVIEW_WIDTH: f32 = 408.;
    pub const TEXT_SCRIM_ALPHA: f32 = 0.45;
    pub const THINKING_WIDTH: f32 = 200.;
    pub const MODEL_DIALOG_WIDTH: f32 = 672.;
    pub const MODEL_DIALOG_COMPACT: f32 = 512.;
    pub const MODEL_DIALOG_FOOTER: f32 = 74.;
    pub const MODEL_SCRIM_BLUR: f32 = 3.;
    pub const MODEL_DIALOG_EXPANDED: f32 = 768.;
    pub const MODEL_MAPPING_HEIGHT: f32 = 128.;
    pub const HOME_MAX: f32 = 1430.;
    pub const HOME_THRESHOLD: f32 = 1080.;
    pub const HOME_COMPACT: f32 = 210.;
    pub const STUDIO_RAIL: f32 = 56.;
    pub const STUDIO_HEAD: f32 = 64.;
    pub const DOCK: [f32; 2] = [123., 36.];
    pub const HIT: f32 = 32.;
    pub const PROMPT_TOOL: f32 = 28.;
    pub const ROW: f32 = 36.;
    pub const COMMAND: f32 = 40.;
    pub const PROMPT_LINE: f32 = super::font::LEAD * 1.25;
    pub const MEDIA_PROMPT_LINE: f32 = 20.;
    pub const TOOL_ICON: f32 = 18.;
    pub const LABEL_ICON: f32 = 14.;
    pub const WRITING_BAR: f32 = 158.;
    pub const NODE_PROMPT: [f32; 2] = [680., 206.];
    pub const PROMPT_MIN_WIDTH: f32 = 320.;
    pub const DURATION_WIDTH: f32 = 412.;
    pub const MEDIA_PARAMETERS: f32 = 328.;
    pub const VIDEO_TAKES_WIDTH: f32 = 51.;
    pub const VIDEO_TAKES_HEIGHT: f32 = 32.;
    pub const VIDEO_TAKES_INSET: f32 = 11.;
    pub const VIDEO_CLICK_MIN: [f32; 2] = [56., 32.];
    pub const VIDEO_MINI_MIN: [f32; 2] = [84., 50.];
    pub const VIDEO_COMPACT_MIN: [f32; 2] = [140., 78.];
    pub const VIDEO_MEDIUM_MIN: [f32; 2] = [200., 110.];
    pub const VIDEO_STANDARD_MIN: [f32; 2] = [300., 150.];
    pub const VIDEO_PLAY_MARK_MIN: f32 = 18.;
    pub const VIDEO_PLAY_MARK_MAX: f32 = 46.;

    /// Geometry in screen points for the video controls. A preset is selected
    /// from the displayed card size, independent of the source resolution.
    #[derive(Clone, Copy, Debug)]
    pub struct VideoBar {
        pub height: f32,
        pub inset: f32,
        pub button: f32,
        pub gap: f32,
        pub scrub: f32,
        pub bottom_gap: f32,
        pub play_icon: f32,
        pub icon: f32,
        pub font: f32,
        pub digit: f32,
        pub colon: f32,
        pub slash: f32,
        pub time_gap: f32,
        pub time_pad: f32,
        pub track: f32,
        pub drag_track: f32,
        pub thumb: f32,
        pub drag_thumb: f32,
        pub shade: f32,
    }

    pub const VIDEO_STANDARD: VideoBar = VideoBar {
        height: 64.,
        inset: super::space::SM,
        button: HIT,
        gap: super::space::XS,
        scrub: 16.,
        bottom_gap: 2.,
        play_icon: super::font::LEAD,
        icon: super::font::SECTION,
        font: super::font::CAPTION,
        digit: 7.5,
        colon: 4.,
        slash: 10.,
        time_gap: 6.,
        time_pad: 10.,
        track: 3.,
        drag_track: 4.5,
        thumb: 8.,
        drag_thumb: 10.,
        shade: 0.50,
    };
    pub const VIDEO_LARGE: VideoBar = VideoBar {
        height: 72.,
        inset: super::space::MD,
        scrub: 18.,
        bottom_gap: super::space::XXS,
        time_pad: 11.,
        shade: 0.52,
        ..VIDEO_STANDARD
    };
    pub const VIDEO_MEDIUM: VideoBar = VideoBar {
        height: 50.,
        inset: super::space::XS,
        button: 26.,
        gap: 6.,
        scrub: 14.,
        bottom_gap: 0.,
        play_icon: super::font::BODY,
        icon: super::font::CONTROL,
        font: 10.5,
        digit: 6.5,
        colon: 3.5,
        slash: 8.,
        time_gap: 5.,
        time_pad: 8.,
        track: 2.5,
        drag_track: 4.,
        thumb: 6.5,
        drag_thumb: 8.,
        shade: 0.52,
    };
    pub const VIDEO_COMPACT: VideoBar = VideoBar {
        height: 42.,
        inset: 6.,
        button: super::space::XL,
        gap: super::space::XXS,
        scrub: super::space::SM,
        play_icon: super::font::CAPTION,
        icon: super::font::BODY,
        time_gap: 4.,
        time_pad: 7.,
        drag_track: 3.5,
        thumb: 6.,
        drag_thumb: 7.,
        shade: 0.54,
        ..VIDEO_MEDIUM
    };
    pub const VIDEO_MINI: VideoBar = VideoBar {
        height: 30.,
        inset: 5.,
        button: super::space::LG,
        scrub: 8.,
        play_icon: super::font::MICRO,
        icon: 11.5,
        track: 2.,
        drag_track: 3.,
        thumb: 5.,
        drag_thumb: 6.,
        shade: 0.56,
        ..VIDEO_COMPACT
    };
    pub const CANVAS_HEADER_COMPACT: f32 = 820.;
    pub const CANVAS_ACTIONS_COMPACT: f32 = 166.;
    pub const TASKS_RIGHT: f32 = 271.;
    pub const TASKS_MAX_WIDTH: f32 = 106.;
    pub const CANVAS_TOOLS: f32 = 48.;
    pub const VIEW_CONTROLS: [f32; 2] = [158., 36.];
    pub const ASSET_PANEL: f32 = 320.;
    pub const AGENT: f32 = 411.;
    /// Floating size is restored independently of the pinned column width.
    pub const DIRECTOR: [f32; 2] = [400., 640.];
    pub const DIRECTOR_MIN: [f32; 2] = [324., 360.];
    pub const DIRECTOR_MAX: [f32; 2] = [680., 960.];
    pub const DIRECTOR_CANVAS_MIN: f32 = 492.;
    pub const DIRECTOR_ROOM_MIN: f32 = 840.;
    pub const DIRECTOR_ACTIONS: f32 = 150.;
    pub const DIRECTOR_HEADER: f32 = 56.;
    pub const DIRECTOR_EDGE: f32 = 8.;
    pub const CHAT_BUBBLE_PAD: f32 = 14.;
    pub const CHAT_COPY_TARGET: f32 = 26.;
    pub const PRODUCTION_DRAWER: f32 = 340.;
    pub const PRODUCTION_START: f32 = 744.;
    pub const PRODUCTION_DOCK: [f32; 2] = [206., 44.];
    pub const TAB_SPACING: f32 = 6.;
    pub const TAB_MIN: f32 = 90.;
    pub const TAB_NATURAL: f32 = 135.;
    pub const TAB_MAX: f32 = 246.;
    pub const PROJECT_MENU: f32 = 200.;
    pub const PROJECT_LIST: f32 = 240.;
    pub const CANVAS_LIST: f32 = 280.;
    pub const CANVAS_LIST_ROW: f32 = 58.;
    pub const CANVAS_LIST_HEADER: f32 = 46.;
    pub const CANVAS_LIST_ACTIONS: f32 = 192.;
    pub const RENAME_WIDTH: f32 = 456.;
    pub const RENAME_COMPACT: f32 = 216.;
    pub const RENAME_FULL: f32 = 250.;
    pub const COVER_ASPECT: f32 = 16. / 9.;
    pub const HOME_RAIL: f32 = 260.;
    pub const RAIL_SMALL: f32 = 64.;
}
pub mod duration {
    pub const WIRE_SWEEP: f64 = 1.5;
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
