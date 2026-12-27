//! A view over live open boards and a user-selected folder. Do not index a
//! second copy, touch unopened projects, or decode offscreen media results.
use super::*;
use crate::canvas::{Id, Kind, NodeTag};
use crate::studio::surface::tags;
use paida_service::{
    Operation,
    operations::{Many, Viewport},
};
use rune::TextEdit;

mod all;
mod cards;
pub(super) use all::node_thumb;
mod folders;
mod menus;
mod view;

pub(super) const PAGE: usize = 24;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum AssetTab {
    #[default]
    Canvas,
    All,
    Folders,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ListMenu {
    Filter,
    Layout,
}

pub(in crate::studio) struct Shelf {
    pub open: bool,
    slide: Slide,
    width: f32,
    edge: bool,
    drag: bool,
    grip: Slide,
    tab: AssetTab,
    pub(super) query: TextEdit,
    kind: Option<Kind>,
    tagged: Option<NodeTag>,
    only_pano: bool,
    page: usize,
    all_page: usize,
    folder_page: usize,
    filter: String,
    pub(super) grid: bool,
    multi: bool,
    picked: Vec<Id>,
    menu: Option<ListMenu>,
    menu_hot: Option<usize>,
    menu_slide: Slide,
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
            tab: AssetTab::Canvas,
            query: TextEdit::new(""),
            kind: None,
            tagged: None,
            only_pano: false,
            page: 0,
            all_page: 0,
            folder_page: 0,
            filter: String::new(),
            grid: false,
            multi: false,
            picked: Vec::new(),
            menu: None,
            menu_hot: None,
            menu_slide: Slide::default(),
        }
    }
}

pub(super) fn limit(w: f32) -> f32 {
    (w - 565.).clamp(276., 468.)
}

