use super::*;
use layout::{
    AuditionLayout, BadgeLayout, ControlsLayout, LayoutSpec, MovieLayout, PlayMarkLayout, TimeMode,
};
use rune::row;

mod fallback;
mod layout;
#[cfg(test)]
mod tests;

fn media_button(
    key: impl Into<String>,
    title: &str,
    w: f32,
    h: f32,
    radius: f32,
    act: impl Fn(&mut Studio) + 'static,
) -> El {
    let key = key.into();
    let controller = el()
        .key(key.clone())
        .button_role()
        .focus_ring(1.5, 1., c(tone::ON_MEDIA))
        .label(title.to_owned())
        .size(w, h)
        .center()
        .cursor(Cursor::Pointer)
        .radius(radius)
        .fill(c(tone::MEDIA).alpha(0.66))
        .hover(c(tone::MEDIA).alpha(0.92))
        .press(c(tone::MEDIA_BUTTON).alpha(0.96))
        .press_scale(tone::duration::PRESS_SCALE)
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            tx.instant();
            s.shell.clear_hints();
            s.show_controls(false);
            act(s);
        });
    paida_ui::hint::<Studio>(controller, &key, title)
}

fn disabled_media_button(key: impl Into<String>, title: &str, w: f32, h: f32, radius: f32) -> El {
    let key = key.into();
    let control = el()
        .key(key.clone())
        .role("button")
        .disabled(true)
        .label(title.to_owned())
        .size(w, h)
        .center()
        .cursor(Cursor::Default)
        .radius(radius)
        .fill(c(tone::MEDIA).alpha(0.36));
    paida_ui::hint::<Studio>(control, &key, title)
}

fn tabular_time(
    text: &str,
    font_size: f32,
    digit_w: f32,
    colon_w: f32,
    color: tone::Swatch,
    h: f32,
) -> El {
    let mut r = row().h(h).items_center();
    for ch in text.chars() {
        let cw = if ch == ':' { colon_w } else { digit_w };
        r = r.child(
            el().size(cw, h)
                .center()
                .child(label(ch.to_string(), font_size, color).single_line()),
        );
    }
    r
}

// Small, idle cards keep their full interaction target. Only the painted
// counter shrinks. Hover, keyboard focus or selection can still open takes.
fn takes_pill(t: Target, count: usize, badge: BadgeLayout, quiet: bool) -> El {
    let [x, y, bw, bh] = badge.rect;
    let scale = if quiet {
        (bh / tone::metrics::VIDEO_TAKES_HEIGHT).clamp(0.72, 1.)
    } else {
        1.
    };
    let mut inner = row()
        .size(bw * scale, bh * scale)
        .center()
        .items_center()
        .gap(badge.gap * scale)
        .child(label(count.to_string(), badge.font_size * scale, tone::ON_MEDIA).single_line());
    if badge.show_chevron {
        inner = inner.child(
            paida_ui::glyph::scaled("down", badge.icon_size * scale, tone::ON_MEDIA).shrink_by(0.),
        );
    }
    if badge.clickable {
        let mut hit = media_button(
            format!("open-history-{}", t.node),
            "展开视频候选",
            bw,
            bh,
            badge.radius,
            move |s| {
                s.compare = Some((t.node, 0));
                s.deck.stop();
                s.reconcile();
            },
        );
        if scale < 1. {
            hit = hit.fill(rune::Color::TRANSPARENT);
            inner = inner
                .key(format!("takes-art-{}", t.node))
                .radius(badge.radius * scale)
                .fill(c(tone::MEDIA).alpha(0.66))
                .absolute(bw * (1. - scale), 0.);
        }
        hit.child(inner).absolute(x, y)
    } else {
        inner
            .key(format!("takes-indicator-{}", t.node))
            .radius(badge.radius * scale)
            .fill(c(tone::MEDIA).alpha(0.68))
            .absolute(x + bw * (1. - scale), y)
    }
}

