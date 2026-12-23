//! Shared layout geometry, header, segmented tabs, search toolbar, inline
//! filter chips, card renderers, pagination footer, and live canvas tab.
use super::*;
use crate::canvas::{Kind, Node};
use rune::{Color, ScrollSpec, SurfaceFit, col, row};

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub width: f32,
    pub height: f32,
    pub pad: f32,
    pub span: f32,
    pub search_w: f32,
    pub btn_size: f32,
    pub btn_gap: f32,
    pub search_gap: f32,
}

impl Layout {
    pub(super) fn new(width: f32, height: f32) -> Self {
        let compact = width < 300.;
        let pad = if compact { space::SM } else { 14. };
        let span = (width - 2. * pad).max(160.);
        let btn_size = if compact { metrics::HIT } else { 34. };
        let btn_gap = 2.;
        let search_gap = if compact { space::XXS } else { 6. };
        let icons_w = 3. * btn_size + 2. * btn_gap;
        let search_w = (span - icons_w - search_gap).max(96.);
        Self {
            width,
            height,
            pad,
            span,
            search_w,
            btn_size,
            btn_gap,
            search_gap,
        }
    }

    pub(super) fn grid_columns(&self) -> (usize, f32, f32, f32, f32) {
        let cols = if self.width >= 398. { 3 } else { 2 };
        let gap = 6.;
        let cw = ((self.span - gap * (cols - 1) as f32) / cols as f32).floor();
        let thumb_h = (cw * 0.63).round();
        let card_h = thumb_h + 38.;
        (cols, gap, cw, thumb_h, card_h)
    }
}

pub(super) const HEADER_Y: f32 = 0.;
pub(super) const TABS_Y: f32 = 54.;
pub(super) const TOOLBAR_Y: f32 = 98.;
pub(super) const CHIPS_Y: f32 = 141.;
pub(super) const LIST_TOP: f32 = 174.;
pub(super) const FOOTER_H: f32 = 44.;
pub(super) const MULTI_H: f32 = 46.;

pub(super) fn kind_meta(n: &Node) -> (&'static str, &'static str) {
    match n.kind {
        Kind::Text => ("文本", "text"),
        Kind::Image if n.camera().is_some() => ("全景", "pano"),
        Kind::Image => ("图片", "image"),
        Kind::Video => ("视频", "video"),
        Kind::Audio => ("音频", "wave"),
    }
}

pub(super) fn matches_node(n: &Node, kind: Option<Kind>, only_pano: bool, query: &str) -> bool {
    let kind_ok = match (kind, only_pano) {
        (None, _) => true,
        (Some(Kind::Image), true) => n.kind == Kind::Image && n.camera().is_some(),
        (Some(k), _) => n.kind == k,
    };
    kind_ok
        && (query.is_empty()
            || n.title.to_lowercase().contains(query)
            || n.prompt.to_lowercase().contains(query))
}

pub(super) fn header(s: &Studio, g: Layout) -> El {
    let heading_x = g.pad + 34.;
    let close_x = g.width - g.pad - metrics::HIT;
    let heading_max = (close_x - 8. - heading_x - 26.).max(64.);
    box_at(0., HEADER_Y, g.width, TABS_Y)
        .child(mark(24.).absolute(g.pad, 15.))
        .child(s.canvas_heading(heading_max).absolute(heading_x, 9.))
        .child(
            controls::tool(
                "library-close",
                "side",
                "收起资产管理",
                metrics::HIT,
                metrics::HIT,
                Style::Plain,
                |s: &mut Studio, _| s.shell.shelf.hide(),
            )
            .absolute(close_x, 11.),
        )
}

