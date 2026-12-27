//! Short drama canvas surfaces. Media pixels and legs of video controls
//! continue to use the shared fixed media palette.
use super::{StateColors, Swatch};

pub const CANVAS: Swatch = super::CANVAS;
pub const DOT: Swatch = Swatch::pair(0x343434, 0xd4d4d4);
pub const RAIL: Swatch = Swatch::pair(0x0f0f0f, 0xfafafa);
pub const TAB: Swatch = super::STRIP;
pub const BAR: Swatch = super::SURF;
pub const BAR_EDGE: Swatch = Swatch::pair(0x262628, 0xe9e9eb);
pub const COMPOSER: Swatch = Swatch::pair(0x252525, 0xffffff);
pub const COMPOSER_EDGE: Swatch = Swatch::pair(0x2e2e2e, 0xe8e8e8);
pub const ADD: Swatch = Swatch::pair(0x2e2e2e, 0xf4f4f4);
pub const POPOVER: Swatch = super::MENU;
pub const SEGMENTS: Swatch = Swatch::pair(0x2b2b2b, 0xf4f4f4);
pub const SELECTED: Swatch = Swatch::pair(0x3c3c3c, 0xffffff);
pub const TRACK: Swatch = Swatch::pair(0x333333, 0xe8e8e8);
pub const TRACK_FILL: Swatch = Swatch::pair(0x5c5c5c, 0xbcbcbd);
pub const SEND_DISABLED: Swatch = Swatch::pair(0x484848, 0xededed);
pub const CHOICE_LABEL: Swatch = Swatch::pair(0x6d6d6d, 0x717178);
pub const PLACEHOLDER: Swatch = Swatch::pair(0x737373, 0x858585);
pub const INK: Swatch = Swatch::pair(0xf2f2f3, 0x141414);
pub const MUTED: Swatch = Swatch::pair(0xa6a6a6, 0x606060);
pub const CARD: Swatch = Swatch::pair(0x1e1e1e, 0xffffff);
pub const CARD_EDGE: Swatch = Swatch::pair(0xaaaaaa, 0x595959);
pub const CONTROL: Swatch = Swatch::pair(0x282828, 0xf4f4f4);
pub const SCREEN: Swatch = Swatch::pair(0x131313, 0xf7f8fa);
pub const TOP_GROUP: Swatch = Swatch::pair(0x141414, 0xffffff);
pub const TOP_ACTIVE: Swatch = Swatch::pair(0x272727, 0xededed);
pub const MENU_TILE: Swatch = Swatch::pair(0x333334, 0xf1f1f3);
pub const MENU_TEXT: Swatch = Swatch::pair(0xe9e9ea, 0x222225);
pub const STORY: Swatch = Swatch::pair(0x1e1e20, 0xffffff);
pub const STORY_PREVIEW: Swatch = Swatch::pair(0x252527, 0xf6f6f8);
pub const STORY_RULE: Swatch = Swatch::pair(0x111113, 0xe6e6e9);
pub const MENU_WIDTH: f32 = 300.;
pub const MENU_PITCH: f32 = 60.;
pub const STORY_BAR: f32 = 40.;
pub const STORY_CLIP: [f32; 2] = [118., 67.];

pub const ACTION: StateColors = StateColors {
    normal: BAR,
    hover: ADD,
    pressed: super::PRESSED,
    active: SELECTED,
    disabled: SEND_DISABLED,
    focus: super::FOCUS,
};
