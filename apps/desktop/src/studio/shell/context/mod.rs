//! Five-context canvas popover menus with upstream/downstream traceability
//! submenus and boundary flipping that reserves room for floating bottom bars.
use super::*;
use crate::canvas::{Id, Kind, Point};
use paida_service::{
    Operation,
    operations::{ArrangeMode, ArrangeNodes, GroupUpdate, Link, Many, Ungroup},
};
use paida_ui::menu;

mod entries;
use entries::{Entry, SubKind, Target};

const WIDTH: f32 = 212.;
const BOTTOM_TOOLBAR_RESERVE: f32 = 88.;

#[derive(Clone, Copy)]
pub(super) struct Popup {
    at: Point,
    world: Point,
    target: Target,
    sub: Option<SubKind>,
    level: usize,
    hot: [Option<usize>; 2],
    pending: Option<(usize, Option<f64>)>,
    slide: [Slide; 2],
}

impl Popup {
    fn rows(self, s: &Studio, level: usize) -> Vec<Entry> {
        if level == 1
            && let Some(sub) = self.sub
        {
            return entries::submenu_entries(s, sub);
        }
        match self.target {
            Target::Create if s.shell.work.stage == Stage::Assets => entries::PRODUCTION.to_vec(),
            Target::Create => entries::DIRECT.to_vec(),
            Target::Blank => entries::BLANK.to_vec(),
            Target::Single(id) => entries::single_entries(s, id),
            Target::Multi => entries::multi_entries(s),
            Target::Group(gid) => entries::group_entries(gid),
            Target::Link(a, b) => entries::link_entries(a, b),
        }
    }
    fn select(&mut self, level: usize, index: usize, sub: Option<SubKind>) {
        self.hot[level] = Some(index);
        self.level = level;
        self.pending = None;
        if level == 0 {
            self.sub = sub;
            self.hot[1] = None;
            if self.sub.is_none() {
                self.slide[1].snap(0.);
            }
        }
    }
    fn hover(&mut self, next_sub: Option<SubKind>, level: usize, index: usize) {
        if level == 1 {
            self.select(level, index, self.sub);
            return;
        }
        if next_sub != self.sub {
            if self.pending.is_none_or(|(k, _)| k != index) {
                self.pending = Some((index, None));
            }
        } else {
            self.select(0, index, next_sub);
        }
    }
    pub(super) fn poll(&mut self, clock: f64, reduce: bool) -> bool {
        let mut changed = false;
        if let Some((k, stamp)) = &mut self.pending {
            let elapsed = clock - *stamp.get_or_insert(clock);
            let delay = if self.sub.is_some() {
                duration::HANDOFF
            } else {
                duration::SUBMENU
            };
            if reduce || elapsed >= delay {
                let idx = *k;
                self.hot[0] = Some(idx);
                self.sub = None;
                self.hot[1] = None;
                self.slide[1].snap(0.);
                self.pending = None;
            }
            changed = true;
        }
        changed |= self.slide[0].step(clock, true, duration::MENU, reduce);
        changed |= self.slide[1].step(clock, self.sub.is_some(), duration::MENU, reduce);
        changed
    }
}

