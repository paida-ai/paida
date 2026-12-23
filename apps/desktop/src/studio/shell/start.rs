use super::*;
use crate::canvas::Kind;

pub(crate) fn empty(s: &Studio, w: f32, h: f32) -> El {
    if s.shell.work.stage==Stage::Assets {
        return production::start(s,w,h);
    }
    let stamp = |index, x, y, ww, hh, r| s.poster_art(index, ww, hh, r).absolute(x, y);
    let left = s.shell.left(w);
    let avail_w = w - left;
    let (field, cursor) = s
        .shell
        .art
        .get_or_init(|| (welcome::dot_field(), welcome::pointer()));
    let gap = 12. + 12. * ((avail_w - 735.) / 145.).clamp(0., 1.);
    let cw = 220f32.min((avail_w - 116. - 2. * gap) / 3.);
    let ch = if cw < 174. { 119. } else { 128. };
    let grid_w = 3. * cw + 2. * gap;
    let cx = (avail_w * 0.5).clamp(
        grid_w * 0.5 + 58.,
        (avail_w - grid_w * 0.5 - 24.).max(grid_w * 0.5 + 58.),
    );
    let start_x = cx - 1.5 * cw - gap;
    let y = (h + metrics::TITLE_BAR - ch) * 0.5;

    let mut layer = el()
        .key("empty-canvas")
        .size(avail_w, h)
        .absolute(left, 0.)
        .child(
            box_at(cx - 342., y + ch * 0.5 - 306., 684., 612.)
                .pixels(field)
                .key("field-glow"),
        )
        .child(txt("双击画布", font::SECTION, LESS, cx - 106., y - 81.))
        .child(
            welcome::mouse(
                cursor,
                if s.shell.reduce { 0. } else { s.shell.elapsed },
                27.,
            )
            .absolute(cx - 25., y - 91.),
        )
        .child(txt("创建节点", font::SECTION, LESS, cx + 43., y - 81.));

    let cards = [
        ("连接本地文件夹", "直连文件夹，素材随取即用"),
        ("从模板开始", "挑选模板，自由编辑"),
        ("创建角色", "用图片节点设计角色"),
    ];
    for (i, (title, foot)) in cards.into_iter().enumerate() {
        let t = s.shell.cards[i].at();
        let heading = if i == 0 && cw < 146. {
            "本地文件夹"
        } else {
            title
        };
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
                0 => s.link_folder(hub::Source::Canvas, tx),
                1 => s.open_templates(),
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
                s.shell.hot = Some(i);
            } else if s.shell.hot == Some(i) {
                s.shell.hot = None;
            }
            tx.instant();
        });
        let card = welcome::card(control, i, heading, foot, art, t, [cw, ch]);
        layer = layer.child(card.absolute(start_x + (cw + gap) * i as f32, y));
    }
    layer
}
