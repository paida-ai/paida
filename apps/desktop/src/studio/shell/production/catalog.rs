//! Both the full-page production catalogue and its mini drawer read the
//! live project. Only the current page of thumbnails is requested.
use super::*;

pub(super) fn search(s: &Studio, w: f32, folder: bool) -> El {
    let state = &s.shell.work.production;
    let query = if folder {
        &state.local.query
    } else {
        &state.query
    };
    let hint = if folder {
        "搜索本地文件"
    } else {
        "搜索资产库"
    };
    let mut field = el()
        .size(w, metrics::HIT)
        .radius(radius::ELEMENT)
        .fill(c(INPUT))
        .border(
            space::HAIR,
            c(if query.focused {
                FIELD.focus
            } else {
                FIELD.normal
            }),
        )
        .child(icon("search", 15., MUTED).absolute(10., 8.5));
    let edit = if folder {
        controls::edit(
            "production-search",
            query,
            |s: &mut Studio| {
                let local = &mut s.shell.work.production.local;
                local.reset_pages();
                &mut local.query
            },
            hint,
            w - 66.,
            21.,
            font::BODY,
        )
    } else {
        controls::edit(
            "production-search",
            query,
            |s: &mut Studio| {
                s.shell.work.production.first_page();
                &mut s.shell.work.production.query
            },
            hint,
            w - 66.,
            21.,
            font::BODY,
        )
    };
    field = field.child(edit.single_line().absolute(32., 6.));
    if !query.text.is_empty() || state.list {
        field = field.child(
            controls::tool(
                "production-clear",
                "close",
                "清空搜索",
                26.,
                26.,
                Style::Plain,
                move |s: &mut Studio, tx| {
                    let state = &mut s.shell.work.production;
                    if folder {
                        state.local.clear_search();
                    } else {
                        state.query = TextEdit::new("");
                        state.search = false;
                        state.first_page();
                    }
                    tx.blur();
                },
            )
            .absolute(w - 29., 3.),
        );
    }
    field
}

fn category_bar(s: &Studio, width: f32, x: f32, y: f32) -> El {
    let state = &s.shell.work.production;
    let right = width - 2. * metrics::COMMAND;
    let show_search = state.search || !state.query.text.is_empty();
    let boundary = right - if show_search { 180. } else { 0. };
    let mut row = box_at(x, y, width, metrics::ROW)
        .key("production-filters")
        .role("tablist")
        .label("资产库类型");
    let mut pos = 0.;
    for (i, &cat) in CATEGORIES.iter().enumerate() {
        let n = s
            .board
            .project_nodes()
            .filter(|item| !state.local_page || s.board.get(item.id).is_some())
            .filter(|item| cat.matches(item))
            .count();
        let name = if i == 0 {
            "全部".to_owned()
        } else {
            format!("{} {n}", cat.spec().0)
        };
        let item_w = paida_ui::tabs::measure(&name).ceil() + space::XL;
        if pos + item_w > boundary - 76. {
            let hidden = CATEGORIES[i..].contains(&state.category);
            let more = if hidden {
                state.category.spec().0
            } else {
                "更多"
            };
            let more = controls::action(
                "production-filter-more",
                "更多资产类别",
                68.,
                metrics::HIT,
                move |s: &mut Studio, _| {
                    s.shell
                        .work
                        .production
                        .show_menu(Menu::Category, [x + pos, y + 40.])
                },
            )
            .radius(radius::TILE)
            .hover(c(ROW.hover))
            .press(c(ROW.pressed))
            .child(txt(
                more,
                font::CAPTION,
                if hidden { INK } else { LESS },
                space::XS,
                7.,
            ))
            .child(icon("drop", 12., LESS).absolute(54., 10.));
            row = row.child(more.absolute(pos, 2.));
            break;
        }
        let button = controls::select(
            format!("production-type-{i}"),
            &name,
            item_w,
            metrics::ROW,
            state.category == cat,
            move |s: &mut Studio, _| s.shell.work.production.set_category(cat),
        );
        row = row.child(button.absolute(pos, 0.));
        pos += item_w + space::XS;
    }
    if show_search {
        row = row.child(search(s, 198., false).absolute(width - 248., 2.));
    } else {
        row = row.child(
            controls::tool(
                "catalog-find",
                "search",
                "搜索资产库 · ⌘ / Ctrl + F",
                metrics::ROW,
                metrics::ROW,
                Style::Plain,
                |s: &mut Studio, tx| {
                    s.shell.work.production.search = true;
                    tx.focus("production-search", false);
                },
            )
            .absolute(right, 0.),
        );
    }
    row.child(
        controls::tool(
            "catalog-add",
            "add",
            "添加资产",
            metrics::ROW,
            metrics::ROW,
            Style::Plain,
            move |s: &mut Studio, _| {
                s.shell
                    .work
                    .production
                    .show_menu(Menu::Add, [x + width - 196., y + 40.])
            },
        )
        .absolute(width - metrics::ROW, 0.),
    )
}

