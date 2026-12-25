//! The library and launcher use the same cards with different information
//! density. They never install samples or start a decoder for a thumbnail.
use super::*;
use rune::{SurfaceFit, TextEdit};
use std::{
    path::Path,
    time::{Duration, SystemTime},
};
mod cards;
mod categories;
pub(super) use cards::thumb;
use categories::Category;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Filter {
    #[default]
    All,
    Favorites,
    Offline,
}
impl Filter {
    pub(super) const ALL: &'static [(Self, &'static str, &'static str)] = &[
        (Self::All, "filter-all", "全部项目"),
        (Self::Favorites, "filter-stars", "已收藏"),
        (Self::Offline, "filter-offline", "暂不可用"),
    ];
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Order {
    #[default]
    Modified,
    Created,
    Recent,
    Name,
}
impl Order {
    pub(super) const ALL: &'static [(Self, &'static str, &'static str)] = &[
        (Self::Modified, "order-modified", "修改时间"),
        (Self::Created, "order-created", "创建时间"),
        (Self::Recent, "order-recent", "最近打开"),
        (Self::Name, "order-name", "项目名称"),
    ];
}
pub(super) const TIMES: &[(u32, &str)] = &[
    (0, "全部时间"),
    (7, "最近一周"),
    (30, "最近一个月"),
    (90, "最近三个月"),
];

#[derive(Default)]
pub(super) struct Gallery {
    pub open: bool,
    category: Category,
    subject_page: usize,
    search: bool,
    input: TextEdit,
    pub filter: Filter,
    pub days: u32,
    pub order: Order,
    pub hover: Option<PathBuf>,
    control_focus: Option<PathBuf>,
    halo: Slide,
    animated: Option<PathBuf>,
    reveal: Slide,
}
impl Gallery {
    pub(super) fn tick(&mut self, now: f64, reduce: bool) -> bool {
        if self.hover.is_some() && self.hover != self.animated {
            self.animated = self.hover.clone();
            self.halo.snap(0.);
        }
        let hot = self
            .halo
            .step(now, self.hover.is_some(), duration::HOVER, reduce);
        hot | self.reveal.step(now, self.search, duration::MENU, reduce)
    }
    fn hover_at(&self, path: &Path) -> f32 {
        if self.animated.as_deref() == Some(path) {
            self.halo.at()
        } else {
            0.
        }
    }
    fn filtered(&self, s: &Studio) -> Vec<usize> {
        let query = self.input.text.trim().to_lowercase();
        let at = |i: usize| {
            s.shell.index.get(&s.shell.recent[i]).map(|v| {
                if self.order == Order::Created {
                    v.created
                } else {
                    v.modified
                }
            })
        };
        let mut items: Vec<usize> = s
            .shell
            .recent
            .iter()
            .enumerate()
            .filter_map(|(i, path)| {
                if s.drama_project(path) != (self.category == Category::Drama) {
                    return None;
                }
                if self.filter == Filter::Favorites && !s.shell.favorites.contains(path) {
                    return None;
                }
                if self.filter == Filter::Offline
                    && (s.opened(path).is_some() || s.shell.index.issue(path).is_none())
                {
                    return None;
                }
                if self.days != 0
                    && at(i).is_none_or(|t| {
                        t.elapsed().unwrap_or_default()
                            > Duration::from_secs(u64::from(self.days) * 86_400)
                    })
                {
                    return None;
                }
                if !query.is_empty() && !s.title_for(path).to_lowercase().contains(&query) {
                    return None;
                }
                Some(i)
            })
            .collect();
        match self.order {
            Order::Recent => {}
            Order::Name => {
                items.sort_by_cached_key(|&i| s.title_for(&s.shell.recent[i]).to_lowercase())
            }
            _ => items.sort_by_cached_key(|&i| std::cmp::Reverse(at(i))),
        }
        items
    }
}

impl Studio {
    pub(super) fn show_library(&mut self) {
        self.shell.gallery.open = true;
        self.shell.gallery.category = Category::Boards;
        self.shell.reset_hover();
        for path in &self.shell.recent {
            self.shell.index.request(path.clone());
        }
    }
    pub(super) fn show_drama_library(&mut self) {
        self.show_library();
        self.shell.gallery.category = Category::Drama;
    }
    pub(super) fn search_library(&mut self, tx: &mut Tx) {
        if !self.shell.gallery.open {
            self.show_library();
        }
        self.shell.gallery.search = true;
        tx.focus("project-search", false);
    }
    pub(super) fn library_key(&mut self, e: &KeyEvent, tx: &mut Tx) -> Option<bool> {
        if e.is_command('f') || e.is_command('k') {
            self.search_library(tx);
            tx.instant();
            return Some(true);
        }
        if !self.shell.gallery.open {
            return None;
        }
        if e.key == Key::Escape
            && self.shell.gallery.search
            && self.shell.gallery.input.preedit().is_none()
        {
            self.shell.gallery.search = false;
            self.shell.gallery.input = TextEdit::default();
            tx.instant();
            return Some(true);
        }
        if tx.focused() == Some("project-search") {
            return Some(false);
        }
        None
    }
}

