//! Procedural storyboard illustrations for standalone Image/Video generation.
//! Drawn strictly with layered `Shape` vectors and gradients from `ui/tokens/artwork.rs`.
//! Never loads fixture files from disk and never shifts pixels across day/night themes.
use crate::{paint::*, tokens::*};
use rune::{Color, El, LineCap, Shape, canvas, el};

const VW: f32 = 320.;
const VH: f32 = 232.;

/// Render one of the 12 inspiration storyboard scenes (0..6 Image, 0..6 Video).
pub fn inspiration(video: bool, index: usize, w: f32, h: f32) -> El {
    let base = el().size(w, h).clip_rounded(0.);
    if video {
        match index % 6 {
            0 => vid_push(base, w, h),
            1 => vid_act(base, w, h),
            2 => vid_rain(base, w, h),
            3 => vid_street(base, w, h),
            4 => vid_light(base, w, h),
            _ => vid_empty(base, w, h),
        }
    } else {
        match index % 6 {
            0 => img_portrait(base, w, h),
            1 => img_summer(base, w, h),
            2 => img_portal(base, w, h),
            3 => img_tram(base, w, h),
            4 => img_mist(base, w, h),
            _ => img_space(base, w, h),
        }
    }
}

fn layer(shape: Shape, w: f32, h: f32) -> El {
    canvas(shape.view_box(VW, VH))
        .size(w, h)
        .absolute(0., 0.)
}

fn glow(x: f32, y: f32, rx: f32, ry: f32, tone: Swatch, alpha: f32, w: f32, h: f32) -> El {
    box_at(x * w - rx * w, y * h - ry * h, rx * 2. * w, ry * 2. * h).radial_gradient(
        [0.5, 0.5],
        [rx * w, ry * h],
        [(0., c(tone).alpha(alpha)), (1., Color::TRANSPARENT)],
    )
}

fn img_portrait(base: El, w: f32, h: f32) -> El {
    let [bg, bright, deep, hair, glint, skin, coat, coat_hi] = artwork::PORTRAIT;
    let scene = Shape::new()
        // Minimal editorial studio backdrop arch & angled light shaft
        .fill_svg(
            "M18 232V108C18 48 66 12 126 12C186 12 222 50 222 108V232Z",
            c(deep).alpha(0.22),
        )
        .fill_svg(
            "M0 0H126L242 232H64Z",
            c(bright).alpha(0.20),
        )
        // Diagonal sunlit horizon sweep on studio seamless paper
        .fill_svg(
            "M0 164Q104 146 202 172Q266 188 320 176V232H0Z",
            c(deep).alpha(0.32),
        )
        // Soft sunlit window slats casting angled editorial studio shadow beams
        .stroke_svg(
            "M42 18L118 214M88 8L170 218",
            14.,
            LineCap::Round,
            c(ON_MEDIA).alpha(0.08),
        )
        // High-contrast fashion silhouette turned away in golden backlight (zero blank oval)
        .fill_svg(
            "M126 24C98 28 84 56 88 84C92 106 102 126 96 154L198 158C188 124 182 94 184 68C186 38 162 20 126 24Z",
            c(hair),
        )
        .fill_svg(
            "M136 28C118 36 110 60 116 86C122 110 132 132 126 154L168 156C162 124 156 96 158 68C160 44 150 30 136 28Z",
            c(glint).alpha(0.45),
        )
        // Warm rim-lit edge highlight along flowing hair wave and neck contour
        .stroke_svg(
            "M168 28C182 42 188 66 184 92C180 116 186 136 196 154",
            2.6,
            LineCap::Round,
            c(skin).alpha(0.88),
        )
        .stroke_svg(
            "M106 42C94 64 94 92 102 116M120 34C108 58 110 86 118 110",
            1.6,
            LineCap::Round,
            c(bright).alpha(0.42),
        )
        // Sculpted cobalt-blue tailored blazer shoulders & sharp editorial lapel lines
        .fill_svg(
            "M34 232C58 184 104 150 158 148C212 146 266 172 298 232Z",
            c(coat),
        )
        .fill_svg(
            "M80 232L134 150L178 194L134 232Z",
            c(coat_hi),
        )
        .fill_svg(
            "M176 148L232 160L258 232L178 232L196 188Z",
            c(coat_hi).alpha(0.58),
        )
        .stroke_svg(
            "M134 150L178 194L224 160M76 178C104 158 132 150 158 148",
            2.0,
            LineCap::Round,
            c(skin).alpha(0.68),
        )
        // Subtle editorial hoop earring glint catching side light
        .stroke_svg(
            "M176 106A6 6 0 1 1 175.9 106Z",
            1.6,
            LineCap::Round,
            c(ON_MEDIA).alpha(0.82),
        )
        .stroke_svg(
            "M184 104V112M180 108H188",
            1.0,
            LineCap::Round,
            c(ON_MEDIA).alpha(0.75),
        );
    base.linear_gradient(
        std::f32::consts::FRAC_PI_4,
        [(0., c(bg)), (0.52, c(bright)), (1., c(deep))],
    )
    .child(glow(0.32, 0.24, 0.44, 0.42, bright, 0.56, w, h))
    .child(glow(0.82, 0.72, 0.36, 0.38, deep, 0.52, w, h))
    .child(glow(0.58, 0.42, 0.24, 0.26, skin, 0.22, w, h))
    .child(layer(scene, w, h))
}

