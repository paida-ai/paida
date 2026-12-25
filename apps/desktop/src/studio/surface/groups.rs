use super::*;
use crate::canvas::{Id, Point};
use paida_service::{
    Operation,
    operations::{GroupUpdate, Move, Ungroup},
};
use paida_ui::{
    appearance::Elevation,
    controls::{self as kit, Style},
    tokens::{font, metrics, radius, space},
};
use rune::{Drag, Key, KeyEvent, TextEdit, row, text_input};

const PAD_X: f32 = 24.;
const PAD_TOP: f32 = 44.;
const PAD_BOTTOM: f32 = 24.;

pub(super) struct GroupRename {
    pub group_id: Id,
    pub input: TextEdit,
    pub color: Option<u8>,
    pub error: Option<String>,
}

pub(super) fn group_screen_rect(s: &Studio, gid: Id) -> Option<[f32; 4]> {
    let group = s.session.board.groups.get(&gid)?;
    let zoom = s.session.board.view.zoom;
    let mut l = f32::MAX;
    let mut t = f32::MAX;
    let mut r = f32::MIN;
    let mut b = f32::MIN;
    for &id in &group.members {
        let n = s.session.board.get(id)?;
        let [x, y] = s.location(id);
        l = l.min(x);
        t = t.min(y);
        r = r.max(x + n.size[0] * zoom);
        b = b.max(y + n.size[1] * zoom);
    }
    if l == f32::MAX {
        return None;
    }
    let z = zoom.clamp(0.12, 1.3);
    let px = PAD_X * z;
    let top = (PAD_TOP * z).max(28. * zoom.sqrt().clamp(0.48, 1.18));
    Some([
        l - px,
        t - top,
        (r - l) + px * 2.,
        (b - t) + top + PAD_BOTTOM * z,
    ])
}

pub(super) fn hit_test_group(s: &Studio, screen_pt: Point) -> Option<Id> {
    for &gid in s.session.board.groups.keys().rev() {
        let Some([x, y, w, h]) = group_screen_rect(s, gid) else {
            continue;
        };
        if screen_pt[0] >= x && screen_pt[0] <= x + w && screen_pt[1] >= y && screen_pt[1] <= y + h
        {
            return Some(gid);
        }
    }
    None
}

impl Studio {
    fn drag_group(&mut self, gid: Id, d: &mut Drag, tx: &mut Tx) {
        tx.instant();
        match d.phase {
            Phase::Down => {
                if let Some(group) = self.session.board.groups.get(&gid) {
                    self.session.selected = group.members.iter().copied().collect();
                    self.editor.selected_link = None;
                }
                self.sync_text();
                self.editor.group_drag = Some((gid, [0., 0.]));
            }
            Phase::Move => {
                self.editor.group_drag = Some((gid, [d.dx, d.dy]));
            }
            Phase::Up => {
                self.editor.group_drag = None;
                if d.cancelled() || d.dx.abs() + d.dy.abs() < 1. {
                    if !d.cancelled() && d.clicks == 2 {
                        self.open_group_rename(gid, tx);
                    }
                    return;
                }
                let Some(members) = self
                    .session
                    .board
                    .groups
                    .get(&gid)
                    .map(|g| g.members.iter().copied().collect::<Vec<_>>())
                else {
                    return;
                };
                let z = self.session.board.view.zoom;
                self.edit(Operation::Move(Move {
                    node_ids: members,
                    delta: [d.dx / z, d.dy / z],
                }));
            }
        }
    }

    pub(super) fn commit_group_rename(&mut self, tx: &mut Tx) {
        let Some(rename) = self.editor.group_rename.as_ref() else {
            return;
        };
        let group_id = rename.group_id;
        let title = rename.input.text.clone();
        let color = rename.color;
        let res = paida_core::canvas::validate_group_title(&title);
        if let Err(err) = res {
            if let Some(r) = self.editor.group_rename.as_mut() {
                r.error = Some(err);
            }
            tx.instant();
            return;
        }
        let ok = self.edit(Operation::GroupUpdate(GroupUpdate {
            group_id,
            title: Some(title),
            color,
            clear_color: color.is_none(),
        }));
        if ok {
            self.editor.group_rename = None;
        }
        tx.instant();
    }

