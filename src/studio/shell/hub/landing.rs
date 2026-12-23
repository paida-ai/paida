//! The reference geometry lives with the 05 review, not in a second mock app.
use super::*;
use paida_ui::{
    appearance::Elevation,
    landing::{Layout, audio_hint, folder_illustration},
};
use rune::Color;
pub(super) fn dots(s: &Studio, w: f32, h: f32, spacing: f32) -> El {
    el().size(w, h).pixels_wrap(
        &s.editor.grid[usize::from(appearance::dark())],
        [0., 0., spacing, spacing],
        rune::PixelsWrap::Repeat,
    )
}
pub(in crate::studio::shell) fn creative(s: &Studio, w: f32, h: f32) -> (El, f32) {
    let Layout {
        scale,
        y,
        ph,
        pw,
        fx,
        prompt_w,
        skills_y,
        tools_y,
        th,
        history_y,
    } = Layout::new(w, h);
    let bottom = history_y + gallery::recent_height(s, w);
    let mut body = el().size(w, bottom);
    let sides = [
        (4, fx - 190., y - 35., 136., 77.),
        (0, fx + pw - 50., y - 60., 137., 77.),
        (4, fx + pw - 30., y + ph - 96., 146., 82.),
    ];
    if w > 810. {
        for (i, (a, x, top, ww, hh)) in sides.into_iter().enumerate() {
            let opacity = if i == 0 { 0.06 } else { 0.42 };
            body = body.child(
                s.poster_art(a, ww, hh, radius::CHIP)
                    .absolute(x, top)
                    .layer_opacity(opacity),
            );
        }
        body = body.child(audio_hint(fx - 200., y + 59.)).child(
            box_at(0., y - 120., w, ph + 150.).linear_gradient(
                std::f32::consts::PI,
                [
                    (0., c(BG)),
                    (0.27, c(BG).alpha(0.18)),
                    (0.67, c(BG).alpha(0.23)),
                    (1., c(BG)),
                ],
            ),
        );
    }
    body = body.child(box_at(0., y - 67., w, 38.).center().child(caption(
        "你好，今天想拍点什么？",
        font::PAGE,
        font::MEDIUM,
        INK,
    )));
    let panel = box_at(fx, y, pw, ph)
        .radius(radius::TILE)
        .clip_rounded(radius::TILE)
        .gradient(c(HOME_SHEET), c(BG))
        .child(dots(s, pw, ph, 19.).absolute(0., 0.).layer_opacity(0.73))
        .child(
            box_at(0., 0., pw, ph)
                .radius(radius::TILE)
                .border_gradient(1., c(OUTLINE), c(BG))
                .gradient(Color::TRANSPARENT, c(BG)),
        )
        .child(rect(13., 13., 5., 5., 2.5, MUTED))
        .child(rect(23., 13., 5., 5., 2.5, MUTED))
        .child(rect(33., 13., 5., 5., 2.5, MUTED))
        .child(
            controls::action(
                "new-canvas",
                "新建画布",
                136.,
                52.,
                |s: &mut Studio, _| s.create_workspace(),
            )
            .radius(26.)
            .fill(c(LAYER))
            .border(1., c(OUTLINE))
            .hover(c(HOVER))
            .press(c(ROW.pressed))
            .press_scale(duration::PRESS_SCALE)
            .child(
                rect(15., 14., 24., 24., 12., INK)
                    .center()
                    .child(icon("add", 16., ON_PRIMARY)),
            )
            .child(title("新建画布", font::SECTION, 49., 14.))
            .absolute((pw - 136.) / 2., 38. + 38. * scale),
        )
        .child(compose(s, prompt_w).absolute((pw - prompt_w) / 2., ph - 56.));
    let body = body
        .child(panel)
        .child(skills(w, skills_y, false))
        .child(quick_tools(s, w, th).absolute(0., tools_y));
    (gallery::recent(s, body, 0., history_y, w, bottom), bottom)
}

fn compose(s: &Studio, w: f32) -> El {
    let hub = &s.shell.hub;
    let mut field = el()
        .size(w, 52.)
        .fill(c(HOME_INPUT))
        .elevation(BUTTON_SHADOW)
        .border(
            space::HAIR,
            c(if hub.idea.focused { EDGE_STRONG } else { EDGE }),
        )
        .radius(radius::TILE);
    let x = if let Some(pic) = &hub.asset {
        field = field.child(pic.remove_button(s, Source::Home).absolute(9., 11.));
        56.
    } else {
        16.
    };
    let ready = !hub.idea.text.trim().is_empty() || hub.asset.is_some();
    field
        .child(
            controls::edit(
                "idea",
                &hub.idea,
                |s: &mut Studio| &mut s.shell.hub.idea,
                "输入想法、剧本，和导演助手一起创作",
                w - x - 92.,
                26.,
                font::CONTROL,
            )
            .on_submit(|s: &mut Studio, tx| {
                s.start_idea(Source::Home);
                tx.instant()
            })
            .absolute(x, 16.),
        )
        .child(
            controls::tool(
                "ref-home",
                "at",
                "引用本机素材",
                30.,
                30.,
                Style::Plain,
                |s: &mut Studio, _| s.show_dialog(Dialog::Pick(Source::Home)),
            )
            .absolute(w - 85., 11.),
        )
        .child(
            super::send("send-idea", "新建画布并保存创作想法", ready, Source::Home)
                .absolute(w - 43., 10.),
        )
}