fn img_summer(base: El, w: f32, h: f32) -> El {
    let [zenith, horizon, cloud, c_shade, sea, sea_hi, grass, grass_dark, red] = artwork::SUMMER;
    let clouds = Shape::new()
        .fill_svg(
            "M166 56Q172 28 202 32Q218 8 248 22Q272 14 286 38Q310 40 314 66Q318 88 294 92H178Q156 88 166 56Z",
            c(cloud),
        )
        .fill_svg(
            "M172 82Q206 72 238 82Q274 72 308 82Q300 94 280 94H184Q170 92 172 82Z",
            c(c_shade).alpha(0.55),
        )
        .fill_svg(
            "M18 46Q28 24 54 30Q72 16 92 34Q110 38 106 58Q100 72 82 72H32Q10 68 18 46Z",
            c(cloud).alpha(0.92),
        );
    let land = Shape::new()
        // Far sunlit island
        .fill_svg(
            "M196 130Q226 112 260 120Q284 126 320 116V138H196Z",
            c(c_shade).alpha(0.52),
        )
        // Sparkling ocean band
        .fill_svg("M0 132H320V232H0Z", c(sea))
        .fill_svg(
            "M120 132H320V168Q250 180 180 172Q136 164 120 132Z",
            c(sea_hi).alpha(0.75),
        )
        // Coastal headland cliff
        .fill_svg(
            "M0 84Q46 80 86 98Q114 114 134 152Q156 196 206 232H0Z",
            c(grass),
        )
        .fill_svg(
            "M0 144Q52 138 96 160Q128 178 148 232H0Z",
            c(grass_dark).alpha(0.62),
        )
        // Winding coastal road
        .stroke_svg(
            "M10 198Q66 168 88 142Q104 124 92 104",
            10.,
            LineCap::Round,
            c(cloud).alpha(0.75),
        )
        // Red & white striped lighthouse
        .fill_svg("M72 44H90L98 104H64Z", c(cloud))
        .fill_svg("M70 58H92L94 74H68Z", c(red))
        .fill_svg("M67 84H95L97 96H65Z", c(red))
        .fill_svg("M69 32Q81 22 93 32L95 44H67Z", c(red))
        .fill_svg("M73 33H89V42H73Z", c(artwork::GOLD))
        // White sailboats
        .fill_svg(
            "M204 156L216 132L218 156ZM260 146L269 128L271 146Z",
            c(cloud),
        )
        .stroke_svg(
            "M158 176H196M228 164H256M276 184H306M190 198H224",
            2.,
            LineCap::Round,
            c(ON_MEDIA).alpha(0.55),
        );
    base.linear_gradient(std::f32::consts::PI, [(0., c(zenith)), (0.62, c(horizon)), (1., c(sea))])
        .child(layer(clouds, w, h))
        .child(layer(land, w, h))
}

