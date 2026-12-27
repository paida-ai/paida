use super::*;
use paida_ui::tokens::drama;
use rune::{PixelsWrap, PointerButton};
use std::collections::BTreeSet;

mod cards;
mod character;
mod grid;
mod manuscript;
mod script;
#[cfg(test)]
mod tests;

/// Titles normally shrink more slowly than the card. In a dense column the
/// next title can then reach the film above it. Query just the title strip in
/// the spatial index. Use saved positions so a passing drag cannot resize rows.
fn title_metrics(s: &Studio, id: Id, active: bool) -> Option<(f32, f32, f32)> {
    let zoom = s.board.view.zoom;
    let drama = s.drama_canvas();
    let scale = if drama && active && zoom < 0.65 && s.board.nodes[&id].size[0] * zoom > 94. {
        0.65
    } else if drama {
        zoom.clamp(0.48, 1.18)
    } else {
        zoom.sqrt().clamp(0.48, 1.18)
    };
    let gap = if drama {
        tone::space::XS
    } else {
        tone::space::XXS
    } * scale;
    let line = (tone::space::LG * scale).max(tone::font::DETAIL);
    if zoom < 1. {
        let node = &s.board.nodes[&id];
        let [x, y] = node.pos;
        let margin = tone::space::HAIR / 2.;
        let top = y - (line + gap + margin) / zoom;
        let mut room = line + gap;
        for other in s.board.in_rect([x, top], [x + node.size[0], y]) {
            let above = &s.board.nodes[&other];
            let separation = y - (above.pos[1] + above.size[1]);
            if separation >= 0. {
                room = room.min(separation * zoom - margin);
            }
        }
        if room < line + gap {
            let compact = room / (tone::space::LG + tone::space::XXS);
            // No invisible hit target on a neighboring image. The card body
            // remains selectable and a selected card always has its tag tool.
            if compact < 0.30 && !active {
                return None;
            }
            let scale = compact.clamp(0.30, scale);
            return Some((scale, tone::space::LG * scale, tone::space::XXS * scale));
        }
    }
    Some((scale, line, gap))
}

