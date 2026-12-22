use super::*;
use paida_ui::appearance::Elevation;
use rune::Cursor;

const BAR: f32 = metrics::TITLE_BAR;

pub(super) fn strip(s: &Studio, w: f32, x: f32) -> El {
    let home = s.shell.home_visible;
    let mut strip = tabs::strip(w).child(
        controls::tool(
            "fixed-home",
            "home",
            "首页",
            metrics::HIT,
            metrics::HIT,
            Style::Plain,
            |s: &mut Studio, _| s.go_home(),
        )
        .role("tab")
        .a11y_selected(home)
        .fill(c(if home { PAPER } else { TAB.normal }))
        .absolute(x, 6.),
    );
    let mut pos = x + 44.;
    if s.session.storage.project.is_some() {
        let name = s.project_title();
        let tw = (name.chars().count() as f32 * 13. + 68.).clamp(135., 246.);
        let hover = s.shell.over_tab;
        let fg = if !home || hover { INK } else { LESS };
        let mut tab = tabs::tab("current-project", &name, pos, tw, !home, hover)
            .on_hover_change(|s: &mut Studio, over, tx| {
                s.shell.over_tab = over;
                tx.instant();
            })
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                s.shell.home_visible = false;
                s.shell.hints.clear();
                tx.instant();
            })
            .child(icon("frame", 16., fg).absolute(9., 8.))
            .child(
                box_at(30., 0., tw - 58., metrics::HIT).center_y().child(
                    caption(
                        &name,
                        font::BODY,
                        if home { font::NORMAL } else { font::MEDIUM },
                        fg,
                    )
                    .max_w(tw - 58.)
                    .single_line()
                    .truncate_fade(),
                ),
            );
        if hover {
            tab = tab.child(
                controls::tool(
                    "close-project",
                    "close",
                    "关闭项目",
                    21.,
                    21.,
                    Style::Plain,
                    |s: &mut Studio, _| {
                        if let Err(e) = s.close_project() {
                            s.session.jobs.note(e)
                        }
                    },
                )
                .absolute(tw - 26., 5.5),
            );
        } else if home {
            strip = strip.child(border(pos - 4., 16., 1., 12.));
        }
        strip = strip.child(tab);
        pos += tw + space::SM;
    }
    strip.child(
        controls::tool(
            "tab-create",
            "add",
            "新建画布",
            metrics::HIT,
            metrics::HIT,
            Style::Plain,
            |s: &mut Studio, _| s.create_workspace(),
        )
        .absolute(pos, 6.),
    )
}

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

fn navigation(width: f32, h: f32) -> El {
    let inside = width - space::XL;
    rect(0., BAR, width, h - BAR, 0., NAV)
        .child(mark(26.).absolute(space::LG, 22.))
        .child(title("拍嗒 AI", font::TITLE, 55., 22.))
        .child(
            link("nav-home", "创作", "home", inside, true, |s, _| {
                s.go_home()
            })
            .absolute(space::SM, 72.),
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
            .absolute(space::SM, 114.),
        )
        .child(border(space::LG, 166., width - 40., 1.))
        .child(
            link(
                "service-settings",
                "生成服务",
                "sliders",
                inside,
                false,
                |s, _| s.configure(),
            )
            .absolute(space::SM, 182.),
        )
        .child(
            link(
                "preferences",
                "设置",
                "settings",
                inside,
                false,
                |s, _| s.shell.preferences = true,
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
        .child(navigation(rail, h));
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
    page = page.child(title("最近项目", font::SECTION, left, y));
    let mut rows = rune::col()
        .key("recent-projects")
        .absolute(left, y + 40.)
        .size(width, (h - y - 64.).max(66.))
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .gap(space::XS)
        .clip_rounded(radius::MENU);
    if s.shell.recent.is_empty() {
        rows = rows.child(
            controls::action(
                "browse-project",
                "打开已有项目",
                width,
                70.,
                |s: &mut Studio, tx| s.choose_folder(tx),
            )
            .radius(radius::MENU)
            .fill(c(HOME_CARD))
            .hover_fill(c(ROW.hover))
            .child(icon("folder", 21., LESS).absolute(space::LG, 24.))
            .child(txt("打开已有项目", font::CONTROL, INK, 56., 15.))
            .child(txt(
                "从本机选择拍嗒项目文件夹",
                font::CAPTION,
                MUTED,
                56.,
                38.,
            ))
            .child(icon("right", 16., SUBTLE).absolute(width - 36., 27.)),
        );
    }
    for (i, path) in s.shell.recent.iter().enumerate() {
        let active = &s.session.root == path;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let target = path.clone();
        let mut line = controls::action(
            format!("recent-{i}"),
            format!("打开 {name}"),
            width,
            72.,
            move |s: &mut Studio, _| {
                if let Err(e) = s.begin_open(target.clone()) {
                    s.session.jobs.note(e)
                }
            },
        )
        .radius(radius::MENU)
        .shrink_by(0.)
        .fill(c(HOME_CARD))
        .cursor(Cursor::Pointer)
        .hover_fill(c(ROW.hover))
        .press_fill(c(ROW.pressed))
        .child(
            rect(space::MD, space::MD, 40., 40., radius::CONTROL, HOME_ICON)
                .center()
                .child(icon("frame", 21., BLUE)),
        )
        .child(
            txt(name.as_ref(), font::CONTROL, INK, 70., 14.)
                .single_line()
                .max_w(width - 190.)
                .truncate_fade(),
        )
        .child(
            txt(path.display().to_string(), font::CAPTION, MUTED, 70., 39.)
                .single_line()
                .max_w(width - 146.)
                .truncate_fade(),
        )
        .child(icon("right", 16., SUBTLE).absolute(width - 38., 28.));
        if active {
            line = line.child(txt("已打开", font::CAPTION, BLUE, width - 96., 27.))
        }
        rows = rows.child(line);
    }
    super::super::panel::notice(s, w, h, page.child(rows))
}
