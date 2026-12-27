//! Text-card resizing stays transient until pointer-up. The board, undo history,
//! serialization, and MCP observers see only the one committed operation.
use super::*;
use crate::canvas::AssetRole;
use paida_ui::tokens::{drama, space};
use rune::Drag;

#[derive(Clone, Copy, PartialEq)]
struct Corner {
    left: bool,
    top: bool,
    horizontal: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Preview {
    pub id: Id,
    corner: Corner,
    original: Point,
    extent: Point,
    view: Viewport,
    pub pos: Point,
    size: Point,
}

impl Preview {
    fn start(s: &Studio, id: Id, corner: Corner) -> Option<Self> {
        if !enabled(s, id) || s.prompt_composing() || s.project_transition_pending() {
            return None;
        }
        let node = s.board.get(id)?;
        Some(Self {
            id,
            corner,
            original: node.pos,
            extent: node.size,
            view: s.board.view,
            pos: node.pos,
            size: node.size,
        })
    }
    pub(super) fn current(self, s: &Studio) -> bool {
        enabled(s, self.id)
            && !s.project_transition_pending()
            && s.board.view == self.view
            && s.board
                .get(self.id)
                .is_some_and(|n| n.size == self.extent && n.pos == self.original)
    }
    fn update(&mut self, delta: Point) {
        for axis in 0..2 {
            if self.corner.horizontal && axis == 1 {
                continue;
            }
            let before = [self.corner.left, self.corner.top][axis];
            let change = if before { -delta[axis] } else { delta[axis] };
            let min = if self.corner.horizontal {
                840.
            } else {
                [120., 80.][axis]
            };
            self.size[axis] = (self.extent[axis] + change).clamp(min, 8192.);
            self.pos[axis] = self.original[axis]
                + if before {
                    self.extent[axis] - self.size[axis]
                } else {
                    0.
                };
        }
    }
    fn commit(self, s: &mut Studio) {
        if self.current(s) && self.size != self.extent {
            s.commit_node_resize(self.id, self.pos, self.size);
        }
    }
}

pub(super) fn enabled(s: &Studio, id: Id) -> bool {
    s.drama_canvas()
        && s.session.selected.as_slice() == [id]
        && s.board.get(id).is_some_and(|n| {
            n.kind == Kind::Timeline || n.kind == Kind::Text && n.role() == AssetRole::Plain
        })
}
pub(super) fn size(s: &Studio, id: Id) -> Point {
    if let Some(p) = s.editor.resize.filter(|p| p.id == id) {
        p.size
    } else {
        s.board.nodes[&id].size
    }
}

fn drag(s: &mut Studio, id: Id, corner: Corner, d: &mut Drag, tx: &mut Tx) {
    tx.instant();
    paida_ui::Window::hints(s).clear();
    if d.phase == Phase::Down {
        if s.lab.space || !s.editor.select_tool || s.prompt_composing() {
            return;
        }
        s.sync_text();
        s.draft.close_popover();
        s.editor.resize = Preview::start(s, id, corner);
        tx.blur();
        return;
    }
    let Some(mut p) = s.editor.resize.take() else {
        return;
    };
    if p.id != id
        || p.corner != corner
        || d.cancelled()
        || !p.current(s)
        || !d.dx.is_finite()
        || !d.dy.is_finite()
    {
        return;
    }
    p.update([d.dx / p.view.zoom, d.dy / p.view.zoom]);
    if d.phase == Phase::Up {
        p.commit(s);
    } else {
        s.editor.resize = Some(p);
    }
}

fn keyboard(s: &mut Studio, id: Id, corner: Corner, e: &KeyEvent, tx: &mut Tx) -> bool {
    if s.editor.resize.is_some() || e.mods.cmd || e.mods.ctrl || e.mods.alt {
        return false;
    }
    let step = if e.mods.shift { 10. } else { 1. };
    let change = match e.key {
        Key::Left => [-step, 0.],
        Key::Right => [step, 0.],
        Key::Up => [0., -step],
        Key::Down => [0., step],
        _ => return false,
    };
    if let Some(mut p) = Preview::start(s, id, corner) {
        p.update(change);
        p.commit(s);
        tx.instant();
        true
    } else {
        false
    }
}

pub(super) fn handles(s: &Studio, mut layer: El) -> El {
    let [id] = s.session.selected.as_slice() else {
        return layer;
    };
    let id = *id;
    if !enabled(s, id)
        || s.editor.drag.is_some()
        || s.editor.group_drag.is_some()
        || s.editor.wire.is_some()
        || s.lab.space
        || !s.editor.select_tool
        || s.draft.expanded
    {
        return layer;
    }
    let z = s.board.view.zoom;
    let [w, h] = size(s, id).map(|u| u * z);
    if (w < 42. || h < 28.) && s.editor.resize.is_none() {
        return layer;
    }
    let [x, y] = s.location(id);
    let pad = (space::XXS * z).clamp(1.5, 4.);
    let side = (space::XS * z).clamp(5., 10.);
    let horizontal = s.board.nodes[&id].kind == Kind::Timeline;
    let target = if horizontal {
        14.
    } else {
        space::LG.min(h * 0.5)
    };
    for (suffix, name, left, top) in [
        ("nw", "左上", true, true),
        ("ne", "右上", false, true),
        ("sw", "左下", true, false),
        ("se", "右下", false, false),
    ] {
        if horizontal && !top {
            continue;
        }
        let corner = Corner {
            left,
            top,
            horizontal,
        };
        let u = if left { x - pad } else { x + w + pad };
        let v = if horizontal {
            y + h * 0.5
        } else if top {
            y - pad
        } else {
            y + h + pad
        };
        let (key, help, cursor) = if horizontal {
            let side = if left { "left" } else { "right" };
            (
                format!("timeline-resize-{id}-{side}"),
                "拖动调整时间线宽度，也可使用左右方向键".to_owned(),
                Cursor::ResizeEw,
            )
        } else {
            (
                format!("text-resize-{id}-{suffix}"),
                format!("拖动{name}角调整文本大小，也可用方向键，按住 Shift 每次移动 10 点"),
                if left == top {
                    Cursor::ResizeNwse
                } else {
                    Cursor::ResizeNesw
                },
            )
        };
        let hit_h = if horizontal {
            (42. * z).clamp(20., 48.)
        } else {
            target.min(2. * (10. - pad))
        };
        let grip = if horizontal {
            el().size(space::XXS, hit_h - space::XS).radius(2.)
        } else {
            el().size(side, side).radius(space::HAIR)
        };
        let target = el()
            .key(key.clone())
            .role("separator")
            .label(help.clone())
            .size(target, hit_h)
            .radius(target * 0.5)
            .absolute(u - target * 0.5, v - hit_h * 0.5)
            .center()
            .focusable(true)
            .keyboard_focus_only()
            .focus_ring(1.5, 1., c(drama::ACTION.focus))
            .cursor(cursor)
            .hover(c(drama::ACTION.hover).alpha(0.56))
            .press(c(drama::ACTION.pressed))
            .child(
                grip.fill(c(drama::INK))
                    .border(space::HAIR, c(drama::CANVAS)),
            )
            .on_key_preview(move |s: &mut Studio, e, tx| keyboard(s, id, corner, e, tx))
            .on_drag(move |s: &mut Studio, d, tx| drag(s, id, corner, d, tx));
        layer = layer.child(paida_ui::hint::<Studio>(target, &key, &help));
    }
    layer
}