pub(in crate::studio) fn draw(s: &Studio, w: f32, h: f32) -> El {
    s.editor.viewport.set([w, h]);
    let eye = s.session.board.view;
    let drama = s.drama_canvas();
    let empty = s.board.nodes.is_empty();
    let gap = if empty && !drama {
        18.
    } else {
        (18. * eye.zoom).clamp(10., 40.)
    };
    let grid = if empty {
        0.78
    } else {
        0.43 * ((eye.zoom - 0.28) / 0.22).clamp(0., 1.)
    };
    let dx = eye.offset[0].rem_euclid(gap);
    let dy = eye.offset[1].rem_euclid(gap);
    let pan_cursor = if s.editor.right_pan.is_some() || s.editor.panning {
        Cursor::Grabbing
    } else if s.lab.space || !s.editor.select_tool {
        Cursor::Grab
    } else {
        Cursor::Default
    };
    let mut page = el()
        // A retiring board stays visible, but has no interactive identity
        // until a successful hand-off or recovery of the previous session.
        .key(if s.project_transition_pending() {
            "retiring-surface"
        } else {
            "surface"
        })
        .absolute(0., 0.)
        .size(w, h)
        .fill(c(if drama { drama::CANVAS } else { tone::CANVAS }))
        .cursor(pan_cursor)
        .clip_rounded(0.)
        .on_layout_tx(|s: &mut Studio, [_, _, width, height], tx| {
            s.initial_layout(width, height, tx)
        });
    page = drop::attach_canvas_drop(page);
    // Only surface content should own viewport gestures. An editor is a
    // sibling of this layer, so reaching either end of a long prompt never
    // forwards its wheel gesture to the board behind it.
    let mut canvas_layer = el()
        .key("canvas-layer")
        .on_wheel(Studio::wheel)
        .on_magnify(Studio::magnify)
        .absolute(0., 0.)
        .size(w, h)
        .cursor(pan_cursor)
        .pointer_buttons([PointerButton::Secondary])
        .on_secondary_press_local(move |s: &mut Studio, p, tx| {
            s.backdrop_context([p.x, p.y], tx);
        })
        .on_drag(Studio::secondary_pan_drag);
    let backdrop = el().key("background").absolute(0., 0.).size(w, h);
    let backdrop = if drama {
        grid::draw(backdrop, [dx, dy, gap, gap])
    } else {
        backdrop
            .pixels_wrap(
                &s.editor.grid[usize::from(paida_ui::appearance::dark())],
                [dx, dy, gap, gap],
                PixelsWrap::Repeat,
            )
            .layer_opacity(grid)
    };
    canvas_layer = canvas_layer.child(
        backdrop
            .cursor(pan_cursor)
            .pointer_buttons([PointerButton::Middle])
            .on_drag(Studio::backdrop),
    );
    if s.shell.enabled && s.session.board.nodes.is_empty() && !s.shell.hide_intro() {
        canvas_layer = canvas_layer.child(super::super::shell::empty(s, w, h));
    }
    let mut ids: BTreeSet<_> = s
        .session
        .board
        .in_rect(eye.world([-32., -66.]), eye.world([w + 32., h + 62.]))
        .into_iter()
        .collect();
    if s.moving_nodes() {
        ids.extend(s.session.selected.iter().copied());
    }
    canvas_layer = groups::draw_frames(s, w, h, canvas_layer);
    let (quiet, active) = wires::wire_layers(s, w, h);
    canvas_layer = canvas_layer.child(quiet);
    let mut order = ids.into_iter().collect::<Vec<_>>();
    let selection: BTreeSet<_> = s.session.selected.iter().copied().collect();
    order.sort_by_key(|i| selection.contains(i));
    // At extreme fit-to-board scales, avoid decoding media or binding a full
    // interaction tree for cards smaller than a single legible symbol. The
    // threshold depends on each card's on-screen size, not a zoom preset.
    let mut tiny = rune::Shape::new();
    let mut full = Vec::with_capacity(order.len());
    for id in order {
        let n = &s.board.nodes[&id];
        let [nw, nh] = resize::size(s, id).map(|side| side * eye.zoom);
        if nw >= 12. && nh >= 7. {
            full.push(id);
            continue;
        }
        let [x, y] = s.location(id);
        let ink = if selection.contains(&id) {
            tone::CANVAS_RING
        } else if n.kind == Kind::Text {
            super::super::panel::paper(n.paper)
        } else {
            tone::SUBTLE
        };
        tiny = tiny.rect([x, y, nw.max(1.), nh.max(1.)], c(ink));
    }
    if !tiny.is_empty() {
        canvas_layer = canvas_layer.child(
            rune::canvas(tiny)
                .key("distant-cards")
                .size(w, h)
                .absolute(0., 0.),
        );
    }
    let order = full;
    for &id in &order {
        let n = &s.session.board.nodes[&id];
        let [x, y] = s.location(id);
        let selected = selection.contains(&id);
        let [nw, nh] = resize::size(s, id).map(|side| side * eye.zoom);
        let main = s.visible_clip(n);
        let radius = if n.kind == Kind::Timeline {
            tone::radius::WINDOW * eye.zoom
        } else if drama {
            (tone::radius::CONTROL * eye.zoom).min(nw.min(nh) / 2.)
        } else {
            tone::radius::node(nw, nh)
        };
        let hovered = s.editor.hovered_node == Some(id);
        if selected || hovered {
            let pad = if drama {
                (eye.zoom * tone::space::XXS).clamp(1.5, 4.)
            } else {
                (eye.zoom * 3.).clamp(1.5, 3.)
            };
            let stroke = if drama {
                eye.zoom.clamp(0.65, 1.25)
            } else {
                (eye.zoom * 1.5).clamp(0.65, 1.5)
            };
            let ink = if selected && n.kind == Kind::Text && resize::enabled(s, id) {
                drama::INK
            } else if drama {
                if selected {
                    drama::CARD_EDGE
                } else {
                    drama::TRACK_FILL
                }
            } else if selected {
                tone::CANVAS_RING
            } else {
                tone::DISABLED
            };
            canvas_layer = canvas_layer.child(
                el().key(format!("node-ring-{id}"))
                    .size(nw + pad * 2., nh + pad * 2.)
                    .absolute(x - pad, y - pad)
                    .border(stroke, c(ink))
                    .radius(radius + pad),
            );
        }
        let is_waiting = s.session.jobs.waiting(id);
        let rec_count = s.session.jobs.recoverable_for(id).len();
        let failed_gen = (!is_waiting)
            .then(|| s.session.jobs.latest_failed_generation(id))
            .flatten();
        let body = if n.kind == Kind::Timeline {
            let mut preview;
            let timeline = if s.editor.resize.is_some_and(|r| r.id == id) {
                preview = n.clone();
                preview.size = resize::size(s, id);
                &preview
            } else {
                n
            };
            el().size(nw, nh)
                .key(format!("node-body-{id}"))
                .on_drag(move |s: &mut Studio, d, tx| s.drag_node(id, d, tx))
                .on_secondary_press_local(move |s: &mut Studio, p, tx| {
                    if s.shell.enabled {
                        s.open_node_popup(id, [x + p.x, y + p.y]);
                        tx.instant();
                    }
                })
                .child(crate::studio::timeline::view(s, timeline, eye.zoom))
        } else if drama
            && s.shell.enabled
            && (cards::blank(n, main.is_some()) || character::is_character(n) || cards::is_scene(n))
        {
            cards::media(
                s,
                n,
                [x, y, nw, nh],
                radius,
                is_waiting,
                usize::from(rec_count > 0) + usize::from(is_waiting || failed_gen.is_some()),
            )
        } else if n.kind == Kind::Audio {
            super::audio::card(s, n, x, y, nw, nh)
        } else if n.kind == Kind::Stage3D {
            super::super::stage3d::card::card(s, n, x, y, nw, nh)
                .on_drag(move |s: &mut Studio, d, tx| s.drag_node(id, d, tx))
        } else if let Some(clip) = main {
            let video = movie(
                s,
                Target {
                    node: id,
                    take: clip.id,
                },
                nw,
                nh,
                false,
            );
            el().size(nw, nh)
                .key(format!("node-body-{id}"))
                .child(video)
                .on_secondary_press_local(move |s: &mut Studio, p, tx| {
                    if s.shell.enabled {
                        s.open_node_popup(id, [x + p.x, y + p.y]);
                        tx.instant();
                    }
                })
        } else if let Some(scene) = lab::card(s, id, nw, nh) {
            scene.on_secondary_press_local(move |s: &mut Studio, p, tx| {
                if s.shell.enabled {
                    s.open_node_popup(id, [x + p.x, y + p.y]);
                    tx.instant();
                }
            })
        } else if let Some(path) = &n.image {
            el().size(nw, nh)
                .radius(radius)
                .clip_rounded(radius)
                .key(format!("node-body-{id}"))
                .fill(c(tone::MEDIA_TILE))
                .child(if n.camera().is_some() {
                    el().size(nw, nh).pixels_fit(
                        &s.still_card(id, path, n.size[0].max(360.)),
                        SurfaceFit::Fill,
                    )
                } else {
                    s.flat_image(id, path, [nw, nh], false)
                })
                .on_drag(move |s: &mut Studio, d, tx| s.drag_node(id, d, tx))
                .on_secondary_press_local(move |s: &mut Studio, p, tx| {
                    if s.shell.enabled {
                        s.open_node_popup(id, [x + p.x, y + p.y]);
                        tx.instant();
                    }
                })
        } else {
            let text = n.kind == Kind::Text;
            let card = el()
                .key(format!("node-body-{id}"))
                .size(nw, nh)
                .fill(c(
                    if drama && n.paper == crate::canvas::TextPaper::Default {
                        drama::BAR
                    } else {
                        super::super::panel::paper(n.paper)
                    },
                ))
                .clip_rounded(radius)
                .radius(radius)
                .border(
                    eye.zoom.clamp(0.5, 1.),
                    c(if drama { drama::BAR_EDGE } else { tone::EDGE }),
                )
                .on_drag(move |s: &mut Studio, d, tx| {
                    s.drag_node(id, d, tx);
                    if text
                        && d.phase == Phase::Up
                        && d.clicks == 2
                        && s.editor.selected_link.is_none()
                        && !d.cancelled()
                        && !s.lab.space
                        && !tx.mods().shift
                        && d.dx.hypot(d.dy) < 4.
                    {
                        if s.shell.enabled {
                            s.edit_text_card(id, false, tx);
                        } else {
                            tx.focus("node-prompt", false);
                        }
                    }
                })
                .on_secondary_press_local(move |s: &mut Studio, p, tx| {
                    if s.shell.enabled {
                        s.open_node_popup(id, [x + p.x, y + p.y]);
                        tx.instant();
                    }
                });
            if text || !n.prompt.is_empty() {
                let blank = n.prompt.is_empty();
                let margin = if text && n.size[0] == n.size[1] {
                    28.
                } else {
                    14.
                };
                let pad = (margin * eye.zoom).min(nw.min(nh) * 0.22);
                let size = (tone::font::BODY * eye.zoom).clamp(3., 36.);
                if text && s.shell.enabled {
                    s.text_card_content(card, id, [nw, nh], pad, size, &n.prompt)
                } else {
                    card.child(
                        label(
                            if blank {
                                "双击编辑文本"
                            } else {
                                &n.prompt
                            },
                            size,
                            if blank { tone::SUBTLE } else { tone::INK },
                        )
                        .key(format!("node-content-{id}"))
                        .max_w((nw - 2. * pad).max(1.))
                        .wrap()
                        .absolute(pad, pad),
                    )
                }
            } else {
                let (drawing, title) = if n.kind == Kind::Image {
                    ("image", "图片")
                } else {
                    ("video", "视频")
                };
                let size = (nh * 0.18).clamp(6., 36.);
                let mut empty = rune::col()
                    .size(nw, nh)
                    .center()
                    .gap(tone::space::XS)
                    .child(controls::glyph(drawing, size, tone::SUBTLE));
                if nw > 128. && nh > 76. {
                    empty = empty.child(label(title, tone::font::CAPTION, tone::MUTED));
                }
                card.child(empty)
            }
        };
        let body = drop::attach_node_drop(body, id, n.kind).on_hover_change(
            move |s: &mut Studio, over, tx| {
                if over {
                    s.editor.hovered_node = Some(id);
                } else if s.editor.hovered_node == Some(id) {
                    s.editor.hovered_node = None;
                }
                tx.instant();
            },
        );
        canvas_layer = canvas_layer.child(body.absolute(x, y));
        canvas_layer = drop::draw_node_badge(s, id, n.kind, x, y, nw, nh, canvas_layer);

        let badge_busy = nw > 154. && (is_waiting || failed_gen.is_some() || rec_count > 0);
        if n.camera().is_some() && nw > 126. && !(drama && badge_busy) {
            canvas_layer = canvas_layer.child(
                rune::row()
                    .key(format!("pano-badge-{id}"))
                    .gap(5.)
                    .items_center()
                    .center()
                    .size(75., 25.)
                    .absolute(x + 10., y + 10.)
                    .radius(12.)
                    .fill(c(tone::MEDIA).alpha(0.86))
                    .child(controls::glyph("pano", 16., tone::MEDIA_ACTIVE))
                    .child(label("360°", 12., tone::ON_MEDIA)),
            );
            if s.lab.in_card(id) && nw > 230. {
                canvas_layer = canvas_layer.child(
                    el().size(161., 25.)
                        .key(format!("pano-guide-{id}"))
                        .absolute(x + (nw - 161.) * 0.5, y + nh - 33.)
                        .center()
                        .radius(12.)
                        .fill(c(tone::MEDIA).alpha(0.79))
                        .child(label("拖动环视  ·  滚轮变焦", 12., tone::ON_MEDIA)),
                );
            }
        }
        let status_y = y + if drama && character::is_character(n) && badge_busy {
            character::status_offset(s, id, [nw, nh])
        } else {
            0.
        };
        if nw > 154. && is_waiting && s.session.jobs.text_task(id).is_none() {
            let pending_n = s.session.jobs.pending_count(id);
            let active_task = s.session.jobs.active_generating(id);
            let gen_task = active_task.or_else(|| s.session.jobs.generating(id));
            let generating = gen_task.and_then(|task| s.session.jobs.receipt(task));
            let all_stopping = gen_task.is_some() && active_task.is_none();
            let badge_text = if s
                .session
                .jobs
                .picture_task()
                .is_some_and(|(_, source)| id == source)
            {
                "正在制作".to_owned()
            } else if all_stopping {
                "正在停止…".to_owned()
            } else if pending_n > 1 {
                if let Some(p) = generating.and_then(|r| r.percent) {
                    format!("生成中 {pending_n} 项 · {p}%")
                } else {
                    format!("生成中 {pending_n} 项")
                }
            } else if let Some(r) = generating {
                r.percent
                    .map(|n| format!("生成中 {n}%"))
                    .unwrap_or_else(|| "正在生成".to_owned())
            } else {
                "正在导入".to_owned()
            };
            let stop_extra = if active_task.is_some() { 24. } else { 0. };
            let bw = (badge_text.chars().count() as f32 * 9.5 + 34. + stop_extra)
                .clamp(100., (nw - 20.).max(100.));
            let text_max = (bw - 26. - stop_extra).max(40.);
            let mut badge = rune::row()
                .key(format!("working-{id}"))
                .size(bw, 27.)
                .radius(13.5)
                .absolute(x + 10., status_y + 10.)
                .fill(c(tone::MEDIA).alpha(0.91))
                .center()
                .gap(6.)
                .child(
                    el().size(6., 6.)
                        .radius(3.)
                        .fill(c(tone::MEDIA_ACTIVE))
                        .shrink_by(0.),
                )
                .child(
                    label(badge_text, 12., tone::ON_MEDIA)
                        .max_w(text_max)
                        .single_line()
                        .truncate_fade(),
                );
            if let Some(task_id) = active_task {
                let stop_key = format!("stop-work-{id}");
                let stop_btn = el()
                    .key(stop_key.clone())
                    .button_role()
                    .label("停止当前生成任务")
                    .size(20., 20.)
                    .shrink_by(0.)
                    .radius(10.)
                    .center()
                    .hover(c(tone::MEDIA_BUTTON))
                    .cursor(Cursor::Pointer)
                    .child(controls::glyph("close", 11., tone::ON_MEDIA))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        s.edit(paida_service::Operation::Cancel(
                            paida_service::operations::Task { task_id },
                        ));
                        tx.instant();
                    });
                badge = badge.child(paida_ui::hint::<Studio>(stop_btn, &stop_key, "停止生成"));
            }
            canvas_layer = canvas_layer.child(badge);
        } else if nw > 154.
            && let Some(failed) = failed_gen
        {
            let text = if failed.status == "cancelled" {
                "已停止 · 重试"
            } else {
                "生成失败 · 重试"
            };
            let detail = failed.message.trim();
            let retry_tip = if detail.is_empty() {
                format!("{text}（点击打开确认窗口）")
            } else {
                format!("{detail} · 点击重新确认")
            };
            let bw = (text.chars().count() as f32 * 10.5 + 54.).clamp(124., (nw - 20.).max(124.));
            let retry_max = (bw - 52.).max(44.);
            let retry_key = format!("retry-work-{id}");
            let dismiss_key = format!("dismiss-failed-{id}");
            let retry_btn = rune::row()
                .key(retry_key.clone())
                .button_role()
                .label(format!("{text}（打开确认窗口）"))
                .h(26.)
                .px(8.)
                .gap(5.)
                .items_center()
                .radius(13.)
                .hover(c(tone::ROW.hover))
                .cursor(Cursor::Pointer)
                .child(controls::glyph("refresh", 12., tone::DANGER).shrink_by(0.))
                .child(
                    label(text, 12., tone::DANGER)
                        .max_w(retry_max)
                        .single_line()
                        .truncate_fade(),
                )
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.session.jobs.dismiss_node_failure(id);
                    s.open_generation(id);
                    tx.instant();
                });
            let dismiss_btn = el()
                .key(dismiss_key.clone())
                .button_role()
                .label("关闭失败提示")
                .size(20., 20.)
                .shrink_by(0.)
                .radius(10.)
                .center()
                .hover(c(tone::ROW.hover))
                .cursor(Cursor::Pointer)
                .child(controls::glyph("close", 11., tone::DANGER))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.session.jobs.dismiss_node_failure(id);
                    tx.instant();
                });
            canvas_layer = canvas_layer.child(
                rune::row()
                    .key(format!("failed-work-{id}"))
                    .size(bw, 26.)
                    .radius(13.)
                    .absolute(x + 10., status_y + 10.)
                    .fill(c(tone::DANGER_BG))
                    .border(1., c(tone::DANGER))
                    .items_center()
                    .gap(2.)
                    .child(paida_ui::hint::<Studio>(retry_btn, &retry_key, &retry_tip))
                    .child(paida_ui::hint::<Studio>(
                        dismiss_btn,
                        &dismiss_key,
                        "关闭失败提示",
                    )),
            );
        }
        if nw > 154. && rec_count > 0 {
            let rtext = format!("待核对 {rec_count}");
            let rw = (rtext.chars().count() as f32 * 10.5 + 26.).max(86.);
            let ry = status_y
                + if is_waiting || failed_gen.is_some() {
                    42.
                } else {
                    10.
                };
            canvas_layer = canvas_layer.child(
                rune::row()
                    .key(format!("reconcile-badge-{id}"))
                    .button_role()
                    .label(format!("打开待核对任务（{rec_count} 项）"))
                    .size(rw, 26.)
                    .radius(13.)
                    .absolute(x + 10., ry)
                    .fill(c(tone::WARNING_BG))
                    .border(1., c(tone::WARNING))
                    .hover(c(tone::ROW.hover))
                    .cursor(Cursor::Pointer)
                    .center()
                    .gap(5.)
                    .child(el().size(6., 6.).radius(3.).fill(c(tone::WARNING)))
                    .child(label(rtext, 12., tone::WARNING))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        s.bridge.menu = false;
                        s.tasks_menu = true;
                        s.tasks_filter_node = Some(id);
                        tx.instant();
                    }),
            );
        }
        if (nw >= 42. || (selected && nw >= 28.))
            && let Some((scale, line, gap)) = title_metrics(s, id, selected || hovered)
        {
            let size = tone::font::BODY * scale;
            let icon = if drama {
                tone::font::SECTION * scale
            } else {
                size + scale
            };
            let top = y - line - gap;
            let tag_width = if s.shell.enabled
                && (n.tag != crate::canvas::NodeTag::None
                    || selected
                        && !(drama
                            && matches!(
                                n.role(),
                                crate::canvas::AssetRole::Script
                                    | crate::canvas::AssetRole::Storyboard
                            ))) {
                if drama && nw >= 145. * scale {
                    60. * scale
                } else {
                    line
                }
            } else {
                0.
            };
            let kind_icon = if drama {
                cards::glyph(n)
            } else {
                match n.kind {
                    Kind::Text => "text",
                    Kind::Image => "image",
                    Kind::Video => "video",
                    Kind::Audio => "wave",
                    Kind::Stage3D => "stage3d",
                    Kind::Timeline => "filmstrip",
                }
            };
            let title_ink = if drama {
                if selected || hovered {
                    drama::INK
                } else {
                    drama::PLACEHOLDER
                }
            } else if selected || hovered {
                tone::LESS
            } else {
                tone::SUBTLE
            };
            canvas_layer = canvas_layer.child(
                rune::row()
                    .key(format!("handle-{id}"))
                    .absolute(x, top)
                    .size(nw - tag_width, line)
                    .px(if drama { 0. } else { gap })
                    .items_center()
                    .gap(if drama { tone::space::XXS * scale } else { gap })
                    .cursor(Cursor::Grab)
                    .child(
                        paida_ui::glyph::scaled(kind_icon, icon, title_ink)
                            .key(format!("kind-{id}"))
                            .shrink_by(0.),
                    )
                    .child(
                        label(&n.title, size, title_ink)
                            .key(format!("node-title-{id}"))
                            .max_w((nw - tag_width - icon - 3. * gap).max(1.))
                            .single_line()
                            .truncate_fade(),
                    )
                    .on_hover_change(move |s: &mut Studio, over, tx| {
                        if over {
                            s.editor.hovered_node = Some(id);
                        } else if s.editor.hovered_node == Some(id) {
                            s.editor.hovered_node = None;
                        }
                        tx.instant();
                    })
                    .on_drag(move |s: &mut Studio, d, tx| s.drag_node(id, d, tx))
                    .on_secondary_press_local(move |s: &mut Studio, p, tx| {
                        if s.shell.enabled {
                            s.open_node_popup(id, [x + p.x, top + p.y]);
                            tx.instant();
                        }
                    }),
            );
            if tag_width > 0. {
                let picker = tags::Picker { id, library: false };
                let trigger = if drama && tag_width > line {
                    tags::drama_trigger(picker, n.tag, tag_width, line, scale)
                } else {
                    tags::trigger(picker, n.tag, tag_width)
                };
                canvas_layer = canvas_layer.child(trigger.absolute(x + nw - tag_width, top));
            }
        }
    }
    canvas_layer = canvas_layer.child(active);
    for id in order {
        canvas_layer = wires::draw_ports(s, id, selection.contains(&id), canvas_layer);
    }
    canvas_layer = resize::handles(s, canvas_layer);
    canvas_layer = wires::wire_handles(s, canvas_layer);

    let (mut canvas_layer, headers) = groups::draw_headers(s, w, h, canvas_layer);
    if let Some((a, b)) = s.editor.marquee {
        let (lo, hi) = bounds(a, b);
        canvas_layer = canvas_layer.child(
            el().key("canvas-marquee")
                .size(hi[0] - lo[0], hi[1] - lo[1])
                .absolute(lo[0], lo[1])
                .fill(c(tone::BLUE).alpha(0.10))
                .border(tone::space::HAIR, c(tone::BLUE))
                .radius(tone::radius::MARQUEE),
        );
    }
    canvas_layer = drop::draw_indicator(s, canvas_layer);
    page = page.child(canvas_layer);
    page = super::super::panel::inspector(s, w, h, page, &headers);
    let mut page = super::super::controls::chrome(s, w, h, page);
    if !s.shell.enabled
        && let Some(overlay) = s.editor_overlay(w, h)
    {
        page = page.child(overlay);
    }
    if s.session.jobs.picture_task().is_some() || s.lab.has_status() {
        page
    } else {
        super::super::panel::notice(s, w, h, page)
    }
}
