use super::*;
use paida_ui::glyph::scaled;

const PAD: f32 = space::SM * 0.5;
const HIT: f32 = metrics::HIT;

fn header(s: &Studio, width: f32) -> El {
    let picker = s.picker();
    let strip = box_at(0., 0., width, HEAD);
    if picker.removed {
        return strip
            .child(
                controls::scaled_tool(
                    "canvas-trash-back",
                    "back",
                    "返回画布列表",
                    [HIT, HIT],
                    font::SECTION,
                    Style::Plain,
                    |s: &mut Studio, tx| s.picker_layer_back(tx),
                )
                .absolute(PAD, (HEAD - HIT) / 2.),
            )
            .child(txt("已删除的画布", font::BODY, LESS, HIT + space::SM, 14.));
    }
    if picker.search {
        let w = width - 66.;
        return strip
            .child(
                rect(space::XS, space::XS, w, 30., radius::ELEMENT, INPUT)
                    .border(
                        space::HAIR,
                        c(if picker.query.focused {
                            FIELD.focus
                        } else {
                            FIELD.normal
                        }),
                    )
                    .child(scaled("search", font::SECTION, MUTED).absolute(space::XS, 7.))
                    .child(
                        controls::edit(
                            "canvas-search-input",
                            &picker.query,
                            |s: &mut Studio| {
                                let p = s.picker_mut();
                                p.hot = None;
                                &mut p.query
                            },
                            "搜索画布",
                            w - 38.,
                            20.,
                            font::BODY,
                        )
                        .single_line()
                        .absolute(28., 5.),
                    ),
            )
            .child(
                controls::action(
                    "canvas-search-cancel",
                    "取消搜索",
                    46.,
                    30.,
                    |s: &mut Studio, tx| s.search_canvases(false, tx),
                )
                .radius(radius::ELEMENT)
                .hover(c(TOOL.hover))
                .press(c(TOOL.pressed))
                .child(center("取消", font::BODY, LESS, 46., 30.))
                .absolute(width - 52., space::XS),
            );
    }
    let right = width - space::XS - HIT;
    let y = (HEAD - HIT) / 2.;
    let mut strip = strip
        .child(txt("画布列表", font::BODY, MUTED, space::MD, 14.))
        .child(
            controls::scaled_tool(
                "production-canvas-search",
                "search",
                "搜索画布",
                [HIT, HIT],
                metrics::TOOL_ICON,
                Style::Plain,
                |s: &mut Studio, tx| s.search_canvases(true, tx),
            )
            .absolute(right - metrics::ROW, y),
        )
        .child(
            controls::scaled_tool(
                "production-canvas-new",
                "add",
                "新建画布",
                [HIT, HIT],
                metrics::TOOL_ICON,
                Style::Plain,
                Studio::new_picker_canvas,
            )
            .absolute(right, y),
        );
    if !s.board.deleted_canvases().is_empty() {
        strip = strip.child(
            controls::scaled_tool(
                "canvas-trash",
                "trash",
                "查看已删除的画布",
                [HIT, HIT],
                font::SECTION,
                Style::Plain,
                Studio::show_removed,
            )
            .absolute(right - metrics::ROW * 2., y),
        );
    }
    strip
}

