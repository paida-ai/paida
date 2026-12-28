//! This drawer belongs to the production board only. Its asset collection
//! never enumerates other projects, even if they are open in another tab.
use super::*;

pub(super) fn draw(s: &Studio, w: f32, h: f32, mut body: El) -> El {
    let state = &s.shell.work.production;
    let t = state.slide.read(state.open);
    let x = metrics::STUDIO_RAIL + space::XS;
    let y = metrics::TITLE_BAR + metrics::STUDIO_HEAD + space::XXS;
    if t < 0.1 && !state.open {
        let button = controls::action(
            "production-library",
            "打开资产库",
            72.,
            28.,
            |s: &mut Studio, _| {
                s.shell.open_assets();
            },
        )
        .fill(c(drama::POPOVER))
        .radius(radius::SMALL)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .child(txt("资产库", font::BODY, INK, 10., 5.))
        .child(icon("side", 14., LESS).absolute(51., 7.));
        body = body.child(button.absolute(x + space::XS, y + 4.));
    }
    if t <= 0. {
        return body;
    }
    let width = state.width(w);
    let height = h - y - 64.;
    let edge = x + width;
    let pane = rect(
        x - (1. - t) * space::XXL,
        y,
        width,
        height,
        radius::TILE,
        SURF,
    )
    .key("production-drawer")
    .role("region")
    .label("短剧资产库")
    .elevation(POPOVER_SHADOW)
    .hit()
    .layer_opacity(t)
    .child(super::super::panel_backing(width, height))
    .child(content(s, width, height, [w, h]).absolute(0., 0.));
    if !state.open {
        return body.child(pane.inert());
    }
    body = body.child(pane);
    if t < 0.97 {
        return body;
    }
    let grip = paida_ui::splitter::rail(
        "production-resize",
        "调整短剧资产库宽度",
        2,
        height - space::XL,
        state.grip.at(),
        state.resizing,
    )
    .absolute(edge - 6., y + space::SM)
    .on_hover_change(|s: &mut Studio, over, tx| {
        s.shell.work.production.over_edge = over;
        tx.instant();
    })
    .on_drag(move |s: &mut Studio, d, tx| {
        s.shell.clear_hints();
        let state = &mut s.shell.work.production;
        if d.phase == Phase::Down {
            d.data = width;
        }
        state.resizing = d.phase != Phase::Up;
        state.drawer_width = if d.cancelled() {
            d.data
        } else {
            (d.data + d.dx).clamp(288., State::drawer_limit(w))
        };
        tx.instant();
    });
    body.child(grip)
}