fn play_mark_el(name: &str, mark: PlayMarkLayout) -> El {
    let [x, y, d, _] = mark.rect;
    let mut circle = el()
        .key(format!("play-mark-{name}"))
        .size(d, d)
        .radius(d * 0.5)
        .center()
        .fill(c(tone::MEDIA).alpha(0.56))
        .child(paida_ui::glyph::scaled(
            "play",
            mark.icon_size,
            tone::ON_MEDIA,
        ));
    if d >= 20. {
        circle = circle.border(tone::space::HAIR, c(tone::ON_MEDIA).alpha(0.18));
    }
    circle.absolute(x, y)
}

fn audition_badge(name: &str, badge: AuditionLayout) -> El {
    let [x, y, bw, bh] = badge.rect;
    let text = if badge.short {
        "预览"
    } else {
        "候选预览"
    };
    el().key(format!("audition-{name}"))
        .size(bw, bh)
        .center()
        .radius(if badge.short {
            tone::radius::SMALL
        } else {
            tone::radius::ELEMENT
        })
        .fill(c(tone::MEDIA).alpha(0.72))
        .child(label(text, badge.font_size, tone::ON_MEDIA).single_line())
        .absolute(x, y)
}

fn transport_bar(
    s: &Studio,
    t: Target,
    name: &str,
    large: bool,
    player: Option<&Player>,
    len: f64,
    ctrl: ControlsLayout,
) -> El {
    let with_hours = len >= 3600.;
    let ended = player.is_some_and(|p| matches!(p.state(), PlayerState::Ended));
    let scrubbing = player.is_some() && s.scrub.is_some();
    let at = player
        .map(|p| {
            s.scrub
                .unwrap_or_else(|| if ended { len } else { p.time().clamp(0., len) })
        })
        .unwrap_or(0.);
    let explicit_playing =
        player.is_some_and(|p| p.is_playing()) && s.deck.mode() == Mode::Playing && !ended;
    let hover_controls = player.is_some() && s.pointer_on_controls;
    let [bar_x, bar_y, bar_w, bar_h] = ctrl.bar;

    let mut controls = el()
        .key(format!("controls-{name}"))
        .size(bar_w, bar_h)
        .absolute(bar_x, bar_y)
        .opacity(
            if player.is_some() && s.controls_dimmed && explicit_playing && !scrubbing {
                0.10
            } else {
                1.
            },
        )
        .child(el().size(bar_w, bar_h).absolute(0., 0.).gradient(
            c(tone::SHADE).alpha(0.),
            c(tone::SHADE).alpha(ctrl.style.shade),
        ));

    let [tx, ty, tw, th] = ctrl.toggle;
    let mut toggle_inner = row()
        .size(tw, th)
        .center()
        .items_center()
        .gap(ctrl.style.time_gap)
        .child(
            paida_ui::glyph::scaled(
                if explicit_playing { "pause" } else { "play" },
                ctrl.style.play_icon,
                tone::ON_MEDIA,
            )
            .shrink_by(0.),
        );
    match ctrl.time_mode {
        TimeMode::None => {}
        TimeMode::ElapsedOnly => {
            toggle_inner = toggle_inner.child(tabular_time(
                &layout::format_time(at, with_hours),
                ctrl.style.font,
                ctrl.style.digit,
                ctrl.style.colon,
                tone::ON_MEDIA,
                th,
            ));
        }
        TimeMode::ElapsedTotal => {
            toggle_inner = toggle_inner.child(
                row()
                    .h(th)
                    .items_center()
                    .child(tabular_time(
                        &layout::format_time(at, with_hours),
                        ctrl.style.font,
                        ctrl.style.digit,
                        ctrl.style.colon,
                        tone::ON_MEDIA,
                        th,
                    ))
                    .child(
                        el().size(ctrl.style.slash, th)
                            .center()
                            .child(label("/", ctrl.style.font, tone::MEDIA_DIM).single_line()),
                    )
                    .child(tabular_time(
                        &layout::format_time(len, with_hours),
                        ctrl.style.font,
                        ctrl.style.digit,
                        ctrl.style.colon,
                        tone::ON_MEDIA_SECONDARY,
                        th,
                    )),
            );
        }
    }
    controls = controls.child(
        media_button(
            format!("toggle-{name}"),
            if explicit_playing { "暂停" } else { "播放" },
            tw,
            th,
            ctrl.radius,
            move |s| s.play(t),
        )
        .child(toggle_inner)
        .absolute(tx, ty),
    );

    if let Some([mx, my, mw, mh]) = ctrl.mute {
        let sound = player.and_then(|p| p.has_sound());
        let no_audio = sound == Some(false);
        let quiet = s.deck.muted() || no_audio;
        let mute_btn = if no_audio {
            disabled_media_button(format!("mute-{name}"), "没有音轨", mw, mh, ctrl.radius).child(
                paida_ui::glyph::scaled("mute", ctrl.style.icon, tone::MEDIA_DIM)
                    .layer_opacity(0.62),
            )
        } else {
            media_button(
                format!("mute-{name}"),
                if quiet { "开启声音" } else { "静音" },
                mw,
                mh,
                ctrl.radius,
                move |s| {
                    s.deck.silence(t);
                    s.reconcile();
                },
            )
            .child(paida_ui::glyph::scaled(
                if quiet { "mute" } else { "speaker" },
                ctrl.style.icon,
                tone::ON_MEDIA,
            ))
        };
        controls = controls.child(mute_btn.absolute(mx, my));
    }

    let [ex, ey, ew, eh] = ctrl.expand;
    controls = controls.child(
        media_button(
            if large {
                "collapse".into()
            } else {
                format!("expand-{name}")
            },
            if large {
                "返回原节点"
            } else {
                "放大预览"
            },
            ew,
            eh,
            ctrl.radius,
            move |s| {
                if large {
                    s.deck.collapse()
                } else {
                    s.deck.enlarge(t);
                    s.reconcile();
                }
            },
        )
        .child(paida_ui::glyph::scaled(
            if large { "collapse" } else { "expand" },
            ctrl.style.icon,
            tone::ON_MEDIA,
        ))
        .absolute(ex, ey),
    );

    let [sx, sy, sw, sh] = ctrl.scrub;
    let progress = (at / len).clamp(0., 1.) as f32 * sw;
    let track_h = if scrubbing {
        ctrl.style.drag_track
    } else if hover_controls {
        ctrl.style.track + 0.5
    } else {
        ctrl.style.track
    };
    let track_y = ((sh - track_h) * 0.5).max(0.);
    let track_r = track_h * 0.5;
    let mut track_layer = el()
        .size(sw, sh)
        .absolute(sx, sy)
        .child(
            el().size(sw, track_h)
                .radius(track_r)
                .absolute(0., track_y)
                .fill(c(tone::ON_MEDIA).alpha(if scrubbing || hover_controls {
                    0.42
                } else {
                    0.30
                })),
        )
        .child(
            el().size(progress, track_h)
                .radius(track_r)
                .absolute(0., track_y)
                .fill(c(tone::ON_MEDIA)),
        );

    if ctrl.scrub_interactive {
        track_layer = track_layer
            .key(format!("scrub-{name}"))
            .role("slider")
            .label("播放进度")
            .range_value(at, 0., len)
            .range_step(1. / 24.)
            .cursor(Cursor::Pointer)
            .on_set_value(move |s: &mut Studio, value, _| {
                s.deck.pause(t);
                s.reconcile();
                s.seek_media(t, value.clamp(0., len), false);
            })
            .on_drag(move |s: &mut Studio, d, tx| {
                tx.instant();
                s.show_controls(true);
                if matches!(d.phase, Phase::Down) {
                    // Scrubbing is an inspection gesture. Stop at the released
                    // source frame until the director explicitly resumes.
                    s.deck.pause(t);
                    s.reconcile();
                    d.data = s.player_for(t).map_or(0., |p| p.time() as f32);
                }
                let position = (d.x / sw.max(1.)).clamp(0., 1.) as f64 * len;
                if d.phase == Phase::Up {
                    s.scrub = None;
                    s.seek_media(
                        t,
                        if d.cancelled() {
                            d.data as f64
                        } else {
                            position
                        },
                        false,
                    );
                } else {
                    s.scrub = Some(position);
                    s.seek_media(t, position, true);
                }
            });
        let thumb_d = if scrubbing {
            Some(ctrl.style.drag_thumb)
        } else if hover_controls {
            Some(ctrl.style.thumb)
        } else {
            None
        };
        if let Some(d) = thumb_d {
            track_layer = track_layer.child(
                el().size(d, d)
                    .radius(d * 0.5)
                    .fill(c(tone::ON_MEDIA))
                    .absolute(
                        (progress - d * 0.5).clamp(0., (sw - d).max(0.)),
                        ((sh - d) * 0.5).max(0.),
                    ),
            );
        }
    }

    controls.child(track_layer)
}