impl Studio {
    fn open_target_popup(&mut self, target: Target, at: Point) {
        self.shell.reset_hover();
        let mut popup = Popup {
            at,
            world: self.board.view.world(at),
            target,
            sub: None,
            level: 0,
            hot: [None; 2],
            pending: None,
            slide: [Slide::default(), Slide::default()],
        };
        for slide in &mut popup.slide {
            slide.snap(0.);
        }
        self.shell.popup = Some(popup);
    }
    pub(crate) fn open_popup(&mut self, at: Point, direct: bool) {
        self.sync_text();
        self.session.selected.clear();
        self.after_edit();
        self.open_target_popup(
            if direct {
                Target::Create
            } else {
                Target::Blank
            },
            at,
        );
    }
    pub(crate) fn open_node_popup(&mut self, id: Id, at: Point) {
        self.sync_text();
        if self.session.selected.len() >= 2 && self.session.selected.contains(&id) {
            self.open_target_popup(Target::Multi, at);
        } else {
            self.session.selected = vec![id];
            self.editor.selected_link = None;
            self.after_edit();
            self.open_target_popup(Target::Single(id), at);
        }
    }
    pub(crate) fn open_group_popup(&mut self, gid: Id, at: Point) {
        self.sync_text();
        if let Some(group) = self.board.groups.get(&gid) {
            self.session.selected = group.members.iter().copied().collect();
        }
        self.after_edit();
        self.open_target_popup(Target::Group(gid), at);
    }
    pub(crate) fn open_link_popup(&mut self, from: Id, to: Id, at: Point) {
        self.open_target_popup(Target::Link(from, to), at);
    }
    fn menu_entry(&mut self, level: usize, i: usize, tx: &mut Tx) {
        let Some(menu) = self.shell.popup else {
            return;
        };
        let rows = menu.rows(self, level);
        let Some(&action) = rows.get(i) else {
            return;
        };
        if let Some(sub) = action.submenu() {
            if let Some(live) = self.shell.popup.as_mut() {
                live.select(0, i, Some(sub));
                live.level = 1;
                live.hot[1] = Some(0);
            }
            tx.instant();
            return;
        }
        if !action.allowed(self) {
            return;
        }
        let p = menu.world;
        self.shell.popup = None;
        self.run_menu_action(action, p, tx);
        tx.instant();
    }
    fn run_menu_action(&mut self, action: Entry, world: Point, tx: &mut Tx) {
        match action {
            Entry::Text | Entry::Image | Entry::Video | Entry::Audio | Entry::Sound | Entry::Note => {
                let kind = match action {
                    Entry::Text | Entry::Note | Entry::Sound => Kind::Text,
                    Entry::Image => Kind::Image,
                    Entry::Audio => Kind::Audio,
                    _ => Kind::Video,
                };
                let [w, h] = kind.default_size();
                let name = match kind {
                    Kind::Text if action == Entry::Sound => "对白与声音",
                    Kind::Text if action == Entry::Note => "便签",
                    Kind::Text => "文本",
                    Kind::Image => "图片",
                    Kind::Video => "视频",
                    Kind::Audio => "音频",
                };
                self.create_node(kind, [world[0] - w * 0.5, world[1] - h * 0.5], name.into());
            }
            Entry::Asset(role) => self.add_asset(role, Some(world), ""),
            Entry::Subject => self.show_dialog(hub::Dialog::Subject),
            Entry::Timeline => self.enter_stage(Stage::Edit),
            Entry::Scene => self.choose_tool(hub::Tool::Scene, tx),
            Entry::Assets => self.shell.open_assets(),
            Entry::Import => self.pick(None, tx),
            Entry::Template => self.open_templates(),
            Entry::Paste => self.paste_clipboard(),
            Entry::Fit => self.fit(),
            Entry::Redo => self.redo(),
            Entry::Undo => self.undo(),
            Entry::Mention(id) => self.show_director(Some(id)),
            Entry::Copy => self.copy_selection(),
            Entry::Clone => self.clone_ids(self.session.selected.clone()),
            Entry::Group => self.group_selection(),
            Entry::Ungroup(gid) => {
                self.edit(Operation::Ungroup(Ungroup { group_id: gid }));
            }
            Entry::JumpNode(id) | Entry::LocateNode(id, _) => {
                let [w, h] = self.editor.viewport.get();
                self.locate_node(id, w, h);
            }
            Entry::AlignLeft | Entry::AlignTop | Entry::TidyGrid => {
                let mode = match action {
                    Entry::AlignLeft => ArrangeMode::AlignLeft,
                    Entry::AlignTop => ArrangeMode::AlignTop,
                    _ => ArrangeMode::TidyGrid,
                };
                self.edit(Operation::ArrangeNodes(ArrangeNodes {
                    node_ids: self.session.selected.clone(),
                    mode,
                    gap: None,
                    columns: None,
                }));
            }
            Entry::RenameGroup(gid) => self.open_group_rename(gid, tx),
            Entry::SetGroupColor(gid, color) => {
                self.edit(Operation::GroupUpdate(GroupUpdate {
                    group_id: gid,
                    title: None,
                    color,
                    clear_color: color.is_none(),
                }));
            }
            Entry::CloneGroup(gid) => {
                if let Some(members) = self
                    .board
                    .groups
                    .get(&gid)
                    .map(|g| g.members.iter().copied().collect())
                {
                    self.clone_ids(members);
                }
            }
            Entry::DeleteGroup(gid) => {
                if let Some(members) = self
                    .board
                    .groups
                    .get(&gid)
                    .map(|g| g.members.iter().copied().collect::<Vec<_>>())
                {
                    self.edit(Operation::Delete(Many { node_ids: members }));
                }
            }
            Entry::DeleteSelection => self.delete_selection(),
            Entry::DisconnectLink(from, to) => {
                self.editor.selected_link = None;
                self.edit(Operation::Disconnect(Link { from, to }));
            }
            Entry::SubmenuCreate
            | Entry::SubmenuRefs(_)
            | Entry::SubmenuDeps(_)
            | Entry::SubmenuGroupColor(_)
            | Entry::EmptyHint(_) => {}
        }
    }
    fn back(&mut self) {
        if let Some(menu) = &mut self.shell.popup
            && menu.sub.is_some()
        {
            menu.sub = None;
            menu.level = 0;
            menu.pending = None;
            menu.hot[1] = None;
            menu.slide[1].snap(0.);
        } else {
            self.shell.popup = None;
        }
    }
    pub(super) fn popup_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(mut menu) = self.shell.popup else {
            return false;
        };
        let level = menu.level;
        let rows = menu.rows(self, level);
        match event.key {
            Key::Escape | Key::Left => self.back(),
            Key::Up | Key::Down => {
                if let Some(i) =
                    menu::advance(menu.hot[level], rows.len(), event.key == Key::Up, |i| {
                        rows[i].allowed(self)
                    })
                {
                    let next_sub = if level == 0 {
                        rows[i].submenu()
                    } else {
                        menu.sub
                    };
                    menu.select(level, i, next_sub);
                    self.shell.popup = Some(menu);
                }
            }
            Key::Right | Key::Enter => {
                let index = menu.hot[level].unwrap_or(0);
                if event.key == Key::Enter || rows.get(index).is_some_and(|e| e.submenu().is_some())
                {
                    self.menu_entry(level, index, tx);
                }
            }
            _ => {}
        }
        tx.instant();
        true
    }
}