fn img_portal(base: El, w: f32, h: f32) -> El {
    let [zenith, haze, far, shore, cyan, rim, crane] = artwork::PORTAL;
    let scene = Shape::new()
        // Layered midnight mountain ridges
        .fill_svg(
            "M0 124L44 92L92 114L142 78L192 108L244 82L292 106L320 96V160H0Z",
            c(far),
        )
        .fill_svg(
            "M0 134L36 116L78 128L128 106L180 126L236 108L282 124L320 118V166H0Z",
            c(shore).alpha(0.86),
        )
        // Mirror lake
        .fill_svg("M0 158H320V232H0Z", c(zenith))
        // Reflected cyan portal shimmer in water
        .fill_svg("M126 160H194L206 232H114Z", c(cyan).alpha(0.32))
        // Luminous vertical monolith portal
        .fill_svg("M124 46H196V160H124Z", c(cyan))
        .fill_svg("M132 54H188V154H132Z", c(rim).alpha(0.45))
        .stroke_svg("M124 46H196V160H124Z", 2.4, LineCap::Round, c(rim))
        // Water horizontal ripple reflections
        .stroke_svg(
            "M118 168H202M130 176H190M110 186H210M136 196H184M104 208H216",
            1.6,
            LineCap::Round,
            c(rim).alpha(0.42),
        )
        // Tiny dark silhouetted traveler standing before the portal
        .fill_svg(
            "M160 144C157 144 156 149 158 151V169H162V151C164 149 163 144 160 144Z",
            c(shore),
        )
        // Crisp white origami crane soaring top-right
        .fill_svg(
            "M264 36L284 22L294 34L306 26L294 46L278 44Z",
            c(crane).alpha(0.95),
        )
        // Subtle star specks
        .stroke_svg(
            "M34 26H35M72 44H73M98 18H99M222 30H223M248 64H249M54 70H55M286 72H287",
            2.2,
            LineCap::Round,
            c(rim).alpha(0.7),
        );
    base.linear_gradient(std::f32::consts::PI, [(0., c(zenith)), (0.64, c(haze)), (1., c(zenith))])
        .child(glow(0.5, 0.45, 0.34, 0.46, cyan, 0.52, w, h))
        .child(glow(0.5, 0.78, 0.28, 0.22, cyan, 0.28, w, h))
        .child(layer(scene, w, h))
}

fn img_tram(base: El, w: f32, h: f32) -> El {
    let [dark, mid, amber, crimson, cool, sil, pole] = artwork::TRAM_STILL;
    let frame = Shape::new()
        // Outer tram glass & mullion pillars
        .fill_svg("M0 0H26V232H0ZM266 0H320V232H266Z", c(dark))
        .fill_svg("M104 0H118V232H104Z", c(pole).alpha(0.72))
        // Silhouette of short-haired passenger looking out at night neon
        .fill_svg(
            "M180 62C152 64 134 90 136 122C138 144 150 156 164 162L140 232H272L262 172C250 144 236 126 226 114C230 82 212 60 180 62Z",
            c(sil),
        )
        .stroke_svg(
            "M140 100C138 124 148 144 166 154",
            2.2,
            LineCap::Round,
            c(amber).alpha(0.72),
        )
        // Diagonal rain reflections on tram glass
        .stroke_svg(
            "M38 18L56 102M64 42L80 128M128 24L142 94M222 14L244 88",
            1.4,
            LineCap::Round,
            c(cool).alpha(0.35),
        );
    base.linear_gradient(std::f32::consts::PI, [(0., c(dark)), (0.5, c(mid)), (1., c(dark))])
        .child(glow(0.18, 0.36, 0.22, 0.28, amber, 0.62, w, h))
        .child(glow(0.32, 0.56, 0.20, 0.24, crimson, 0.54, w, h))
        .child(glow(0.74, 0.30, 0.22, 0.26, cool, 0.34, w, h))
        .child(layer(frame, w, h))
}

fn img_mist(base: El, w: f32, h: f32) -> El {
    let [sky, fog, ridge, bank, sheen, pine] = artwork::MIST;
    let scene = Shape::new()
        .fill_svg(
            "M0 84Q56 64 114 82Q178 96 242 66Q284 52 320 72V140H0Z",
            c(ridge).alpha(0.58),
        )
        .fill_svg(
            "M0 108Q72 90 144 112Q218 128 320 96V168H0Z",
            c(fog).alpha(0.55),
        )
        // Curved calm morning river
        .fill_svg(
            "M0 126Q96 122 142 144Q186 164 252 178L320 200V232H0Z",
            c(bank),
        )
        .fill_svg(
            "M82 128Q142 132 182 156Q216 178 274 232H144Q122 180 82 128Z",
            c(sheen).alpha(0.82),
        )
        // Distant arched bridge & shoreline pines
        .stroke_svg(
            "M96 128Q126 118 156 128",
            2.6,
            LineCap::Round,
            c(pine).alpha(0.65),
        )
        .fill_svg(
            "M28 164L38 134L48 164ZM52 174L64 140L76 174ZM258 154L268 126L278 154Z",
            c(pine).alpha(0.76),
        );
    base.linear_gradient(std::f32::consts::PI, [(0., c(sky)), (0.48, c(fog)), (1., c(bank))])
        .child(glow(0.55, 0.34, 0.48, 0.24, fog, 0.56, w, h))
        .child(layer(scene, w, h))
}

