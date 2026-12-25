//! Filter and layout popover overlays anchored below the search toolbar.
use super::*;
use paida_ui::menu;

const POPOVER_W: f32 = 216.;

pub(super) fn overlay(
    s: &Studio,
    which: ListMenu,
    edge: f32,
    g: view::Layout,
    w: f32,
    h: f32,
) -> El {
    let shelf = &s.shell.shelf;
    let th = match which {
        ListMenu::Filter if shelf.tab == AssetTab::Canvas => 346.,
        ListMenu::Filter => 282.,
        ListMenu::Layout => 112.,
    };
    let x = (edge - POPOVER_W - g.pad).clamp(space::XS, (w - POPOVER_W - space::XS).max(space::XS));
    let min_y = metrics::TITLE_BAR + space::XS;
    let y = (metrics::TITLE_BAR + 138.).clamp(min_y, (h - th - space::XS).max(min_y));
    let progress = shelf.menu_slide.read(true);
    let mut card = menu::panel("library-popover", [x, y, POPOVER_W, th], progress);
    let dismiss = |s: &mut Studio, tx: &mut Tx| {
        s.shell.shelf.close_menu();
        tx.instant();
    };
    match which {
        ListMenu::Filter => {
            card = card.child(txt("按类型筛选", font::CAPTION, MUTED, space::MD, 9.));
            let active = shelf.active_filter_index();
            let rows: [(&str, &str, &str); 6] = [
                ("filter-all", "全部", "layers"),
                ("filter-image", "图片", "image"),
                ("filter-pano", "全景", "pano"),
                ("filter-video", "视频", "video"),
                ("filter-text", "文本", "text"),
                ("filter-audio", "音频", "wave"),
            ];
            for (i, (key, title, glyph)) in rows.into_iter().enumerate() {
                let enabled = shelf.menu_item_enabled(ListMenu::Filter, i);
                let hot = shelf.menu_hot == Some(i);
                let chosen = active == i && enabled;
                let ink = if enabled { INK } else { LABEL.disabled };
                let row_y = 30. + i as f32 * 34.;
                let mut item = menu::item(
                    key,
                    title,
                    [POPOVER_W - space::XS, 32.],
                    enabled,
                    hot,
                    move |s: &mut Studio, _| {
                        s.shell.shelf.apply_menu_item(ListMenu::Filter, i);
                    },
                )
                .child(icon(glyph, 16., if chosen { BLUE } else { ink }).absolute(10., 8.))
                .child(txt(title, font::BODY, ink, 34., 7.));
                if chosen {
                    item = item.child(icon("check", 15., BLUE).absolute(POPOVER_W - 34., 8.5));
                }
                card = card.child(item.absolute(space::XXS, row_y));
            }
            if shelf.tab == AssetTab::Canvas {
                card = card.child(txt("标签颜色", font::CAPTION, MUTED, space::MD, 240.));
                for (index, (tag, title)) in tags::CHOICES.iter().copied().enumerate() {
                    let slot = 7 + index;
                    let key = format!("filter-tag-{index}");
                    let action =
                        controls::action(&key, title, 30., 30., move |s: &mut Studio, _| {
                            s.shell.shelf.apply_menu_item(ListMenu::Filter, slot);
                        })
                        .center()
                        .child(tags::mark(tag, font::SECTION));
                    let button = tags::state(
                        action,
                        shelf.tagged == Some(tag),
                        shelf.menu_hot == Some(slot),
                    );
                    card = card.child(
                        paida_ui::hint::<Studio>(button, &key, title)
                            .absolute(space::XS + 34. * index as f32, 262.),
                    );
                }
            }
            card = card.child(border(
                space::MD,
                th - 45.,
                POPOVER_W - space::XXL,
                space::HAIR,
            ));
            let reset_enabled = shelf.menu_item_enabled(ListMenu::Filter, 6);
            let reset_hot = shelf.menu_hot == Some(6);
            let reset_ink = if reset_enabled { LESS } else { LABEL.disabled };
            let reset = menu::item(
                "filters-reset",
                "清空筛选",
                [POPOVER_W - space::XS, 32.],
                reset_enabled,
                reset_hot,
                |s: &mut Studio, _| {
                    s.shell.shelf.apply_menu_item(ListMenu::Filter, 6);
                },
            )
            .child(center(
                "清空筛选",
                font::CAPTION,
                reset_ink,
                POPOVER_W - space::XS,
                32.,
            ));
            card = card.child(reset.absolute(space::XXS, th - 39.));
        }
        ListMenu::Layout => {
            card = card.child(txt("布局方式", font::CAPTION, MUTED, space::MD, 9.));
            for (i, (key, title, glyph)) in [
                ("layout-list", "列表视图", "rows"),
                ("layout-grid", "紧凑缩略图", "grid"),
            ]
            .into_iter()
            .enumerate()
            {
                let hot = shelf.menu_hot == Some(i);
                let chosen = usize::from(shelf.grid) == i;
                let mut item = menu::item(
                    key,
                    title,
                    [POPOVER_W - space::XS, 34.],
                    true,
                    hot,
                    move |s: &mut Studio, _| {
                        s.shell.shelf.apply_menu_item(ListMenu::Layout, i);
                    },
                )
                .child(icon(glyph, 16., if chosen { BLUE } else { INK }).absolute(10., 9.))
                .child(txt(title, font::BODY, INK, 34., 8.));
                if chosen {
                    item = item.child(icon("check", 15., BLUE).absolute(POPOVER_W - 34., 9.5));
                }
                card = card.child(item.absolute(space::XXS, 32. + i as f32 * 36.));
            }
        }
    }
    box_at(0., 0., w, h)
        .key("library-popover-layer")
        .role("dialog")
        .modal_tx(true, dismiss)
        .child(
            super::super::scrim(w, h)
                .key("library-popover-dismiss")
                .on_press(dismiss),
        )
        .child(card)
}
