//! Selection and audition are separate. Both workspaces use the exact
//! video surface, poster hand-off and compare command used by the canvas.
use super::*;
use crate::{canvas::Node, video::Target};
use rune::SurfaceFit;

pub(super) fn draw(s: &Studio, w: f32, h: f32, cut: bool) -> El {
    let clips: Vec<_> = s
        .board
        .nodes
        .values()
        .filter(|n| n.kind == Kind::Video)
        .collect();
    let current = s.shell.work.shot_id;
    let selected = s.session.selected.first().copied();
    let index = clips
        .iter()
        .position(|n| Some(n.id) == selected)
        .or_else(|| clips.iter().position(|n| Some(n.id) == current))
        .unwrap_or(0);
    let header = if cut { "剪辑工作台" } else { "分镜" };
    let mut root = el()
        .key(if cut { "cut-desk" } else { "shots-desk" })
        .size(w, h)
        .child(title(header, font::SECTION, space::XL, 14.))
        .child(txt(
            format!("{} 个镜头", clips.len()),
            font::BODY,
            MUTED,
            if cut { 124. } else { 80. },
            17.,
        ));
    let switch = if cut { "分镜列表" } else { "进入剪辑" };
    let node = clips.get(index).copied();
    root = root
        .child(
            controls::button(
                "shot-mode",
                switch,
                92.,
                metrics::HIT,
                false,
                true,
                move |s: &mut Studio, _| {
                    s.enter_stage(if cut { Stage::Shots } else { Stage::Edit })
                },
            )
            .absolute(w - 332., 9.),
        )
        .child(
            controls::button(
                "shot-compare",
                "对比版本",
                98.,
                metrics::HIT,
                false,
                node.is_some_and(|n| n.roll.len() > 1),
                {
                    let id = node.map(|n| n.id);
                    move |s: &mut Studio, _| {
                        if let Some(id) = id {
                            s.focus_document(id);
                            s.compare = Some((id, 0));
                            s.compare_grid = false;
                        }
                    }
                },
            )
            .absolute(w - 232., 9.),
        )
        .child(
            controls::button(
                "shot-import",
                "导入素材",
                98.,
                metrics::HIT,
                true,
                true,
                |s: &mut Studio, tx| s.pick(None, tx),
            )
            .absolute(w - 126., 9.),
        );
    let right = space::XL;
    let inner = w - 2. * right;
    let bottom = if cut && h > 550. { 190. } else { 137. };
    let mh = (h - bottom - 64.).max(110.);
    let mut plate =
        rect(right, 56., inner, mh, radius::MENU, MEDIA_TILE).clip_rounded(radius::MENU);
    if let Some(n) = node
        && let Some(clip) = s.visible_clip(n)
    {
        let target = Target {
            node: n.id,
            take: clip.id,
        };
        let ratio = clip.width.max(1) as f32 / clip.height.max(1) as f32;
        let display_w = inner.min(mh * ratio);
        let display_h = display_w / ratio;
        let film = crate::studio::movie(s, target, display_w, display_h, false);
        plate = plate.child(film.absolute((inner - display_w) / 2., (mh - display_h) / 2.));
    } else {
        let id = node.map(|n| n.id);
        let note = if id.is_some() {
            "这个镜头尚未选片"
        } else {
            "从第一个镜头开始"
        };
        plate = plate.fill(c(PANEL_QUIET)).center().child(
            rune::col()
                .gap(space::SM)
                .items_center()
                .child(icon("filmstrip", 32., MUTED))
                .child(caption(note, font::SECTION, font::MEDIUM, INK))
                .child(controls::button(
                    "shot-create",
                    if id.is_some() {
                        "回到画布试拍"
                    } else {
                        "新建视频节点"
                    },
                    148.,
                    metrics::ROW,
                    true,
                    true,
                    move |s: &mut Studio, _| {
                        s.enter_stage(s.shell.work.canvas());
                        if let Some(id) = id {
                            let [w, h] = s.editor.viewport.get();
                            s.locate_node(id, w, h);
                        } else {
                            s.add_node(Kind::Video);
                        }
                    },
                )),
        );
    }
    let timeline = strip(s, &clips, inner, bottom, index, cut);
    root.child(plate)
        .child(timeline.absolute(right, h - bottom))
}
fn strip(s: &Studio, clips: &[&Node], w: f32, h: f32, index: usize, cut: bool) -> El {
    let cols = ((w - 42.) / 115.).floor().clamp(2., 10.) as usize;
    let first = s.shell.work.offset.min(clips.len().saturating_sub(cols));
    let cw = (w - 2. * space::MD - (cols - 1) as f32 * space::XS) / cols as f32;
    let ch = (cw / metrics::COVER_ASPECT).min(h - 78.);
    let mut bar = rect(
        0.,
        0.,
        w,
        h - space::SM,
        radius::MENU,
        if cut { PANEL_QUIET } else { BG },
    );
    let duration: f64 = clips
        .iter()
        .filter_map(|n| n.roll.main())
        .map(|clip| clip.duration)
        .sum();
    let label = if cut {
        format!("已选镜头  ·  {duration:.1} 秒")
    } else if clips.is_empty() {
        "分镜列表".to_owned()
    } else {
        format!(
            "片段 {:02}  ·  {} 个版本",
            index + 1,
            clips[index].roll.len()
        )
    };
    bar = bar.child(title(label, font::BODY, space::MD, 11.));
    for (i, (ic, key, name, enabled)) in [
        ("left", "shots-previous", "上一组镜头", first > 0),
        (
            "right",
            "shots-next",
            "下一组镜头",
            first + cols < clips.len(),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        bar = bar.child(
            controls::tool(
                key,
                ic,
                name,
                30.,
                30.,
                if enabled {
                    Style::Plain
                } else {
                    Style::Disabled
                },
                move |s: &mut Studio, _| {
                    s.shell.work.offset = if i == 0 {
                        first.saturating_sub(cols)
                    } else {
                        first + cols
                    }
                },
            )
            .absolute(w - 200. + i as f32 * 32., 5.),
        );
    }
    bar = bar.child(
        controls::button(
            "add-shot",
            "＋ 视频节点",
            108.,
            30.,
            false,
            true,
            |s: &mut Studio, _| {
                s.enter_stage(s.shell.work.canvas());
                s.add_node(Kind::Video);
            },
        )
        .absolute(w - 122., 4.),
    );
    for (i, &node) in clips.iter().enumerate().skip(first).take(cols) {
        let id = node.id;
        let active = i == index;
        let mut thumb =
            rect(0., 0., cw, ch, radius::ELEMENT, MEDIA_TILE).clip_rounded(radius::ELEMENT);
        if let Some(clip) = node.roll.main()
            && let Some(px) = s.video_poster(clip)
        {
            thumb = thumb.pixels_fit(&px, SurfaceFit::Fill).child(
                center(
                    format!("{:.1}s", clip.duration),
                    font::DETAIL,
                    ON_MEDIA,
                    39.,
                    18.,
                )
                .radius(radius::CHIP)
                .fill(c(MEDIA).alpha(0.72))
                .absolute(cw - 43., ch - 22.),
            );
        } else {
            thumb = thumb.center().child(icon("video", 18., ON_MEDIA_SECONDARY));
        }
        let tag = format!(
            "{:02}  {}",
            i + 1,
            trim(&node.title, ((cw - 28.) / font::CAPTION) as usize)
        );
        let card = controls::action(
            format!("fragment-{id}"),
            tag.clone(),
            cw,
            ch + 22.,
            move |s: &mut Studio, _| s.focus_document(id),
        )
        .a11y_selected(active)
        .radius(radius::ELEMENT)
        .hover(c(ROW.hover))
        .press(c(ROW.pressed))
        .child(thumb)
        .child(txt(
            tag,
            font::CAPTION,
            if active { INK } else { LESS },
            2.,
            ch + 4.,
        ));
        let card = if active {
            card.child(
                box_at(0., 0., cw, ch)
                    .radius(radius::ELEMENT)
                    .border(1.5, c(INK)),
            )
        } else {
            card
        };
        bar = bar.child(card.absolute(space::MD + (i - first) as f32 * (cw + space::XS), 44.));
    }
    bar
}