fn img_space(base: El, w: f32, h: f32) -> El {
    let [space, hull, metal, planet, p_dark, halo, helmet] = artwork::SPACE;
    let scene = Shape::new()
        // Glowing ochre planet seen through circular spacecraft porthole
        .fill_svg(
            "M160 30A92 92 0 1 1 159.9 30Z",
            c(planet),
        )
        .fill_svg(
            "M106 76Q162 42 238 92Q232 176 146 196Q100 176 106 76Z",
            c(p_dark).alpha(0.52),
        )
        // Tilted planetary ring
        .stroke_svg(
            "M44 134Q160 72 280 120",
            9.,
            LineCap::Round,
            c(halo).alpha(0.32),
        )
        // Circular spacecraft hull bezel (cutout frame drawn as thick ring + corners)
        .fill_svg(
            "M0 0H320V232H0ZM160 22A86 86 0 1 0 160.1 22Z",
            c(hull),
        )
        .stroke_svg(
            "M160 22A86 86 0 1 1 159.9 22Z",
            10.,
            LineCap::Round,
            c(metal),
        )
        // Backlit astronaut silhouette inside cabin
        .fill_svg(
            "M118 232C122 184 138 158 160 158C182 158 198 184 202 232Z",
            c(space),
        )
        .fill_svg(
            "M160 116A28 28 0 1 1 159.9 116Z",
            c(space),
        )
        .stroke_svg(
            "M136 132A28 28 0 0 1 184 132",
            2.4,
            LineCap::Round,
            c(helmet).alpha(0.85),
        );
    base.linear_gradient(std::f32::consts::PI, [(0., c(space)), (0.55, c(hull)), (1., c(space))])
        .child(glow(0.5, 0.44, 0.44, 0.44, halo, 0.36, w, h))
        .child(layer(scene, w, h))
}

fn vid_push(base: El, w: f32, h: f32) -> El {
    let [ext, bounce, bokeh, frame, sil, cheek, cool] = artwork::VID_PUSH;
    let scene = Shape::new()
        // Outer tram carriage roof, sill & vertical window mullions
        .fill_svg("M0 0H320V26H0ZM0 198H320V232H0ZM96 0H110V232H96ZM268 0H282V232H268Z", c(frame))
        // Diagonal interior warm light bar pouring across window pane
        .fill_svg("M110 26H198L142 198H110Z", c(bounce).alpha(0.34))
        // Distant platform awning & warm illuminated carriage seats
        .fill_svg("M18 140H86V198H18ZM126 136H252V198H126Z", c(sil).alpha(0.82))
        .stroke_svg("M132 138H246", 3.2, LineCap::Round, c(cheek).alpha(0.55))
        // Vertical brushed-metal grab pole & cool glass reflection sheen
        .fill_svg("M212 26H219V198H212Z", c(cool).alpha(0.55))
        .stroke_svg("M34 38L52 130M152 34L178 148M244 40L258 118", 2.0, LineCap::Round, c(ON_MEDIA).alpha(0.16))
        // Atmospheric shoulder/collar silhouette backlit from the platform window
        .fill_svg(
            "M140 232C150 182 174 152 204 148C234 144 258 176 268 232Z",
            c(sil),
        )
        .stroke_svg(
            "M142 196C154 166 176 150 202 148",
            2.2,
            LineCap::Round,
            c(cheek).alpha(0.75),
        );
    base.linear_gradient(std::f32::consts::FRAC_PI_4, [(0., c(ext)), (0.55, c(bounce)), (1., c(ext))])
        .child(glow(0.18, 0.36, 0.14, 0.18, bokeh, 0.62, w, h))
        .child(glow(0.46, 0.32, 0.12, 0.16, cheek, 0.48, w, h))
        .child(glow(0.76, 0.40, 0.16, 0.22, bokeh, 0.45, w, h))
        .child(glow(0.32, 0.62, 0.10, 0.12, cool, 0.36, w, h))
        .child(layer(scene, w, h))
}