pub(super) fn overlay(s: &Studio, menu: Popup, w: f32, h: f32) -> El {
    let [px, py] = menu.at;
    let count = 1 + usize::from(menu.sub.is_some());
    let usable_w = (w - space::XS).max(WIDTH + space::MD);
    let max_bottom = (h - BOTTOM_TOOLBAR_RESERVE - space::XS).max(160.);
    let (base, step) = menu::columns(px, usable_w, WIDTH, count);
    let mut layer =
        box_at(0., 0., w, h)
            .key("canvas-popover")
            .role("dialog")
            .modal_tx(true, |s: &mut Studio, tx| {
                s.back();
                tx.instant();
            })
            .key_layer(Studio::popup_key)
            .child(super::scrim(w, h).key("dismiss-menu").on_press(
                |s: &mut Studio, tx: &mut Tx| {
                    s.shell.popup = None;
                    tx.instant();
                },
            ));
    let mut top = py;
    for level in 0..count {
        let rows = menu.rows(s, level);
        let heading = if level == 1 {
            match menu.sub {
                Some(SubKind::Create) => Some("添加节点"),
                Some(SubKind::Upstream(_)) => Some("本节点引用了谁"),
                Some(SubKind::Downstream(_)) => Some("谁引用了本节点"),
                Some(SubKind::GroupColor(_)) => Some("选择色标"),
                None => None,
            }
        } else if menu.target == Target::Create {
            Some(if s.shell.work.stage == Stage::Assets {
                "添加节点"
            } else {
                "新建节点"
            })
        } else {
            None
        };
        let mut y = space::XXS + if heading.is_some() { space::XXL } else { 0. };
        let separators = (0..rows.len())
            .filter(|&i| entries::section_before(menu.target, level, i))
            .count();
        let fixed = y + separators as f32 * space::XS;
        let pitch =
            ((max_bottom - 52. - fixed) / rows.len().max(1) as f32).clamp(30., metrics::COMMAND);
        let row_h = (pitch - 2.).min(metrics::ROW);
        let height = fixed + rows.len() as f32 * pitch;
        let x = base + step * level as f32;
        top = top.clamp(52., (max_bottom - height).max(52.));
        let mut panel = menu::panel(
            format!("menu-panel-{level}"),
            [x, top, WIDTH, height],
            menu.slide[level].at(),
        );
        if let Some(label_text) = heading {
            panel = panel.child(txt(label_text, font::CAPTION, SUBTLE, space::MD, 11.));
        }
        for (i, &entry) in rows.iter().enumerate() {
            if entries::section_before(menu.target, level, i) {
                panel = panel.child(border(space::MD, y + 2., WIDTH - space::XXL, 1.));
                y += space::XS;
            }
            let (id, title, drawing, shortcut) = entry.spec(s);
            let enabled = entry.allowed(s);
            let tone = if enabled { INK } else { LABEL.disabled };
            let mut row = menu::item(
                id,
                &title,
                [WIDTH - space::XS, row_h],
                enabled,
                menu.hot[level] == Some(i),
                move |s: &mut Studio, tx| s.menu_entry(level, i, tx),
            )
            .on_pointer_move_local(move |s: &mut Studio, _, tx| {
                let next_sub = s.shell.popup.and_then(|p| {
                    if level == 0 {
                        p.rows(s, 0).get(i).and_then(|e| e.submenu())
                    } else {
                        p.sub
                    }
                });
                if let Some(live) = &mut s.shell.popup {
                    if level == 0 && next_sub.is_some() {
                        live.select(0, i, next_sub);
                    } else {
                        live.hover(next_sub, level, i);
                    }
                }
                tx.instant();
            })
            .child(
                txt(
                    &title,
                    font::BODY,
                    tone,
                    if !drawing.is_empty() || matches!(entry, Entry::SetGroupColor(..)) {
                        34.
                    } else {
                        space::SM
                    },
                    (row_h - 18.) * 0.5,
                )
                .max_w(WIDTH - 84.)
                .single_line()
                .truncate(),
            );
            if let Entry::SetGroupColor(_, color) = entry {
                let swatch = color
                    .and_then(|idx| TAGS.get(idx as usize).copied())
                    .unwrap_or(PAPER);
                row = row.child(
                    el().size(12., 12.)
                        .radius(6.)
                        .fill(c(swatch))
                        .border(1., c(EDGE_STRONG))
                        .absolute(space::SM, 12.),
                );
            } else if !drawing.is_empty() {
                row = row.child(icon(drawing, 16., tone).absolute(space::SM, (row_h - 16.) * 0.5));
            }
            if entry.submenu().is_some() {
                row = row.child(icon("right", 14., LESS).absolute(WIDTH - 35., 11.));
            } else if !shortcut.is_empty() {
                row = row.child(txt(
                    shortcut,
                    font::CAPTION,
                    if enabled { LESS } else { LABEL.disabled },
                    WIDTH - 24. - shortcut.chars().count() as f32 * 6.5,
                    (row_h - 18.) * 0.5,
                ));
            }
            panel = panel.child(row.absolute(space::XXS, y));
            y += pitch;
        }
        layer = layer.child(panel);
    }
    layer
}