fn content(s: &Studio, w: f32, h: f32, win: [f32; 2]) -> El {
    let state = &s.shell.work.production;
    let x = metrics::STUDIO_RAIL + space::XS;
    let y = metrics::TITLE_BAR + metrics::STUDIO_HEAD + space::XXS;
    let mut root = el()
        .size(w, h)
        .clip_rounded(radius::TILE)
        .child(title("资产库", font::CONTROL, 20., 21.))
        .child(
            controls::tool(
                "production-hide",
                "side",
                "收起资产库",
                metrics::HIT,
                metrics::HIT,
                Style::Plain,
                |s: &mut Studio, tx| {
                    s.shell.work.production.close();
                    tx.blur();
                },
            )
            .absolute(w - 46., 16.),
        );
    if state.tab == DrawerTab::Assets {
        let count = s.board.project_nodes().filter(|n| unplayed(s, n)).count();
        let button = controls::action(
            "production-unplayed",
            "只看本次打开后未播放的主视频",
            98.,
            28.,
            |s: &mut Studio, _| {
                let state = &mut s.shell.work.production;
                let on = !state.unplayed;
                state.reset_filter();
                state.unplayed = on;
            },
        )
        .a11y_selected(state.unplayed)
        .radius(radius::ELEMENT)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .child(txt(
            "未播放",
            font::CAPTION,
            if state.unplayed { BLUE } else { LESS },
            8.,
            5.,
        ))
        .child(
            center(
                format!("{count}"),
                font::CAPTION,
                if state.unplayed { BLUE } else { INK },
                34.,
                20.,
            )
            .radius(radius::SMALL)
            .fill(c(if state.unplayed { TOOL.active } else { PAPER }))
            .absolute(54., 4.),
        );
        root = root.child(
            paida_ui::hint::<Studio>(
                button,
                "production-unplayed",
                "筛选当前项目标签中还没播放过的主视频",
            )
            .absolute(w - 144., 18.),
        );
    }
    let compact_tabs = w < 332.;
    let tab_font = if compact_tabs {
        font::CAPTION
    } else {
        font::CONTROL
    };
    let tabs = if compact_tabs {
        [
            (DrawerTab::Assets, "全部资产", 52., 12.),
            (DrawerTab::Folders, "本地文件夹", 64., 76.),
            (DrawerTab::Continuity, "锁定包", 40., 152.),
            (DrawerTab::Voices, "声线", 32., 204.),
        ]
    } else {
        [
            (DrawerTab::Assets, "全部资产", 56., 12.),
            (DrawerTab::Folders, "本地文件夹", 70., 84.),
            (DrawerTab::Continuity, "锁定包", 46., 170.),
            (DrawerTab::Voices, "声线", 36., 232.),
        ]
    };
    for (i, (tab_kind, label, width, tx_x)) in tabs.into_iter().enumerate() {
        let active = state.tab == tab_kind;
        let mut tab = controls::action(
            format!("production-tab-{i}"),
            label,
            width + 12.,
            metrics::ROW,
            move |s: &mut Studio, tx| {
                let state = &mut s.shell.work.production;
                state.set_tab(tab_kind);
                state.query.focused = false;
                state.local.query.focused = false;
                tx.blur();
            },
        )
        .radius(radius::ELEMENT)
        .a11y_selected(active)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .child(txt(
            label,
            tab_font,
            if active { INK } else { LESS },
            6.,
            if compact_tabs { 8. } else { 6. },
        ));
        if active {
            tab = tab.child(rect(6., 34., width, 2., 1., INK));
        }
        root = root.child(tab.absolute(tx_x, 54.));
    }
    if state.tab == DrawerTab::Continuity {
        return root.child(
            continuity::body(s, w - 2. * space::MD, h - 114.).absolute(space::MD, 102.),
        );
    }
    if state.tab == DrawerTab::Voices {
        return root.child(
            voices::body(s, w - 2. * space::MD, h - 114., win).absolute(space::MD, 102.),
        );
    }
    let folders = state.tab == DrawerTab::Folders;
    let has_folder = s.shell.hub.files.root.is_some();
    if !folders || has_folder {
        let field_w = w - 72.;
        root = root.child(catalog::search(s, field_w, folders).absolute(space::MD, 105.));
    }
    if folders {
        if has_folder {
            let grid = state.local.grid;
            root = root.child(
                controls::tool(
                    "production-folder-layout",
                    if grid { "list" } else { "grid" },
                    if grid {
                        "切换到列表"
                    } else {
                        "切换到宫格"
                    },
                    32.,
                    32.,
                    Style::Plain,
                    move |s: &mut Studio, _| s.shell.work.production.local.grid = !grid,
                )
                .absolute(w - 48., 105.),
            );
        }
        return assets::linked_folder(s, w, h, root, &state.local.query.text.trim().to_lowercase());
    }
    root = root.child(
        controls::tool(
            "production-create",
            "add",
            "添加资产",
            metrics::HIT,
            metrics::HIT,
            Style::Plain,
            move |s: &mut Studio, _| {
                s.shell
                    .work
                    .production
                    .show_menu(Menu::Add, [x + w - 212., y + 140.])
            },
        )
        .absolute(w - 48., 105.),
    );
    let group = state
        .group
        .and_then(|id| s.board.project_groups().find(|g| g.id == id))
        .map(|g| trim(&g.title, 4))
        .unwrap_or_else(|| "全部编组".into());
    for (i, (name, which)) in [
        (group, Menu::Group),
        (state.category.spec().0.to_owned(), Menu::Category),
    ]
    .into_iter()
    .enumerate()
    {
        let px = space::SM + i as f32 * 82.;
        let key = format!("production-filter-{i}");
        let count = if i == 0 {
            s.board.project_groups().count()
        } else {
            CATEGORIES.len()
        };
        let btn = controls::action(&key, &name, 78., 28., move |s: &mut Studio, _| {
            s.shell.work.production.show_menu(which, [x + px, y + 180.]);
        })
        .radius(radius::SMALL)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .child(txt(&name, font::CAPTION, INK, 6., 5.))
        .child(icon("drop", 13., MUTED).absolute(59., 8.));
        let tip = if i == 0 {
            format!("按编组筛选 · {count} 个编组")
        } else {
            "按资产类别筛选".into()
        };
        root = root.child(paida_ui::hint::<Studio>(btn, &key, &tip).absolute(px, 149.));
    }
    let mut modes = rect(w - 90., 151., 74., 24., radius::ELEMENT, INPUT);
    for i in 0..2 {
        let grid = i == 1;
        let active = state.grid == grid;
        let tool = controls::tool(
            if grid {
                "production-grid"
            } else {
                "production-rows"
            },
            if grid { "grid" } else { "list" },
            if grid { "宫格视图" } else { "列表视图" },
            34.,
            21.,
            Style::Plain,
            move |s: &mut Studio, _| s.shell.work.production.grid = grid,
        )
        .a11y_selected(active);
        modes = modes.child(
            if active { tool.fill(c(PAPER)) } else { tool }.absolute(2. + i as f32 * 36., 1.5),
        );
    }
    root.child(modes)
        .child(catalog::body(s, w - 32., h - 203., true, win).absolute(space::MD, 189.))
}
