//! Color strips paired with the original studio sample photography.
use super::*;
pub const PLATES: [Swatch; 6] = [
    Swatch::fixed(0x7d4f43),
    Swatch::fixed(0x386677),
    Swatch::fixed(0x17656d),
    Swatch::fixed(0x694635),
    Swatch::fixed(0x2d515b),
    Swatch::fixed(0x354861),
];
// A tint edits media data. A change in interface appearance cannot alter it.
pub const TINTS: [Swatch; 7] = [
    Swatch::fixed(0xdb5248),
    Swatch::fixed(0xe4a455),
    Swatch::fixed(0xddc78a),
    Swatch::fixed(0x339988),
    Swatch::fixed(0x4688d7),
    Swatch::fixed(0x9e6bd7),
    Swatch::fixed(0xd681b2),
];
// Local illustration pigments. Do not recolor the character with the chrome.
pub const HAIR_SHADOW: Swatch = Swatch::fixed(0x0c193b);
pub const HAIR: Swatch = Swatch::fixed(0x193578);
pub const HAIR_LIGHT: Swatch = Swatch::fixed(0x3662ae);
pub const EAR: Swatch = Swatch::fixed(0xca714c);
pub const SKIN_SHADOW: Swatch = Swatch::fixed(0xd77d51);
pub const SKIN: Swatch = Swatch::fixed(0xffb97d);
pub const SKIN_LIGHT: Swatch = Swatch::fixed(0xffc99b);
pub const BLUSH: Swatch = Swatch::fixed(0xff916f);
pub const NOSE: Swatch = Swatch::fixed(0xd9885c);
pub const LIP: Swatch = Swatch::fixed(0x994936);
pub const GOLD: Swatch = Swatch::fixed(0xffdb7a);
pub const FRINGE: Swatch = Swatch::fixed(0x142656);
pub const FRINGE_LIGHT: Swatch = Swatch::fixed(0x234688);
pub const SHINE: Swatch = Swatch::fixed(0x4d77ce);
pub const STRAND: Swatch = Swatch::fixed(0x193567);
pub const FRAME: Swatch = Swatch::fixed(0x0c1830);
pub const LENS: Swatch = Swatch::fixed(0x1c3866);
pub const GLARE: Swatch = Swatch::fixed(0x7198c7);
pub const REFLECTION: Swatch = Swatch::fixed(0xcce5f9);

// Paint for the small daybreak and blue-hour storyboard drawings.
pub const DAWN: [Swatch; 5] = [
    Swatch::fixed(0x546797),
    Swatch::fixed(0xffc28d),
    Swatch::fixed(0xffe9ba),
    Swatch::fixed(0x885e79),
    Swatch::fixed(0x433a5c),
];
pub const LAKE: [Swatch; 5] = [
    Swatch::fixed(0x1e365b),
    Swatch::fixed(0x7acbce),
    Swatch::fixed(0xe8fff3),
    Swatch::fixed(0x2f667e),
    Swatch::fixed(0x142d4c),
];