fn time_label(at: SystemTime, created: bool) -> String {
    let age = at.elapsed().unwrap_or_default().as_secs();
    let text = match age {
        0..60 => "刚刚".to_owned(),
        60..3600 => format!("{}分钟前", age / 60),
        3600..86_400 => format!("{}小时前", age / 3600),
        _ => jiff::ZonedDateTime::try_from(at)
            .map(|d| {
                if d.year() == jiff::ZonedDateTime::now().year() {
                    format!("{:02}月{:02}日", d.month(), d.day())
                } else {
                    format!("{}年{:02}月{:02}日", d.year(), d.month(), d.day())
                }
            })
            .unwrap_or_else(|_| format!("{}天前", age / 86_400)),
    };
    format!("{text}{}", if created { "创建" } else { "修改" })
}

fn filter_bar(s: &Studio, left: f32, w: f32) -> El {
    let g = &s.shell.gallery;
    let label = match g.filter {
        Filter::All => "筛选",
        Filter::Favorites => "已收藏",
        Filter::Offline => "暂不可用",
    };
    let time = if g.days == 0 {
        "时间"
    } else {
        TIMES.iter().find(|v| v.0 == g.days).unwrap().1
    };
    let order = if g.order == Order::Modified {
        "排序"
    } else {
        Order::ALL.iter().find(|v| v.0 == g.order).unwrap().2
    };
    let mut layer = box_at(left, 107., w, metrics::HIT)
        .child(caption("画布", font::BODY, font::MEDIUM, INK).absolute(space::SM, 7.))
        .child(border(70., 9., 1., 14.));
    let mut x = space::XS + 70.;
    for (key, text, active) in [
        ("filter", label, g.filter != Filter::All),
        ("time", time, g.days != 0),
        ("order", order, g.order != Order::Modified),
    ] {
        let tone = if active { BLUE } else { LESS };
        let width = tabs::measure(text) + 43.;
        let bx = x;
        layer = layer.child(
            controls::action(
                format!("library-{key}"),
                text,
                width,
                metrics::HIT,
                move |s: &mut Studio, _| s.gallery_menu([left + bx, 144.], key),
            )
            .radius(radius::ELEMENT)
            .hover_fill(c(ROW.hover))
            .press_fill(c(ROW.pressed))
            .child(txt(text, font::BODY, tone, space::SM, 7.))
            .child(icon("drop", 15., tone).absolute(width - 26., 8.5))
            .absolute(x, 0.),
        );
        x += width + space::XXS;
    }
    layer
}
pub(super) fn view(s: &Studio, page: El, left: f32, width: f32, h: f32) -> El {
    let gallery = &s.shell.gallery;
    if !matches!(gallery.category, Category::Boards | Category::Drama) {
        return categories::secondary(s, page, left, width, h, gallery.category);
    }
    let progress = gallery.reveal.at();
    let updating = s.shell.index.reading() || s.shell.copies.pending() || s.shell.name.open();
    let mut page = page
        .child(categories::bar(
            s,
            left,
            width - 210. - progress * ((width - 232.).min(296.) - 42.),
        ))
        .child(filter_bar(s, left, width));
    let right = left + width;
    let field_width = (width - 232.).min(296.);
    if gallery.search || progress > 0. {
        let editor = controls::edit(
            "project-search",
            &gallery.input,
            |s: &mut Studio| &mut s.shell.gallery.input,
            "搜索项目名称",
            field_width - 74.,
            space::LG,
            font::BODY,
        )
        .single_line()
        .on_submit(|s: &mut Studio, _| {
            if let Some(&i) = s.shell.gallery.filtered(s).first() {
                s.visit_project(s.shell.recent[i].clone());
            }
        });
        let field = rect(
            right - 157. - field_width + (1. - progress) * space::SM,
            64.,
            field_width,
            metrics::ROW,
            radius::CONTROL,
            HOME_INPUT,
        )
        .key("library-search-field")
        .border(
            1.,
            c(if gallery.input.focused {
                FIELD.focus
            } else {
                FIELD.normal
            }),
        )
        .child(icon("search", 16., LESS).absolute(space::SM, 10.))
        .child(editor.absolute(36., space::XS + 1.))
        .child(
            controls::tool(
                "search-close",
                "close",
                "清空并关闭搜索",
                28.,
                28.,
                Style::Plain,
                |s: &mut Studio, _| {
                    s.shell.gallery.input = TextEdit::default();
                    s.shell.gallery.search = false;
                },
            )
            .absolute(field_width - 32., 4.),
        )
        .layer_opacity(0.1 + 0.9 * progress);
        page = page.child(if gallery.search { field } else { field.inert() });
    } else {
        page = page.child(
            controls::tool(
                "search-projects",
                "search",
                "搜索项目",
                metrics::ROW,
                metrics::ROW,
                Style::Plain,
                |s: &mut Studio, tx| s.search_library(tx),
            )
            .absolute(right - 192., 64.),
        );
    }
    page = page
        .child(
            controls::tool(
                if updating {
                    "library-busy"
                } else {
                    "library-refresh"
                },
                "refresh",
                if updating {
                    "等待项目列表更新"
                } else {
                    "刷新项目列表"
                },
                metrics::ROW,
                metrics::ROW,
                if updating {
                    Style::Disabled
                } else {
                    Style::Plain
                },
                |s: &mut Studio, _| {
                    if s.shell.gallery.category == Category::Drama {
                        s.show_drama_library()
                    } else {
                        s.show_library()
                    }
                },
            )
            .absolute(right - 147., 64.),
        )
        .child(
            controls::button(
                "library-open",
                "打开项目",
                101.,
                metrics::ROW,
                false,
                true,
                |s: &mut Studio, tx| s.choose_folder(tx),
            )
            .absolute(right - 101., 64.),
        );
    let items = gallery.filtered(s);
    let narrowed =
        gallery.days != 0 || gallery.filter != Filter::All || !gallery.input.text.trim().is_empty();
    if items.is_empty() && narrowed {
        return page.child(
            box_at(left, 160., width, h - 212.).center().child(
                rune::col()
                    .items_center()
                    .gap(space::MD)
                    .child(icon("search", 28., MUTED))
                    .child(label("没有符合条件的项目", font::CONTROL, LESS))
                    .child(controls::button(
                        "clear-filters",
                        "清除筛选",
                        112.,
                        metrics::ROW,
                        false,
                        true,
                        |s: &mut Studio, _| {
                            s.shell.gallery = Gallery {
                                open: true,
                                category: s.shell.gallery.category,
                                ..Default::default()
                            };
                        },
                    )),
            ),
        );
    }
    page.child(cards::grid(
        s,
        [left, 164., width, h - 164.],
        items,
        true,
        !narrowed,
    ))
}

