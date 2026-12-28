use super::*;
use paida_ui::{
    controls as kit,
    tokens::{font, metrics, radius, space},
};
pub(super) fn references(s: &Studio, r: &Review, w: f32, compact: bool) -> El {
    let anchored =
        r.kind == Kind::Video && r.video_mode == paida_core::render::VideoMode::FirstLastFrame;
    let title = match r.operation {
        Some(Capability::Panorama) => "发送投影图与补全区域蒙版，原图保留".to_owned(),
        Some(_) => "发送完整原图与修改区域蒙版，原图保留".to_owned(),
        None if anchored => {
            let text = if r.text_choices.is_empty() {
                String::new()
            } else {
                format!("{} 条文字 · ", r.text_ids.len())
            };
            let frames = match r.uploads.len() {
                0 if r.binding.tail.is_some() => "已保留尾帧，请补选首帧",
                0 => "请先选择首帧",
                1 => "仅发送首帧 · 点击图片可调整",
                _ => "按首帧、尾帧顺序发送 · 点击可调整",
            };
            format!("{text}{frames}")
        }
        None if !r.text_choices.is_empty() => format!(
            "已选 {} 条文字 · {} 张图片    点击切换，按编号发送，连线保持不变",
            r.text_ids.len(),
            r.uploads.len()
        ),
        None if r.available.is_empty() => "仅发送提示词与生成参数".into(),
        None => format!(
            "发送 {} 张参考图  ·  点击切换，按选择顺序发送",
            r.uploads.len()
        ),
    };
    let av = r.media_allowed(&s.session.services);
    let extras = if av {
        r.binding.choices.as_slice()
    } else {
        &[]
    };
    let total = r.text_choices.len() + r.available.len() + extras.len();
    let title = if av {
        format!(
            "文字 {} · 图片 {} · 视频 {} · 音频 {}    参考视频仅发送画面",
            r.text_ids.len(),
            r.uploads.len(),
            r.binding.videos.len(),
            r.binding.audios.len()
        )
    } else {
        title
    };
    let title = if total > 6 {
        format!(
            "{title}　·　第 {} / {} 页",
            r.first / 6 + 1,
            total.div_ceil(6)
        )
    } else {
        title
    };
    let tile_y = if compact { 22. } else { 26. };
    let tile_h = if compact { 52. } else { 57. };
    let mut panel = el()
        .size(w, tile_y + tile_h + 6.)
        .child(label(title, 12.5, DIM).absolute(0., 0.));
    if r.has_missing_materials() {
        panel = panel.child(
            kit::action(
                "review-remove-missing",
                "移除已断开的引用",
                116.,
                tile_y,
                |s: &mut Studio, tx| {
                    let services = &s.session.services;
                    if let Some(r) = &mut s.gen_ui.review {
                        r.remove_missing_materials(services);
                    }
                    s.refresh_review_plan();
                    tx.instant();
                },
            )
            .radius(radius::SMALL)
            .fill(c(tone::SLOT))
            .hover_fill(c(tone::ROW.hover))
            .press_fill(c(tone::ROW.pressed))
            .center()
            .child(label("移除断开引用", font::DETAIL, tone::WARNING))
            .absolute(w - 116., -3.),
        );
    }
    if total == 0 {
        return panel.child(
            el().absolute(0., tile_y)
                .size(w, tile_h)
                .radius(10.)
                .fill(c(tone::SURF))
                .center()
                .child(label("要使用参考图，请返回画布连接图片节点。", 12.5, DIM)),
        );
    }
    // Frame roles may be the reverse of file arrival or link order. Lead
    // with selected roles even when there are enough sources for many pages.
    // Keep every ref-{id} key and the user-selected upload order unchanged.
    let order = |id| {
        r.uploads
            .iter()
            .position(|&v| v == id)
            .or_else(|| (r.binding.tail == Some(id)).then_some(1))
    };
    let frames = r
        .uploads
        .iter()
        .copied()
        .chain(r.binding.tail)
        .filter(|id| anchored && r.available.contains(id))
        .map(|id| (false, id));
    let sources = frames
        .chain(r.text_choices.iter().map(|&id| (true, id)))
        .chain(
            r.available
                .iter()
                .copied()
                .filter(|&id| !anchored || order(id).is_none())
                .map(|id| (false, id)),
        )
        .chain(extras.iter().map(|v| (false, v.0)));
    for (i, (is_text, id)) in sources.skip(r.first).take(6).enumerate() {
        if is_text {
            panel = panel.child(
                submit_sources::text_tile(s, r, id, 71., tile_h).absolute(i as f32 * 81., tile_y),
            );
            continue;
        }
        let Some(n) = s.session.board.get(id) else {
            continue;
        };
        if matches!(n.kind, Kind::Audio | Kind::Video) {
            panel = panel.child(media_tile(n, r, tile_h).absolute(i as f32 * 81., tile_y));
            continue;
        }
        let Some(path) = n.image.as_ref() else {
            continue;
        };
        let idx = order(id);
        let name = match (anchored, idx) {
            (true, Some(0)) => format!("首帧 · {}", n.title),
            (true, Some(1)) => format!("尾帧 · {}", n.title),
            _ => n.title.clone(),
        };
        let mut tile = el()
            .key(format!("ref-{id}"))
            .label(name)
            .button_role()
            .a11y_selected(idx.is_some())
            .disabled(r.operation.is_some())
            .size(71., tile_h)
            .radius(10.)
            .fill(c(tone::PAPER))
            .absolute(i as f32 * 81., tile_y)
            .child(
                el().absolute(2., 2.)
                    .size(67., tile_h - 4.)
                    .clip_rounded(8.)
                    .pixels_fit(&s.still_card(id, path, 360.), SurfaceFit::Fill),
            );
        if let Some(order) = idx {
            let badge = if anchored {
                match order {
                    0 => "首".to_owned(),
                    1 => "尾".to_owned(),
                    _ => (order + 1).to_string(),
                }
            } else {
                (order + 1).to_string()
            };
            tile = tile.border(2., c(tone::BLUE)).child(
                el().size(19., 19.)
                    .radius(9.5)
                    .center()
                    .absolute(47., 5.)
                    .fill(c(tone::BLUE))
                    .child(label(badge, 12., tone::ON_PRIMARY)),
            );
        } else {
            tile = tile.child(
                el().size(71., tile_h)
                    .radius(10.)
                    .fill(c(tone::SHADE).alpha(0.45)),
            );
        }
        if r.operation.is_none() {
            tile = tile
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    let services = s.session.services.clone();
                    active(s).toggle(id, &services);
                    s.refresh_review_plan();
                    tx.instant();
                });
        }
        panel = panel.child(tile);
    }
    if total > 6 {
        if r.first > 0 {
            panel = panel.child(
                icon("ref-back", "left", "上一组", false, |s, _| {
                    active(s).first -= 6
                })
                .absolute(w - 77., tile_y + 10.),
            );
        }
        if r.first + 6 < total {
            panel = panel.child(
                icon("ref-more", "right", "下一组", false, |s, _| {
                    active(s).first += 6
                })
                .absolute(w - 38., tile_y + 10.),
            );
        }
    }
    panel
}

