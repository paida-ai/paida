use super::*;
use crate::canvas::Kind;

/// These pictures are illustrations, never project assets.
fn stamp(index: usize, x: f32, y: f32, w: f32, h: f32, r: f32) -> El {
    welcome::landscape(matches!(index, 15 | 10), w, h, r).absolute(x, y)
}

pub(crate) fn empty(s: &Studio, w: f32, h: f32) -> El {
    let left = s.shell.left(w);
    let w = w - left;
    let (field, cursor) = s
        .shell
        .art
        .get_or_init(|| (welcome::dot_field(), welcome::pointer()));
    let gap = (12. + 12. * ((w - 735.) / 145.).clamp(0., 1.)).min(space::XL);
    let cw = 220f32.min((w - 128. - 2. * gap) / 3.);
    let ch = 128.;
    let center = (w * 0.5 + 14.).min(w - 1.5 * cw - gap - 28.);
    let y = (h + metrics::TITLE_BAR - ch) * 0.5;
    let mut layer = el()
        .key("empty-canvas")
        .size(w, h)
        .absolute(left, 0.)
        .child(
            box_at(center - 342., y + ch * 0.5 - 306., 684., 612.)
                .pixels(field)
                .key("field-glow"),
        )
        .child(txt("双击画布", font::SECTION, LESS, center - 106., y - 81.))
        .child(
            welcome::mouse(
                cursor,
                if s.shell.reduce { 0. } else { s.shell.elapsed },
                27.,
            )
            .absolute(center - 25., y - 91.),
        )
        .child(txt("创建节点", font::SECTION, LESS, center + 43., y - 81.));
    for (i, (title, foot)) in [
        ("导入本机素材", "选择本机图片或视频"),
        ("创建视频", "从视频节点开始试拍"),
        ("创建角色", "用图片节点设计角色"),
    ]
    .into_iter()
    .enumerate()
    {
        let t = s.shell.cards[i].at();
        let art = match i {
            0 => welcome::folder(t, stamp),
            1 => welcome::links(t, stamp),
            _ => paida_ui::glyph::portrait(t),
        };
        let control = controls::action(
            format!("start-{i}"),
            title,
            cw,
            ch,
            move |s: &mut Studio, tx| match i {
                0 => s.pick(None, tx),
                1 => s.add_node(Kind::Video),
                _ => {
                    let [w, h] = s.editor.viewport.get();
                    let anchor = s.board.view.world([(w + s.shell.left(w)) * 0.5, h / 2.]);
                    let (p, title) = s.session.centered_placement(Kind::Image, anchor, "角色");
                    s.create_node(Kind::Image, p, title);
                }
            },
        )
        .on_hover_change(move |s: &mut Studio, on, tx| {
            if on {
                s.shell.hot = Some(i)
            } else if s.shell.hot == Some(i) {
                s.shell.hot = None
            }
            tx.instant();
        });
        let card = welcome::card(control, i, title, foot, art, t, [cw, ch]);
        layer = layer.child(card.absolute(center - 1.5 * cw - gap + i as f32 * (cw + gap), y));
    }
    layer
}
