//! Small board-local review tools. Stack order does not change node, edge or job identifiers.
use super::*;
use graph::{Board, Kind, Node};
impl Board {
    pub fn stack(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        self.layers
            .iter()
            .copied()
            .chain(self.layers.len()..self.nodes.len())
    }
    pub fn raise_or_lower(&mut self, a: usize, b: usize) {
        if !self.alive(a) || !self.alive(b) || a == b {
            return;
        }
        self.layers.extend(self.layers.len()..self.nodes.len());
        if let (Some(i), Some(j)) = (
            self.layers.iter().position(|&v| v == a),
            self.layers.iter().position(|&v| v == b),
        ) {
            self.layers.swap(i, j);
            self.history.record(editing::Change::Reorder(i, j));
        }
    }
}
impl Desk {
    pub fn add_table(&mut self, tx: &mut Tx) {
        let mut node = self.draft(Kind::Text, "表格".into());
        node.cells = [
            "镜号", "画面", "运镜", "01", "", "", "02", "", "", "03", "", "",
        ]
        .into_iter()
        .map(TextEdit::new)
        .collect();
        let i = self.insert(node);
        tx.focus(format!("edit-cell-{i}-4"), false);
    }
}
pub fn table(n: &Node, id: usize, w: f32, h: f32, editing: bool) -> El {
    let mut base = rect(0., 0., w, h, radius::CONTROL, PANEL)
        .clip_rounded(radius::CONTROL)
        .border(space::HAIR, c(EDGE));
    let row = h / 4.;
    if w < 120. {
        return base.center().child(icon("table", 17., LESS));
    }
    base = base.child(rect(0., 0., w, row, 0., LAYER));
    let xs = [0., w * 0.22, w * 0.70, w];
    for (i, edit) in n.cells.iter().enumerate() {
        let k = i % 3;
        let x = xs[k];
        let y = (i / 3) as f32 * row;
        let ww = xs[k + 1] - x;
        let size = (w / 28.).clamp(9., 15.);
        let label = if editing {
            text_input(edit, TextStyle::new(size, font::NORMAL))
                .key(format!("edit-cell-{id}-{i}"))
                .label(format!("第 {} 行第 {} 列", 1 + i / 3, 1 + k))
                .on_edit(move |s: &mut Desk| &mut s.board_mut().nodes[id].cells[i])
                .single_line()
                .color(c(INK))
                .caret(c(BLUE), c(SELECTION))
                .size((ww - 16.).max(8.), row * 0.78)
                .absolute(x + 8., y + (row - size * 1.32) * 0.5)
        } else {
            caption(
                &edit.text,
                size,
                if i < 3 { font::MEDIUM } else { font::NORMAL },
                INK,
            )
            .single_line()
            .max_w(ww - 12.)
            .truncate_fade()
            .absolute(x + 8., y + (row - size * 1.32) * 0.5)
        };
        base = base.child(label);
        if k > 0 {
            base = base.child(border(x, y, 1., row));
        }
        if i >= 3 {
            base = base.child(border(x, y, ww, 1.));
        }
        if editing && edit.focused {
            base = base.child(box_at(x, y, ww, row).border(1., c(FIELD.focus)));
        }
    }
    base
}
pub fn layers(s: &Desk, w: f32, h: f32) -> El {
    let b = s.board();
    let ids = b.stack().rev().filter(|&i| b.alive(i)).collect::<Vec<_>>();
    let viewport = h - 92.;
    let limit = (ids.len() as f32 * 57. - viewport).max(0.);
    let dy = s.stage_ui().layer_scroll.clamp(0., limit);
    let mut body = el().size(w, h).child(txt(
        "靠上的图层显示在前面。点击图层可回到对应节点。",
        font::BODY,
        LESS,
        0.,
        1.,
    ));
    let mut list = box_at(0., 35., w, viewport)
        .clip_rounded(0.)
        .key("layers-list")
        .on_wheel(move |s: &mut Desk, e, tx| {
            s.edit_ui().layer_scroll = (dy - e.dy).clamp(0., limit);
            tx.instant();
            true
        });
    if ids.is_empty() {
        list = list
            .center()
            .child(label("还没有图层，先添加一张图片或文字", font::BODY, MUTED));
    }
    for (i, &id) in ids.iter().enumerate() {
        let n = &b.nodes[id];
        let y = i as f32 * 57. - dy;
        if y + 53. <= 0. || y > viewport {
            continue;
        }
        let mut item = hit(format!("select-layer-{id}"), &n.name, w, 52., move |s| {
            s.dismiss();
            s.focus_node(id);
            s.reveal(id);
        })
        .fill(c(LAYER))
        .hover(c(ROW.hover))
        .radius(radius::ELEMENT)
        .child(txt(trim(&n.serial_name(), 16), font::BODY, INK, 68., 16.));
        item = item.child(if n.filled() {
            s.img(n.art, 8., 8., 49., 36., 6.)
        } else {
            icon(n.kind.glyph(), 17., LESS).absolute(23., 16.)
        });
        for (index, dir) in [-1isize, 1].into_iter().enumerate() {
            let Some(other) = i.checked_add_signed(dir).and_then(|k| ids.get(k)).copied() else {
                continue;
            };
            item = item.child(
                tool(
                    format!("order-{id}-{index}"),
                    if dir < 0 { "up" } else { "drop" },
                    if dir < 0 {
                        "上移图层"
                    } else {
                        "下移图层"
                    },
                    30.,
                    30.,
                    move |s| {
                        s.board_mut().raise_or_lower(id, other);
                    },
                )
                .absolute(w - 77. + index as f32 * 35., 11.),
            );
        }
        list = list.child(item.absolute(0., y));
    }
    body = body.child(list);
    for (k, name) in ["添加文字", "添加图片"].into_iter().enumerate() {
        body = body.child(
            action(
                format!("layer-add-{k}"),
                name,
                109.,
                metrics::ROW,
                move |s, tx| {
                    s.make_node(if k == 0 { Kind::Text } else { Kind::Image }, tx);
                },
            )
            .center()
            .fill(c(PAPER))
            .hover(c(HOVER))
            .radius(radius::ELEMENT)
            .child(label(name, font::BODY, INK))
            .absolute(117. * k as f32, h - 37.),
        );
    }
    body.child(
        btn("finish-layers", "完成", 83., metrics::ROW, true, |s| {
            s.dismiss()
        })
        .absolute(w - 83., h - 37.),
    )
}