fn media_tile(n: &crate::canvas::Node, r: &Review, h: f32) -> El {
    let kind = n.kind;
    let id = n.id;
    let (items, label_name, icon) = if kind == Kind::Video {
        (&r.binding.videos, "视频", "video")
    } else {
        (&r.binding.audios, "音频", "volume")
    };
    let order = items.iter().position(|v| *v == id);
    let active_item = order.is_some();
    let badge = order.map_or_else(
        || label_name.to_string(),
        |i| format!("{label_name}{}", i + 1),
    );
    let title = format!(
        "{} · {} · {}",
        badge,
        n.title,
        if active_item {
            "取消本次引用"
        } else {
            "添加本次引用"
        }
    );
    let key = format!("review-material-{id}");
    let tile = kit::action(&key, &title, 71., h, move |s: &mut Studio, tx| {
        let services = &s.session.services;
        if let Some(r) = &mut s.gen_ui.review {
            r.toggle_media(id, kind, services);
        }
        s.refresh_review_plan();
        tx.instant();
    })
    .role("checkbox")
    .checked(active_item)
    .radius(radius::CONTROL)
    .fill(c(if active_item {
        tone::ACCENT_SOFT
    } else {
        tone::SURF
    }))
    .hover_fill(c(tone::ROW.hover))
    .press_fill(c(tone::ROW.pressed))
    .center()
    .child(
        rune::col()
            .gap(space::XXS)
            .items_center()
            .child(paida_ui::glyph::scaled(
                icon,
                metrics::LABEL_ICON,
                if active_item { tone::BLUE } else { DIM },
            ))
            .child(label(
                badge,
                font::DETAIL,
                if active_item { tone::BLUE } else { DIM },
            )),
    );
    paida_ui::hint::<Studio>(tile, &key, &title)
}

