//! Production controls occupy the perimeter. The ordinary canvas palette
//! and home cards remain owned by the 05 shell.
use super::*;

pub(super) fn header(s: &Studio, w: f32, list: bool) -> El {
    let x = metrics::STUDIO_RAIL + space::SM;
    let y = metrics::TITLE_BAR + 14.;
    let compact = w < 975.;
    let selector_w = if compact { 156. } else { 232. };
    let title_w = paida_ui::tabs::measure(&s.project_title()).ceil() + space::LG;
    let title_w = title_w.clamp(72., (w - 410. - x - selector_w - 38.).clamp(92., 210.));
    let sx = x + title_w + space::XXL;
    // Use the space before Search for the page name when it fits. A long
    // project title in a narrow window must still leave an operable arrow.
    let selector_w = if compact {
        (w - 434. - sx).clamp(selector_w, metrics::CANVAS_LIST)
    } else {
        let natural = paida_ui::tabs::measure(s.board.active_canvas_name()).ceil() + 168.;
        natural.clamp(
            selector_w,
            (w - sx - 434.).clamp(selector_w, metrics::CANVAS_LIST),
        )
    };
    let bg = if list { BG } else { CANVAS_GLASS };
    let mut bar = box_at(0., 0., w, y + metrics::ROW)
        .child(s.canvas_heading(title_w).absolute(x, y))
        .child(
            controls::tool(
                "preferences",
                "settings",
                "设置",
                metrics::ROW,
                metrics::ROW,
                Style::Plain,
                |s: &mut Studio, _| s.open_settings(SettingsSection::Appearance),
            )
            .absolute(w - 50., y - 2.),
        );
    let mut mode = rect(sx, y, selector_w, metrics::ROW, radius::ELEMENT, bg)
        .key("production-views")
        .role("group")
        .label("制作资产库视图")
        .border(space::HAIR, c(EDGE_SOFT))
        .child(super::super::panel_backing(selector_w, metrics::ROW));
    let tab_width = if compact { 60. } else { 62. };
    for (i, (key, text, glyph, target)) in [
        ("production-list", "列表", "grid", Stage::AssetList),
        ("production-canvas", "画布", "project-mark", Stage::Assets),
    ]
    .into_iter()
    .enumerate()
    {
        let selected = s.shell.work.stage == target;
        let fg = if selected { INK } else { LESS };
        if selected {
            let width = if list {
                tab_width
            } else {
                selector_w - tab_width - 8.
            };
            mode = mode.child(rect(
                4. + i as f32 * tab_width,
                4.,
                width,
                28.,
                radius::SMALL,
                PAPER,
            ));
        }
        mode = mode.child(
            controls::action(
                key,
                format!("制作资产库 · {text}"),
                tab_width,
                28.,
                move |s: &mut Studio, tx| {
                    if s.shell.work.stage != target {
                        tx.blur();
                        s.enter_stage(target);
                    }
                },
            )
            .a11y_selected(selected)
            .radius(radius::SMALL)
            .hover(c(if selected { SLOT } else { TOOL.hover }))
            .press(c(TOOL.pressed))
            .child(icon(glyph, 15., fg).absolute(7., 6.5))
            .child(
                box_at(26., 0., tab_width - 30., 28.)
                    .center_y()
                    .child(label(text, font::BODY, fg).single_line()),
            )
            .absolute(4. + i as f32 * tab_width, 4.),
        );
    }
    let switch_x = 4. + tab_width * 2.;
    let sw = selector_w - switch_x - 4.;
    let canvas_name = s.board.active_canvas_name();
    let menu_open = matches!(s.shell.work.production.menu, Some((Menu::View, _)));
    let switch_fg = if list && !menu_open { LESS } else { INK };
    let switch_hover = if list { TOOL.hover } else { SLOT };
    let mut switch = controls::action(
        "production-switch",
        format!("切换项目画布 · {canvas_name}"),
        sw,
        28.,
        move |s: &mut Studio, tx| {
            let active = s.board.active_canvas_id();
            let state = &mut s.shell.work.production;
            if matches!(state.menu, Some((Menu::View, _))) {
                state.close_menu();
            } else {
                state.show_menu(
                    Menu::View,
                    [
                        sx + selector_w - Menu::View.width() + metrics::STUDIO_RAIL,
                        y + metrics::ROW + space::XXS,
                    ],
                );
                tx.focus("production-canvas-search", false);
                tx.scroll_into_view(&format!("production-canvas-{active}"));
            }
        },
    )
    .a11y_selected(menu_open)
    .radius(radius::SMALL)
    .hover(c(switch_hover))
    .press(c(TOOL.pressed))
    .child(rect(
        0.,
        7.,
        space::HAIR,
        14.,
        0.,
        if list { EDGE } else { OUTLINE },
    ));
    let caret = if menu_open { "up" } else { "drop" };
    if sw < 66. {
        switch = switch.child(icon(caret, 14., switch_fg).absolute((sw - 14.) * 0.5, 7.));
    } else {
        let text_w = (sw - 27.).max(16.);
        switch = switch
            .child(
                box_at(7., 0., text_w, 28.)
                    .center_y()
                    .clip_rounded(0.)
                    .child(
                        label(canvas_name, font::BODY, switch_fg)
                            .max_w(text_w)
                            .single_line()
                            .truncate_fade(),
                    ),
            )
            .child(icon(caret, 14., switch_fg).absolute(sw - 18., 7.));
    }
    let switch_hint = format!("{canvas_name} · 切换或管理本项目画布");
    mode = mode.child(
        paida_ui::hint::<Studio>(switch, "production-switch", &switch_hint).absolute(switch_x, 4.),
    );
    bar = bar.child(mode);
    let after = sx + selector_w + space::SM;
    if !list && after + 86. < w - 425. {
        bar = bar.child(txt(
            format!("节点 {}", s.board.nodes.len()),
            font::MICRO,
            MUTED,
            after,
            y + 10.,
        ));
    }
    if !list && after + metrics::HIT < w - 388. {
        bar = bar.child(
            controls::tool(
                "production-find",
                "search",
                "搜索画布资产 · ⌘ / Ctrl + F",
                metrics::HIT,
                metrics::HIT,
                Style::Plain,
                |s: &mut Studio, tx| {
                    let state = &mut s.shell.work.production;
                    state.open = true;
                    state.folders = false;
                    tx.focus("production-search", false);
                },
            )
            .absolute(w - 422., y + 2.),
        );
    }
    bar
}

