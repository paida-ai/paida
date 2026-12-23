use super::*;
use rune::{PixelsWrap, PointerButton, Shape, canvas};
use std::collections::BTreeSet;

pub(in crate::studio) fn draw(s: &Studio, w: f32, h: f32) -> El {
    s.editor.viewport.set([w, h]);
    let eye = s.session.board.view;
    let mut gap = 18. * eye.zoom;
    while gap < 15. {
        gap *= 2.;
    }
    while gap > 30. {
        gap *= 0.5;
    }
    let dx = eye.offset[0].rem_euclid(gap);
    let dy = eye.offset[1].rem_euclid(gap);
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
        .fill(c(tone::CANVAS))
        .clip_rounded(0.)
        .on_layout_tx(|s: &mut Studio, [_, _, width, height], tx| {
            s.initial_layout(width, height, tx)
        })
        .on_wheel(|s: &mut Studio, ev, tx| {
            tx.instant();
            if ev.precise && !ev.mods.ctrl && !ev.mods.cmd {
                s.session.board.view.pan([ev.dx, ev.dy]);
            } else {
                s.session
                    .board
                    .view
                    .zoom_at([ev.x, ev.y], (ev.dy * 0.003).clamp(-1., 1.).exp());
            }
            s.session.changed();
            s.release_outside_view();
            true
        })
        .on_magnify(|s: &mut Studio, ev, tx| {
            tx.instant();
            s.session.board.view.zoom_at([ev.x, ev.y], 1. + ev.delta);
            s.session.changed();
            s.release_outside_view();
            true
        });
    page = drop::attach_canvas_drop(page);
    page = page.child(
        el().key("background")
            .absolute(0., 0.)
            .size(w, h)
            .pixels_wrap(
                &s.editor.grid[usize::from(paida_ui::appearance::dark())],
                [dx, dy, gap, gap],
                PixelsWrap::Repeat,
            )
            .layer_opacity(if s.board.nodes.is_empty() { 0.78 } else { 0.46 })
            .cursor(if s.lab.space {
                Cursor::Grab
            } else if s.editor.select_tool {
                Cursor::Crosshair
            } else {
                Cursor::Default
            })
            .pointer_buttons([PointerButton::Middle])
            .on_secondary_press_local(move |s: &mut Studio, p, tx| {
                s.backdrop_context([p.x, p.y], w, h, tx);
            })
            .on_drag(Studio::backdrop),
    );
    if s.shell.enabled && s.session.board.nodes.is_empty() && !s.shell.hide_intro() {
        page = page.child(super::super::shell::empty(s, w, h));
    }
    let mut ids: BTreeSet<_> = s
        .session
        .board
        .in_rect(eye.world([-32., -66.]), eye.world([w + 32., h + 62.]))
        .into_iter()
        .collect();
    if s.editor.drag.is_some() || s.editor.group_drag.is_some() {
        ids.extend(s.session.selected.iter().copied());
    }
    if eye.zoom < 0.22 {
        let mut overview = Shape::new();
        for (&gid, group) in &s.session.board.groups {
            if let Some([gx, gy, gw, gh]) = groups::group_screen_rect(s, gid) {
                let swatch = group
                    .color
                    .and_then(|idx| tone::TAGS.get(idx as usize).copied())
                    .unwrap_or(tone::EDGE_STRONG);
                overview = overview.rect([gx, gy, gw.max(2.), gh.max(2.)], c(swatch).alpha(0.12));
            }
        }
        for id in ids {
            let n = &s.session.board.nodes[&id];
            let [x, y] = s.location(id);
            let colour = if s.session.selected.contains(&id) {
                tone::BLUE
            } else {
                match n.kind {
                    Kind::Image => tone::GRID,
                    Kind::Video => tone::BLUE,
                    Kind::Text => tone::VIOLET,
                }
            };
            overview = overview.rect(
                [
                    x,
                    y,
                    (n.size[0] * eye.zoom).max(1.),
                    (n.size[1] * eye.zoom).max(1.),
                ],
                c(colour),
            );
        }
        page = page.child(canvas(overview).size(w, h).absolute(0., 0.));
        page = drop::draw_indicator(s, page);
        return super::super::controls::chrome(s, w, h, page);
    }

    page = groups::draw_frames(s, w, h, page);
    page = wires::draw_wires(s, &ids, w, h, page);
    let mut order = ids.into_iter().collect::<Vec<_>>();
    order.sort_by_key(|i| s.session.selected.contains(i));
    for id in order {
        let n = &s.session.board.nodes[&id];
        let [x, y] = s.location(id);
        let selected = s.session.selected.contains(&id);
        let (nw, nh) = (n.size[0] * eye.zoom, n.size[1] * eye.zoom);
        let main = s.visible_clip(n);
        if selected {
            page = page.child(
                el().size(nw + 8., nh + 8.)
                    .absolute(x - 4., y - 4.)
                    .border(1.6, c(tone::BLUE))
                    .radius(16.),
            );
        }
        let body = if let Some(clip) = main {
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
                .radius(11.)
                .clip_rounded(11.)
                .key(format!("node-body-{id}"))
                .fill(c(tone::SLOT))
                .pixels_fit(
                    &s.still_card(id, path, n.size[0].max(360.)),
                    SurfaceFit::Fill,
                )
                .on_drag(move |s: &mut Studio, d, tx| s.drag_node(id, d, tx))
                .on_secondary_press_local(move |s: &mut Studio, p, tx| {
                    if s.shell.enabled {
                        s.open_node_popup(id, [x + p.x, y + p.y]);
                        tx.instant();
                    }
                })
        } else {
            let card = el()
                .key(format!("node-body-{id}"))
                .size(nw, nh)
                .fill(c(tone::SURF))
                .clip_rounded(tone::radius::MENU)
                .radius(tone::radius::MENU)
                .border(1., c(tone::EDGE_SOFT))
                .on_drag(move |s: &mut Studio, d, tx| s.drag_node(id, d, tx))
                .on_secondary_press_local(move |s: &mut Studio, p, tx| {
                    if s.shell.enabled {
                        s.open_node_popup(id, [x + p.x, y + p.y]);
                        tx.instant();
                    }
                });
            if !n.prompt.is_empty() {
                card.child(
                    label(&n.prompt, tone::font::CONTROL, tone::SECONDARY)
                        .max_w((nw - 28.).max(8.))
                        .wrap()
                        .absolute(14., 14.),
                )
            } else if nw > 125. && nh > 76. {
                let (drawing, title) = match n.kind {
                    Kind::Text => ("text", "写下想法"),
                    Kind::Image => ("image", "图片"),
                    Kind::Video => ("video", "视频"),
                };
                card.child(
                    rune::col()
                        .size(nw, nh)
                        .center()
                        .gap(tone::space::XS)
                        .child(controls::glyph(drawing, 26., tone::SUBTLE))
                        .child(label(title, tone::font::CAPTION, tone::MUTED)),
                )
            } else {
                card
            }
        };
        let body = drop::attach_node_drop(body, id, n.kind);
        page = page.child(body.absolute(x, y));
        page = drop::draw_node_badge(s, id, n.kind, x, y, nw, nh, page);

        if n.camera().is_some() && nw > 126. {
            page = page.child(
                rune::row()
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
                page = page.child(
                    el().size(161., 25.)
                        .absolute(x + (nw - 161.) * 0.5, y + nh - 33.)
                        .center()
                        .radius(12.)
                        .fill(c(tone::MEDIA).alpha(0.79))
                        .child(label("拖动环视  ·  滚轮变焦", 12., tone::ON_MEDIA)),
                );
            }
        }
        let is_waiting = s.session.jobs.waiting(id);
        let rec_count = s.session.jobs.recoverable_for(id).len();
        if nw > 154. && is_waiting {
            let pending_n = s.session.jobs.pending_count(id);
            let generating = s
                .session
                .jobs
                .generating(id)
                .and_then(|task| s.session.jobs.receipt(task));
            let badge_text = if s
                .session
                .jobs
                .picture_task()
                .is_some_and(|(_, source)| id == source)
            {
                "正在制作".to_owned()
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
            let bw =
                (badge_text.chars().count() as f32 * 9.5 + 34.).clamp(100., (nw - 20.).max(100.));
            page = page.child(
                rune::row()
                    .key(format!("working-{id}"))
                    .size(bw, 27.)
                    .radius(13.5)
                    .absolute(x + 10., y + 10.)
                    .fill(c(tone::MEDIA).alpha(0.91))
                    .center()
                    .gap(6.)
                    .child(el().size(6., 6.).radius(3.).fill(c(tone::MEDIA_ACTIVE)))
                    .child(label(badge_text, 12., tone::ON_MEDIA)),
            );
        }
        if nw > 154. && rec_count > 0 {
            let rtext = format!("待核对 {rec_count}");
            let rw = (rtext.chars().count() as f32 * 10.5 + 26.).max(86.);
            let ry = y + if is_waiting { 42. } else { 10. };
            page = page.child(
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
        if nw > 100. {
            page = page.child(
                el().key(format!("handle-{id}"))
                    .absolute(x, y - 33.)
                    .size(nw, 30.)
                    .center_y()
                    .child(
                        label(
                            &n.title,
                            13.,
                            if selected {
                                tone::SECONDARY
                            } else {
                                tone::LESS
                            },
                        )
                        .truncate(),
                    )
                    .on_drag(move |s: &mut Studio, d, tx| s.drag_node(id, d, tx))
                    .on_secondary_press_local(move |s: &mut Studio, p, tx| {
                        if s.shell.enabled {
                            s.open_node_popup(id, [x + p.x, y - 33. + p.y]);
                            tx.instant();
                        }
                    }),
            );
        }
        page = wires::draw_ports(s, id, selected, page);
    }

    page = groups::draw_headers(s, w, h, page);
    if let Some((a, b)) = s.editor.marquee {
        let (lo, hi) = bounds(a, b);
        page = page.child(
            el().size(hi[0] - lo[0], hi[1] - lo[1])
                .absolute(lo[0], lo[1])
                .fill(c(tone::BLUE).alpha(0.09))
                .border(1., c(tone::BLUE).alpha(0.75))
                .radius(5.),
        );
    }
    page = drop::draw_indicator(s, page);
    page = super::super::panel::inspector(s, w, h, page);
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
