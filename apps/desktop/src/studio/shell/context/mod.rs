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
#[cfg(test)]
mod tests;

const WIDTH: f32 = 212.;
const MIN_COLUMN_WIDTH: f32 = 160.;
const TOP_SAFE_MARGIN: f32 = metrics::TITLE_BAR + space::XS;
const BOTTOM_TOOLBAR_RESERVE: f32 = 88.;

#[derive(Clone, Copy)]
pub(super) struct Popup {
    at: Point,
    world: Point,
    target: Target,
    sub: Option<SubKind>,
    level: usize,
    hot: [Option<usize>; 2],
    pending: Option<(Option<usize>, Option<f64>)>,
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
            Target::Downstream { .. } => {
                vec![Entry::Text, Entry::Image, Entry::Video, Entry::Audio]
            }
            Target::Blank => entries::BLANK.to_vec(),
            Target::Single(id) => entries::single_entries(s, id),
            Target::Multi => entries::multi_entries(s),
            Target::Group(gid) => entries::group_entries(gid),
            Target::Link(a, b) => entries::link_entries(a, b),
        }
    }
    fn select(&mut self, level: usize, index: usize, sub: Option<SubKind>) -> bool {
        let changed = self.hot[level] != Some(index)
            || self.level != level
            || self.pending.is_some()
            || (level == 0 && (self.sub != sub || self.hot[1].is_some()));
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
        changed
    }
    fn clear_hot(&mut self, level: usize) -> bool {
        let changed = self.hot[level].is_some() || self.pending.is_some();
        self.hot[level] = None;
        self.pending = None;
        changed
    }
    fn hover(
        &mut self,
        next_sub: Option<SubKind>,
        level: usize,
        index: usize,
        enabled: bool,
    ) -> bool {
        if level == 1 {
            if enabled {
                return self.select(level, index, self.sub);
            }
            return self.clear_hot(1);
        }
        if !enabled {
            if self.sub.is_some() {
                if self.pending.is_none_or(|(k, _)| k.is_some()) {
                    self.pending = Some((None, None));
                    return true;
                }
                return false;
            }
            return self.clear_hot(0);
        }
        if next_sub != self.sub {
            if self.pending.is_none_or(|(k, _)| k != Some(index)) {
                self.pending = Some((Some(index), None));
                return true;
            }
            false
        } else {
            self.select(0, index, next_sub)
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
                self.hot[0] = idx;
                self.level = 0;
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
    /// The toolbar button must not hit-test a wire that runs behind its menu.
    pub(in crate::studio) fn show_selection_actions(&mut self, id: Id, at: Point) {
        if self.session.selected.as_slice() == [id] && self.board.get(id).is_some() {
            self.sync_text();
            self.open_target_popup(Target::Single(id), at);
        }
    }

    pub(crate) fn open_node_popup(&mut self, id: Id, at: Point) {
        if let Some((from, to)) = self.pick_crossing_wire(id, at) {
            self.open_link_popup(from, to, at);
            return;
        }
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
    pub(in crate::studio) fn downstream_menu(&mut self, source: Id, at: Point, at_drop: bool) {
        self.sync_text();
        self.draft.close_popover();
        self.open_target_popup(Target::Downstream { source, at_drop }, at);
    }
    pub(in crate::studio) fn wire_preview(&self) -> Option<(Id, bool, Point)> {
        let menu = self.shell.popup?;
        if let Target::Downstream {
            source,
            at_drop: true,
        } = menu.target
            && self.board.get(source).is_some()
        {
            Some((source, true, menu.at))
        } else {
            None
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
            if !action.allowed(self) {
                return;
            }
            let mut next = menu;
            next.select(0, i, Some(sub));
            next.level = 1;
            let sub_rows = next.rows(self, 1);
            next.hot[1] = menu::advance(None, sub_rows.len(), false, |j| sub_rows[j].allowed(self));
            self.shell.popup = Some(next);
            if let Some(j) = next.hot[1] {
                let key = sub_rows[j].spec(self).0;
                tx.scroll_into_view(&key);
                tx.focus(key, false);
            } else {
                tx.focus(&action.spec(self).0, false);
            }
            tx.instant();
            return;
        }
        if !action.allowed(self) {
            return;
        }
        let p = menu.world;
        self.shell.popup = None;
        tx.blur();
        self.run_menu_action(action, p, menu.target, tx);
        tx.instant();
    }
    fn run_menu_action(&mut self, action: Entry, world: Point, target: Target, tx: &mut Tx) {
        match action {
            Entry::Text
            | Entry::Image
            | Entry::Video
            | Entry::Audio
            | Entry::Stage3D
            | Entry::Sound
            | Entry::Note => {
                let kind = match action {
                    Entry::Text | Entry::Note | Entry::Sound => Kind::Text,
                    Entry::Image => Kind::Image,
                    Entry::Audio => Kind::Audio,
                    Entry::Stage3D => Kind::Stage3D,
                    _ => Kind::Video,
                };
                let [w, h] = if self.drama_canvas() {
                    self.session.creative_size(kind, None)
                } else {
                    kind.blank_size()
                };
                let name = match kind {
                    Kind::Text if action == Entry::Sound => "对白与声音",
                    Kind::Text if action == Entry::Note => "便签",
                    Kind::Text => "文本",
                    Kind::Image => "图片",
                    Kind::Video => "视频",
                    Kind::Audio => "音频",
                    Kind::Stage3D => "3D 导演台",
                    Kind::Timeline => "多轨剪辑器",
                };
                if let Target::Downstream { source, at_drop } = target {
                    let (mut pos, title) = self.session.blank_placement(kind, world, name);
                    if !at_drop {
                        match self.session.beside(source, [w, h]) {
                            Ok(point) => pos = point,
                            Err(message) => {
                                self.session.jobs.note(message);
                                return;
                            }
                        }
                    }
                    // node_create with inputs commits the card and connection
                    // together, including rollback if its source disappeared.
                    self.create_node_with_input(kind, pos, title, Some(source));
                } else {
                    self.create_node(kind, [world[0] - w * 0.5, world[1] - h * 0.5], name.into());
                }
            }
            Entry::Asset(role) => self.add_asset(role, Some(world), ""),
            Entry::Subject => self.show_dialog(hub::Dialog::Subject),
            Entry::Timeline if self.drama_canvas() => {
                let [width, height] = self.session.creative_size(Kind::Timeline, None);
                self.create_node(
                    Kind::Timeline,
                    [world[0] - width * 0.5, world[1] - height * 0.5],
                    "多轨剪辑器".into(),
                );
            }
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
            Entry::PreviewMedia(id) => self.preview_media(id, tx),
            Entry::InspectPrompt(id) => self.inspect_prompt(id, tx),
            Entry::ExportMedia(id) => self.export_media(id, tx),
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
    fn back(&mut self, tx: &mut Tx) {
        if let Some(mut menu) = self.shell.popup
            && menu.sub.is_some()
        {
            menu.sub = None;
            menu.level = 0;
            menu.pending = None;
            menu.hot[1] = None;
            menu.slide[1].snap(0.);
            let focus_key = menu.hot[0].and_then(|idx| {
                let rows = menu.rows(self, 0);
                rows.get(idx)
                    .filter(|e| e.allowed(self))
                    .map(|e| e.spec(self).0)
            });
            self.shell.popup = Some(menu);
            if let Some(key) = focus_key {
                tx.focus(&key, false);
            } else {
                tx.blur();
            }
        } else {
            self.shell.popup = None;
            tx.blur();
        }
    }
    pub(super) fn popup_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(mut menu) = self.shell.popup else {
            return false;
        };
        let level = menu.level;
        let rows = menu.rows(self, level);
        match event.key {
            Key::Escape | Key::Left => self.back(tx),
            Key::Up | Key::Down | Key::Tab => {
                let up = event.key == Key::Up || (event.key == Key::Tab && event.mods.shift);
                if let Some(i) =
                    menu::advance(menu.hot[level], rows.len(), up, |i| rows[i].allowed(self))
                {
                    let next_sub = if level == 0 {
                        rows[i].submenu()
                    } else {
                        menu.sub
                    };
                    menu.select(level, i, next_sub);
                    let focus_key = rows[i].spec(self).0;
                    self.shell.popup = Some(menu);
                    tx.scroll_into_view(&focus_key);
                    tx.focus(&focus_key, false);
                }
            }
            Key::Right => {
                // With a newly opened menu the pointer may still be
                // outside the first row. Right enters its submenu directly.
                let index = menu.hot[0].unwrap_or(0);
                if level == 0 && rows.get(index).is_some_and(|e| e.submenu().is_some()) {
                    self.menu_entry(0, index, tx);
                }
            }
            Key::Enter => {
                let index = menu.hot[level].or_else(|| {
                    (level == 0)
                        .then(|| menu::advance(None, rows.len(), false, |i| rows[i].allowed(self)))
                        .flatten()
                });
                if let Some(index) = index {
                    self.menu_entry(level, index, tx);
                }
            }
            _ => {}
        }
        tx.instant();
        true
    }
}

struct ColumnMetrics {
    rect: [f32; 4],
    row_h: f32,
    row_tops: Vec<f32>,
    sep_ys: Vec<f32>,
}

fn measure_column(
    row_count: usize,
    has_heading: bool,
    sep_flags: &[bool],
    avail_h: f32,
    compact_media: bool,
) -> (f32, f32, Vec<f32>, Vec<f32>) {
    let top_pad = space::XXS + if has_heading { space::XXL } else { 0. };
    let bottom_pad = space::XXS;
    let sep_count = sep_flags.iter().filter(|&&on| on).count();
    let fixed = top_pad + bottom_pad + sep_count as f32 * space::XS;
    let max_pitch = if compact_media {
        metrics::ROW
    } else {
        metrics::COMMAND
    };
    let min_pitch = if compact_media { 26. } else { 30. };
    let count = row_count.max(1) as f32;
    let fit_pitch = ((avail_h - fixed) / count).max(20.);
    let pitch = if fit_pitch < min_pitch {
        fit_pitch
    } else {
        fit_pitch.clamp(min_pitch, max_pitch)
    };
    let row_h = (pitch - 2.).min(metrics::ROW);
    let mut y = top_pad;
    let mut row_tops = Vec::with_capacity(row_count);
    let mut sep_ys = Vec::with_capacity(sep_count);
    for &sep in sep_flags.iter().take(row_count) {
        if sep {
            sep_ys.push(y + 3.);
            y += space::XS;
        }
        row_tops.push(y);
        y += pitch;
    }
    let height = if row_count == 0 {
        top_pad + bottom_pad
    } else {
        y - (pitch - row_h) + bottom_pad
    };
    (height, row_h, row_tops, sep_ys)
}

fn measure_popup(s: &Studio, menu: Popup, w: f32, h: f32) -> (Vec<Vec<Entry>>, Vec<ColumnMetrics>) {
    let [px, py] = menu.at;
    let count = 1 + usize::from(menu.sub.is_some());
    let viewport_w = s.editor.viewport.get()[0].min(w);
    let mut origin = 0.;
    let mut limit = viewport_w;
    // Avoid laying a media menu on top of a conversation. The space on
    // either side of its *displayed* rect can differ from saved preferences.
    if matches!(menu.target, Target::Single(id) if entries::is_canvas_media_single(s, id))
        && let Some(room) = s.director_obstacle(w, h)
    {
        let left = room.x;
        let right = viewport_w - room.right();
        let required = MIN_COLUMN_WIDTH * count as f32 + space::XXL;
        if left.max(right) >= required {
            if left >= required && (px < room.x || right < required) {
                limit = left;
            } else {
                origin = room.right();
            }
        }
    }
    let usable_w = (limit - origin - space::XS).max(MIN_COLUMN_WIDTH + space::MD);
    let max_col_w = if count > 1 {
        ((usable_w - 2. * space::XS - (count - 1) as f32 * space::XXS) / count as f32).floor()
    } else {
        usable_w - 2. * space::XS
    };
    let col_w = WIDTH.min(max_col_w.max(MIN_COLUMN_WIDTH));
    let (base, step) = menu::columns(px - origin, usable_w, col_w, count);
    let top_min = TOP_SAFE_MARGIN;
    let max_bottom = (h - BOTTOM_TOOLBAR_RESERVE - space::XS).max(top_min + 120.);
    let avail_h = (max_bottom - top_min).max(120.);

    let mut all_rows: Vec<Vec<Entry>> = Vec::with_capacity(count);
    let mut columns: Vec<ColumnMetrics> = Vec::with_capacity(count);
    for level in 0..count {
        let rows = menu.rows(s, level);
        let has_heading = column_heading(s, menu, level).is_some();
        let sep_flags: Vec<bool> = (0..rows.len())
            .map(|i| entries::section_before(s, menu.target, level, i))
            .collect();
        let compact_media = level == 0
            && matches!(menu.target, Target::Single(id) if entries::is_canvas_media_single(s, id));
        let visible = if level == 1 {
            rows.len().min(12)
        } else {
            rows.len()
        };
        let (height, row_h, row_tops, sep_ys) =
            measure_column(visible, has_heading, &sep_flags, avail_h, compact_media);
        let x = origin + base + step * level as f32;
        let max_top = (max_bottom - height).max(top_min);
        let preferred_top = if level == 0 {
            if py + height > max_bottom && py - height >= top_min {
                py - height
            } else {
                py
            }
        } else {
            let parent_rows = &all_rows[0];
            let parent_col = &columns[0];
            let parent_idx = menu.hot[0]
                .filter(|&idx| parent_rows.get(idx).and_then(|e| e.submenu()) == menu.sub)
                .or_else(|| parent_rows.iter().position(|e| e.submenu() == menu.sub))
                .unwrap_or(0);
            let parent_row_y = parent_col.rect[1]
                + parent_col
                    .row_tops
                    .get(parent_idx)
                    .copied()
                    .unwrap_or(space::XXS);
            let anchor_top = parent_row_y - space::XXS;
            if anchor_top + height > max_bottom {
                let anchor_bottom = parent_row_y + parent_col.row_h + space::XXS;
                if anchor_bottom - height >= top_min {
                    anchor_bottom - height
                } else {
                    anchor_top
                }
            } else {
                anchor_top
            }
        };
        let top = preferred_top.clamp(top_min, max_top);
        all_rows.push(rows);
        columns.push(ColumnMetrics {
            rect: [x, top, col_w, height],
            row_h,
            row_tops,
            sep_ys,
        });
    }
    (all_rows, columns)
}

fn column_heading(s: &Studio, menu: Popup, level: usize) -> Option<&'static str> {
    if level == 1 {
        match menu.sub {
            Some(SubKind::Create) => Some("添加节点"),
            Some(SubKind::Upstream(_)) => Some("本节点引用了谁"),
            Some(SubKind::Downstream(_)) => Some("谁引用了本节点"),
            Some(SubKind::GroupColor(_)) => Some("选择色标"),
            None => None,
        }
    } else if matches!(menu.target, Target::Downstream { .. }) {
        Some("创建下游节点")
    } else if menu.target == Target::Create {
        Some(if s.shell.work.stage == Stage::Assets {
            "添加节点"
        } else {
            "新建节点"
        })
    } else {
        None
    }
}

pub(super) fn overlay(s: &Studio, menu: Popup, w: f32, h: f32) -> El {
    let (all_rows, columns) = measure_popup(s, menu, w, h);
    let mut layer =
        box_at(0., 0., w, h)
            .key("canvas-popover")
            .role("dialog")
            .label(entries::panel_label(s, menu.target, menu.sub, 0))
            .modal_tx(true, |s: &mut Studio, tx| {
                s.back(tx);
                tx.instant();
            })
            .key_layer(Studio::popup_key)
            .on_key_preview(|s: &mut Studio, e: &KeyEvent, tx| {
                // When the highlighted row owns focus Rune would otherwise tab
                // within a single tab stop before the popup's key layer runs.
                e.key == Key::Tab && s.popup_key(e, tx)
            })
            .child(super::scrim(w, h).key("dismiss-menu").on_press(
                |s: &mut Studio, tx: &mut Tx| {
                    s.shell.popup = None;
                    tx.blur();
                    tx.instant();
                },
            ));
    for (level, (rows, col)) in all_rows.into_iter().zip(columns.into_iter()).enumerate() {
        let [_, _, col_w, _] = col.rect;
        let mut panel = menu::panel(
            format!("menu-panel-{level}"),
            col.rect,
            menu.slide[level].at(),
        )
        .label(entries::panel_label(s, menu.target, menu.sub, level))
        // A press in a separator or on a disabled item stays in the panel.
        .on_press(|_: &mut Studio, tx: &mut Tx| tx.live_only())
        .border(space::HAIR, c(EDGE_SOFT));
        if let Some(label_text) = column_heading(s, menu, level) {
            panel = panel.child(txt(label_text, font::CAPTION, SUBTLE, space::MD, 11.));
        }
        for sep_y in col.sep_ys {
            panel = panel.child(border(space::MD, sep_y, col_w - space::XXL, 1.));
        }
        let row_w = col_w - space::XS;
        let scroll_top = col.row_tops.first().copied().unwrap_or(space::XXS);
        let mut links = (level == 1 && rows.len() > col.row_tops.len()).then(|| {
            let key = match menu.sub {
                Some(SubKind::Upstream(id)) => format!("references-in-{id}"),
                Some(SubKind::Downstream(id)) => format!("references-out-{id}"),
                _ => unreachable!("only references can exceed the column limit"),
            };
            rune::col()
                .key(key)
                .size(row_w, col.rect[3] - scroll_top - space::XXS)
                .absolute(space::XXS, scroll_top)
                .gap(space::XXS * 0.5)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .clip_rounded(radius::ELEMENT)
        });
        for (i, &entry) in rows.iter().enumerate() {
            let (id, title, drawing, shortcut) = entry.spec(s);
            let enabled = entry.allowed(s);
            let a11y_name = entry.a11y_label(s);
            let tone = if enabled { INK } else { LABEL.disabled };
            let mut row = menu::item(
                id,
                &a11y_name,
                [row_w, col.row_h],
                enabled,
                menu.hot[level] == Some(i),
                move |s: &mut Studio, tx| s.menu_entry(level, i, tx),
            )
            .on_pointer_move_local(move |s: &mut Studio, _, tx| {
                let Some(snapshot) = s.shell.popup else {
                    return;
                };
                let hovered = snapshot.rows(s, level).get(i).copied();
                let is_enabled = hovered.is_some_and(|e| e.allowed(s));
                let next_sub = if level == 0 {
                    hovered.filter(|_| is_enabled).and_then(|e| e.submenu())
                } else {
                    snapshot.sub
                };
                if let Some(live) = &mut s.shell.popup {
                    let changed = if level == 0 && is_enabled && next_sub.is_some() {
                        live.select(0, i, next_sub)
                    } else {
                        live.hover(next_sub, level, i, is_enabled)
                    };
                    if changed {
                        tx.instant();
                    }
                }
            });
            let mut content = rune::row()
                .size(row_w, col.row_h)
                .items_center()
                .px(space::SM)
                .gap(space::XS);
            let has_leading = matches!(entry, Entry::SetGroupColor(_, _)) || !drawing.is_empty();
            if let Entry::SetGroupColor(_, color) = entry {
                let swatch = color
                    .and_then(|idx| TAGS.get(idx as usize).copied())
                    .unwrap_or(PAPER);
                content = content.child(
                    el().size(font::SECTION, font::SECTION).center().child(
                        el().size(space::SM, space::SM)
                            .radius(radius::SMALL)
                            .fill(c(swatch))
                            .border(space::HAIR, c(EDGE_STRONG)),
                    ),
                );
            } else if !drawing.is_empty() {
                content = content
                    .child(paida_ui::glyph::scaled(drawing, font::SECTION, tone).shrink_by(0.));
            }
            let leading_w = if has_leading {
                font::SECTION + space::XS
            } else {
                0.
            };
            let trailing_w = if entry.submenu().is_some() {
                font::CONTROL + space::XS
            } else if !shortcut.is_empty() {
                (shortcut.chars().count() as f32 * 8. + space::XS).clamp(24., 68.)
            } else {
                0.
            };
            let title_max_w = (row_w - 2. * space::SM - leading_w - trailing_w).max(60.);
            content = content
                .child(
                    label(&title, font::BODY, tone)
                        .max_w(title_max_w)
                        .single_line()
                        .truncate_fade(),
                )
                .child(el().grow(1.));
            if entry.submenu().is_some() {
                content = content.child(paida_ui::glyph::scaled(
                    "right",
                    font::CONTROL,
                    if enabled { LESS } else { LABEL.disabled },
                ));
            } else if !shortcut.is_empty() {
                content = content.child(
                    label(
                        shortcut,
                        font::CAPTION,
                        if enabled { LESS } else { LABEL.disabled },
                    )
                    .single_line()
                    .shrink_by(0.),
                );
            }
            row = row.child(content);
            if let Some(list) = links.take() {
                links = Some(list.child(row.shrink_by(0.)));
            } else {
                panel = panel.child(row.absolute(space::XXS, col.row_tops[i]));
            }
        }
        if let Some(list) = links {
            panel = panel.child(list);
        }
        layer = layer.child(panel);
    }
    layer
}
