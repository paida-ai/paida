//! State variants are semantic choices, never a blanket inversion or opacity.
use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateColors {
    pub normal: Swatch,
    pub hover: Swatch,
    pub active: Swatch,
    pub pressed: Swatch,
    pub disabled: Swatch,
    pub focus: Swatch,
}
pub const ACTION: StateColors = StateColors {
    normal: INK,
    hover: EMPHASIS_HOVER,
    active: INK,
    pressed: LESS,
    disabled: SLOT,
    focus: FOCUS,
};
pub const ROW: StateColors = StateColors {
    normal: PANEL,
    hover: HOVER_SOFT,
    active: SELECTED,
    pressed: PRESSED,
    disabled: CARD,
    focus: FOCUS,
};
pub const TOOL: StateColors = StateColors {
    normal: SURF,
    hover: SELECTED,
    active: ACCENT_SOFT,
    pressed: PRESSED,
    disabled: LAYER,
    focus: FOCUS,
};
pub const FIELD: StateColors = StateColors {
    normal: EDGE,
    hover: OUTLINE,
    active: EDGE_STRONG,
    pressed: BLUE,
    disabled: EDGE_SOFT,
    focus: FOCUS,
};
pub const SUBMENU: StateColors = StateColors {
    normal: MENU,
    hover: HOVER,
    active: HOVER,
    pressed: SELECTED,
    disabled: DISABLED,
    focus: BLUE,
};
pub const TILE: StateColors = StateColors {
    normal: PANEL,
    hover: CARD,
    active: ACCENT_SOFT,
    pressed: SELECTED,
    disabled: EDGE_SOFT,
    focus: FOCUS,
};
pub const TAB: StateColors = StateColors {
    normal: STRIP,
    hover: ROLLOVER,
    active: CANVAS,
    pressed: PAPER,
    disabled: DIM,
    focus: FOCUS,
};
pub const PROJECT: StateColors = StateColors {
    normal: BG,
    hover: PROJECT_HOVER,
    active: PROJECT_HOVER,
    pressed: PRESSED,
    disabled: PROJECT_EMPTY,
    focus: FOCUS,
};
pub const LABEL: StateColors = StateColors {
    normal: LESS,
    hover: INK,
    active: INK,
    pressed: SECONDARY,
    disabled: DISABLED,
    focus: BLUE,
};