fn vid_act(base: El, w: f32, h: f32) -> El {
    let [teal, wash, streak, hair, skin, jacket] = artwork::VID_ACT;
    let scene = Shape::new()
        // Atmospheric carriage paneling, recessed doorway slit & vertical window dividers
        .fill_svg("M0 0H42V232H0ZM282 0H320V232H282Z", c(hair).alpha(0.68))
        .fill_svg("M148 16H172V188H148Z", c(wash).alpha(0.24))
        // Diagonal misty window light wash across teal interior
        .fill_svg("M42 0H124L198 232H74Z", c(streak).alpha(0.14))
        .fill_svg("M208 0H268L310 232H238Z", c(streak).alpha(0.10))
        // Hanging overhead straps & vertical handrail pole
        .fill_svg("M92 0H98V192H92ZM224 0H229V188H224Z", c(wash).alpha(0.45))
        .stroke_svg(
            "M66 26V58M128 26V52M194 26V56M252 26V54",
            1.8,
            LineCap::Round,
            c(streak).alpha(0.42),
        )
        // Subtle teal coat shoulder silhouette gazing toward doorway light
        .fill_svg(
            "M18 232C34 186 72 158 118 156C164 154 202 184 218 232Z",
            c(jacket).alpha(0.75),
        )
        .stroke_svg(
            "M42 188C72 162 104 156 138 158",
            2.2,
            LineCap::Round,
            c(skin).alpha(0.45),
        )
        // Fine diagonal rain streaks on window glass
        .stroke_svg(
            "M56 38L44 106M116 24L104 94M188 44L176 112M246 62L234 126",
            1.3,
            LineCap::Round,
            c(streak).alpha(0.32),
        );
    base.linear_gradient(std::f32::consts::FRAC_PI_2, [(0., c(wash)), (0.52, c(teal)), (1., c(hair))])
        .child(glow(0.50, 0.36, 0.24, 0.38, streak, 0.30, w, h))
        .child(glow(0.26, 0.42, 0.22, 0.30, wash, 0.26, w, h))
        .child(glow(0.72, 0.50, 0.20, 0.28, skin, 0.16, w, h))
        .child(layer(scene, w, h))
}

fn vid_rain(base: El, w: f32, h: f32) -> El {
    let [blue, mist, warm, cyan, shadow, lit, rain] = artwork::VID_RAIN;
    let scene = Shape::new()
        // Layered dark urban buildings & glowing vertical neon signboards
        .fill_svg("M0 0H76V154H0ZM244 0H320V162H244Z", c(shadow))
        .fill_svg("M14 26H34V82H14ZM44 48H62V112H44Z", c(cyan).alpha(0.52))
        .fill_svg("M258 32H278V98H258ZM286 58H304V116H286Z", c(warm).alpha(0.58))
        // Rain-slick asphalt street & converging gleaming steel tram tracks
        .fill_svg("M0 148H320V232H0Z", c(shadow).alpha(0.92))
        .stroke_svg(
            "M148 148L34 232M172 148L286 232M156 148L102 232M164 148L218 232",
            2.2,
            LineCap::Round,
            c(rain).alpha(0.42),
        )
        // Distant neon storefront puddle reflections shimmering vertically
        .stroke_svg(
            "M28 164V216M62 172V224M116 184V218M204 176V214M262 162V222M292 174V226",
            3.6,
            LineCap::Round,
            c(warm).alpha(0.32),
        )
        .stroke_svg(
            "M44 168V210M184 180V220M276 168V216",
            2.8,
            LineCap::Round,
            c(cyan).alpha(0.30),
        )
        // Distant approaching tram glow down center of tracks
        .fill_svg("M144 114H176V146H144Z", c(shadow))
        .fill_svg("M149 120H171V133H149Z", c(lit).alpha(0.88))
        // Diagonal falling rain streaks catching neon bounce
        .stroke_svg(
            "M26 14L12 78M84 22L68 96M136 10L122 80M218 18L202 92M164 116L148 188M94 136L80 208M244 128L230 202",
            1.3,
            LineCap::Round,
            c(rain).alpha(0.48),
        );
    base.linear_gradient(std::f32::consts::PI, [(0., c(blue)), (0.58, c(mist)), (1., c(shadow))])
        .child(glow(0.20, 0.36, 0.16, 0.22, cyan, 0.42, w, h))
        .child(glow(0.80, 0.34, 0.18, 0.24, warm, 0.46, w, h))
        .child(glow(0.50, 0.56, 0.22, 0.20, lit, 0.40, w, h))
        .child(glow(0.34, 0.26, 0.10, 0.12, warm, 0.54, w, h))
        .child(glow(0.66, 0.22, 0.10, 0.12, cyan, 0.48, w, h))
        .child(layer(scene, w, h))
}