pub(super) fn shot_options(s: &Studio, r: &Review, model: El, w: f32) -> (El, f32) {
    let services = &s.session.services;
    let value = r
        .spec(services)
        .map(|f| shot_ui::compact(&r.shot_values(), &f))
        .unwrap_or_else(|| "检查参考素材".to_string());
    let actions = row()
        .size(w, metrics::HIT)
        .gap(space::SM)
        .items_center()
        .child(if r.kind == Kind::Video {
            video_mode_row(s, r, w - 220.)
        } else {
            el().grow(1.)
        })
        .child(
            kit::action(
                "review-parameters-open",
                "镜头参数",
                210.,
                metrics::HIT,
                |s: &mut Studio, tx| {
                    active(s).binding.editor = true;
                    tx.instant();
                },
            )
            .radius(radius::ELEMENT)
            .fill(c(tone::SLOT))
            .hover_fill(c(tone::ROW.hover))
            .press_fill(c(tone::ROW.pressed))
            .center()
            .child(label(format!("{value}  ·  参数 ›"), font::CAPTION, tone::BLUE).truncate()),
        );
    (
        rune::col()
            .size(w, 68.)
            .gap(space::XXS)
            .child(model)
            .child(actions),
        68.,
    )
}

pub(super) fn shot_editor(s: &Studio, r: &Review, w: f32, h: f32) -> El {
    let width = 390_f32.min(w - space::XL * 2.);
    let height = 514_f32.min(h - space::XL * 2.);
    let inner = width - space::LG * 2.;
    let body = if let Ok((p, m)) = r.resolve_active(&s.session.services) {
        let ctx = shot_ui::ContinuityContext::for_review(
            s,
            r.id,
            r.continuity_pack_id,
            r.kind == Kind::Video,
            r.has_anchors(),
            !r.binding.videos.is_empty(),
            r.binding.audios.len(),
            r.negative_prompt.clone(),
            r.lip_sync_start_edit.clone(),
            r.lip_sync_end_edit.clone(),
        );
        shot_ui::panel_with_continuity(
            p,
            &m.id,
            r.capability(&s.session.services),
            r.counts(),
            r.shot_values(),
            inner,
            height - 120.,
            false,
            Some(ctx),
            |s, v| {
                active(s).set_shot_values(v);
                s.refresh_review_plan();
            },
        )
    } else {
        label("当前模型不可用，请返回重新选择", font::BODY, tone::WARNING)
    };
    el().size(w, h).fill(c(tone::BG)).center().child(
        el().size(width, height)
            .role("dialog")
            .key("review-parameters-panel")
            .radius(radius::PANEL)
            .fill(c(tone::PANEL))
            .child(label("本次生成参数", font::TITLE, PAPER).absolute(space::LG, space::LG))
            .child(body.absolute(space::LG, 52.))
            .child(
                kit::button(
                    "review-parameters-back",
                    "返回生成参数",
                    108.,
                    metrics::ROW,
                    false,
                    true,
                    |s: &mut Studio, tx| {
                        active(s).binding.editor = false;
                        s.refresh_review_plan();
                        tx.instant();
                    },
                )
                .absolute(width - 108. - space::LG, height - 55.),
            ),
    )
}
