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

// Palettes for the 12 procedural inspiration storyboard cards (6 Image, 6 Video).
// Fixed pigments never shift with day/night appearance changes.
pub const PORTRAIT: [Swatch; 8] = [
    Swatch::fixed(0xe0783d), // backdrop top warm orange
    Swatch::fixed(0xf1a15d), // backdrop bright rim
    Swatch::fixed(0x9a4424), // deep amber falloff
    Swatch::fixed(0x1c171a), // dark hair shadow
    Swatch::fixed(0x3a2a26), // hair warm glint
    Swatch::fixed(0xe8b594), // lit skin
    Swatch::fixed(0x2740a3), // cobalt blazer
    Swatch::fixed(0x4b6bd6), // blazer highlight
];
pub const SUMMER: [Swatch; 9] = [
    Swatch::fixed(0x1d86d8), // zenith sky
    Swatch::fixed(0x70c7f5), // horizon sky
    Swatch::fixed(0xf7fbff), // sunlit cloud
    Swatch::fixed(0x9bc4e6), // cloud shade
    Swatch::fixed(0x1e7fa8), // ocean deep
    Swatch::fixed(0x4ab5cc), // ocean sheen
    Swatch::fixed(0x4d944a), // cliff grass
    Swatch::fixed(0x2f6132), // cliff shade
    Swatch::fixed(0xd45142), // lighthouse red
];
pub const PORTAL: [Swatch; 7] = [
    Swatch::fixed(0x0b1f2f), // night zenith
    Swatch::fixed(0x163d4c), // ridge haze
    Swatch::fixed(0x0d2b36), // far mountain
    Swatch::fixed(0x071a22), // near shore & figure
    Swatch::fixed(0x12d8df), // portal core cyan
    Swatch::fixed(0xb4fffc), // portal hot rim
    Swatch::fixed(0xf0f6f8), // origami crane
];
pub const TRAM_STILL: [Swatch; 7] = [
    Swatch::fixed(0x1e1820), // cabin dark
    Swatch::fixed(0x483135), // glass mid
    Swatch::fixed(0xf29f58), // warm neon bokeh
    Swatch::fixed(0xd45b4a), // crimson sign glow
    Swatch::fixed(0x436a78), // cool glass reflection
    Swatch::fixed(0x151319), // silhouette
    Swatch::fixed(0x2f3b4a), // pole sheen
];
pub const MIST: [Swatch; 6] = [
    Swatch::fixed(0x6f8fa0), // dawn mist sky
    Swatch::fixed(0xbdd1d9), // bright fog band
    Swatch::fixed(0x436373), // distant ridge
    Swatch::fixed(0x2c4755), // near bank
    Swatch::fixed(0x88aab8), // river sheen
    Swatch::fixed(0x1f333f), // pine & bridge
];
pub const SPACE: [Swatch; 7] = [
    Swatch::fixed(0x0d1422), // deep space
    Swatch::fixed(0x1b2434), // cabin hull
    Swatch::fixed(0x3a4a62), // metallic rim
    Swatch::fixed(0xdc6232), // ochre planet lit
    Swatch::fixed(0x7c2d1f), // planet shadow
    Swatch::fixed(0xffb570), // hard backlight halo
    Swatch::fixed(0xe8eef5), // astronaut helmet rim
];
pub const VID_PUSH: [Swatch; 7] = [
    Swatch::fixed(0x2c2b2c), // exterior dark
    Swatch::fixed(0x5d574c), // warm window bounce
    Swatch::fixed(0x9a8f7a), // soft bokeh light
    Swatch::fixed(0x1d2326), // carriage frame
    Swatch::fixed(0x26292d), // figure silhouette
    Swatch::fixed(0xdba77d), // warm cheek rim
    Swatch::fixed(0x3c5258), // glass cool streak
];
pub const VID_ACT: [Swatch; 6] = [
    Swatch::fixed(0x1e3338), // teal interior
    Swatch::fixed(0x4d6b70), // window light wash
    Swatch::fixed(0x9eb8b6), // specular streak
    Swatch::fixed(0x131a1f), // bob hair
    Swatch::fixed(0xc79581), // soft skin tone
    Swatch::fixed(0x2b6e6c), // teal jacket
];
pub const VID_RAIN: [Swatch; 7] = [
    Swatch::fixed(0x1b2738), // wet night blue
    Swatch::fixed(0x3b4d63), // misty avenue
    Swatch::fixed(0xf7e1a0), // warm bokeh orb
    Swatch::fixed(0x7bd3e8), // cyan bokeh orb
    Swatch::fixed(0x191d24), // face shadow
    Swatch::fixed(0xe4a774), // face warm light
    Swatch::fixed(0xcfe4f0), // rain streak
];
pub const VID_STREET: [Swatch; 6] = [
    Swatch::fixed(0x1d2331), // dusk sky
    Swatch::fixed(0x374152), // buildings
    Swatch::fixed(0x151922), // wet asphalt
    Swatch::fixed(0xe5a458), // tram window glow
    Swatch::fixed(0xfff0c4), // headlight flare
    Swatch::fixed(0x5c8aa1), // puddle cyan
];
pub const VID_LIGHT: [Swatch; 6] = [
    Swatch::fixed(0x202731), // cool shadow wall
    Swatch::fixed(0x343f4a), // seat shade
    Swatch::fixed(0xf0b264), // sun/sign shaft
    Swatch::fixed(0xffdfa3), // bright seat lip
    Swatch::fixed(0x151a22), // mullion bar
    Swatch::fixed(0x5f4e43), // warm wood bounce
];
pub const VID_EMPTY: [Swatch; 6] = [
    Swatch::fixed(0x1c2c3c), // blue-hour sky
    Swatch::fixed(0x415b6d), // distant mist
    Swatch::fixed(0x121b24), // platform canopy
    Swatch::fixed(0x283542), // damp tiles
    Swatch::fixed(0xf5c882), // station lantern
    Swatch::fixed(0x88b4c9), // rail reflection
];