fn empty(s: &Studio, w: f32, h: f32, drawer: bool) -> El {
    let state = &s.shell.work.production;
    let filter = (!drawer && state.local_page)
        || (drawer && state.unplayed)
        || !state.query.text.is_empty()
        || state.category != Category::All
        || (drawer && state.group.is_some());
    let show_art = h >= 200.;
    let y = ((h - if show_art { 212. } else { 104. }) * 0.47).max(0.);
    let mut blank = el()
        .key("production-empty-list")
        .size(w, h)
        .clip_rounded(0.);
    if show_art {
        blank = blank
            .child(
                s.poster_art(8, 96., 61., radius::ELEMENT)
                    .rotate(-0.09)
                    .absolute(w / 2. - 74., y + 18.),
            )
            .child(
                s.poster_art(4, 99., 65., radius::ELEMENT)
                    .rotate(0.105)
                    .absolute(w / 2. - 30., y + 8.),
            );
    }
    let top = y + if show_art { 109. } else { 4. };
    let (heading, sub) = if drawer && state.unplayed {
        ("没有待播放的主视频", "悬停预览不计入播放")
    } else if filter {
        ("没有符合条件的资产", "试试其他关键词或分类")
    } else {
        ("暂时没有资产", "可以先创建角色、场景或道具")
    };
    blank = blank
        .child(center(heading, font::LEAD, INK, w, 24.).absolute(0., top))
        .child(center(sub, font::CAPTION, MUTED, w, 20.).absolute(0., top + 32.));
    if filter {
        blank = blank.child(
            controls::button(
                "catalog-reset",
                "查看全部",
                96.,
                metrics::HIT,
                false,
                true,
                |s: &mut Studio, tx| {
                    s.shell.work.production.reset_filter();
                    tx.blur();
                },
            )
            .absolute((w - 96.) / 2., top + 65.),
        );
    }
    blank
}

fn thumbnail(s: &Studio, node: &Node, w: f32, h: f32) -> El {
    if node.image.is_some() || node.roll.main().is_some() {
        return assets::node_thumb(s, &s.session.root, true, node, w, h);
    }
    let (category, glyph) = Category::of(node).spec();
    let mut tile = el()
        .size(w, h)
        .fill(c(PANEL_QUIET))
        .radius(radius::ELEMENT)
        .clip_rounded(radius::ELEMENT);
    if w < 158. || h < 74. || node.prompt.is_empty() {
        return tile.center().child(icon(glyph, h.min(28.) * 0.76, SUBTLE));
    }
    tile = tile
        .child(icon(glyph, font::SECTION, LESS).absolute(space::SM, space::SM))
        .child(txt(category, font::CAPTION, LESS, 36., 11.));
    let preview = node
        .prompt
        .split_whitespace()
        .take(64)
        .collect::<Vec<_>>()
        .join(" ");
    let lines = ((h - 54.) / font::TITLE).floor().max(1.) as usize;
    tile.child(
        label(trim(&preview, 112), font::BODY, LESS)
            .max_w(w - 28.)
            .max_lines(lines)
            .absolute(14., 42.),
    )
}