    pub(super) fn group_name_key(&mut self, event: &KeyEvent, tx: &mut Tx) -> bool {
        if self
            .editor
            .group_rename
            .as_ref()
            .is_some_and(|r| r.input.preedit().is_some())
        {
            return false;
        }
        match event.key {
            Key::Escape => {
                self.editor.group_rename = None;
                tx.instant();
                true
            }
            Key::Enter => {
                self.commit_group_rename(tx);
                true
            }
            _ => false,
        }
    }
}

pub(super) fn draw_frames(s: &Studio, w: f32, h: f32, mut page: El) -> El {
    let selected_set: std::collections::BTreeSet<Id> = s.session.selected.iter().copied().collect();
    for (&gid, group) in &s.session.board.groups {
        let Some([x, y, gw, gh]) = group_screen_rect(s, gid) else {
            continue;
        };
        if x + gw < -16. || x > w + 16. || y + gh < -16. || y > h + 16. {
            continue;
        }
        let swatch = group
            .color
            .and_then(|idx| tone::TAGS.get(idx as usize).copied())
            .unwrap_or(tone::EDGE_STRONG);
        let all_selected = group.members.iter().all(|id| selected_set.contains(id));
        page = page.child(
            el().key(format!("group-frame-{gid}"))
                .size(gw, gh)
                .absolute(x, y)
                .radius(3.)
                .fill(c(tone::INK).alpha(if all_selected { 0.065 } else { 0.035 }))
                .border(
                    space::HAIR,
                    if all_selected {
                        c(swatch)
                    } else {
                        c(tone::EDGE_SOFT)
                    },
                ),
        );
    }
    page
}

pub(super) fn draw_headers(s: &Studio, w: f32, h: f32, mut page: El) -> (El, Vec<[f32; 4]>) {
    let mut obstacles = Vec::new();
    let selected_set: std::collections::BTreeSet<Id> = s.session.selected.iter().copied().collect();
    for (&gid, group) in &s.session.board.groups {
        let Some([x, y, gw, gh]) = group_screen_rect(s, gid) else {
            continue;
        };
        if gw < 24. || gh < 12. || x + gw < -16. || x > w + 16. || y + gh < -16. || y > h + 16. {
            continue;
        }
        let swatch = group
            .color
            .and_then(|idx| tone::TAGS.get(idx as usize).copied())
            .unwrap_or(tone::SUBTLE);
        let all_selected = group.members.iter().all(|id| selected_set.contains(id));
        let extra = if all_selected { 26. } else { 0. };
        let pill_w = (paida_ui::tabs::measure(&group.title) + 30. + extra).clamp(52. + extra, 222.);
        let top = y - 27.;
        if s.session.selected.len() == 1 {
            obstacles.push([x, top, pill_w, 22.]);
        }
        let mut header = row()
            .key(format!("group-header-{gid}"))
            .size(pill_w, 22.)
            .absolute(x, top)
            .px(space::XXS)
            .gap(space::XXS)
            .items_center()
            .radius(radius::CHIP)
            .fill(c(tone::SURF))
            .hover(c(tone::ROW.hover))
            .press(c(tone::ROW.pressed))
            .cursor(Cursor::Grab)
            .label(format!(
                "编组 {}，{} 个节点",
                group.title,
                group.members.len()
            ))
            .help("拖动编组，双击修改名称和颜色")
            .child(paida_ui::glyph::scaled(
                "group",
                font::LEAD,
                if group.color.is_some() {
                    swatch
                } else {
                    tone::INK
                },
            ))
            .child(
                label(&group.title, font::CAPTION, tone::INK)
                    .max_w(pill_w - 27. - extra)
                    .single_line()
                    .truncate_fade(),
            )
            .on_drag(move |s: &mut Studio, d, tx| s.drag_group(gid, d, tx))
            .on_secondary_press_local(move |s: &mut Studio, p, tx| {
                if s.shell.enabled {
                    s.open_group_popup(gid, [x + p.x, top + p.y]);
                    tx.instant();
                }
            });
        if all_selected {
            header = header.child(kit::tool(
                format!("group-ungroup-{gid}"),
                "ungroup",
                "解组 · ⇧⌘G",
                22.,
                22.,
                Style::Plain,
                move |s: &mut Studio, _| {
                    s.edit(Operation::Ungroup(Ungroup { group_id: gid }));
                },
            ));
        }
        page = page.child(header);
    }
    (page, obstacles)
}

