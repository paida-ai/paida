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
    let subject = Shape::new()
        // Sweeping dark editorial hair waves framing the shoulders
        .fill_svg(
            "M120 14C86 24 72 64 78 96C83 122 96 138 118 144C142 151 174 148 190 120C205 94 202 42 178 18C162 4 138 8 120 14Z",
            c(hair),
        )
        .fill_svg(
            "M118 20C96 34 90 66 98 92C105 114 128 130 152 126C174 122 184 96 180 68C176 42 154 14 118 20Z",
            c(glint).alpha(0.55),
        )
        // Neck & sunlit jawline profile
        .fill_svg(
            "M148 114L178 118L192 172L144 176L146 132Z",
            c(skin),
        )
        .fill_svg(
            "M142 42C122 48 114 70 118 92C122 114 138 128 158 128C176 128 188 112 189 88C190 60 168 34 142 42Z",
            c(skin),
        )
        .fill_svg(
            "M122 68C128 48 150 38 168 44C150 48 134 62 128 84C123 102 132 118 146 125C124 120 114 96 122 68Z",
            c(deep).alpha(0.26),
        )
        // Cobalt tailored blazer sweeping across lower frame
        .fill_svg(
            "M72 232C82 188 114 152 156 146C198 140 248 162 284 232Z",
            c(coat),
        )
        .fill_svg(
            "M92 232C110 190 138 160 168 154L198 192L162 232Z",
            c(coat_hi),
        )
        .stroke_svg(
            "M148 150L188 184L228 166M146 106L150 116",
            2.2,
            LineCap::Round,
            c(bright).alpha(0.75),
        )
        // Subtle editorial hair wisps & earring glint
        .stroke_svg(
            "M96 60C82 78 86 104 102 118M174 26C194 42 198 72 190 96",
            2.6,
            LineCap::Round,
            c(hair),
        )
        .stroke_svg(
            "M124 102L119 116M116 112L126 112",
            1.6,
            LineCap::Round,
            c(ON_MEDIA).alpha(0.85),
        );
    base.linear_gradient(
        std::f32::consts::FRAC_PI_4,
        [(0., c(bg)), (0.55, c(bright)), (1., c(deep))],
    )
    .child(glow(0.32, 0.25, 0.42, 0.42, bright, 0.55, w, h))
    .child(glow(0.82, 0.72, 0.35, 0.38, deep, 0.48, w, h))
    .child(layer(subject, w, h))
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
        // Outer tram roof & vertical window divider
        .fill_svg("M0 0H320V28H0ZM108 0H120V232H108Z", c(frame))
        // Character turning toward warm window light
        .fill_svg(
            "M158 46C124 46 102 74 102 108C102 140 118 162 138 166L108 232H238L222 172C212 148 206 136 206 112C206 72 190 46 158 46Z",
            c(sil),
        )
        .fill_svg(
            "M138 72C126 88 128 118 144 138C158 152 178 146 184 126C190 104 182 72 158 66C148 64 142 66 138 72Z",
            c(cheek).alpha(0.85),
        )
        .stroke_svg(
            "M144 136Q158 148 174 136",
            1.6,
            LineCap::Round,
            c(frame).alpha(0.45),
        )
        .stroke_svg("M24 38V200M286 42V196", 3., LineCap::Round, c(cool).alpha(0.28));
    base.linear_gradient(std::f32::consts::FRAC_PI_4, [(0., c(ext)), (0.55, c(bounce)), (1., c(ext))])
        .child(glow(0.22, 0.42, 0.16, 0.22, bokeh, 0.5, w, h))
        .child(glow(0.82, 0.36, 0.18, 0.24, bokeh, 0.42, w, h))
        .child(glow(0.56, 0.52, 0.25, 0.26, cheek, 0.35, w, h))
        .child(layer(scene, w, h))
}

fn vid_act(base: El, w: f32, h: f32) -> El {
    let [teal, wash, streak, hair, skin, jacket] = artwork::VID_ACT;
    let scene = Shape::new()
        // Soft vertical glass sheen streaks
        .fill_svg("M26 0H66V232H26ZM268 0H300V232H268Z", c(streak).alpha(0.16))
        // Teal jacket shoulders
        .fill_svg(
            "M118 232C132 184 162 156 208 154C254 152 288 182 308 232Z",
            c(jacket),
        )
        // Downcast profile silhouette with warm skin bounce
        .fill_svg(
            "M192 26C152 28 128 60 128 98C128 134 148 156 178 160C208 164 238 148 242 110C246 66 226 24 192 26Z",
            c(hair),
        )
        .fill_svg(
            "M158 76C146 92 146 126 164 144C182 158 206 150 212 128C218 106 208 78 182 74Z",
            c(skin).alpha(0.88),
        )
        // Short bangs draping softly over brow
        .fill_svg(
            "M136 60Q168 48 204 68Q184 80 144 84Z",
            c(hair),
        )
        .stroke_svg(
            "M166 112Q176 118 186 114",
            1.8,
            LineCap::Round,
            c(hair).alpha(0.8),
        );
    base.linear_gradient(std::f32::consts::FRAC_PI_2, [(0., c(wash)), (0.52, c(teal)), (1., c(hair))])
        .child(glow(0.32, 0.42, 0.30, 0.42, streak, 0.34, w, h))
        .child(layer(scene, w, h))
}

fn vid_rain(base: El, w: f32, h: f32) -> El {
    let [blue, mist, warm, cyan, shadow, lit, rain] = artwork::VID_RAIN;
    let scene = Shape::new()
        // Close-up profile lit from left neon avenue
        .fill_svg(
            "M208 26C174 36 164 78 176 110C184 134 202 150 220 156L208 232H320V20C274 10 236 16 208 26Z",
            c(shadow),
        )
        .fill_svg(
            "M184 64C174 86 178 122 200 140C214 148 234 142 238 120C242 96 226 60 198 58Z",
            c(lit).alpha(0.9),
        )
        // Diagonal rain streaks sweeping across the glass
        .stroke_svg(
            "M18 16L6 78M68 28L52 104M122 8L108 76M156 122L142 192M94 144L82 214M38 134L22 208",
            1.3,
            LineCap::Round,
            c(rain).alpha(0.45),
        );
    base.linear_gradient(std::f32::consts::FRAC_PI_2, [(0., c(blue)), (0.48, c(mist)), (1., c(shadow))])
        .child(glow(0.18, 0.48, 0.14, 0.18, warm, 0.72, w, h))
        .child(glow(0.36, 0.28, 0.11, 0.14, cyan, 0.65, w, h))
        .child(glow(0.46, 0.66, 0.16, 0.20, warm, 0.56, w, h))
        .child(glow(0.12, 0.22, 0.10, 0.12, cyan, 0.52, w, h))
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
