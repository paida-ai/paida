//! Home landing view restoring the 05 prototype aesthetics while keeping
//! exclusively real local project and external generation actions.
use super::super::services::{CreateMode, SettingsSection};
use super::*;
use hub::Section;
use rune::row;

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
        .press_fill(c(ROW.pressed));
    if small {
        entry = entry.center().child(icon(glyph, 20., INK));
        entry = paida_ui::hint::<Studio>(entry, key, text);
    } else {
        entry = entry.child(
            row()
                .size(w, metrics::HIT)
                .px(10.)
                .gap(10.)
                .items_center()
                .child(icon(glyph, 20., INK))
                .child(
                    caption(
                        text,
                        font::BODY,
                        if selected { font::BOLD } else { font::NORMAL },
                        INK,
                    )
                    .layer_opacity(opacity),
                ),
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
    .press_fill(c(ROW.pressed));
    if small {
        entry = entry.center().child(icon(glyph, 20., LINK));
        entry = paida_ui::hint::<Studio>(entry, key, text);
    } else {
        entry = entry.child(
            row()
                .size(w, metrics::HIT)
                .px(10.)
                .gap(10.)
                .items_center()
                .child(icon(glyph, 20., LINK))
                .child(caption(text, font::BODY, font::MEDIUM, SKY).layer_opacity(opacity))
                .child(el().grow(1.))
                .child(icon("right", 13., DIM).layer_opacity(opacity)),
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
        |s: &mut Studio, _| s.dashboard(Section::Create),
    )
    .child(mark(27.).absolute(7., 7.));
    rail = rail.child(
        if small {
            brand_btn
        } else {
            brand_btn.child(
                caption("拍嗒 AI", font::BRAND, font::BOLD, INK)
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
    let page = s.shell.hub.section;
    let library = s.shell.gallery.open;
    for (key, name, ic, section, y) in [
        ("nav-home", "创作", "home", Section::Create, 112.),
        ("nav-explore", "探索", "compass", Section::Explore, 148.),
        ("nav-tools", "AI 工具", "toolkit", Section::Tools, 184.),
        ("nav-library", "资产和主体", "folder", Section::Create, 220.),
    ] {
        let shelf = key == "nav-library";
        let selected = if shelf {
            library
        } else {
            !library && page == section
        };
        let glyph = if selected && ic == "home" {
            "homeOn"
        } else {
            ic
        };
        rail = rail.child(
            nav_link(
                key,
                name,
                glyph,
                inside,
                small,
                opacity,
                selected,
                move |s, _| {
                    if shelf {
                        s.show_library()
                    } else {
                        s.dashboard(section)
                    }
                },
            )
            .absolute(space::SM, y - shift),
        );
    }
    for y in [262., 351.] {
        rail = rail.child(border(space::LG, y - shift, width - 40., space::HAIR));
    }
    for (i, (key, name, ic, mode)) in [
        ("nav-create-image", "图片生成", "image", CreateMode::Image),
        ("nav-create-video", "视频生成", "video", CreateMode::Video),
    ]
    .into_iter()
    .enumerate()
    {
        rail = rail.child(
            quick_link(key, name, ic, inside, small, opacity, mode)
                .absolute(space::SM, 273. - shift + metrics::ROW * i as f32),
        );
    }
    for (key, name, ic, section, y) in [
        ("nav-studio", "短剧工作室", "clip", Section::Drama, 362.),
        ("nav-edit", "剪辑工作台", "cut", Section::Edit, 398.),
    ] {
        rail = rail.child(
            nav_link(
                key,
                name,
                ic,
                inside,
                small,
                opacity,
                !library && page == section,
                move |s, _| s.dashboard(section),
            )
            .absolute(space::SM, y - shift),
        );
    }
    if body_h > 420. {
        if !small {
            rail = rail.child(
                controls::action(
                    "service-settings",
                    "生成服务",
                    116.,
                    metrics::ROW,
                    |s: &mut Studio, _| s.open_settings(SettingsSection::MediaModels),
                )
                .radius(radius::ELEMENT)
                .hover_fill(c(PAPER))
                .press_fill(c(ROW.pressed))
                .layer_opacity(opacity)
                .child(
                    row()
                        .size(116., metrics::ROW)
                        .px(10.)
                        .gap(10.)
                        .items_center()
                        .child(icon("sliders", 16., LESS))
                        .child(label("生成服务", font::BODY, LESS)),
                )
                .absolute(12., body_h - 49.),
            );
        }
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
    }
    rail
}

fn utilities(s: &Studio, right_x: f32, inside: f32) -> El {
    let show_open = inside >= 770.;
    let group_w = 96.;
    let total_w = if show_open {
        104. + 10. + group_w
    } else {
        group_w
    };
    let mut top = box_at(right_x - total_w, BAR + 18., total_w, metrics::ROW);
    if show_open {
        top = top.child(
            controls::action(
                "home-open",
                "打开项目",
                104.,
                metrics::ROW,
                |s: &mut Studio, tx| s.choose_folder(tx),
            )
            .radius(radius::ELEMENT)
            .fill(c(PANEL).alpha(0.9))
            .border(space::HAIR, c(EDGE))
            .hover_fill(c(PAPER))
            .press_fill(c(ROW.pressed))
            .child(
                row()
                    .size(104., metrics::ROW)
                    .px(12.)
                    .gap(8.)
                    .items_center()
                    .child(icon("folder", 17., INK))
                    .child(label("打开项目", font::BODY, INK)),
            )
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
                |s: &mut Studio, tx| s.search_library(tx),
            )
            .absolute(3., 3.),
        )
        .child(
            controls::tool(
                "home-tasks",
                "clock",
                "任务中心",
                30.,
                30.,
                Style::Plain,
                |s: &mut Studio, _| {
                    s.ensure_standalone_journal_loaded();
                    s.tasks_filter_node = None;
                    s.tasks_menu = true;
                },
            )
            .absolute(33., 3.),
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
            .absolute(63., 3.),
        );
    let (running, recover) = crate::studio::tasks::badge_counts(s);
    let bar = if running + recover > 0 {
        bar.child(rect(
            54.,
            6.,
            6.,
            6.,
            3.,
            if recover > 0 { WARNING } else { BLUE },
        ))
    } else {
        bar
    };
    top.child(bar.absolute(total_w - group_w, 0.))
}

pub(super) fn view(s: &Studio, w: f32, h: f32) -> El {
    let t = s.shell.home_rail.read(s.shell.home_collapsed);
    let expanded = if w < metrics::HOME_THRESHOLD {
        metrics::HOME_COMPACT
    } else {
        metrics::HOME_RAIL
    };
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

    let side = 26. + 14. * ((rw - 840.) / 140.).clamp(0., 1.);
    let inner = (rw - 2. * side).min(metrics::HOME_MAX);
    let left = (rw - inner) / 2.;
    let (content, bottom) = match s.shell.hub.section {
        Section::Create => hub::creative(s, inner, body_h),
        Section::Drama => hub::studio(s, inner, body_h),
        _ => hub::browse(s, inner, body_h),
    };
    let limit = (bottom - body_h + 26.).max(0.);
    let panel = box_at(rail, BAR, rw, body_h)
        .clip_rounded(radius::ELEMENT)
        .on_wheel(move |s: &mut Studio, e, tx| {
            if limit <= 0. {
                return false;
            }
            s.shell.hub.scroll = (s.shell.hub.scroll.min(limit) - e.dy).clamp(0., limit);
            tx.instant();
            true
        })
        .child(content.absolute(left, -s.shell.hub.scroll.min(limit)));
    page = page.child(panel).child(utilities(s, w - space::LG, inner));
    super::super::panel::notice(
        s,
        w,
        h,
        page.child(
            controls::tool(
                "home-help",
                "headset",
                "帮助与快捷键",
                metrics::ROW,
                metrics::ROW,
                Style::Plain,
                |s: &mut Studio, _| s.show_dialog(hub::Dialog::Help),
            )
            .fill(c(CARD))
            .border(space::HAIR, c(EDGE))
            .absolute(w - 39., h - 47.),
        ),
    )
}