/// Local-space bounds shared with the floating node inspector. Do not infer
/// the capsule footprint from the canvas zoom: portrait cards also vary.
pub(super) fn card_overlays(w: f32, h: f32, take_count: usize) -> (Option<[f32; 4]>, f32) {
    let layout = MovieLayout::compute(
        w,
        h,
        LayoutSpec {
            large: false,
            compare: false,
            take_count,
            audition: false,
            has_hours: false,
        },
    );
    (layout.takes.map(|b| b.rect), h - layout.controls_hot_y(h))
}

pub(super) fn movie(s: &Studio, t: Target, w: f32, h: f32, large: bool) -> El {
    let node = &s.session.board.nodes[&t.node];
    let clip = node.roll.clip(t.take).unwrap();
    let compare = !large && s.compare.is_some();
    let name = if compare {
        format!("{}-{}", t.node, t.take)
    } else {
        t.node.to_string()
    };
    let player = s.player_for(t);
    let selected = s.session.selected.contains(&t.node) && !compare;
    let r = if large { 0. } else { tone::radius::node(w, h) };
    let mut card = el()
        .key(format!("movie-{}-{}", t.node, t.take))
        .size(w, h)
        .fill(c(tone::MEDIA_TILE))
        .clip_rounded(r)
        .radius(r);
    if t.node == 3 && !large && s.probe.as_ref().is_some_and(probe::Probe::measuring) {
        card = card.on_layout(|s: &mut Studio, rect| {
            if let Some(probe) = &mut s.probe {
                probe.card_bounds(rect);
            }
        });
    }
    let missing = s.missing.contains(&clip.file);
    let failure = player.and_then(|p| {
        if let PlayerState::Failed(e) = p.state() {
            Some(e)
        } else {
            None
        }
    });
    #[cfg(any(target_os = "linux", test))]
    let failure = failure.or_else(|| {
        s.linux_start
            .timed_out(t)
            .then(|| linux_start::MESSAGE.to_owned())
    });
    let unavailable = missing || failure.is_some();

    let len = player
        .and_then(|p| p.duration())
        .unwrap_or(clip.duration)
        .max(0.001);
    let with_hours = len >= 3600.;
    let is_audition = !compare && node.roll.main().is_some_and(|main| main.id != t.take);
    let layout = MovieLayout::compute(
        w,
        h,
        LayoutSpec {
            large,
            compare,
            take_count: node.roll.len(),
            audition: is_audition,
            has_hours: with_hours,
        },
    );

    if !unavailable {
        // Keep the same opaque backing while the compositor uploads a new
        // surface. The decoder can publish a PTS one paint before its texture
        // is drawable, particularly on Windows when the pipeline is cold.
        if let Some(cover) = s.video_poster(clip) {
            card = card.child(
                el().key(format!("cover-{name}"))
                    .size(w, h)
                    .absolute(0., 0.)
                    .pixels_fit(&cover, SurfaceFit::Fit),
            );
        } else if w >= 90. && h >= 54. {
            let (msg, size) = if w >= 160. && h >= 90. {
                ("正在准备预览", 12.5)
            } else {
                ("准备预览…", 11.)
            };
            card = card.child(
                el().size(w, h)
                    .absolute(0., 0.)
                    .center()
                    .child(label(msg, size, tone::MEDIA_DIM).single_line()),
            );
        }
        if let Some(p) = player {
            card = card.child(
                s.video_element(
                    p,
                    el().key(format!("footage-{name}"))
                        .size(w, h)
                        .absolute(0., 0.),
                ),
            );
        }
        let surface = el()
            .key(format!("play-{name}"))
            .size(w, h)
            .absolute(0., 0.)
            .role("button")
            .focusable(large || compare)
            .label(if layout.clickable_body {
                "播放或暂停"
            } else {
                "视频缩略图"
            })
            .cursor(if layout.clickable_body {
                Cursor::Pointer
            } else {
                Cursor::Default
            });
        card = card.child(if large || compare {
            surface.on_press(move |s: &mut Studio, tx: &mut Tx| {
                tx.instant();
                s.play(t);
            })
        } else if layout.clickable_body {
            surface.on_drag(move |s: &mut Studio, d, tx| s.drag_movie(t, d, tx))
        } else {
            surface.on_drag(move |s: &mut Studio, d, tx| s.drag_node(t.node, d, tx))
        });
        if player.is_some() {
            let hot_y = layout.controls_hot_y(h);
            card = card.on_pointer_move_local(move |s: &mut Studio, p, tx| {
                let near = p.y >= hot_y;
                if s.controls_dimmed || s.pointer_on_controls != near {
                    tx.instant();
                } else {
                    tx.live_only();
                }
                s.show_controls(near);
            });
        }
        if !large {
            let allow_hover_preview = layout.clickable_body;
            card = card.on_hover_change(move |s: &mut Studio, inside, tx| {
                // Only the isolated color probe drives its own hover and click.
                if s.probe.as_ref().is_some_and(probe::Probe::measuring) {
                    return;
                }
                if inside {
                    s.over = Some(t);
                    if allow_hover_preview && !s.moving_nodes() {
                        s.deck.hover(t, s.now());
                        tx.wake_after(Duration::from_millis(168));
                    }
                    tx.instant();
                } else {
                    if s.deck.active() == Some(t) {
                        s.pointer_on_controls = false;
                    }
                    if s.over == Some(t) {
                        s.over = None;
                    }
                    let previous = s.deck.active();
                    s.deck.leave(t);
                    if previous != s.deck.active() {
                        s.reconcile();
                    }
                    tx.instant();
                }
            });
        }
    }

    if !large && !compare && node.roll.len() > 1 && layout.takes.is_some() {
        // Only warm the first alternative of the focused card. Its first
        // paint in the comparison should not race a file read or upload.
        if (s.over == Some(t) || s.session.selected.as_slice() == [t.node])
            && let Some(other) = node.roll.iter().find(|c| c.id != t.take)
        {
            s.warm_candidate(other);
        }
    }

    if unavailable {
        card = card.child(fallback::overlay(
            t,
            &name,
            w,
            h,
            large,
            compare,
            layout.tier,
            layout.takes,
            missing,
            failure,
        ));
        if let Some(badge) = layout.takes {
            card = card.child(takes_pill(t, node.roll.len(), badge, false));
        }
        return card;
    }

    if let Some(aud) = layout.audition {
        card = card.child(audition_badge(&name, aud));
    }
    let active_chrome = large || player.is_some() || s.over == Some(t) || selected;
    if let Some(badge) = layout.takes {
        let quiet = !active_chrome && s.shell.work.stage.on_canvas();
        card = card.child(takes_pill(t, node.roll.len(), badge, quiet));
    }
    if !active_chrome || layout.controls.is_none() {
        if player.is_none()
            && let Some(mark) = layout.play_mark
        {
            card = card.child(play_mark_el(&name, mark));
        }
        return card;
    }

    let ctrl = layout.controls.unwrap();
    card.child(transport_bar(s, t, &name, large, player, len, ctrl))
}