fn menu_count(menu: ListMenu) -> usize {
    match menu {
        ListMenu::Filter => 7 + tags::CHOICES.len(),
        ListMenu::Layout => 2,
    }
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
        self.close_menu();
    }

    pub(super) fn poll(&mut self, clock: f64, reduce: bool) -> bool {
        let mut changed = self.slide.step(clock, self.open, duration::PANEL, reduce);
        changed |= self.grip.step(
            clock,
            (self.edge || self.drag) && self.open,
            duration::GRIP,
            reduce,
        );
        changed |= self
            .menu_slide
            .step(clock, self.menu.is_some(), duration::MENU, reduce);
        if self.filter != self.query.text {
            self.filter.clone_from(&self.query.text);
            self.reset_pages();
            changed = true;
        }
        changed
    }

    pub(super) fn hide(&mut self) {
        self.open = false;
        self.edge = false;
        self.drag = false;
        self.query.focused = false;
        self.close_menu();
    }

    pub(super) fn reset_pages(&mut self) {
        self.page = 0;
        self.all_page = 0;
        self.folder_page = 0;
    }

    pub(super) fn clear_search(&mut self) {
        self.query = TextEdit::new("");
        self.filter.clear();
        self.reset_pages();
    }

    pub(super) fn set_tab(&mut self, tab: AssetTab) {
        self.close_menu();
        if self.tab == tab {
            return;
        }
        self.tab = tab;
        self.clear_search();
        self.tagged = None;
        self.kind = None;
        self.only_pano = false;
        self.multi = false;
        self.picked.clear();
    }

    pub(super) fn set_filter(&mut self, kind: Option<Kind>, only_pano: bool) {
        self.kind = kind;
        self.only_pano = kind == Some(Kind::Image) && only_pano;
        self.reset_pages();
    }

    pub(super) fn clear_filters(&mut self) {
        self.tagged = None;
        self.kind = None;
        self.only_pano = false;
        self.reset_pages();
    }

    pub(super) fn has_filter(&self) -> bool {
        self.kind.is_some() || self.only_pano || self.tagged.is_some()
    }

    pub(super) fn filter_summary(&self) -> &'static str {
        if let Some(color) = self.tagged
            && let Some((_, name)) = tags::CHOICES.iter().find(|v| v.0 == color)
        {
            return name;
        }
        match (self.kind, self.only_pano) {
            (None, _) => "全部",
            (Some(Kind::Image), true) => "全景",
            (Some(Kind::Image), false) => "图片",
            (Some(Kind::Video), _) => "视频",
            (Some(Kind::Text), _) => "文本",
            (Some(Kind::Audio), _) => "音频",
            (Some(Kind::Stage3D), _) => "3D 导演台",
            (Some(Kind::Timeline), _) => "多轨剪辑器",
        }
    }

    pub(super) fn active_filter_index(&self) -> usize {
        match (self.kind, self.only_pano) {
            (None, _) => 0,
            (Some(Kind::Image), false) => 1,
            (Some(Kind::Image), true) => 2,
            (Some(Kind::Video), _) => 3,
            (Some(Kind::Text), _) => 4,
            (Some(Kind::Audio), _) => 5,
            (Some(Kind::Stage3D), _) => 2,
            (Some(Kind::Timeline), _) => 0,
        }
    }

    pub(super) fn toggle_menu(&mut self, menu: ListMenu) {
        if self.menu == Some(menu) {
            self.close_menu();
            return;
        }
        self.menu = Some(menu);
        self.menu_hot = Some(match menu {
            ListMenu::Filter => self.active_filter_index(),
            ListMenu::Layout => usize::from(self.grid),
        });
        self.query.focused = false;
    }

    pub(super) fn close_menu(&mut self) {
        self.menu = None;
        self.menu_hot = None;
    }

    pub(super) fn toggle_multi(&mut self) {
        self.close_menu();
        self.multi = !self.multi;
        self.picked.clear();
    }

    pub(super) fn cancel_multi(&mut self) {
        self.multi = false;
        self.picked.clear();
    }

    pub(super) fn toggle_pick(&mut self, id: Id) {
        if let Some(pos) = self.picked.iter().position(|v| *v == id) {
            self.picked.remove(pos);
        } else {
            self.picked.push(id);
        }
    }

    pub(super) fn menu_item_enabled(&self, menu: ListMenu, index: usize) -> bool {
        match menu {
            ListMenu::Filter => match index {
                0 | 1 | 3 | 5 => true,
                2 | 4 => self.tab != AssetTab::Folders,
                6 => self.has_filter(),
                7.. => self.tab == AssetTab::Canvas && index < menu_count(menu),
            },
            ListMenu::Layout => index < 2,
        }
    }

    pub(super) fn apply_menu_item(&mut self, menu: ListMenu, index: usize) {
        if !self.menu_item_enabled(menu, index) {
            return;
        }
        match menu {
            ListMenu::Filter => match index {
                0 => self.clear_filters(),
                1 => self.set_filter(Some(Kind::Image), false),
                2 => self.set_filter(Some(Kind::Image), true),
                3 => self.set_filter(Some(Kind::Video), false),
                4 => self.set_filter(Some(Kind::Text), false),
                5 => self.set_filter(Some(Kind::Audio), false),
                6 => {
                    self.clear_filters();
                    self.close_menu();
                }
                7.. => {
                    let tag = tags::CHOICES[index - 7].0;
                    self.tagged = (self.tagged != Some(tag)).then_some(tag);
                    self.reset_pages();
                }
            },
            ListMenu::Layout => {
                self.grid = index == 1;
                self.reset_pages();
                self.close_menu();
            }
        }
    }

    fn move_menu_focus(&mut self, menu: ListMenu, up: bool) {
        let mut slots: Vec<_> = (0..menu_count(menu)).collect();
        if menu == ListMenu::Filter {
            // The six type rows and reset retain their original action IDs.
            // Keyboard order follows the visible palette before reset.
            slots[6..].rotate_left(1);
        }
        let current = slots.iter().position(|&slot| Some(slot) == self.menu_hot);
        self.menu_hot = paida_ui::menu::advance(current, slots.len(), up, |i| {
            self.menu_item_enabled(menu, slots[i])
        })
        .map(|i| slots[i]);
    }

    fn confirm_menu(&mut self, menu: ListMenu) {
        if let Some(i) = self.menu_hot {
            self.apply_menu_item(menu, i);
        }
    }

    fn escape_step(&mut self) {
        if self.menu.is_some() {
            self.close_menu();
        } else if self.query.focused && !self.query.text.is_empty() {
            self.clear_search();
        } else if self.multi {
            self.cancel_multi();
        } else {
            self.hide();
        }
    }

    pub(super) fn takes_priority(&self, e: &KeyEvent) -> bool {
        self.open
            && (self.menu.is_some() || self.query.focused || (self.multi && e.key == Key::Escape))
    }
    pub(super) fn key(&mut self, e: &KeyEvent) -> Option<bool> {
        if !self.open {
            return None;
        }
        if let Some(menu) = self.menu {
            match e.key {
                Key::Escape | Key::Left => self.close_menu(),
                Key::Up | Key::Down | Key::Tab => {
                    let up = e.key == Key::Up || (e.key == Key::Tab && e.mods.shift);
                    self.move_menu_focus(menu, up);
                }
                Key::Enter => self.confirm_menu(menu),
                _ => {}
            }
            return Some(true);
        }
        if e.key == Key::Escape {
            self.escape_step();
            return Some(true);
        }
        self.query.focused.then_some(false)
    }
}