fn row(s: &Studio, page: &CanvasInfo, bounds: [f32; 4]) -> El {
    let id = page.id;
    let picker = s.picker();
    let width = bounds[2];
    let key = row_key(id);
    let hot = picker.hot == Some(id);
    let dragging = picker.moving.is_some_and(|m| m.id == id);
    let count = format!("节点 {}", page.node_count);
    let a11y = if picker.removed {
        format!("还原画布 {}，{count}", page.name)
    } else {
        let selected = if page.active {
            "当前画布"
        } else {
            "切换画布"
        };
        let pin = if page.pinned { "已置顶，" } else { "" };
        format!("{}，{pin}{selected}，{count}", page.name)
    };
    let mut cell = el()
        .size(width, PITCH)
        .key(format!("canvas-row-{id}"))
        .radius(radius::CONTROL)
        .shrink_by(0.)
        .hover(c(SUBMENU.hover))
        .press(c(SUBMENU.pressed));
    if page.active || hot || dragging {
        cell = cell.fill(c(if dragging {
            TOOL.pressed
        } else if hot {
            SUBMENU.hover
        } else {
            SUBMENU.active
        }));
    }
    let grip = if picker.search || picker.removed {
        space::SM
    } else {
        30.
    };
    let available = width - grip - HIT - space::SM;
    let mut body = controls::action(&key, &a11y, available, PITCH, move |s: &mut Studio, tx| {
        s.activate_picker_row(id, tx)
    })
    .role("menuitem")
    .no_press_on_return()
    .a11y_selected(page.active)
    .checked(page.active)
    .radius(radius::ELEMENT)
    .hover(c(SUBMENU.hover))
    .press(c(SUBMENU.pressed))
    .child(
        caption(
            &page.name,
            font::BODY,
            if page.active {
                font::MEDIUM
            } else {
                font::NORMAL
            },
            INK,
        )
        .max_w(available - space::XXS)
        .single_line()
        .truncate_fade()
        .absolute(0., 11.),
    )
    .child(txt(&count, font::MICRO, MUTED, 0., 33.));
    if page.pinned {
        body = body.child(
            scaled("pin", font::BODY, LESS).absolute(tabs::measure(&count) + space::XS, 34.),
        );
    }
    if !picker.removed {
        body = body
            .on_secondary_press(move |s: &mut Studio, p, tx| s.inspect_canvas(id, [p.x, p.y], tx));
    }
    let hint = if picker.removed {
        a11y.clone()
    } else {
        format!("{} · {count}", page.name)
    };
    cell = cell.child(paida_ui::hint::<Studio>(body, &key, &hint).absolute(grip, 0.));
    if !picker.search && !picker.removed {
        let grip_key = format!("canvas-grip-{id}");
        let handle = el()
            .size(grip, PITCH)
            .key(grip_key.clone())
            .role("button")
            .label(format!("拖动排序画布“{}”", page.name))
            .center()
            .cursor(if dragging {
                rune::Cursor::Grabbing
            } else {
                rune::Cursor::Grab
            })
            .on_drag(move |s: &mut Studio, d, tx| s.picker_drag(id, d, bounds, tx))
            .child(scaled(
                "canvas-grip",
                font::CONTROL,
                if dragging { INK } else { SUBTLE },
            ));
        cell = cell.child(
            paida_ui::hint::<Studio>(handle, &grip_key, "拖动排序 · ⌥ / Alt + ↑ ↓")
                .absolute(0., 0.),
        );
    }
    let more = if picker.removed {
        controls::scaled_tool(
            format!("canvas-restore-{id}"),
            "undo",
            "还原画布",
            [HIT, HIT],
            font::SECTION,
            Style::Plain,
            move |s: &mut Studio, tx| s.activate_picker_row(id, tx),
        )
    } else {
        controls::scaled_tool(
            format!("canvas-more-{id}"),
            "more",
            &format!("画布“{}”的更多操作", page.name),
            [HIT, HIT],
            font::SECTION,
            Style::Plain,
            move |s: &mut Studio, tx| {
                let at = tx
                    .press_point()
                    .map(|p| [p.window_x, p.window_y + space::MD])
                    .unwrap_or_default();
                s.inspect_canvas(id, at, tx)
            },
        )
    };
    cell = cell.child(
        more.no_press_on_return()
            .absolute(width - HIT - PAD, (PITCH - HIT) * 0.5),
    );
    if let Some(m) = picker.moving
        && m.target == id
        && m.id != id
    {
        let y = if m.after { PITCH - 2. } else { 0. };
        cell = cell.child(rect(space::XXS, y, width - space::XS, 2., 1., BLUE));
    }
    cell
}

fn actions(s: &Studio, menu: &Actions, x: f32, y: f32, w: f32, h: f32) -> El {
    let height = 3. * 34. + space::XS;
    let width = metrics::CANVAS_LIST_ACTIONS;
    let [px, py] = menu.at;
    let ax = if px == 0. {
        x + metrics::CANVAS_LIST - space::SM
    } else {
        px - width + space::SM
    };
    let ay = if py == 0. {
        y + HEAD
    } else if py + height > h - space::XS {
        py - height - HIT
    } else {
        py
    };
    let rect = [
        ax.clamp(space::XS, (w - width - space::XS).max(space::XS)),
        ay.clamp(
            metrics::TITLE_BAR,
            (h - height - space::XS).max(metrics::TITLE_BAR),
        ),
        width,
        height,
    ];
    let mut panel = menu::panel("canvas-options", rect, 1.)
        .label(format!("画布“{}”的更多操作", menu.target.name))
        .child(super::super::super::panel_backing(width, height));
    let pin = if menu.target.pinned {
        "取消置顶"
    } else {
        "置顶"
    };
    for (i, name) in [pin, "重命名", "删除画布"].into_iter().enumerate() {
        let enabled = i != 2 || s.board.has_multiple_canvases();
        let tone = if enabled { INK } else { LABEL.disabled };
        let key = MORE_KEYS[i];
        let selected = menu.hot == Some(i);
        let mut opt = menu::item(
            key,
            name,
            [width - space::XS, 34.],
            enabled,
            selected,
            move |s: &mut Studio, tx| s.canvas_action(i, tx),
        )
        .focusable(enabled)
        .on_hover_change(move |s: &mut Studio, on, tx| {
            if on
                && enabled
                && let Some(m) = &mut s.picker_mut().actions
            {
                m.hot = Some(i);
                tx.instant();
            }
        })
        .child(txt(name, font::BODY, tone, space::SM, 8.));
        if !enabled {
            opt = paida_ui::hint::<Studio>(opt, key, "项目需要至少保留一张画布");
        }
        panel = panel.child(opt.absolute(space::XXS, space::XXS + i as f32 * 34.));
    }
    panel
}

