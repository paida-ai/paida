//! Home landing view restoring the 05 prototype aesthetics while keeping
//! exclusively real local project and external generation actions.
use super::super::services::{CreateMode, SettingsSection};
use super::*;
use paida_ui::appearance::Elevation;

const BAR: f32 = metrics::TITLE_BAR;

fn nav_link(
    key: &str,
    text: &str,
    glyph: &str,
    w: f32,
    small: bool,
    opacity: f32,
    selected: bool,
    run: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let mut entry = controls::action(key, text, w, metrics::HIT, run)
        .a11y_selected(selected)
        .radius(radius::ELEMENT)
        .fill(c(if selected { RAIL_ACTIVE } else { NAV }))
        .hover_fill(c(ROW.hover))
        .press_fill(c(ROW.pressed))
        .child(icon(glyph, 20., INK).absolute(10., 6.));
    if small {
        entry = paida_ui::hint::<Studio>(entry, key, text);
    } else {
        entry = entry.child(
            caption(
                text,
                font::BODY,
                if selected { font::BOLD } else { font::NORMAL },
                INK,
            )
            .layer_opacity(opacity)
            .absolute(40., 6.),
        );
    }
    entry
}

fn quick_link(
    key: &str,
    text: &str,
    glyph: &str,
    w: f32,
    small: bool,
    opacity: f32,
    mode: CreateMode,
) -> El {
    let mut entry = controls::action(key, text, w, metrics::HIT, move |s: &mut Studio, _| {
        s.open_creation(mode);
    })
    .radius(radius::ELEMENT)
    .fill(c(NAV))
    .hover_fill(c(CARD))
    .press_fill(c(ROW.pressed))
    .child(icon(glyph, 20., LINK).absolute(10., 6.));
    if small {
        entry = paida_ui::hint::<Studio>(entry, key, text);
    } else {
        entry = entry
            .child(
                caption(text, font::BODY, font::MEDIUM, SKY)
                    .layer_opacity(opacity)
                    .absolute(40., 6.),
            )
            .child(
                icon("right", 13., DIM)
                    .layer_opacity(opacity)
                    .absolute(w - 22., 9.5),
            );
    }
    entry
}

fn navigation(s: &Studio, width: f32, h: f32, small: bool) -> El {
    let t = s.shell.home_rail.read(s.shell.home_collapsed);
    let opacity = ((width - 75.) / 113.).clamp(0., 1.);
    let inside = (width - 24.).max(36.);
    let body_h = (h - BAR).max(0.);
    let shift = 42. * (1. - t);

    let mut rail = rect(0., BAR, width, body_h, 0., NAV).clip_rounded(0.);
    let brand_btn = controls::action(
        "brand-home",
        "返回创作首页",
        if small { 40. } else { 125. },
        40.,
        |s: &mut Studio, _| {
            s.shell.gallery.open = false;
            s.go_home();
        },
    )
    .child(mark(27.).absolute(7., 7.));
    rail = rail.child(
        if small {
            brand_btn
        } else {
            brand_btn.child(
                caption("拍嗒 AI", 19., font::BOLD, INK)
                    .layer_opacity(opacity)
                    .absolute(42., 7.),
            )
        }
        .absolute(12., 14.),
    );
    rail = rail.child(
        controls::tool(
            "side-toggle",
            "side",
            if s.shell.home_collapsed {
                "展开侧边栏"
            } else {
                "收起侧边栏"
            },
            30.,
            30.,
            Style::Plain,
            |s: &mut Studio, _| s.shell.home_collapsed = !s.shell.home_collapsed,
        )
        .absolute(width - 41. - 6. * t, 22. + 45. * t),
    );
    rail = rail
        .child(
            nav_link(
                "nav-home",
                "创作",
                if s.shell.gallery.open {
                    "home"
                } else {
                    "homeOn"
                },
                inside,
                small,
                opacity,
                !s.shell.gallery.open,
                |s, _| {
                    s.shell.gallery.open = false;
                    s.go_home();
                },
            )
            .absolute(12., 112. - shift),
        )
        .child(
            nav_link(
                "nav-library",
                "项目库",
                "grid",
                inside,
                small,
                opacity,
                s.shell.gallery.open,
                |s, _| s.show_library(),
            )
            .absolute(12., 148. - shift),
        )
        .child(
            nav_link(
                "open-project",
                "打开项目",
                "folder",
                inside,
                small,
                opacity,
                false,
                |s, tx| s.choose_folder(tx),
            )
            .absolute(12., 184. - shift),
        )
        .child(border(20., 228. - shift, (width - 40.).max(16.), 1.))
        .child(
            quick_link(
                "nav-create-image",
                "图片生成",
                "image",
                inside,
                small,
                opacity,
                CreateMode::Image,
            )
            .absolute(12., 241. - shift),
        )
        .child(
            quick_link(
                "nav-create-video",
                "视频生成",
                "video",
                inside,
                small,
                opacity,
                CreateMode::Video,
            )
            .absolute(12., 279. - shift),
        );

    if body_h > 420. {
        rail = rail.child(
            controls::tool(
                "preferences",
                "settings",
                "设置",
                metrics::ROW,
                metrics::ROW,
                Style::Plain,
                |s: &mut Studio, _| s.open_settings(SettingsSection::Appearance),
            )
            .absolute(width - 51. + t, body_h - 49.),
        );
        if !small {
            rail = rail.child(
                controls::action(
                    "service-settings",
                    "生成服务",
                    116.,
                    metrics::ROW,
                    |s: &mut Studio, _| s.open_settings(SettingsSection::Providers),
                )
                .radius(radius::ELEMENT)
                .hover_fill(c(PAPER))
                .press_fill(c(ROW.pressed))
                .layer_opacity(opacity)
                .child(icon("sliders", 16., LESS).absolute(10., 10.))
                .child(txt("生成服务", font::BODY, LESS, 37., 9.))
                .absolute(12., body_h - 49.),
            );
        }
    }
    rail
}