fn card(s: &Studio, n: &Node, w: f32, ch: f32, grid: bool, drawer: bool, win: [f32; 2]) -> El {
    let [ww, hh] = win;
    let id = n.id;
    let name = &n.title;
    let selected = s.session.selected.contains(&id);
    let key = format!("production-asset-{id}");
    let role = Category::of(n).spec().0;
    let page = s.board.source_name(id).unwrap_or_default();
    let detail = if s.board.has_multiple_canvases() {
        format!("{role} · {page}")
    } else {
        role.to_owned()
    };
    let mut button = controls::action(
        &key,
        format!("定位{detail} · {name}"),
        w,
        ch,
        move |s: &mut Studio, tx| {
            tx.blur();
            s.locate_asset(id, ww, hh);
        },
    )
    .a11y_selected(selected)
    .hover(c(ROW.hover))
    .press(c(ROW.pressed))
    .radius(radius::CONTROL)
    .on_secondary_press(move |s: &mut Studio, p, tx| {
        s.shell
            .work
            .production
            .show_menu(Menu::Edit(id), [p.x, p.y]);
        tx.instant();
    });
    if selected {
        button = button.fill(c(TOOL.active));
    }
    if grid {
        let mh = ch - if drawer { 40. } else { 62. };
        button = button
            .child(thumbnail(s, n, w - 8., mh).absolute(4., 4.))
            .child(
                txt(name, font::BODY, INK, space::XS, mh + 11.)
                    .max_w(w - 42.)
                    .single_line()
                    .truncate_fade(),
            );
        if !drawer {
            button = button.child(
                txt(&detail, font::CAPTION, MUTED, space::XS, mh + 34.)
                    .max_w(w - space::MD)
                    .single_line()
                    .truncate_fade(),
            );
        }
    } else {
        button = button
            .child(thumbnail(s, n, 64., 44.).absolute(6., 6.))
            .child(
                txt(name, font::BODY, INK, 80., 7.)
                    .max_w(w - 120.)
                    .single_line()
                    .truncate_fade(),
            )
            .child(
                txt(&detail, font::CAPTION, MUTED, 80., 30.)
                    .max_w(w - 120.)
                    .single_line()
                    .truncate_fade(),
            );
    }
    let opts = controls::tool(
        format!("production-asset-menu-{id}"),
        "more",
        "定位或更改分类",
        28.,
        28.,
        Style::Plain,
        move |s: &mut Studio, tx| {
            let point = tx
                .press_point()
                .map(|p| [p.window_x, p.window_y + 6.])
                .unwrap_or([ww / 2. - 90., hh / 2. - 80.]);
            s.shell.work.production.show_menu(Menu::Edit(id), point);
        },
    );
    let y = if grid {
        ch - if drawer { 34. } else { 56. }
    } else {
        14.
    };
    el().size(w, ch)
        .child(
            paida_ui::hint::<Studio>(button, &key, &format!("在「{page}」中定位 · {name}"))
                .absolute(0., 0.),
        )
        .child(opts.absolute(w - 32., y))
}

pub(super) fn body(s: &Studio, w: f32, h: f32, drawer: bool, win: [f32; 2]) -> El {
    let items = matching(s, drawer);
    if items.is_empty() {
        return empty(s, w, h, drawer);
    }
    let state = &s.shell.work.production;
    let grid = !drawer || state.grid;
    let cols = if !drawer {
        ((w / 190.).floor() as usize).clamp(3, 7)
    } else if grid {
        if w >= 386. { 3 } else { 2 }
    } else {
        1
    };
    let gap = if drawer { space::XS } else { space::MD };
    let cw = ((w - (cols - 1) as f32 * gap) / cols as f32).floor();
    let ch = if !grid {
        56.
    } else if drawer {
        cw * 0.63 + 40.
    } else {
        cw / metrics::COVER_ASPECT + 62.
    };
    let total = items.len().div_ceil(assets::PAGE);
    let page = if drawer {
        state.page
    } else {
        state.catalog_page
    }
    .min(total - 1);
    let high = if total > 1 { h - 44. } else { h };
    let mut list = rune::col()
        .size(w, high)
        .key(if drawer {
            "production-drawer-items"
        } else {
            "production-cards"
        })
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT)
        .gap(gap);
    let first = page * assets::PAGE;
    for chunk in items[first..(first + assets::PAGE).min(items.len())].chunks(cols) {
        let mut line = rune::row().size(w, ch).shrink_by(0.).gap(gap);
        for n in chunk {
            line = line.child(card(s, n, cw, ch, grid, drawer, win));
        }
        list = list.child(line);
    }
    let mut content = el().size(w, h).child(list);
    if total > 1 {
        content = content.child(
            center(
                format!("{} / {total}", page + 1),
                font::CAPTION,
                LESS,
                w,
                32.,
            )
            .absolute(0., h - 34.),
        );
        for (i, (icon, label, enable)) in [
            ("left", "上一页", page > 0),
            ("right", "下一页", page + 1 < total),
        ]
        .into_iter()
        .enumerate()
        {
            content = content.child(
                controls::tool(
                    format!("production-turn-{i}"),
                    icon,
                    label,
                    32.,
                    32.,
                    if enable {
                        Style::Plain
                    } else {
                        Style::Disabled
                    },
                    move |s: &mut Studio, _| {
                        let next = if i == 0 {
                            page.saturating_sub(1)
                        } else {
                            (page + 1).min(total - 1)
                        };
                        let state = &mut s.shell.work.production;
                        if drawer {
                            state.page = next;
                        } else {
                            state.catalog_page = next;
                        }
                    },
                )
                .absolute(w / 2. - 81. + i as f32 * 130., h - 34.),
            );
        }
    }
    content
}