fn vid_street(base: El, w: f32, h: f32) -> El {
    let [sky, bldg, road, glow_amber, flare, puddle] = artwork::VID_STREET;
    let scene = Shape::new()
        .fill_svg("M0 32H84V146H0ZM232 20H320V146H232Z", c(bldg))
        .fill_svg("M0 146H320V232H0Z", c(road))
        // Moving tram carriage angled along wet street
        .fill_svg("M86 58H212V150H86Z", c(bldg))
        .fill_svg("M96 72H128V110H96ZM136 72H168V110H136ZM176 72H204V110H176Z", c(glow_amber))
        .fill_svg("M106 130A6 6 0 1 1 105.9 130ZM190 130A6 6 0 1 1 189.9 130Z", c(flare))
        // Wet asphalt reflections
        .stroke_svg(
            "M100 162H128M168 164H202M82 184H142M164 190H236M44 210H116",
            3.2,
            LineCap::Round,
            c(glow_amber).alpha(0.45),
        )
        .stroke_svg(
            "M14 174H68M244 176H298M124 202H188",
            2.4,
            LineCap::Round,
            c(puddle).alpha(0.48),
        );
    base.linear_gradient(std::f32::consts::PI, [(0., c(sky)), (0.63, c(bldg)), (1., c(road))])
        .child(glow(0.48, 0.56, 0.34, 0.24, glow_amber, 0.38, w, h))
        .child(layer(scene, w, h))
}

fn vid_light(base: El, w: f32, h: f32) -> El {
    let [wall, shade, shaft, lip, bar, wood] = artwork::VID_LIGHT;
    let scene = Shape::new()
        // Empty carriage windows & mullions
        .fill_svg("M24 24H106V108H24ZM126 24H208V108H126ZM228 24H300V108H228Z", c(bar))
        // Sequential diagonal golden light shafts sweeping over seat backs
        .fill_svg("M24 24L96 24L168 232L82 232Z", c(shaft).alpha(0.32))
        .fill_svg("M126 24L198 24L276 232L188 232Z", c(shaft).alpha(0.24))
        // Row of curved seat backs
        .fill_svg("M20 124H110V182H20ZM130 124H220V182H130ZM240 124H320V182H240Z", c(shade))
        .fill_svg("M20 166H110V232H20ZM130 166H220V232H130ZM240 166H320V232H240Z", c(wood).alpha(0.5))
        .stroke_svg(
            "M28 124H102M138 124H212M248 124H308",
            4.2,
            LineCap::Round,
            c(lip).alpha(0.75),
        );
    base.linear_gradient(std::f32::consts::PI, [(0., c(wall)), (0.58, c(shade)), (1., c(bar))])
        .child(glow(0.36, 0.56, 0.28, 0.36, shaft, 0.24, w, h))
        .child(layer(scene, w, h))
}

fn vid_empty(base: El, w: f32, h: f32) -> El {
    let [sky, mist, canopy, tile, lantern, rail] = artwork::VID_EMPTY;
    let scene = Shape::new()
        // Overhead station canopy silhouette
        .fill_svg("M0 0H320V44L260 64H60L0 44Z", c(canopy))
        // Converging wet platform tiles
        .fill_svg("M0 156H320V232H0Z", c(tile))
        .stroke_svg("M160 126L20 232M160 126L300 232", 2.2, LineCap::Round, c(rail).alpha(0.72))
        .stroke_svg("M160 126L110 232M160 126L210 232", 1.4, LineCap::Round, c(mist).alpha(0.58))
        // Distant glowing tram centered down the track
        .fill_svg("M142 96H178V132H142Z", c(canopy))
        .fill_svg("M148 102H172V116H148Z", c(lantern))
        .fill_svg("M150 124A3 3 0 1 1 149.9 124ZM170 124A3 3 0 1 1 169.9 124Z", c(ON_MEDIA))
        // Hanging platform lanterns
        .fill_svg("M72 52A5 5 0 1 1 71.9 52ZM248 52A5 5 0 1 1 247.9 52Z", c(lantern))
        .stroke_svg("M62 174H82M238 174H258", 2.6, LineCap::Round, c(lantern).alpha(0.35));
    base.linear_gradient(std::f32::consts::PI, [(0., c(sky)), (0.55, c(mist)), (1., c(tile))])
        .child(glow(0.5, 0.48, 0.24, 0.24, lantern, 0.34, w, h))
        .child(glow(0.22, 0.24, 0.14, 0.16, lantern, 0.36, w, h))
        .child(glow(0.78, 0.24, 0.14, 0.16, lantern, 0.36, w, h))
        .child(layer(scene, w, h))
}