pub(super) fn recent_height(s: &Studio, w: f32) -> f32 {
    if s.shell.hub.history {
        return 286.;
    }
    let cols = ((w + space::MD) / (180. + space::MD)).floor().max(2.) as usize;
    let cw = (w - space::MD * (cols - 1) as f32) / cols as f32;
    60. + s
        .recent_indices(false)
        .take(10)
        .count()
        .max(1)
        .div_ceil(cols) as f32
        * ((cw / metrics::COVER_ASPECT).round() + 54.)
}
pub(super) fn recent(s: &Studio, page: El, left: f32, y: f32, w: f32, h: f32) -> El {
    let page = page
        .child(
            controls::select(
                "recent-label",
                "最近项目",
                80.,
                metrics::ROW,
                !s.shell.hub.history,
                |s: &mut Studio, _| s.shell.hub.history = false,
            )
            .absolute(left, y),
        )
        .child(
            controls::select(
                "recent-chats",
                "最近手记",
                82.,
                metrics::ROW,
                s.shell.hub.history,
                |s: &mut Studio, _| s.shell.hub.history = true,
            )
            .absolute(left + 88., y),
        )
        .child(
            controls::action(
                "all-projects",
                "查看全部",
                86.,
                metrics::ROW,
                |s: &mut Studio, _| s.show_library(),
            )
            .radius(radius::ELEMENT)
            .hover_fill(c(ROW.hover))
            .press_fill(c(ROW.pressed))
            .child(center("查看全部", font::BODY, LESS, 86., metrics::ROW))
            .absolute(left + w - 78., y),
        );
    let top = y + metrics::ROW + space::MD;
    if s.shell.hub.history {
        return page.child(hub::recent_notes(s, w, h - top).absolute(left, top));
    }
    let projects: Vec<_> = s.recent_indices(false).take(10).collect();
    if projects.is_empty() {
        return page.child(
            controls::action(
                "browse-project",
                "打开已有项目",
                w,
                94.,
                |s: &mut Studio, tx| s.choose_folder(tx),
            )
            .fill(c(HOME_CARD))
            .hover_fill(c(ROW.hover))
            .press_fill(c(ROW.pressed))
            .radius(radius::MENU)
            .border(1., c(EDGE_SOFT))
            .child(
                rect(20., 22., 50., 50., radius::CONTROL, HOME_ICON)
                    .center()
                    .child(icon("folder", 24., LESS)),
            )
            .child(title("打开已有项目", font::CONTROL, 88., 23.))
            .child(txt(
                "选择拍嗒项目文件夹，继续上次的创作",
                font::CAPTION,
                LESS,
                88.,
                49.,
            ))
            .child(icon("right", 16., MUTED).absolute(w - 40., 39.))
            .absolute(left, top),
        );
    }
    page.child(cards::grid(
        s,
        [left, top, w, h - top],
        projects,
        false,
        false,
    ))
}