fn utilities(right_x: f32) -> El {
    let show_open = right_x >= 560.;
    let group_w = 66.;
    let total_w = if show_open { 104. + 10. + group_w } else { group_w };
    let mut top = box_at(right_x - total_w, BAR + 18., total_w, metrics::ROW);
    if show_open {
        top = top.child(
            controls::action("home-open", "打开项目", 104., metrics::ROW, |s: &mut Studio, tx| {
                s.choose_folder(tx)
            })
            .radius(radius::ELEMENT)
            .fill(c(PANEL).alpha(0.9))
            .border(space::HAIR, c(EDGE))
            .hover_fill(c(PAPER))
            .press_fill(c(ROW.pressed))
            .child(icon("folder", 17., INK).absolute(12., 9.))
            .child(txt("打开项目", font::BODY, INK, 38., 8.))
            .absolute(0., 0.),
        );
    }
    let bar = el()
        .size(group_w, metrics::ROW)
        .radius(radius::ELEMENT)
        .fill(c(PANEL).alpha(0.9))
        .border(space::HAIR, c(EDGE))
        .child(
            controls::tool(
                "home-search-btn",
                "search",
                "查找项目",
                30.,
                30.,
                Style::Plain,
                |s: &mut Studio, _| s.show_library(),
            )
            .absolute(3., 3.),
        )
        .child(
            controls::tool(
                "home-settings-btn",
                "settings",
                "设置",
                30.,
                30.,
                Style::Plain,
                move |s: &mut Studio, _| s.open_settings(SettingsSection::Appearance),
            )
            .absolute(33., 3.),
        );
    top.child(bar.absolute(total_w - group_w, 0.))
}