fn confirm_remove(s: &Studio, menu: &Actions, w: f32, h: f32) -> El {
    let size = metrics::RENAME_WIDTH.min(w - 2. * space::MD);
    let high = if s.picker().error.is_some() {
        220.
    } else {
        180.
    };
    let x = (w - size) * 0.5;
    let y = (h - high) * 0.5;
    let target = &menu.target;
    let mut dialog = rect(x, y, size, high, radius::PANEL, SURF)
        .key("canvas-delete-dialog")
        .role("dialog")
        .label(format!("删除画布“{}”", target.name))
        .elevation(POPOVER_SHADOW)
        .child(super::super::super::panel_backing(size, high))
        .child(title("删除画布？", font::TITLE, space::XL, space::LG))
        .child(
            txt(
                format!("「{}」 · {} 个节点", target.name, target.node_count),
                font::BODY,
                INK,
                space::XL,
                56.,
            )
            .max_w(size - space::XL * 2.)
            .single_line()
            .truncate_fade(),
        )
        .child(txt(
            "可在当前项目的「已删除的画布」中还原。",
            font::BODY,
            LESS,
            space::XL,
            82.,
        ))
        .child(
            controls::button(
                "canvas-delete-cancel",
                "取消",
                80.,
                metrics::ROW,
                false,
                true,
                Studio::picker_layer_back,
            )
            .no_press_on_return()
            .absolute(size - space::XL - 174., high - 58.),
        )
        .child(
            controls::action(
                "canvas-delete-confirm",
                "确认删除画布",
                86.,
                metrics::ROW,
                |s: &mut Studio, tx| s.canvas_action(3, tx),
            )
            .no_press_on_return()
            .radius(radius::CONTROL)
            .fill(c(DANGER_BG))
            .hover(c(DANGER_BG).alpha(0.83))
            .press(c(TOOL.pressed))
            .child(center("删除画布", font::BODY, DANGER, 86., metrics::ROW))
            .absolute(size - space::XL - 86., high - 58.),
        );
    if let Some(error) = &s.picker().error {
        dialog = dialog.child(
            txt(error, font::CAPTION, DANGER, space::XL, 112.)
                .max_w(size - 2. * space::XL)
                .max_lines(2),
        );
    }
    dialog
}

pub(in crate::studio::shell::production) fn view(
    s: &Studio,
    w: f32,
    h: f32,
    [x, y]: Point,
    root: El,
) -> El {
    let state = &s.shell.work.production;
    let picker = &state.picker;
    let pages = picker.rows(s);
    let width = metrics::CANVAS_LIST.min(w - 2. * space::XS);
    let x = x.clamp(space::XS, (w - width - space::XS).max(space::XS));
    let y = y.clamp(
        metrics::TITLE_BAR + space::XS,
        (h - HEAD - PITCH - space::MD).max(metrics::TITLE_BAR + space::XS),
    );
    let error_h = if picker.error.is_some() && picker.actions.is_none() {
        metrics::ROW
    } else {
        0.
    };
    let maximum = ((h - y - HEAD - PAD - space::SM - error_h) / PITCH)
        .floor()
        .clamp(1., 7.);
    let list_h = PITCH * (pages.len().max(1) as f32).min(maximum);
    let height = HEAD + list_h + PAD + error_h;
    let bounds = [x + PAD, y + HEAD, width - PAD * 2., list_h];
    let mut list = rune::col()
        .key("production-canvas-list")
        .size(bounds[2], list_h)
        .clip_rounded(radius::CONTROL)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        });
    if pages.is_empty() {
        let note = if picker.removed {
            "没有已删除的画布"
        } else {
            "没有匹配的画布"
        };
        list =
            list.child(center(note, font::BODY, MUTED, bounds[2], list_h).key("canvas-no-results"));
    }
    for page in &pages {
        list = list.child(row(s, page, bounds));
    }
    let mut panel = menu::panel(
        "production-menu",
        [x, y, width, height],
        state.transition.read(true),
    )
    .label("画布列表")
    .child(super::super::super::panel_backing(width, height))
    .child(header(s, width))
    .child(list.absolute(PAD, HEAD));
    if error_h > 0. {
        panel = panel.child(
            txt(
                picker.error.as_deref().unwrap_or_default(),
                font::CAPTION,
                DANGER,
                space::SM,
                HEAD + list_h + 5.,
            )
            .max_w(width - space::XL)
            .max_lines(2),
        );
    }
    let mut overlay = box_at(0., 0., w, h)
        .key("production-popup")
        .modal_tx(true, Studio::picker_layer_back)
        .key_layer(Studio::production_menu_key)
        .child(super::super::super::scrim(w, h).on_press(Studio::leave_picker))
        .child(panel);
    if let Some(more) = &picker.actions {
        let backdrop = super::super::super::scrim(w, h).on_press(Studio::picker_layer_back);
        overlay = if more.confirm {
            overlay
                .child(backdrop.fill(c(BG).alpha(0.56)))
                .child(confirm_remove(s, more, w, h))
        } else {
            overlay.child(backdrop).child(actions(s, more, x, y, w, h))
        };
    }
    root.child(overlay)
}
