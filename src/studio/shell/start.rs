use super::*;
use crate::canvas::Kind;

/// These pictures are illustrations, never project assets.
fn stamp(index: usize, x: f32, y: f32, w: f32, h: f32, r: f32) -> El {
    welcome::landscape(matches!(index, 15 | 10), w, h, r).absolute(x, y)
}

pub(crate) fn empty(s: &Studio, w: f32, h: f32) -> El {
    let left = s.shell.left(w);
    let avail_w = w - left;
    let (field, cursor) = s
        .shell
        .art
        .get_or_init(|| (welcome::dot_field(), welcome::pointer()));
    let two_by_two = left > 0. || avail_w < 1040.;
    let cols = if two_by_two { 2 } else { 4 };
    let rows = if two_by_two { 2 } else { 1 };
    let gap = 16f32;
    let max_span = (avail_w - 136.).max(320.);
    let cw = 200f32.min((max_span - gap * (cols - 1) as f32) / cols as f32);
    let ch = 128.;
    let grid_w = cw * cols as f32 + gap * (cols - 1) as f32;
    let grid_h = ch * rows as f32 + gap * (rows - 1) as f32;
    let cx = (avail_w * 0.5 + 14.).clamp(grid_w * 0.5 + 68., (avail_w - grid_w * 0.5 - 24.).max(grid_w * 0.5 + 68.));
    let start_x = cx - grid_w * 0.5;
    let start_y = (h + metrics::TITLE_BAR - grid_h) * 0.5 + if two_by_two { 14. } else { 0. };

    let mut layer = el()
        .key("empty-canvas")
        .size(avail_w, h)
        .absolute(left, 0.)
        .child(
            box_at(cx - 342., start_y + grid_h * 0.5 - 306., 684., 612.)
                .pixels(field)
                .key("field-glow"),
        )
        .child(txt("双击画布", font::SECTION, LESS, cx - 106., start_y - 78.))
        .child(
            welcome::mouse(
                cursor,
                if s.shell.reduce { 0. } else { s.shell.elapsed },
                27.,
            )
            .absolute(cx - 25., start_y - 88.),
        )
        .child(txt("创建节点", font::SECTION, LESS, cx + 43., start_y - 78.));

    let cards = [
        ("导入本机素材", "选择本机图片或视频"),
        ("从模板开始", "一键搭建结构化节点流程"),
        ("创建视频", "从视频节点开始试拍"),
        ("创建角色", "用图片节点设计角色"),
    ];
    for (i, (title, foot)) in cards.into_iter().enumerate() {
        let t = s.shell.cards[i % 3].at();
        let art = match i {
            0 => welcome::folder(t, stamp),
            1 => el()
                .size(48., 44.)
                .center()
                .radius(radius::CONTROL)
                .fill(c(ACCENT_SOFT))
                .border(1., c(BLUE).alpha(0.35))
                .child(icon("template", 24., BLUE)),
            2 => welcome::links(t, stamp),
            _ => paida_ui::glyph::portrait(t),
        };
        let control = controls::action(
            format!("start-{i}"),
            title,
            cw,
            ch,
            move |s: &mut Studio, tx| match i {
                0 => s.pick(None, tx),
                1 => s.open_templates(),
                2 => s.add_node(Kind::Video),
                _ => {
                    let [w, h] = s.editor.viewport.get();
                    let anchor = s.board.view.world([(w + s.shell.left(w)) * 0.5, h / 2.]);
                    let (p, title) = s.session.centered_placement(Kind::Image, anchor, "角色");
                    s.create_node(Kind::Image, p, title);
                }
            },
        )
        .on_hover_change(move |s: &mut Studio, on, tx| {
            let slot = i % 3;
            if on {
                s.shell.hot = Some(slot);
            } else if s.shell.hot == Some(slot) {
                s.shell.hot = None;
            }
            tx.instant();
        });
        let col_i = i % cols;
        let row_i = i / cols;
        let x = start_x + col_i as f32 * (cw + gap);
        let y = start_y + row_i as f32 * (ch + gap);
        let card = welcome::card(control, i, title, foot, art, t, [cw, ch]);
        layer = layer.child(card.absolute(x, y));
    }
    layer
}