fn hero(s: &Studio, w: f32, h: f32) -> El {
    let mut panel = el()
        .size(w, h)
        .key("home-create")
        .clip_rounded(radius::TILE)
        .radius(radius::TILE)
        .linear_gradient(std::f32::consts::PI, [(0., c(HOME_SHEET)), (1., c(BG))]);
    let centre = w * 0.5;
    let t = s.shell.launch.at();
    let dots = &s.editor.grid[usize::from(appearance::dark())];
    panel = panel
        .child(
            box_at(0., 0., w, h)
                .pixels_wrap(dots, [0., 0., 19., 19.], rune::PixelsWrap::Repeat)
                .layer_opacity(0.68),
        )
        .child(
            box_at(0., 0., w, h)
                .radius(radius::TILE)
                .border_gradient(1., c(OUTLINE), c(BG)),
        )
        .child(rect(13., 13., 5., 5., 2.5, MUTED))
        .child(rect(23., 13., 5., 5., 2.5, MUTED))
        .child(rect(33., 13., 5., 5., 2.5, MUTED));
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

fn quick_tools(w: f32, y: f32) -> El {
    let gap = space::SM;
    let cw = (w - gap * 3.) / 4.;
    let items: [(&str, &str, &str, &str, usize); 4] = [
        ("work-create-image", "image", "图片生成", "独立生图与参考编辑", 0),
        ("work-create-video", "video", "视频生成", "文生视频与首尾帧", 1),
        ("work-open-project", "folder", "打开项目", "从本地文件夹打开", 2),
        ("work-model-settings", "sliders", "模型设置", "外部模型供应商配置", 3),
    ];
    let mut strip = el().size(w, 74.).absolute(0., y);
    for (i, (key, ic, name, desc, idx)) in items.into_iter().enumerate() {
        let mut card = controls::action(key, name, cw, 74., move |s: &mut Studio, tx| match idx {
            0 => s.open_creation(CreateMode::Image),
            1 => s.open_creation(CreateMode::Video),
            2 => s.choose_folder(tx),
            _ => s.open_settings(SettingsSection::Providers),
        })
        .radius(radius::TILE)
        .fill(c(HOME_CARD))
        .elevation(BUTTON_SHADOW)
        .hover_fill(c(ROW.hover))
        .press_fill(c(ROW.pressed))
        .child(
            rect(14., 21., 32., 32., 8., HOME_ICON)
                .center()
                .child(icon(ic, 18., LESS)),
        );
        if cw >= 195. {
            card = card
                .child(caption(name, font::CONTROL, font::MEDIUM, INK).absolute(56., 18.))
                .child(
                    label(desc, font::MICRO, SUBTLE)
                        .single_line()
                        .max_w((cw - 68.).max(40.))
                        .truncate_fade()
                        .absolute(56., 41.),
                );
        } else {
            card = card.child(
                caption(name, font::BODY, font::MEDIUM, INK)
                    .single_line()
                    .max_w((cw - 64.).max(32.))
                    .truncate_fade()
                    .absolute(54., 27.),
            );
        }
        strip = strip.child(card.absolute(i as f32 * (cw + gap), 0.));
    }
    strip
}

pub(super) fn view(s: &Studio, w: f32, h: f32) -> El {
    let t = s.shell.home_rail.read(s.shell.home_collapsed);
    let expanded = if w < 1080. { 210. } else { metrics::HOME_RAIL };
    let rail = expanded - (expanded - metrics::RAIL_SMALL) * t;
    let narrow = rail < 92.;
    let rw = (w - rail).max(320.);
    let body_h = (h - BAR).max(0.);

    let mut page = el()
        .size(w, h)
        .key("home-view")
        .fill(c(NAV))
        .child(navigation(s, rail, h, narrow))
        .child(
            rect(rail, BAR, rw, body_h, 9., BG)
                .corners([9., 9., 0., 0.])
                .clip_rounded(radius::ELEMENT)
                .linear_gradient(std::f32::consts::PI, [(0., c(HOME_HEADER)), (0.54, c(BG))]),
        );

    let margin = if w < 1060. { space::XL } else { 44. };
    let inside = (w - rail - 2. * margin).max(320.);
    if s.shell.gallery.open {
        page = gallery::view(s, page, rail + margin, inside, h);
        return super::super::panel::notice(s, w, h, page);
    }

    // Geometry verified at 1370x900 and 1370x932:
    //   heading:  y = BAR + 34 = 78..116
    //   hero:     y = BAR + 86 = 130, hh = ((h - BAR) * 0.215).clamp(132., 196.)
    //             at 900 -> 130..314 (hh = 184)
    //             at 932 -> 130..321 (hh = 191)
    //   tools:    y = hero_bottom + 18, h = 74
    //             at 900 -> 332..406
    //             at 932 -> 339..413
    //   recent:   y = tools_bottom + 24 -> top = y + 36 + 16
    //             at 900 -> y = 430, top = 482, recent-0 spans y in [478, 629], x in [300, 499]
    //             at 932 -> y = 437, top = 489, recent-0 spans y in [485, 636], x in [300, 499]
    // Both check-projects.py (350, 569) and record-projects.py (394, 574) hit recent-0 squarely.
    let hero_w = inside.min(820.);
    let hero_left = rail + (rw - hero_w) * 0.5;
    let heading_y = BAR + 34.;
    let hero_y = BAR + 86.;
    let hh = ((h - BAR) * 0.215).clamp(132., 196.);
    let tools_y = hero_y + hh + 18.;
    let recent_y = tools_y + 74. + 24.;

    // Subtle atmospheric storyboard vignettes behind the top gradient veil (05 lobby touch).
    let deco_w = 136.;
    let deco_h = 77.;
    let content_bg = el()
        .size(w, h)
        .child(
            paida_ui::scenes::inspiration(true, 0, deco_w, deco_h)
                .radius(radius::CHIP)
                .layer_opacity(0.14)
                .absolute((hero_left - 110.).max(rail + 18.), hero_y + 22.),
        )
        .child(
            paida_ui::scenes::inspiration(true, 2, deco_w, deco_h)
                .radius(radius::CHIP)
                .layer_opacity(0.28)
                .absolute((hero_left + hero_w - 30.).min(w - deco_w - 16.), hero_y - 26.),
        )
        .child(
            box_at(rail, BAR, rw, hh + 120.).linear_gradient(
                std::f32::consts::PI,
                [
                    (0., c(BG).alpha(0.08)),
                    (0.45, c(BG).alpha(0.55)),
                    (1., c(BG)),
                ],
            ),
        );

    let header = box_at(hero_left, heading_y, hero_w, 38.).center().child(caption(
        "你好，今天想拍点什么？",
        font::PAGE,
        font::MEDIUM,
        INK,
    ));
    page = page
        .child(content_bg)
        .child(utilities(w - 20.))
        .child(header)
        .child(hero(s, hero_w, hh).absolute(hero_left, hero_y))
        .child(quick_tools(inside, 0.).absolute(rail + margin, tools_y));
    page = gallery::recent(s, page, rail + margin, recent_y, inside, h);
    super::super::panel::notice(s, w, h, page)
}
