//! A view over the live board. Do not index a second copy or decode offscreen
//! results. Narrow displays can resize or close the panel without moving nodes.
use super::*;
use crate::canvas::{Id, Kind, Node};
use paida_service::{
    Operation,
    operations::{Many, Viewport},
};
use rune::{Phase, SurfaceFit, TextEdit};
const PAGE: usize = 24;

pub(in crate::studio) struct Shelf {
    pub open: bool,
    slide: Slide,
    width: f32,
    edge: bool,
    drag: bool,
    grip: Slide,
    query: TextEdit,
    kind: Option<Kind>,
    page: usize,
    filter: String,
}
impl Default for Shelf {
    fn default() -> Self {
        Self {
            open: false,
            slide: Slide::default(),
            width: metrics::ASSET_PANEL,
            edge: false,
            drag: false,
            grip: Slide::default(),
            query: TextEdit::new(""),
            kind: None,
            page: 0,
            filter: String::new(),
        }
    }
}
fn limit(w: f32) -> f32 {
    (w - 565.).clamp(276., 468.)
}
impl Shelf {
    fn width(&self, w: f32) -> f32 {
        self.width.min(limit(w))
    }
    pub(in crate::studio) fn suspend(&mut self) {
        self.edge = false;
        self.drag = false;
        self.grip.snap(0.);
        self.query.focused = false;
    }
    pub(super) fn poll(&mut self, clock: f64, reduce: bool) -> bool {
        let mut changed = self.slide.step(clock, self.open, duration::PANEL, reduce);
        changed |= self.grip.step(
            clock,
            (self.edge || self.drag) && self.open,
            duration::GRIP,
            reduce,
        );
        if self.filter != self.query.text {
            self.filter.clone_from(&self.query.text);
            self.page = 0;
            changed = true;
        }
        changed
    }
    pub(super) fn hide(&mut self) {
        self.open = false;
        self.edge = false;
        self.drag = false;
        self.query.focused = false;
    }
    pub(super) fn key(&mut self, e: &KeyEvent) -> Option<bool> {
        if !self.open {
            return None;
        }
        if e.key == Key::Escape {
            if self.query.focused && !self.query.text.is_empty() {
                self.query = TextEdit::new("");
            } else {
                self.hide()
            }
            return Some(true);
        }
        self.query.focused.then_some(false)
    }
}
impl Shell {
    pub(crate) fn left(&self, w: f32) -> f32 {
        self.shelf.width(w) * self.shelf.slide.read(self.shelf.open)
    }
    pub(crate) fn open_assets(&mut self) {
        self.reset_hover();
        self.shelf.open = true;
    }
}
impl Studio {
    pub(super) fn locate_node(&mut self, id: Id, w: f32, h: f32) {
        self.locate(id, w, h);
    }
    fn locate(&mut self, id: Id, w: f32, h: f32) {
        let Some(n) = self.board.get(id) else { return };
        let left = self.shell.left(w) + 68.;
        let z = self
            .board
            .view
            .zoom
            .clamp(0.3, 1.5)
            .min((w - left - 48.) / n.size[0])
            .min((h - 290.) / n.size[1]);
        let x = (w + left) * 0.5 - (n.pos[0] + 0.5 * n.size[0]) * z;
        let y = (h + 28.) * 0.5 - (n.pos[1] + 0.5 * n.size[1]) * z;
        if self.edit(Operation::Select(Many { node_ids: vec![id] })) {
            self.edit(Operation::View(Viewport {
                fit: false,
                offset: Some([x, y]),
                zoom: Some(z),
            }));
        }
    }
}

fn line(s: &Studio, n: &Node, width: f32, w: f32, h: f32) -> El {
    let id = n.id;
    let selected = s.session.selected.contains(&id);
    let (tag, glyph) = match n.kind {
        Kind::Text => ("文本", "text"),
        Kind::Image if n.camera().is_some() => ("全景", "pano"),
        Kind::Image => ("图片", "image"),
        Kind::Video => ("视频", "video"),
    };
    let mut preview = el()
        .size(48., 40.)
        .radius(radius::SMALL)
        .clip_rounded(radius::SMALL)
        .center()
        .fill(c(PAPER));
    if let Some(path) = &n.image {
        preview = preview.pixels_fit(&s.still_card(id, path, 120.), SurfaceFit::Fill);
    } else if let Some(cover) = n.roll.main().and_then(|clip| s.video_poster(clip)) {
        preview = preview.pixels_fit(&cover, SurfaceFit::Fill);
    } else {
        preview = preview.child(icon(glyph, 19., LESS))
    }
    let label = if n.title.trim().is_empty() {
        tag
    } else {
        &n.title
    };
    let detail = if let Some(gid) = s.board.group_of(id)
        && let Some(group) = s.board.groups.get(&gid)
    {
        if n.roll.is_empty() {
            format!("{tag} · {}", group.title)
        } else {
            format!("{tag} · {} 版 · {}", n.roll.len(), group.title)
        }
    } else if n.roll.is_empty() {
        tag.to_string()
    } else {
        format!("{tag} · {} 版", n.roll.len())
    };
    controls::action(
        format!("locate-node-{id}"),
        format!("定位 {label}"),
        width,
        58.,
        move |s: &mut Studio, _| s.locate(id, w, h),
    )
    .a11y_selected(selected)
    .radius(radius::CONTROL)
    .shrink_by(0.)
    .fill(c(if selected { ROW.active } else { PANEL }))
    .hover_fill(c(ROW.hover))
    .press_fill(c(ROW.pressed))
    .child(preview.absolute(9., 9.))
    .child(
        txt(label, font::BODY, INK, 70., 9.)
            .single_line()
            .max_w(width - 91.)
            .truncate_fade(),
    )
    .child(txt(detail, font::CAPTION, LESS, 70., 32.))
}

