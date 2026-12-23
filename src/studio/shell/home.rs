use super::*;
use paida_ui::appearance::Elevation;

const BAR: f32 = metrics::TITLE_BAR;

fn link(
    key: &str,
    text: &str,
    glyph: &str,
    w: f32,
    selected: bool,
    run: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    controls::action(key, text, w, metrics::ROW, run)
        .a11y_selected(selected)
        .radius(radius::ELEMENT)
        .fill(c(if selected { RAIL_ACTIVE } else { NAV }))
        .hover_fill(c(ROW.hover))
        .press_fill(c(ROW.pressed))
        .child(icon(glyph, 20., INK).absolute(space::SM, space::XS))
        .child(
            caption(
                text,
                font::CONTROL,
                if selected { font::BOLD } else { font::NORMAL },
                INK,
            )
            .absolute(44., space::XS),
        )
}

fn navigation(s: &Studio, width: f32, h: f32) -> El {
    let inside = width - space::XL;
    rect(0., BAR, width, h - BAR, 0., NAV)
        .child(mark(26.).absolute(space::LG, 22.))
        .child(title("拍嗒 AI", font::TITLE, 55., 22.))
        .child(
            link(
                "nav-home",
                "创作",
                if s.shell.gallery.open {
                    "home"
                } else {
                    "homeOn"
                },
                inside,
                !s.shell.gallery.open,
                |s, _| {
                    s.shell.gallery.open = false;
                    s.go_home()
                },
            )
            .absolute(space::SM, 72.),
        )
        .child(
            link(
                "nav-library",
                "项目库",
                "grid",
                inside,
                s.shell.gallery.open,
                |s, _| s.show_library(),
            )
            .absolute(space::SM, 114.),
        )
        .child(
            link(
                "open-project",
                "打开项目",
                "folder",
                inside,
                false,
                |s, tx| s.choose_folder(tx),
            )
            .absolute(space::SM, 156.),
        )
        .child(border(space::LG, 204., width - 40., 1.))
        .child(
            link(
                "nav-create-image",
                "图片生成",
                "image",
                inside,
                false,
                |s, _| s.open_creation(super::super::services::CreateMode::Image),
            )
            .absolute(space::SM, 218.),
        )
        .child(
            link(
                "nav-create-video",
                "视频生成",
                "video",
                inside,
                false,
                |s, _| s.open_creation(super::super::services::CreateMode::Video),
            )
            .absolute(space::SM, 260.),
        )
        .child(border(space::LG, 308., width - 40., 1.))
        .child(
            link(
                "service-settings",
                "模型供应商",
                "model",
                inside,
                false,
                |s, _| s.open_settings(super::super::services::SettingsSection::Providers),
            )
            .absolute(space::SM, 322.),
        )
        .child(
            link(
                "preferences",
                "设置",
                "settings",
                inside,
                false,
                |s, _| s.open_settings(super::super::services::SettingsSection::Appearance),
            )
            .absolute(space::SM, h - BAR - 56.),
        )
}

fn hero(s: &Studio, w: f32, h: f32) -> El {
    let mut panel = el()
        .size(w, h)
        .key("home-create")
        .fill(c(HOME_SHEET))
        .clip_rounded(radius::PANEL)
        .radius(radius::PANEL)
        .border(1., c(EDGE_SOFT));
    let centre = w * 0.5;
    let t = s.shell.launch.at();
    let dots = &s.editor.grid[usize::from(appearance::dark())];
    panel = panel.child(
        box_at(0., 0., w, h)
            .pixels_wrap(dots, [0., 0., 19., 19.], rune::PixelsWrap::Repeat)
            .layer_opacity(0.66),
    );
    let space_for_art = (centre - 110.).max(110.);
    let fw = (space_for_art * 0.52).min(0.79 * h);
    let fh = fw * 9. / 16.;
    for (index, reversed) in [false, true].into_iter().enumerate() {
        let sign = if reversed { 1. } else { -1. };
        let dist = 110. + space_for_art * 0.48 + 8. * t;
        let x = centre + sign * dist - fw * 0.5;
        let y = (h - fh) * 0.5 + sign * (7. + t * 4.);
        let card = welcome::landscape(reversed, fw, fh, radius::ELEMENT)
            .key(format!("scene-art-{index}"))
            .layer_opacity(0.87 + 0.13 * t)
            .rotate(sign * (0.055 + 0.082 * t))
            .scale(1. + 0.045 * t)
            .elevation(BUTTON_SHADOW);
        let edge = centre + sign * 72.;
        let near = centre + sign * (dist - fw * 0.5 + 1.);
        let curve = format!(
            "M{edge} {} C{} {} {} {} {near} {}",
            h * 0.5,
            edge + sign * 25.,
            h * 0.5,
            near - sign * 23.,
            y + fh * 0.5,
            y + fh * 0.5
        );
        let stroke = rune::Shape::new().stroke_svg(
            &curve,
            1.3,
            rune::LineCap::Round,
            c(WIRE.mix(BLUE, t)).alpha(0.45 + 0.36 * t),
        );
        panel = panel
            .child(
                rune::canvas(stroke.view_box(w, h))
                    .size(w, h)
                    .absolute(0., 0.),
            )
            .child(card.absolute(x, y));
    }
    panel.child(
        controls::action(
            "new-canvas",
            "新建画布",
            146.,
            52.,
            |s: &mut Studio, _| s.create_workspace(),
        )
        .on_hover_change(|s: &mut Studio, over, tx| {
            s.shell.launch_hover = over;
            tx.instant();
        })
        .fill(c(ACTION.normal))
        .radius(26.)
        .hover_fill(c(ACTION.hover))
        .press_fill(c(ACTION.pressed))
        .press_scale(duration::PRESS_SCALE)
        .elevation(BUTTON_SHADOW)
        .child(icon("pluscircle", 24., ON_PRIMARY).absolute(19., 14.))
        .child(caption("新建画布", font::SECTION, font::BOLD, ON_PRIMARY).absolute(53., 14.))
        .absolute(centre - 73., h / 2. - 26.),
    )
}

pub(super) fn view(s: &Studio, w: f32, h: f32) -> El {
    let rail = if w < 1060. { 196. } else { metrics::HOME_RAIL };
    let mut page = el()
        .size(w, h)
        .key("home-view")
        .fill(c(BG))
        .child(navigation(s, rail, h));
    let margin = if w < 1060. { space::XL } else { 44. };
    let inside = w - rail - 2. * margin;
    if s.shell.gallery.open {
        page = gallery::view(s, page, rail + margin, inside, h);
        return super::super::panel::notice(s, w, h, page);
    }
    let width = (w - rail - 80.).min(920.);
    let left = (w + rail - width) * 0.5;
    let top = BAR + ((h - BAR) * 0.13).clamp(42., 126.);
    let hh = ((h - BAR) * 0.245).clamp(130., 230.);
    let header = box_at(left, top, width, 40.).center().child(caption(
        "你好，今天想拍点什么？",
        font::PAGE,
        font::BOLD,
        INK,
    ));
    page = page
        .child(header)
        .child(hero(s, width, hh).absolute(left, top + 74.));
    let y = top + 74. + hh + space::XXL;
    page = gallery::recent(s, page, rail + margin, y, inside, h);
    super::super::panel::notice(s, w, h, page)
}