pub(super) fn tools(s: &Studio, w: f32, h: f32, mut root: El) -> El {
    let [dw, dh] = metrics::PRODUCTION_DOCK;
    let x = (w + metrics::STUDIO_RAIL - dw) * 0.5;
    let y = h - dh - space::SM;
    let mut dock = rect(x, y, dw, dh, radius::MENU, SURF)
        .key("production-dock")
        .role("toolbar")
        .label("短剧创作工具")
        .elevation(BUTTON_SHADOW)
        .child(super::super::panel_backing(dw, dh));
    let tab = s.editor.select_tool;
    let add = controls::action(
        "production-add",
        "添加节点",
        metrics::ROW,
        metrics::ROW,
        move |s: &mut Studio, _| s.shell.work.production.show_menu(Menu::Node, [x, y]),
    )
    .center()
    .radius(radius::ELEMENT)
    .fill(c(ACTION.normal))
    .hover(c(ACTION.hover))
    .press(c(ACTION.pressed))
    .child(icon("plus", metrics::TOOL_ICON, ON_PRIMARY));
    dock = dock.child(
        paida_ui::hint::<Studio>(add, "production-add", "添加节点 · 也可双击空白处")
            .absolute(4., 4.),
    );
    for (i, (key, glyph, name)) in [
        ("production-toolbox", "toolkit", "工具箱"),
        ("production-upload", "import", "从本机导入素材"),
        ("production-keys", "keyboard", "查看快捷键与鼠标操作"),
        (
            "production-pointer",
            if tab { "pointer" } else { "hand" },
            if tab {
                "切换为平移 · H"
            } else {
                "切换为框选 · V"
            },
        ),
    ]
    .into_iter()
    .enumerate()
    {
        dock = dock.child(
            controls::tool(
                key,
                glyph,
                name,
                metrics::ROW,
                metrics::ROW,
                Style::Plain,
                move |s: &mut Studio, tx| match i {
                    0 => s.shell.work.production.show_menu(Menu::Tools, [x, y]),
                    1 => s.pick(None, tx),
                    2 => s.show_dialog(hub::Dialog::Help),
                    _ => s.editor.select_tool = !s.editor.select_tool,
                },
            )
            .absolute(44. + 40. * i as f32, 4.),
        );
    }
    let bar_width = if w < 970. { 246. } else { 286. };
    let mut viewport = rect(
        metrics::STUDIO_RAIL + space::MD,
        h - 48.,
        bar_width,
        metrics::ROW,
        radius::ELEMENT,
        CANVAS_GLASS,
    )
    .key("view-controls")
    .role("toolbar")
    .label("短剧视野和编辑")
    .border(space::HAIR, c(EDGE_SOFT))
    .child(super::super::panel_backing(bar_width, metrics::ROW));
    for (i, (key, glyph, name, enabled)) in [
        ("undo", "undo", "撤销", s.can_undo()),
        ("redo", "redo", "重做", s.can_redo()),
        ("fit", "fit", "适应全部 · F", !s.board.nodes.is_empty()),
        ("production-images", "person", "查看角色资产", true),
        ("zoom-out", "minus", "缩小", true),
        ("zoom-in", "add", "放大", true),
    ]
    .into_iter()
    .enumerate()
    {
        let pitch = if w < 970. { 30. } else { 36. };
        viewport = viewport.child(
            controls::tool(
                key,
                glyph,
                name,
                30.,
                30.,
                if enabled {
                    Style::Plain
                } else {
                    Style::Disabled
                },
                move |s: &mut Studio, _| match i {
                    0 => s.undo(),
                    1 => s.redo(),
                    2 => s.fit(),
                    3 => {
                        let state = &mut s.shell.work.production;
                        state.open = true;
                        state.folders = false;
                        state.reset_filter();
                        state.grid = true;
                        state.category = Category::Role(AssetRole::Character);
                    }
                    4 => s.zoom(1. / 1.18),
                    _ => s.zoom(1.18),
                },
            )
            .absolute(4. + i as f32 * pitch, 3.),
        );
    }
    let pct = controls::action(
        "zoom-reset",
        "恢复 100%",
        54.,
        30.,
        |s: &mut Studio, _| s.zoom(1. / s.board.view.zoom),
    )
    .center()
    .radius(radius::SMALL)
    .hover(c(TOOL.hover))
    .press(c(TOOL.pressed))
    .child(label(
        format!("{}%", (s.board.view.zoom * 100.).round()),
        font::CAPTION,
        INK,
    ));
    viewport = viewport.child(
        paida_ui::hint::<Studio>(pct, "zoom-reset", "恢复 100% · Ctrl + 滚轮缩放")
            .absolute(bar_width - 58., 3.),
    );
    root = root.child(viewport);
    root.child(dock)
}