pub(super) fn show(s: &Studio, w: f32, h: f32, root: El) -> El {
    let shelf = &s.shell.shelf;
    let edge = s.shell.left(w);
    if edge <= 0. {
        return root;
    }
    let width = shelf.width(w);
    let span = width - 28.;
    let height = h - metrics::TITLE_BAR;
    let mut panel = rect(edge - width, metrics::TITLE_BAR, width, height, 0., PANEL)
        .key("project-assets")
        .role("region")
        .label("画布资产")
        .hit()
        .clip_rounded(0.)
        .child(border(width - 1., 0., 1., height))
        .child(mark(24.).absolute(space::LG, 18.))
        .child(s.canvas_heading((width - 128.).max(92.)).absolute(52., 12.))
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
            .absolute(width - 46., 14.),
        )
        .child(title("画布资产", font::SECTION, space::LG, 69.))
        .child(txt(
            s.board.nodes.len().to_string(),
            font::CAPTION,
            MUTED,
            96.,
            72.,
        ));
    let field = rect(14., 108., span, metrics::ROW, radius::ELEMENT, INPUT)
        .border(
            1.,
            c(if shelf.query.focused {
                FIELD.focus
            } else {
                FIELD.normal
            }),
        )
        .child(icon("search", 17., MUTED).absolute(10., 9.))
        .child(
            controls::edit(
                "library-search",
                &shelf.query,
                |s: &mut Studio| &mut s.shell.shelf.query,
                "搜索节点…",
                span - 46.,
                24.,
                font::BODY,
            )
            .absolute(34., 6.),
        );
    panel = panel.child(field);
    let mut chips = rune::row().gap(space::XXS).absolute(space::MD, 154.);
    for (i, (kind, label)) in [
        (None, "全部"),
        (Some(Kind::Image), "图片"),
        (Some(Kind::Video), "视频"),
        (Some(Kind::Text), "文本"),
    ]
    .into_iter()
    .enumerate()
    {
        chips = chips.child(controls::select(
            format!("asset-filter-{i}"),
            label,
            50.,
            29.,
            shelf.kind == kind,
            move |s: &mut Studio, _| {
                s.shell.shelf.kind = kind;
                s.shell.shelf.page = 0;
            },
        ));
    }
    panel = panel.child(chips);
    let query = shelf.query.text.trim().to_lowercase();
    let matches = |n: &&Node| {
        shelf.kind.is_none_or(|k| n.kind == k)
            && (query.is_empty()
                || n.title.to_lowercase().contains(&query)
                || n.prompt.to_lowercase().contains(&query))
    };
    let mut items = s
        .board
        .nodes
        .values()
        .rev()
        .filter(matches)
        .skip(PAGE * shelf.page)
        .take(PAGE + 1)
        .collect::<Vec<_>>();
    let more = items.len() > PAGE;
    items.truncate(PAGE);
    let footer = shelf.page > 0 || more;
    if items.is_empty() {
        let message = if s.board.nodes.is_empty() {
            "暂无节点"
        } else {
            "没有匹配的节点"
        };
        panel = panel
            .child(center(message, font::CONTROL, MUTED, width, 40.).absolute(0., height * 0.54));
    } else {
        let mut visible = rune::col()
            .key(format!("asset-list-{}-{:?}", shelf.page, shelf.kind))
            .size(span, height - 200. - if footer { 46. } else { 0. })
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .clip_rounded(radius::CONTROL)
            .gap(space::XXS)
            .absolute(14., 193.);
        for node in items {
            visible = visible.child(line(s, node, span, w, h));
        }
        panel = panel.child(visible);
    }
    if footer {
        for (index, (name, can)) in [("上一页", shelf.page > 0), ("下一页", more)]
            .into_iter()
            .enumerate()
        {
            panel = panel.child(
                controls::button(
                    format!("asset-page-{index}"),
                    name,
                    80.,
                    32.,
                    false,
                    can,
                    move |s: &mut Studio, _| {
                        let page = &mut s.shell.shelf.page;
                        *page = if index == 0 {
                            page.saturating_sub(1)
                        } else {
                            *page + 1
                        };
                    },
                )
                .absolute(width * 0.5 - 84. + index as f32 * 88., height - 41.),
            );
        }
    }
    let panel = if shelf.open { panel } else { panel.inert() };
    let body = root.child(panel);
    if !shelf.open {
        return body;
    }
    let grip = paida_ui::splitter::rail(
        "library-splitter",
        "调整资产管理宽度",
        0,
        height,
        shelf.grip.at(),
        shelf.drag,
    )
    .absolute(edge - 6., metrics::TITLE_BAR)
    .on_hover_change(|s: &mut Studio, on, tx| {
        s.shell.shelf.edge = on;
        tx.instant();
    })
    .on_drag(move |s: &mut Studio, d, tx| {
        if d.phase == rune::Phase::Down {
            d.data = width;
            s.shell.hints.clear();
        }
        s.shell.shelf.drag = d.phase != Phase::Up;
        s.shell.shelf.width = if d.cancelled() {
            d.data
        } else {
            (d.data + d.dx).clamp(276., limit(w))
        };
        tx.instant();
    });
    body.child(grip)
}
