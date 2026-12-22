//! Private, per-board asset browser. Node selection and navigation use the canvas model.
//! A folder link is a shortcut to a picker, never permission to scan a directory.
use super::*;
use graph::{GROUPS, Kind};

#[derive(Clone, Copy, PartialEq)]
pub enum ListMenu {
    Filter,
    Layout,
    Tag(usize, f32),
}
pub struct Library {
    pub open: bool,
    pub width: f32,
    tab: usize,
    search: TextEdit,
    scroll: f32,
    grid: bool,
    multi: bool,
    picked: Vec<usize>,
    kind: Option<Kind>,
    tagged: Option<usize>,
    folded: [bool; 5],
    pub menu: Option<ListMenu>,
}
impl Default for Library {
    fn default() -> Self {
        Self {
            open: false,
            width: metrics::ASSET_PANEL,
            tab: 0,
            search: TextEdit::default(),
            scroll: 0.,
            grid: false,
            multi: false,
            picked: vec![],
            kind: None,
            tagged: None,
            folded: [false; 5],
            menu: None,
        }
    }
}
impl Desk {
    pub fn toggle_library(&mut self) {
        self.cancel_board_action();
        let lib = &mut self.active().library;
        lib.open = !lib.open;
        lib.menu = None;
    }
    fn library_tab(&mut self, j: usize) {
        let lib = &mut self.active().library;
        lib.tab = j;
        lib.menu = None;
        lib.scroll = 0.;
        lib.search = TextEdit::default();
        lib.kind = None;
        lib.tagged = None;
        lib.multi = false;
        lib.picked.clear();
    }
}
fn limit(w: f32) -> f32 {
    (w - 590.).clamp(290., 460.).min((w * 0.34).max(310.))
}
pub fn left(s: &Desk, w: f32) -> f32 {
    if !matches!(s.tabs.active, Page::Canvas(_)) {
        return 0.;
    }
    let lib = &s.state().library;
    let progress = s.motion.library.read(lib.open);
    (lib.width.min(limit(w)) * progress).round()
}
pub fn draw(s: &Desk, mut frame: El, w: f32, h: f32, span: f32) -> El {
    let lib = &s.state().library;
    let width = lib.width.min(limit(w));
    let mut pane = rect(span - width, 0., width, h, 0., PANEL_SIDE)
        .key("asset-library")
        .clip_rounded(0.)
        .child(header(s, width))
        .child(border(width - 1., 0., 1., h).fill(c(HAIRLINE)));
    if lib.tab == 2 {
        pane = pane.child(folders(s, width, h));
    } else {
        pane = pane.child(controls(s, width)).child(results(s, width, h));
    }
    if lib.multi && lib.tab == 1 && !lib.picked.is_empty() {
        let name = format!("添加到画布  ·  {}", lib.picked.len());
        pane = pane.child(
            btn("collect-assets", &name, width - 38., 36., true, |s| {
                let ids = std::mem::take(&mut s.active().library.picked);
                for id in ids {
                    let name = s.display_name(id).to_owned();
                    s.add_node(id, &name)
                }
                s.active().library.multi = false;
            })
            .absolute(19., h - 49.),
        );
    }
    if let Some(menu) = lib.menu {
        pane = pane.child(popup(s, menu, width, h));
    }
    if !lib.open {
        pane = pane.inert();
    }
    frame = frame.child(pane);
    // Rounded fractional widths must not unmount the captured divider during a drag.
    if lib.open && s.motion.library.read(lib.open) >= 0.985 {
        frame =
            frame.child(split::divider(s, 0, h - 30., limit(w), width).absolute(span - 6., 15.));
    }
    frame
}
fn header(s: &Desk, w: f32) -> El {
    let name = &s.board().title;
    let tw = (name.chars().count() as f32 * 13.4 + 11.).clamp(72., w - 139.);
    let mut head = box_at(0., 0., w, 101.)
        .child(
            hit("back-home", "返回首页", 42., 42., |s| {
                s.visit(Page::Home)
            })
            .center()
            .child(mark(26.))
            .absolute(10., 9.),
        )
        .child(
            action("header-title", name, tw, 34., |s, tx| {
                s.rename_board();
                tx.focus("board-name", false)
            })
            .hover(c(PAPER))
            .radius(radius::ELEMENT)
            .child(caption(trim(name, ((tw - 7.) / 13.) as usize), 13., 560., INK).absolute(5., 7.))
            .absolute(55., 13.),
        )
        .child(
            tool("header-menu", "drop", "项目菜单", 24., 27., |s| {
                s.popup(popover::Panel::Project, [10., 50.])
            })
            .absolute(55. + tw, 16.5),
        )
        .child(
            tool(
                "library-close",
                "sideR",
                "收起资产管理",
                32.,
                32.,
                |s| s.toggle_library(),
            )
            .absolute(w - 46., 14.),
        );
    let step = (w - 25.) / 3.;
    for (i, tag) in ["画布资产", "全部资产", "关联文件夹"]
        .into_iter()
        .enumerate()
    {
        let on = s.state().library.tab == i;
        let width = (if i == 2 { 87f32 } else { 72. }).min(step);
        let x = if w >= 300. {
            14. + i as f32 * 76.
        } else {
            10. + i as f32 * step
        };
        head = head.child(
            hit(format!("library-tab-{i}"), tag, width, 36., move |s| {
                s.library_tab(i)
            })
            .role("tab")
            .a11y_selected(on)
            .center()
            .radius(radius::ELEMENT)
            .fill(if on { c(LAYER) } else { Color::TRANSPARENT })
            .hover(c(EDGE))
            .child(caption(
                tag,
                font::BODY,
                if on { 570. } else { 470. },
                if on { INK } else { LESS },
            ))
            .absolute(x, 58.),
        );
    }
    head
}
fn controls(s: &Desk, w: f32) -> El {
    let lib = &s.state().library;
    let sw = w - 140.;
    let mut bar = box_at(14., 102., w - 26., 36.).child(
        rect(0., 0., sw, 36., 8., PANEL_SIDE)
            .border(
                1.,
                c(if lib.search.focused {
                    FIELD.focus
                } else {
                    FIELD.normal
                }),
            )
            .child(icon("search", 15., LESS).absolute(11., 10.5))
            .child(
                edit(
                    "library-search",
                    &lib.search,
                    |s| &mut s.active().library.search,
                    if lib.tab == 0 {
                        "搜索节点..."
                    } else {
                        "搜索资产..."
                    },
                    sw - 45.,
                    29.,
                    12.5,
                )
                .single_line()
                .absolute(36., 9.),
            ),
    );
    for (i, (ic, title, selected)) in [
        ("task", "多选", lib.multi),
        ("filter", "筛选", lib.kind.is_some() || lib.tagged.is_some()),
        (
            if lib.grid { "grid" } else { "rows" },
            "布局",
            lib.menu == Some(ListMenu::Layout),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let control = tool(
            format!("library-action-{i}"),
            ic,
            title,
            34.,
            34.,
            move |s| {
                let lib = &mut s.active().library;
                match i {
                    0 => {
                        lib.multi = !lib.multi;
                        lib.menu = None;
                        lib.picked.clear();
                    }
                    1 => lib.menu = Some(ListMenu::Filter),
                    _ => lib.menu = Some(ListMenu::Layout),
                }
            },
        )
        .fill(if selected {
            c(SLOT)
        } else {
            Color::TRANSPARENT
        });
        bar = bar.child(control.absolute(sw + 3. + 38. * i as f32, 1.))
    }
    bar
}
struct Asset {
    id: usize,
    group: Option<usize>,
    label: String,
    art: usize,
    glyph: &'static str,
    tag: Option<usize>,
}
fn items(s: &Desk) -> Vec<Asset> {
    let lib = &s.state().library;
    let q = lib.search.text.trim().to_lowercase();
    if lib.tab == 0 {
        s.board()
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                if n.hidden
                    || lib.kind.is_some_and(|k| n.kind != k)
                    || lib.tagged.is_some_and(|t| n.tag != Some(t))
                    || !(n.serial_name().to_lowercase().contains(&q)
                        || n.prompt.text.to_lowercase().contains(&q))
                {
                    return None;
                }
                Some(Asset {
                    id: i,
                    group: n.group,
                    label: n.serial_name(),
                    art: n.art,
                    glyph: n.kind.glyph(),
                    tag: n.tag,
                })
            })
            .collect()
    } else {
        s.assets()
            .into_iter()
            .filter_map(|(name, art, ty)| {
                let kind = match ty {
                    "视频" => Kind::Video,
                    "场景" => Kind::Place,
                    "角色" => Kind::Actor,
                    _ => Kind::Image,
                };
                if lib.kind.is_some_and(|k| kind != k) || !name.to_lowercase().contains(&q) {
                    return None;
                }
                Some(Asset {
                    id: art,
                    group: None,
                    label: name.to_string(),
                    art,
                    glyph: kind.glyph(),
                    tag: None,
                })
            })
            .collect()
    }
}
fn folders(s: &Desk, w: f32, h: f32) -> El {
    let folder = s.linked_folder();
    let y = ((h - 100.) * 0.5 - 68.).max(180.);
    let name = folder
        .and_then(|p| p.file_name())
        .map(|v| v.to_string_lossy().into_owned())
        .unwrap_or_else(|| "暂无关联文件夹".to_owned());
    let mut pane = box_at(0., y, w, 158.)
        .child(icon("folder", 29., SUBTLE).absolute(w / 2. - 14., 6.))
        .child(center(trim(&name, 16), 14., LESS, w, 34.).absolute(0., 43.))
        .child(
            action(
                "library-folder",
                if folder.is_some() {
                    "从文件夹选择"
                } else {
                    "连接本地文件夹"
                },
                157.,
                34.,
                |s, tx| {
                    if s.linked_folder().is_some() {
                        local::choose(tx, s.linked_folder().cloned())
                    } else {
                        s.connect_folder(tx)
                    }
                },
            )
            .radius(radius::ELEMENT)
            .fill(c(PAPER))
            .hover(c(SELECTED))
            .center()
            .child(label(
                if folder.is_some() {
                    "从文件夹选择"
                } else {
                    "连接本地文件夹"
                },
                font::BODY,
                INK,
            ))
            .absolute((w - 157.) * 0.5, 84.),
        );
    if folder.is_some() {
        pane = pane.child(
            hit("manage-linked", "管理关联文件夹", 126., 29., |s| {
                s.dialog = Dialog::Folder
            })
            .center()
            .child(label("管理关联文件夹", font::CAPTION, LESS))
            .absolute((w - 126.) / 2., 124.),
        );
    }
    pane
}
fn results(s: &Desk, w: f32, h: f32) -> El {
    let lib = &s.state().library;
    let entries = items(s);
    let ht = h
        - 150.
        - if lib.multi && lib.tab == 1 && !lib.picked.is_empty() {
            53.
        } else {
            0.
        };
    if entries.is_empty() {
        let message = if lib.tab == 0 && s.board().is_empty() {
            "暂无节点"
        } else {
            "没有匹配的内容"
        };
        return center(message, font::CONTROL, DIM, w, 36.).absolute(0., 147. + ht * 0.5);
    }
    let columns: usize = if lib.grid {
        if w >= 398. { 3 } else { 2 }
    } else {
        1
    };
    let cw = (w - 24. - 6. * (columns - 1) as f32) / columns as f32;
    let row_h = if lib.grid { cw * 0.63 + 36. } else { 56. };
    let mut fences = vec![];
    let mut locations = vec![];
    let mut y = 2.;
    for g in (0..5).map(Some).chain([None]) {
        let mut section = entries.iter().filter(|e| e.group == g).peekable();
        if section.peek().is_none() {
            continue;
        }
        if let Some(num) = g {
            fences.push((num, y));
            y += 34.;
            if lib.folded[num] {
                continue;
            }
        }
        let mut count = 0;
        for e in section {
            locations.push((
                e,
                12. + (cw + 6.) * (count % columns) as f32,
                y + (count / columns) as f32 * row_h,
            ));
            count += 1;
        }
        y += count.div_ceil(columns) as f32 * row_h;
    }
    let max = (y - ht + 10.).max(0.);
    let dy = lib.scroll.min(max);
    let mut list = box_at(0., 150., w, ht)
        .key("library-items")
        .clip_rounded(0.)
        .on_wheel(move |s: &mut Desk, e, tx| {
            s.active().library.scroll = (dy - e.dy).clamp(0., max);
            tx.instant();
            true
        });
    for (g, top) in fences {
        let y = top - dy;
        if y + 34. <= 0. || y >= ht {
            continue;
        }
        list = list.child(
            hit(
                format!("library-group-{g}"),
                GROUPS[g],
                cw.max(w - 24.),
                30.,
                move |s| {
                    let l = &mut s.active().library;
                    l.folded[g] = !l.folded[g];
                },
            )
            .radius(radius::SMALL)
            .hover(c(CARD))
            .child(icon(if lib.folded[g] { "right" } else { "drop" }, 12., LESS).absolute(3., 9.))
            .child(txt(GROUPS[g], font::CAPTION, LESS, 23., 6.))
            .absolute(12., y),
        );
    }
    let selected = s.selected_nodes();
    for (e, x, top) in locations {
        let y = top - dy;
        if y + row_h <= 0. || y >= ht {
            continue;
        }
        list = list.child(item(s, e, cw, row_h, selected.contains(&e.id), y).absolute(x, y));
    }
    list
}
fn item(s: &Desk, e: &Asset, w: f32, h: f32, selected: bool, y: f32) -> El {
    let lib = &s.state().library;
    let grid = lib.grid;
    let id = e.id;
    let board = lib.tab == 0;
    let on = if board {
        selected
    } else {
        lib.picked.contains(&id)
    };
    let mut face = action(
        format!("library-item-{id}"),
        &e.label,
        w,
        h - 4.,
        move |s, tx| {
            let many = s.state().library.multi || tx.mods().shift;
            if board {
                if many {
                    s.toggle_selection(id)
                } else {
                    s.pick_node(id)
                }
                s.reveal(id);
            } else if many {
                let selected = &mut s.active().library.picked;
                if selected.contains(&id) {
                    selected.retain(|v| *v != id)
                } else {
                    selected.push(id)
                }
            } else {
                let name = s.display_name(id).to_owned();
                s.add_node(id, &name);
            }
        },
    )
    .radius(radius::ELEMENT)
    .fill(if on {
        c(ACCENT_SOFT)
    } else {
        Color::TRANSPARENT
    })
    .hover(c(LAYER));
    let (x0, y0, ww, hh) = if grid {
        (3., 3., w - 6., h - 36.)
    } else {
        (6., 6., 55., 40.)
    };
    let art = if e.art < graph::NOTE || e.art >= local::START {
        s.pics.photo(e.art, ww, hh, 6.)
    } else {
        el().size(ww, hh)
            .fill(c(HOVER_SOFT))
            .radius(radius::SMALL)
            .center()
            .child(icon(e.glyph, font::TITLE, LESS))
    };
    face = face.child(art.absolute(x0, y0));
    let (tx, ty) = if grid { (5., h - 29.) } else { (71., 16.) };
    face = face.child(
        label(&e.label, 12.5, if on { INK } else { LESS })
            .max_w((w - tx - 30.).max(35.))
            .single_line()
            .truncate_fade()
            .absolute(tx, ty),
    );
    if lib.multi {
        face = face.child(
            rect(w - 24., ty + 2., 16., 16., 5., if on { BLUE } else { SURF })
                .border(1., c(if on { BLUE } else { EDGE_STRONG }))
                .child(icon("check", 12., if on { ON_PRIMARY } else { SURF }).absolute(2., 2.)),
        );
    } else if board {
        let dot = if let Some(c) = e.tag {
            rect(7., 7., 9., 9., 4.5, TAGS[c])
        } else {
            icon("more", 14., MUTED).absolute(4., 4.)
        };
        face = face.child(
            hit(
                format!("library-tag-{id}"),
                "标签颜色",
                23.,
                23.,
                move |s| {
                    s.active().library.menu = Some(ListMenu::Tag(id, 150. + y + ty));
                },
            )
            .hover(c(HOVER))
            .radius(radius::CHIP)
            .child(dot)
            .absolute(w - 27., ty - 1.),
        );
    } else {
        face = face.child(icon("add", 15., LESS).absolute(w - 23., ty + 2.))
    }
    face
}
fn popup(s: &Desk, menu: ListMenu, w: f32, h: f32) -> El {
    let lib = &s.state().library;
    let tw = 228.;
    let (top, th) = match menu {
        ListMenu::Filter => (143., if lib.tab == 0 { 263. } else { 197. }),
        ListMenu::Tag(_, top) => (top.clamp(92., h - 106.), 92.),
        ListMenu::Layout => (143., if lib.tab == 0 { 213. } else { 116. }),
    };
    let mut panel = overlay::popup(w - tw - 13., top, tw, th)
        .key("library-popover")
        .role("dialog")
        .modal(true, |s: &mut Desk| s.active().library.menu = None)
        .fill(c(LAYER));
    if menu == ListMenu::Layout {
        panel = panel.child(txt("布局方式", font::CAPTION, MUTED, 15., 10.));
        for (i, title) in ["列表视图", "宫格视图", "展开全部编组", "收起全部编组"]
            .into_iter()
            .enumerate()
        {
            if i >= 2 && lib.tab != 0 {
                break;
            }
            let top = 35. + i as f32 * 36. + if i > 1 { 28. } else { 0. };
            let mut opt = hit(format!("layout-{i}"), title, tw - 10., 35., move |s| {
                let lib = &mut s.active().library;
                if i < 2 {
                    lib.grid = i == 1;
                } else {
                    lib.folded.fill(i == 3);
                }
                lib.scroll = 0.;
                lib.menu = None;
            })
            .radius(radius::ELEMENT)
            .hover(c(SELECTED))
            .child(txt(title, font::BODY, INK, 11., 8.));
            if i == usize::from(lib.grid) {
                opt = opt.child(icon("check", 17., INK).absolute(tw - 40., 8.))
            }
            panel = panel.child(opt.absolute(5., top));
        }
        if lib.tab == 0 {
            panel = panel.child(txt("分组设置", font::CAPTION, MUTED, 15., 112.));
        }
        return panel;
    }
    if menu == ListMenu::Filter {
        panel = panel.child(txt("节点类型", font::CAPTION, MUTED, 15., 12.));
        let types = [
            Kind::Text,
            Kind::Image,
            Kind::Video,
            Kind::Audio,
            Kind::Actor,
            Kind::Place,
        ];
        for (i, k) in types.into_iter().enumerate() {
            let on = lib.kind == Some(k);
            panel = panel.child(
                hit(format!("filter-{i}"), k.label(), 98., 31., move |s| {
                    let lib = &mut s.active().library;
                    lib.kind = (!on).then_some(k);
                    lib.scroll = 0.;
                })
                .fill(c(if on { ACCENT_ACTIVE } else { SLOT }))
                .hover(c(SELECTED))
                .radius(7.)
                .child(icon(k.glyph(), 15., if on { BLUE } else { LESS }).absolute(11., 8.))
                .child(txt(k.label(), font::CAPTION, INK, 36., 6.))
                .absolute(13. + (i % 2) as f32 * 104., 38. + (i / 2) as f32 * 36.),
            );
        }
        panel = panel.child(
            hit("filters-reset", "清空全部", tw - 22., 31., |s| {
                let lib = &mut s.active().library;
                lib.tagged = None;
                lib.kind = None;
                lib.menu = None;
                lib.scroll = 0.;
            })
            .radius(7.)
            .hover(c(HOVER))
            .center()
            .child(label("清空全部", font::CAPTION, LESS))
            .absolute(11., th - 39.),
        );
        if lib.tab != 0 {
            return panel;
        }
    }
    let y = if menu == ListMenu::Filter { 150. } else { 10. };
    panel = panel.child(txt("标签颜色", font::CAPTION, MUTED, 15., y));
    for (i, name) in ["青绿", "靛蓝", "紫色", "橙色", "黄色", "无标签"]
        .into_iter()
        .enumerate()
    {
        let tag = (i < TAGS.len()).then_some(i);
        let active = if let ListMenu::Tag(id, _) = menu {
            s.board().nodes[id].tag == tag
        } else {
            lib.tagged == tag
        };
        let mut cell = hit(format!("tag-pick-{i}"), name, 30., 30., move |s| {
            if let ListMenu::Tag(id, _) = menu {
                let doc = s.board_mut();
                if doc.alive(id) && doc.nodes[id].tag != tag {
                    doc.history
                        .record(editing::Change::Tag(id, doc.nodes[id].tag));
                    doc.nodes[id].tag = tag;
                }
                s.active().library.menu = None;
            } else {
                let lib = &mut s.active().library;
                lib.tagged = if active { None } else { tag };
                lib.scroll = 0.;
            }
        })
        .radius(radius::ELEMENT)
        .hover(c(SELECTED))
        .center();
        cell = if let Some(color) = tag {
            cell.child(rect(7., 7., 16., 16., 8., TAGS[color]))
        } else {
            cell.child(icon("close", 16., LESS))
        };
        if active {
            cell = cell.border(1., c(EDGE_STRONG));
        }
        panel = panel.child(cell.absolute(12. + i as f32 * 34., y + 28.));
    }
    panel
}