pub(super) fn skills(w: f32, y: f32, drama: bool) -> El {
    let (indexes, source) = if drama {
        ([0, 2, 1, 4], Source::Drama)
    } else {
        ([0, 1, 2, 3], Source::Home)
    };
    let width = ((w - 144.) / 4.).clamp(82., 112.);
    let total = width * 4. + 144.;
    let mut strip = box_at((w - total) / 2., y, total, metrics::ROW);
    let mut x = 0.;
    for i in indexes {
        let name = SKILLS[i];
        let iw = width + if i == 1 { 20. } else { 0. };
        let button = controls::action(
            format!("home-skill-{i}"),
            name,
            iw,
            metrics::ROW,
            move |s: &mut Studio, tx| s.prompt_skill(source, i, tx),
        );
        strip = strip.child(chip(button, format!("/  {name}")).absolute(x, 0.));
        x += iw + space::XS;
    }
    let button = controls::action(
        "skills-all",
        "更多技能",
        92.,
        metrics::ROW,
        move |s: &mut Studio, _| s.show_dialog(Dialog::Skills(source)),
    );
    strip.child(chip(button, "更多技能  〉".into()).absolute(x, 0.))
}
fn chip(button: El, name: String) -> El {
    button
        .radius(metrics::ROW / 2.)
        .border(space::HAIR, c(EDGE_SOFT))
        .fill(c(NAV))
        .hover(c(PAPER))
        .press(c(ROW.pressed))
        .center()
        .child(label(name, font::CAPTION, INK))
}
fn quick_tools(s: &Studio, w: f32, h: f32) -> El {
    let side = h.min(w * 0.21);
    let mut strip = el().size(w, h);
    let folder = controls::action(
        "local-folder",
        "关联本地文件夹",
        side,
        h,
        |s: &mut Studio, tx| s.link_folder(Source::Home, tx),
    )
    .gradient(c(BG), c(MENU))
    .hover(c(CARD))
    .child(dots(s, side, h, 15.).absolute(0., 0.).layer_opacity(0.65))
    .border(1., c(EDGE))
    .child(
        center(
            if s.shell.hub.files.root.is_none() {
                "关联本地文件夹"
            } else {
                "本地素材文件夹"
            },
            font::LEAD,
            INK,
            side,
            24.,
        )
        .absolute(0., h * 0.10),
    )
    .child(
        center(
            if side > 175. {
                "直连文件夹、素材随取即用"
            } else {
                "素材随取即用"
            },
            font::CAPTION,
            LESS,
            side,
            20.,
        )
        .absolute(0., h * 0.24),
    )
    .child(
        folder_illustration().absolute((side - 71.) / 2., h * 0.53 - 4. * s.shell.hub.reveal(12)),
    );
    strip = strip.child(hover(folder.press(c(ROW.pressed)), 12).absolute(0., 0.));
    for x in [0., side] {
        for y in [0., h] {
            strip = strip.child(rect(x - 1.8, y - 1.8, 3.6, 3.6, 2., LESS));
        }
    }
    let gap = if w < 900. { 12. } else { 20. };
    let cw = (w - side - gap - 24.) / 3.;
    let ch = (h - 12.) / 2.;

    for (i, key) in [
        "work-create-image",
        "work-create-video",
        "work-sound",
        "work-retouch",
        "work-scene",
        "work-shots",
    ]
    .into_iter()
    .enumerate()
    {
        strip = strip.child(small_card(s, key, i, cw, ch).absolute(
            side + gap + (i % 3) as f32 * (cw + space::SM),
            (i / 3) as f32 * (ch + space::SM),
        ));
    }
    strip
}

pub(in crate::studio::shell) fn small_card(s: &Studio, key: &str, i: usize, w: f32, h: f32) -> El {
    let (tool, ic, name, hint) = TOOLS[i];
    let badge = (h - 44.).clamp(22., 32.);
    let top = (h * 0.14).clamp(7., 12.);
    let baseline = if h > 78. { h - 35. } else { h - 30. };
    let prefix = 20. + font::CONTROL * name.chars().count() as f32;
    let t = s.shell.hub.reveal(i);
    let mut card = controls::action(key, name, w, h, move |s: &mut Studio, tx| {
        s.choose_tool(tool, tx)
    })
    .radius(radius::TILE)
    .fill(c(HOME_CARD))
    .elevation(BUTTON_SHADOW)
    .hover(c(ROW.hover))
    .press(c(ROW.pressed))
    .press_scale(duration::PRESS_SCALE)
    .child(
        rect(14., top - 2. * t, badge, badge, radius::ELEMENT, HOME_ICON)
            .center()
            .child(icon(
                ic,
                metrics::TOOL_ICON + t,
                if t > 0.45 { INK } else { LESS },
            )),
    )
    .child(caption(name, font::CONTROL, font::MEDIUM, INK).absolute(14., baseline));
    if w >= prefix + hint.chars().count() as f32 * font::BODY + 10. {
        card = card.child(txt(hint, font::BODY, SUBTLE, prefix, baseline + 1.));
    }
    hover(card, i)
}