impl Shell {
    pub(super) fn active_shelf(&self) -> &Shelf {
        if self.work.stage == Stage::Assets {
            &self.work.production.local
        } else {
            &self.shelf
        }
    }
    fn active_shelf_mut(&mut self) -> &mut Shelf {
        if self.work.stage == Stage::Assets {
            &mut self.work.production.local
        } else {
            &mut self.shelf
        }
    }

    pub(crate) fn left(&self, w: f32) -> f32 {
        if self.work.stage.in_assets() {
            self.work.production.left(w)
        } else {
            self.shelf.width(w) * self.shelf.slide.read(self.shelf.open)
        }
    }

    pub(crate) fn open_assets(&mut self) {
        self.reset_hover();
        if self.work.stage == Stage::Assets {
            self.work.production.open = true;
        } else {
            self.shelf.open = true;
        }
    }
}

impl Studio {
    pub(in crate::studio) fn locate_node(&mut self, id: Id, w: f32, h: f32) {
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

    pub(super) fn locate_many(&mut self, ids: &[Id], w: f32, h: f32) {
        let live: Vec<Id> = ids
            .iter()
            .copied()
            .filter(|id| self.board.get(*id).is_some())
            .collect();
        if live.is_empty() {
            return;
        }
        if live.len() == 1 {
            self.locate(live[0], w, h);
            return;
        }
        let mut l = f32::MAX;
        let mut t = f32::MAX;
        let mut r = f32::MIN;
        let mut b = f32::MIN;
        for &id in &live {
            let n = &self.board.nodes[&id];
            l = l.min(n.pos[0]);
            t = t.min(n.pos[1]);
            r = r.max(n.pos[0] + n.size[0]);
            b = b.max(n.pos[1] + n.size[1]);
        }
        let span_w = (r - l).max(1.);
        let span_h = (b - t).max(1.);
        let left = self.shell.left(w) + 68.;
        let avail_w = (w - left - 48.).max(120.);
        let avail_h = (h - 210.).max(120.);
        let z = self
            .board
            .view
            .zoom
            .clamp(0.15, 1.5)
            .min(avail_w / span_w)
            .min(avail_h / span_h)
            .max(0.05);
        let x = (w + left) * 0.5 - (l + r) * 0.5 * z;
        let y = (h + 28.) * 0.5 - (t + b) * 0.5 * z;
        if self.edit(Operation::Select(Many { node_ids: live })) {
            self.edit(Operation::View(Viewport {
                fit: false,
                offset: Some([x, y]),
                zoom: Some(z),
            }));
        }
    }
}

pub(super) fn linked_folder(s: &Studio, w: f32, h: f32, body: El, query: &str) -> El {
    folders::draw(s, body, view::Layout::new(w, h), query)
}
pub(super) fn popover(s: &Studio, w: f32, h: f32, root: El) -> El {
    let shelf = &s.shell.shelf;
    let Some(menu) = shelf.menu.filter(|_| shelf.open) else {
        return root;
    };
    let canvas_w = s.editor.viewport.get()[0];
    let geom = view::Layout::new(shelf.width(canvas_w), h - metrics::TITLE_BAR);
    root.child(menus::overlay(s, menu, s.shell.left(canvas_w), geom, w, h))
}

pub(super) fn show(s: &Studio, w: f32, h: f32, root: El) -> El {
    let shelf = &s.shell.shelf;
    let edge = s.shell.left(w);
    if edge <= 0. {
        return root;
    }
    let width = shelf.width(w);
    let height = h - metrics::TITLE_BAR;
    let geom = view::Layout::new(width, height);
    let mut panel = rect(edge - width, metrics::TITLE_BAR, width, height, 0., PANEL)
        .key("project-assets")
        .role("region")
        .label("画布资产")
        .hit()
        .clip_rounded(0.)
        .child(super::panel_backing(width, height))
        .child(border(width - 1., 0., 1., height))
        .child(view::header(s, geom))
        .child(view::tabs(s, geom))
        .child(view::toolbar(s, geom));
    let query = shelf.query.text.trim().to_lowercase();
    panel = match shelf.tab {
        AssetTab::Canvas => view::canvas(s, panel, geom, &query, w, h),
        AssetTab::All => all::draw(s, panel, geom, &query, w, h),
        AssetTab::Folders => folders::draw(s, panel, geom, &query),
    };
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
        s.shell.shelf.drag = d.phase != rune::Phase::Up;
        s.shell.shelf.width = if d.cancelled() {
            d.data
        } else {
            (d.data + d.dx).clamp(276., limit(w))
        };
        tx.instant();
    });
    body.child(grip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_keyboard_helpers_skip_disabled_items_and_apply_filters() {
        let mut shelf = Shelf::default();
        shelf.open = true;
        shelf.set_tab(AssetTab::Folders);
        shelf.toggle_menu(ListMenu::Filter);
        assert_eq!(shelf.menu_hot, Some(0));
        // On Folders tab: pano (2), text (4), and reset (6 when unfiltered) are disabled.
        shelf.move_menu_focus(ListMenu::Filter, false);
        assert_eq!(shelf.menu_hot, Some(1));
        shelf.move_menu_focus(ListMenu::Filter, false);
        assert_eq!(shelf.menu_hot, Some(3));
        shelf.move_menu_focus(ListMenu::Filter, false);
        assert_eq!(shelf.menu_hot, Some(5));
        shelf.move_menu_focus(ListMenu::Filter, false);
        assert_eq!(shelf.menu_hot, Some(0));

        shelf.move_menu_focus(ListMenu::Filter, false);
        shelf.confirm_menu(ListMenu::Filter);
        assert_eq!(shelf.kind, Some(Kind::Image));
        assert!(!shelf.only_pano);
        assert!(shelf.menu_item_enabled(ListMenu::Filter, 6));

        shelf.menu_hot = Some(6);
        shelf.confirm_menu(ListMenu::Filter);
        assert_eq!(shelf.kind, None);
        assert_eq!(shelf.menu, None);
    }

    #[test]
    fn escape_step_unwinds_menu_search_multi_then_closes() {
        let mut shelf = Shelf::default();
        shelf.open = true;
        shelf.multi = true;
        shelf.picked = vec![1, 2];
        shelf.query = TextEdit::new("雨夜");
        shelf.query.focused = true;
        shelf.filter = "雨夜".into();
        shelf.toggle_menu(ListMenu::Layout);

        shelf.escape_step();
        assert_eq!(shelf.menu, None);
        assert!(shelf.open);

        shelf.query.focused = true;
        shelf.escape_step();
        assert!(shelf.query.text.is_empty());
        assert!(shelf.open);

        shelf.escape_step();
        assert!(!shelf.multi);
        assert!(shelf.picked.is_empty());
        assert!(shelf.open);

        shelf.escape_step();
        assert!(!shelf.open);
    }
}