pub(super) fn page(s: &Studio, w: f32, h: f32) -> El {
    let rail = metrics::STUDIO_RAIL;
    let pad = ((w - rail) * 0.058).clamp(space::XL, 84.);
    let x = rail + pad;
    let span = w - rail - 2. * pad;
    let top = if h >= 750. { 132. } else { 108. };
    let tabs = top + if h >= 750. { 105. } else { 78. };
    let mut page = el()
        .key("production-catalog")
        .size(w, h)
        .fill(c(BG))
        .child(title("资产", font::PAGE, x, top))
        .child(txt(
            "查看和整理本剧的角色、场景与素材",
            font::CAPTION,
            LESS,
            x,
            top + 41.,
        ))
        .child(
            controls::button(
                "catalog-shots",
                "查看分镜列表 →",
                130.,
                metrics::ROW,
                false,
                true,
                |s: &mut Studio, _| s.enter_stage(Stage::Shots),
            )
            .absolute(x + span - 130., top),
        )
        .child(border(x, tabs - 16., span, space::HAIR).fill(c(EDGE_SOFT)))
        .child(category_bar(s, span, x, tabs))
        .child(body(s, span, h - tabs - 128., false, [w, h]).absolute(x, tabs + 52.));
    if s.board.has_multiple_canvases() {
        let local = s.shell.work.production.local_page;
        let left = x + span - 130. - space::SM - 168.;
        let mut scope = rect(left, top, 168., metrics::ROW, radius::CONTROL, INPUT)
            .key("asset-scope")
            .role("group")
            .label("资产范围");
        for (i, label) in ["全部画布", "当前画布"].into_iter().enumerate() {
            let active = local == (i == 1);
            let mut btn = controls::action(
                format!("asset-scope-{i}"),
                label,
                80.,
                28.,
                move |s: &mut Studio, tx| {
                    let state = &mut s.shell.work.production;
                    state.local_page = i == 1;
                    state.first_page();
                    tx.blur();
                },
            )
            .radius(radius::ELEMENT)
            .a11y_selected(active)
            .hover(c(TOOL.hover))
            .press(c(TOOL.pressed))
            .child(center(
                label,
                font::BODY,
                if active { INK } else { LESS },
                80.,
                28.,
            ));
            if active {
                btn = btn.fill(c(PAPER));
            }
            scope = scope.child(btn.absolute(space::XXS + i as f32 * 80., space::XXS));
        }
        page = page.child(scope);
    }
    let wide = w >= 1030.;
    let width = if wide { 422. } else { 206. };
    let mut foot = rect(w - width - 154., h - 52., width, 40., radius::PANEL, SURF)
        .child(
            controls::button(
                "catalog-script",
                "回到剧本页",
                92.,
                28.,
                false,
                true,
                |s: &mut Studio, _| s.enter_stage(Stage::Script),
            )
            .absolute(width - 197., 6.),
        )
        .child(
            controls::button(
                "catalog-board",
                "前往画布",
                92.,
                28.,
                true,
                true,
                |s: &mut Studio, _| s.enter_stage(Stage::Assets),
            )
            .absolute(width - 98., 6.),
        );
    if wide {
        foot = foot.child(txt(
            "资产与画布使用同一份素材",
            font::CAPTION,
            LESS,
            18.,
            11.,
        ));
    }
    page = page.child(foot);
    page
}