pub(super) fn tabs(s: &Studio, g: Layout) -> El {
    let active = s.shell.shelf.tab;
    let gap = space::XXS;
    let avail = g.span - 2. * gap;
    let t2 = (avail * 0.37).floor().clamp(84., 116.);
    let t0 = ((avail - t2) * 0.5).floor();
    let t1 = avail - t2 - t0;
    let mut strip = row()
        .key("library-tabs")
        .role("tablist")
        .label("资产范围")
        .gap(gap)
        .size(g.span, metrics::ROW)
        .absolute(g.pad, TABS_Y);
    for (i, (tab, text, tw, tip)) in [
        (AssetTab::Canvas, "画布资产", t0, "浏览并定位当前画布节点"),
        (AssetTab::All, "全部资产", t1, "浏览已打开项目中的素材"),
        (
            AssetTab::Folders,
            "关联文件夹",
            t2,
            "浏览主动关联的本地文件夹",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let on = active == tab;
        let key = format!("library-tab-{i}");
        let control = controls::action(&key, text, tw, metrics::ROW, move |s: &mut Studio, _| {
            s.shell.shelf.set_tab(tab);
        })
        .role("tab")
        .a11y_selected(on)
        .center()
        .radius(radius::ELEMENT)
        .fill(if on { c(LAYER) } else { Color::TRANSPARENT })
        .hover_fill(c(if on { LAYER } else { ROW.hover }))
        .press_fill(c(ROW.pressed))
        .child(caption(
            text,
            font::BODY,
            if on { font::BOLD } else { font::NORMAL },
            if on { LABEL.active } else { LABEL.normal },
        ));
        strip = strip.child(paida_ui::hint::<Studio>(control, &key, tip));
    }
    strip
}

pub(super) fn toolbar(s: &Studio, g: Layout) -> El {
    let shelf = &s.shell.shelf;
    let folder_ready = s.shell.hub.files.root.is_some();
    let search_enabled = shelf.tab != AssetTab::Folders || folder_ready;
    let placeholder = match shelf.tab {
        AssetTab::Canvas => "搜索节点…",
        AssetTab::All => "搜索资产…",
        AssetTab::Folders if folder_ready => "搜索文件…",
        AssetTab::Folders => "先关联本地文件夹",
    };
    let has_text = search_enabled && !shelf.query.text.is_empty();
    let edit_w = (g.search_w - if has_text { 62. } else { 40. }).max(40.);
    let mut search_box = rect(0., 0., g.search_w, metrics::ROW, radius::ELEMENT, INPUT)
        .border(
            space::HAIR,
            c(if !search_enabled {
                FIELD.disabled
            } else if shelf.query.focused {
                FIELD.focus
            } else {
                FIELD.normal
            }),
        )
        .child(
            icon(
                "search",
                15.,
                if !search_enabled {
                    LABEL.disabled
                } else if shelf.query.focused {
                    INK
                } else {
                    LESS
                },
            )
            .absolute(10., 10.5),
        );
    if search_enabled {
        search_box = search_box.child(
            controls::edit(
                "library-search",
                &shelf.query,
                |s: &mut Studio| &mut s.shell.shelf.query,
                placeholder,
                edit_w,
                22.,
                font::BODY,
            )
            .single_line()
            .absolute(32., 8.),
        );
        if has_text {
            search_box = search_box.child(
                controls::tool(
                    "library-search-clear",
                    "close",
                    "清空搜索",
                    24.,
                    24.,
                    Style::Plain,
                    |s: &mut Studio, _| s.shell.shelf.clear_search(),
                )
                .absolute(g.search_w - 28., 6.),
            );
        }
    } else {
        search_box = search_box.child(
            el().key("library-search")
                .role("textbox")
                .label(placeholder)
                .disabled(true)
                .size(edit_w, 22.)
                .center_y()
                .absolute(32., 7.)
                .child(
                    label(placeholder, font::BODY, LABEL.disabled)
                        .max_w(edit_w)
                        .single_line()
                        .truncate(),
                ),
        );
    }
    let multi_enabled = shelf.tab == AssetTab::Canvas && (shelf.multi || !s.board.nodes.is_empty());
    let multi_tip = if shelf.tab != AssetTab::Canvas {
        "仅画布资产支持多选定位"
    } else if !multi_enabled {
        "暂无可多选的节点"
    } else if shelf.multi {
        "退出多选"
    } else {
        "多选节点"
    };
    let filter_enabled = shelf.tab != AssetTab::Folders || folder_ready;
    let filter_tip = if !filter_enabled {
        "先关联本地文件夹"
    } else if shelf.has_filter() {
        shelf.filter_summary()
    } else {
        "按类型筛选"
    };
    let layout_enabled = shelf.tab != AssetTab::Folders || folder_ready;
    let layout_tip = if !layout_enabled {
        "先关联本地文件夹"
    } else if shelf.grid {
        "布局 · 紧凑缩略图"
    } else {
        "布局 · 列表视图"
    };
    let mut bar = box_at(g.pad, TOOLBAR_Y, g.span, metrics::ROW).child(search_box);
    let icon_y = (metrics::ROW - g.btn_size) * 0.5;
    let icon_start = g.search_w + g.search_gap;
    for (i, (glyph, tip, enabled, selected)) in [
        ("task", multi_tip, multi_enabled, shelf.multi),
        (
            "filter",
            filter_tip,
            filter_enabled,
            shelf.menu == Some(ListMenu::Filter) || shelf.has_filter(),
        ),
        (
            if shelf.grid { "grid" } else { "rows" },
            layout_tip,
            layout_enabled,
            shelf.menu == Some(ListMenu::Layout),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let style = if !enabled {
            Style::Disabled
        } else if selected {
            Style::Selected
        } else {
            Style::Plain
        };
        bar = bar.child(
            controls::tool(
                format!("library-action-{i}"),
                glyph,
                tip,
                g.btn_size,
                g.btn_size,
                style,
                move |s: &mut Studio, _| match i {
                    0 => s.shell.shelf.toggle_multi(),
                    1 => s.shell.shelf.toggle_menu(ListMenu::Filter),
                    _ => s.shell.shelf.toggle_menu(ListMenu::Layout),
                },
            )
            .absolute(icon_start + i as f32 * (g.btn_size + g.btn_gap), icon_y),
        );
    }
    bar
}

pub(super) fn filter_chips(s: &Studio, g: Layout, total: usize, allow_text: bool) -> El {
    let shelf = s.shell.active_shelf();
    let meta_w = if g.span < 280. { 42. } else { 48. };
    let chip_w = ((g.span - meta_w - 4. * space::XXS - 2.) / 5.).floor().clamp(36., 48.);
    let strip = box_at(g.pad, CHIPS_Y, g.span, 26.);
    let mut chips = row().gap(space::XXS).items_center();
    for (i, (kind, text, tip)) in [
        (None, "全部", "显示全部类型"),
        (Some(Kind::Image), "图片", "仅显示图片"),
        (Some(Kind::Video), "视频", "仅显示视频"),
        (Some(Kind::Text), "文本", "仅显示文本"),
        (Some(Kind::Audio), "音频", "仅显示音频"),
    ]
    .into_iter()
    .enumerate()
    {
        let enabled = allow_text || kind != Some(Kind::Text);
        let active = shelf.kind == kind && !(kind == Some(Kind::Image) && shelf.only_pano);
        let key = format!("asset-filter-{i}");
        let control = if enabled {
            controls::select(&key, text, chip_w, 26., active, move |s: &mut Studio, _| {
                s.shell.active_shelf_mut().set_filter(kind, false);
            })
        } else {
            el().key(key.clone())
                .size(chip_w, 26.)
                .role("button")
                .label(text)
                .disabled(true)
                .center()
                .radius(13.)
                .child(caption(text, font::BODY, font::NORMAL, LABEL.disabled))
        };
        let tip = if !enabled {
            "本地文件夹仅支持图片、视频和音频"
        } else {
            tip
        };
        chips = chips.child(paida_ui::hint::<Studio>(control, &key, tip));
    }
    let meta = if shelf.only_pano {
        format!("全景 {total}")
    } else {
        format!("{total} 项")
    };
    strip.child(chips.absolute(0., 0.)).child(
        box_at(g.span - meta_w, 0., meta_w, 26.).center_y().child(
            label(
                meta,
                font::MICRO,
                if shelf.only_pano { BLUE } else { MUTED },
            )
            .max_w(meta_w)
            .single_line()
            .truncate(),
        ),
    )
}

pub(super) fn preview_plate(px: Option<&rune::Pixels>, glyph: &str, w: f32, h: f32) -> El {
    let base = el()
        .size(w, h)
        .radius(radius::SMALL)
        .clip_rounded(radius::SMALL)
        .center()
        .fill(c(PAPER));
    match px {
        // RGBA sources must blend with the same matte in both appearances.
        // Keep the image on a child so it cannot replace the backing paint.
        Some(pixels) => base
            .fill(c(MEDIA_TILE))
            .child(el().size(w, h).pixels_fit(pixels, SurfaceFit::Fill)),
        None => base.child(icon(glyph, (h * 0.45).clamp(16., 22.), LESS)),
    }
}

pub(super) fn checkbox(checked: bool) -> El {
    rect(
        0.,
        0.,
        16.,
        16.,
        radius::CHIP,
        if checked { BLUE } else { SURF },
    )
    .border(space::HAIR, c(if checked { BLUE } else { EDGE_STRONG }))
    .center()
    .child(icon("check", 12., if checked { ON_PRIMARY } else { SURF }))
}

#[derive(Clone, Copy)]
pub(super) enum CardBadge<'a> {
    None,
    Check(bool),
    Chevron,
    Add,
    Corner(&'a str),
}

pub(super) struct Card<'a> {
    pub key: String,
    pub a11y: String,
    pub tip: String,
    pub title: &'a str,
    pub detail: &'a str,
    pub preview: El,
    pub selected: bool,
    pub badge: CardBadge<'a>,
    pub overlay_tag: Option<(&'static str, bool)>,
    pub multi_check: Option<bool>,
}

pub(super) fn row_card(card: Card<'_>, w: f32, run: impl Fn(&mut Studio, &mut Tx) + 'static) -> El {
    let h = 56.;
    let right_pad = if matches!(card.badge, CardBadge::None) {
        8.
    } else {
        28.
    };
    let text_w = (w - 64. - right_pad).max(32.);
    let mut face = controls::action(&card.key, &card.a11y, w, h, run)
        .a11y_selected(card.selected)
        .radius(radius::ELEMENT)
        .shrink_by(0.)
        .fill(c(if card.selected { ACCENT_SOFT } else { PANEL }))
        .hover_fill(c(if card.selected {
            ACCENT_SOFT
        } else {
            ROW.hover
        }))
        .press_fill(c(ROW.pressed))
        .child(card.preview.absolute(6., 8.))
        .child(
            caption(
                card.title,
                font::BODY,
                if card.selected {
                    font::MEDIUM
                } else {
                    font::NORMAL
                },
                if card.selected { INK } else { SECONDARY },
            )
            .single_line()
            .max_w(text_w)
            .truncate_fade()
            .absolute(62., 9.),
        )
        .child(
            label(card.detail, font::MICRO, MUTED)
                .single_line()
                .max_w(text_w)
                .truncate_fade()
                .absolute(62., 31.),
        );
    match card.badge {
        CardBadge::None => {}
        CardBadge::Check(on) => face = face.child(checkbox(on).absolute(w - 22., 20.)),
        CardBadge::Chevron => {
            face = face.child(icon("right", 14., MUTED).absolute(w - 21., 21.));
        }
        CardBadge::Add => {
            face = face.child(icon("add", 15., LESS).absolute(w - 22., 20.5));
        }
        CardBadge::Corner(_) => {}
    }
    paida_ui::hint::<Studio>(face, &card.key, &card.tip)
}

pub(super) fn grid_card(
    card: Card<'_>,
    cw: f32,
    card_h: f32,
    thumb_h: f32,
    run: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    let mut thumb = box_at(3., 3., cw - 6., thumb_h)
        .radius(radius::SMALL)
        .clip_rounded(radius::SMALL)
        .child(card.preview);
    if let Some((tag, accent)) = card.overlay_tag {
        thumb = thumb.child(
            center(
                tag,
                font::DETAIL,
                if accent { MEDIA_ACTIVE } else { ON_MEDIA },
                if accent { 34. } else { 30. },
                16.,
            )
            .radius(radius::CHIP)
            .fill(c(MEDIA).alpha(0.76))
            .absolute(4., 4.),
        );
    }
    if let Some(checked) = card.multi_check {
        thumb = thumb.child(
            rect(
                cw - 27.,
                4.,
                17.,
                17.,
                radius::CHIP,
                if checked { BLUE } else { MEDIA_TILE },
            )
            .border(
                space::HAIR,
                c(if checked { BLUE } else { ON_MEDIA_SECONDARY }),
            )
            .center()
            .child(if checked {
                icon("check", 12., ON_MEDIA)
            } else {
                el()
            })
            .layer_opacity(if checked { 1. } else { 0.85 }),
        );
    } else if matches!(card.badge, CardBadge::Chevron) {
        thumb = thumb.child(
            rect(cw - 25., 4., 16., 16., radius::CHIP, MEDIA_TILE)
                .center()
                .child(icon("right", 11., ON_MEDIA))
                .layer_opacity(0.82),
        );
    } else if let CardBadge::Corner(ext) = card.badge {
        let bw = (ext.len() as f32 * 6. + 10.).clamp(26., 42.);
        thumb = thumb.child(
            center(ext, font::DETAIL, ON_MEDIA, bw, 16.)
                .radius(radius::CHIP)
                .fill(c(MEDIA).alpha(0.76))
                .absolute(cw - 10. - bw, thumb_h - 20.),
        );
    }
    let face = controls::action(&card.key, &card.a11y, cw, card_h, run)
        .a11y_selected(card.selected)
        .radius(radius::ELEMENT)
        .shrink_by(0.)
        .fill(c(if card.selected { ACCENT_SOFT } else { CARD }))
        .hover_fill(c(if card.selected {
            ACCENT_SOFT
        } else {
            ROW.hover
        }))
        .press_fill(c(ROW.pressed))
        .child(thumb)
        .child(
            caption(
                card.title,
                font::CAPTION,
                if card.selected {
                    font::MEDIUM
                } else {
                    font::NORMAL
                },
                if card.selected { INK } else { SECONDARY },
            )
            .single_line()
            .max_w(cw - 12.)
            .truncate_fade()
            .absolute(6., thumb_h + 6.),
        )
        .child(
            label(card.detail, font::DETAIL, MUTED)
                .single_line()
                .max_w(cw - 12.)
                .truncate_fade()
                .absolute(6., thumb_h + 23.),
        );
    paida_ui::hint::<Studio>(face, &card.key, &card.tip)
}

pub(super) fn pagination(
    panel: El,
    g: Layout,
    key_prefix: &'static str,
    page: usize,
    total_pages: usize,
    bottom_offset: f32,
    on_change: impl Fn(&mut Studio, usize) + Clone + 'static,
) -> El {
    let y = g.height - bottom_offset - 36.;
    let prev_ok = page > 0;
    let next_ok = page + 1 < total_pages;
    let btn_w = if g.width < 300. { 68. } else { 76. };
    let on_prev = on_change.clone();
    let on_next = on_change;
    let label_w = (g.span - 2. * btn_w - 8.).max(44.);
    panel
        .child(
            controls::button(
                format!("{key_prefix}-0"),
                "上一页",
                btn_w,
                metrics::HIT,
                false,
                prev_ok,
                move |s: &mut Studio, _| on_prev(s, page.saturating_sub(1)),
            )
            .absolute(g.pad, y),
        )
        .child(
            center(
                format!("{} / {}", page + 1, total_pages.max(1)),
                font::MICRO,
                MUTED,
                label_w,
                metrics::HIT,
            )
            .absolute(g.pad + btn_w + 4., y),
        )
        .child(
            controls::button(
                format!("{key_prefix}-1"),
                "下一页",
                btn_w,
                metrics::HIT,
                false,
                next_ok,
                move |s: &mut Studio, _| on_next(s, page + 1),
            )
            .absolute(g.width - g.pad - btn_w, y),
        )
}

fn node_preview(s: &Studio, n: &Node, w: f32, h: f32) -> El {
    let (_, glyph) = kind_meta(n);
    if let Some(path) = &n.image {
        let px = s.still_card(n.id, path, (w * 2.).max(120.));
        preview_plate(Some(&px), glyph, w, h)
    } else if let Some(cover) = n.roll.main().and_then(|clip| s.video_poster(clip)) {
        preview_plate(Some(&cover), glyph, w, h)
    } else {
        preview_plate(None, glyph, w, h)
    }
}

fn node_detail(s: &Studio, n: &Node, tag: &'static str) -> String {
    let group_title = s
        .board
        .group_of(n.id)
        .and_then(|gid| s.board.groups.get(&gid))
        .map(|g| g.title.as_str());
    let base = if let Some(a) = &n.audio {
        format!("{tag} · {}", paida_feature_audio::format_time_ms(a.duration_ms))
    } else if !n.roll.is_empty() {
        format!("{tag} · {} 版", n.roll.len())
    } else {
        tag.to_owned()
    };
    match group_title {
        None => base,
        Some(gt) => format!("{base} · {gt}"),
    }
}

pub(super) fn canvas(s: &Studio, mut panel: El, g: Layout, query: &str, w: f32, h: f32) -> El {
    let shelf = &s.shell.shelf;
    let matched: Vec<&Node> = s
        .board
        .nodes
        .values()
        .rev()
        .filter(|n| matches_node(n, shelf.kind, shelf.only_pano, query))
        .collect();
    let total = matched.len();
    let total_pages = total.div_ceil(PAGE).max(1);
    let page = shelf.page.min(total_pages - 1);
    let more_pages = total > PAGE;
    let multi_h = if shelf.multi { MULTI_H } else { 0. };
    let footer_h = if more_pages { FOOTER_H } else { 0. };
    let list_h = (g.height - LIST_TOP - multi_h - footer_h - 6.).max(48.);

    panel = panel.child(filter_chips(s, g, total, true));

    let items = &matched[(PAGE * page)..(PAGE * (page + 1)).min(total)];
    if items.is_empty() {
        let message = if s.board.nodes.is_empty() {
            "暂无节点"
        } else {
            "没有匹配的节点"
        };
        panel = panel.child(
            center(message, font::CONTROL, MUTED, g.width, 40.)
                .absolute(0., LIST_TOP + list_h * 0.42),
        );
    } else if shelf.grid {
        let (cols, gap, cw, thumb_h, card_h) = g.grid_columns();
        let mut list = col()
            .key(format!("asset-list-{page}-{:?}", shelf.kind))
            .size(g.span, list_h)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .clip_rounded(radius::CONTROL)
            .gap(gap)
            .absolute(g.pad, LIST_TOP);
        for chunk in items.chunks(cols) {
            let mut r = row().size(g.span, card_h).shrink_by(0.).gap(gap);
            for node in chunk {
                let id = node.id;
                let (tag, _) = kind_meta(node);
                let title = if node.title.trim().is_empty() {
                    tag
                } else {
                    node.title.as_str()
                };
                let detail = node_detail(s, node, tag);
                let selected = if shelf.multi {
                    shelf.picked.contains(&id)
                } else {
                    s.session.selected.contains(&id)
                };
                let multi = shelf.multi;
                let overlay_tag = match node.kind {
                    Kind::Image if node.camera().is_some() => Some(("360°", true)),
                    Kind::Video => Some(("视频", false)),
                    Kind::Audio => Some(("音频", false)),
                    _ => None,
                };
                let card = Card {
                    key: format!("locate-node-{id}"),
                    a11y: if multi {
                        format!("{} {title}", if selected { "取消选择" } else { "选择" })
                    } else {
                        format!("定位 {title}")
                    },
                    tip: if multi {
                        format!("{} · {title}", if selected { "取消勾选" } else { "勾选" })
                    } else {
                        format!("定位 {title}")
                    },
                    title,
                    detail: &detail,
                    preview: node_preview(s, node, cw - 6., thumb_h),
                    selected,
                    badge: CardBadge::None,
                    overlay_tag,
                    multi_check: multi.then_some(selected),
                };
                r = r.child(grid_card(
                    card,
                    cw,
                    card_h,
                    thumb_h,
                    move |s: &mut Studio, _| {
                        if s.shell.shelf.multi {
                            s.shell.shelf.toggle_pick(id);
                        } else {
                            s.locate(id, w, h);
                        }
                    },
                ));
            }
            list = list.child(r);
        }
        panel = panel.child(list);
    } else {
        let mut list = col()
            .key(format!("asset-list-{page}-{:?}", shelf.kind))
            .size(g.span, list_h)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .clip_rounded(radius::CONTROL)
            .gap(space::XXS)
            .absolute(g.pad, LIST_TOP);
        for node in items {
            let id = node.id;
            let (tag, _) = kind_meta(node);
            let title = if node.title.trim().is_empty() {
                tag
            } else {
                node.title.as_str()
            };
            let detail = node_detail(s, node, tag);
            let selected = if shelf.multi {
                shelf.picked.contains(&id)
            } else {
                s.session.selected.contains(&id)
            };
            let multi = shelf.multi;
            let card = Card {
                key: format!("locate-node-{id}"),
                a11y: if multi {
                    format!("{} {title}", if selected { "取消选择" } else { "选择" })
                } else {
                    format!("定位 {title}")
                },
                tip: if multi {
                    format!("{} · {title}", if selected { "取消勾选" } else { "勾选" })
                } else {
                    format!("定位 {title}")
                },
                title,
                detail: &detail,
                preview: node_preview(s, node, 48., 40.),
                selected,
                badge: if multi {
                    CardBadge::Check(selected)
                } else {
                    CardBadge::None
                },
                overlay_tag: None,
                multi_check: None,
            };
            list = list.child(row_card(card, g.span, move |s: &mut Studio, _| {
                if s.shell.shelf.multi {
                    s.shell.shelf.toggle_pick(id);
                } else {
                    s.locate(id, w, h);
                }
            }));
        }
        panel = panel.child(list);
    }

    if more_pages {
        panel = pagination(
            panel,
            g,
            "asset-page",
            page,
            total_pages,
            multi_h,
            |s, next| {
                s.shell.shelf.page = next;
            },
        );
    }

    if shelf.multi {
        let picked_count = shelf
            .picked
            .iter()
            .filter(|id| s.board.get(**id).is_some())
            .count();
        let cancel_w = 64.;
        let locate_w = (g.span - cancel_w - space::XS).max(112.);
        let locate_label = if picked_count == 0 {
            "点选节点定位".to_owned()
        } else {
            format!("定位选中 ({picked_count})")
        };
        let bar = box_at(g.pad, g.height - MULTI_H, g.span, MULTI_H)
            .key("asset-multi-bar")
            .child(border(0., 0., g.span, space::HAIR).fill(c(HAIRLINE)))
            .child(
                controls::button(
                    "asset-multi-cancel",
                    "取消",
                    cancel_w,
                    metrics::HIT,
                    false,
                    true,
                    |s: &mut Studio, _| s.shell.shelf.cancel_multi(),
                )
                .absolute(0., 8.),
            )
            .child(
                controls::button(
                    "asset-multi-locate",
                    &locate_label,
                    locate_w,
                    metrics::HIT,
                    true,
                    picked_count > 0,
                    move |s: &mut Studio, _| {
                        let ids = s.shell.shelf.picked.clone();
                        s.locate_many(&ids, w, h);
                    },
                )
                .absolute(cancel_w + space::XS, 8.),
            );
        panel = panel.child(bar);
    }

    panel
}