pub(super) fn rename_overlay(rename: &GroupRename, w: f32, h: f32) -> El {
    let dw = 360f32.min(w - 32.);
    let dh = if rename.error.is_some() { 208. } else { 184. };
    let dx = (w - dw) * 0.5;
    let dy = (h - dh) * 0.5;
    let mut dialog = el()
        .key("group-rename-dialog")
        .role("dialog")
        .label("重命名编组")
        .size(dw, dh)
        .absolute(dx, dy)
        .padding(space::LG)
        .fill(c(tone::SURF))
        .border(space::HAIR, c(tone::EDGE))
        .radius(radius::TILE)
        .elevation(tone::WINDOW_SHADOW)
        .hit()
        .child(label("编辑编组", font::SECTION, tone::INK).absolute(space::LG, 16.))
        .child(
            el().size(dw - space::LG * 2., metrics::ROW)
                .absolute(space::LG, 52.)
                .px(10.)
                .center_y()
                .radius(radius::ELEMENT)
                .fill(c(tone::INPUT))
                .border(space::HAIR, c(tone::FOCUS))
                .child(
                    text_input(&rename.input, TextStyle::new(font::CONTROL, font::NORMAL))
                        .on_edit(|s: &mut Studio| {
                            &mut s.editor.group_rename.as_mut().unwrap().input
                        })
                        .on_submit(|s: &mut Studio, tx| s.commit_group_rename(tx))
                        .key_layer(Studio::group_name_key)
                        .key("group-name")
                        .label("编组名称")
                        .single_line()
                        .color(c(tone::INK))
                        .placeholder("输入编组名称…", c(tone::PLACEHOLDER))
                        .caret(c(tone::BLUE), c(tone::SELECTION))
                        .size(dw - space::LG * 2. - 20., 20.),
                ),
        );

    let mut swatches = row().gap(8.).items_center().absolute(space::LG, 100.);
    swatches = swatches.child(
        el().key("group-color-none")
            .button_role()
            .label("无颜色")
            .size(22., 22.)
            .radius(11.)
            .fill(c(tone::PAPER))
            .border(
                if rename.color.is_none() { 2. } else { 1. },
                if rename.color.is_none() {
                    c(tone::INK)
                } else {
                    c(tone::EDGE_STRONG)
                },
            )
            .on_press(|s: &mut Studio, tx: &mut Tx| {
                if let Some(r) = &mut s.editor.group_rename {
                    r.color = None;
                }
                tx.instant();
            }),
    );
    for (idx, swatch) in tone::TAGS.into_iter().enumerate() {
        let active = rename.color == Some(idx as u8);
        swatches = swatches.child(
            el().key(format!("group-color-{idx}"))
                .button_role()
                .label(format!("颜色 {}", idx + 1))
                .size(22., 22.)
                .radius(11.)
                .fill(c(swatch))
                .border(if active { 2. } else { 0. }, c(tone::INK))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    if let Some(r) = &mut s.editor.group_rename {
                        r.color = Some(idx as u8);
                    }
                    tx.instant();
                }),
        );
    }
    dialog = dialog.child(swatches);
    if let Some(err) = &rename.error {
        dialog = dialog.child(label(err, font::CAPTION, tone::DANGER).absolute(space::LG, 132.));
    }
    let btn_y = dh - 48.;
    dialog = dialog
        .child(
            kit::action(
                "group-rename-cancel",
                "取消",
                72.,
                32.,
                |s: &mut Studio, _| {
                    s.editor.group_rename = None;
                },
            )
            .center()
            .radius(radius::ELEMENT)
            .fill(c(tone::PAPER))
            .hover(c(tone::ROW.hover))
            .child(label("取消", font::BODY, tone::INK))
            .absolute(dw - space::LG - 154., btn_y),
        )
        .child(
            kit::action(
                "group-rename-save",
                "保存",
                72.,
                32.,
                |s: &mut Studio, tx| {
                    s.commit_group_rename(tx);
                },
            )
            .center()
            .radius(radius::ELEMENT)
            .fill(c(tone::BLUE))
            .hover(c(tone::LINK))
            .child(label("保存", font::BODY, tone::ON_PRIMARY))
            .absolute(dw - space::LG - 72., btn_y),
        );

    el().key("group-rename-overlay")
        .size(w, h)
        .absolute(0., 0.)
        .fill(c(tone::SCRIM).alpha(0.42))
        .on_press(|s: &mut Studio, tx: &mut Tx| {
            s.editor.group_rename = None;
            tx.instant();
        })
        .child(dialog)
}
