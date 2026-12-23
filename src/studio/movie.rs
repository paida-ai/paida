use super::controls::glyph;
use super::*;
use rune::{col, row};

fn action(key: impl Into<String>, title: &str, w: f32, act: impl Fn(&mut Studio) + 'static) -> El {
    let key = key.into();
    let controller = row()
        .key(key.clone())
        .button_role()
        .focus_ring(1.5, 1., c(tone::ON_MEDIA))
        .label(title.to_owned())
        .size(w, 32.)
        .center()
        .gap(6.)
        .cursor(Cursor::Pointer)
        .radius(17.)
        .fill(c(tone::MEDIA).alpha(0.66))
        .hover(c(tone::MEDIA).alpha(0.93))
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            tx.instant();
            s.shell.clear_hints();
            s.show_controls(false);
            act(s);
        });
    paida_ui::hint::<Studio>(controller, &key, title)
}
fn code(t: f64) -> String {
    let d = t.floor() as u32;
    format!("{:02}:{:02}", d / 60, d % 60)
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
    let r = if large {
        0.
    } else {
        (w * 0.025).clamp(5., 13.)
    };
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
        } else if w >= 135. && h >= 84. {
            card = card.child(el().size(w, h).absolute(0., 0.).center().child(label(
                "正在准备预览",
                13.,
                tone::MEDIA_DIM,
            )));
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
            .label("播放或暂停")
            .cursor(Cursor::Pointer);
        card = card.child(if large || compare {
            surface.on_press(move |s: &mut Studio, tx: &mut Tx| {
                tx.instant();
                s.play(t);
            })
        } else {
            surface.on_drag(move |s: &mut Studio, d, tx| s.drag_movie(t, d, tx))
        });
        if player.is_some() {
            card = card.on_pointer_move_local(move |s: &mut Studio, p, tx| {
                if s.controls_dimmed {
                    tx.instant();
                } else {
                    tx.live_only();
                }
                s.show_controls(p.y >= h - 62.);
            });
        }
        if !large {
            card = card.on_hover_change(move |s: &mut Studio, inside, tx| {
                // Only the isolated color probe drives its own hover and click.
                if s.probe.as_ref().is_some_and(probe::Probe::measuring) {
                    return;
                }
                if inside {
                    s.over = Some(t);
                    if !s.moving_nodes() {
                        s.deck.hover(t, s.now());
                        tx.wake_after(Duration::from_millis(168));
                    }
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
                }
            });
        }
    }
    if w < 135. || h < 84. {
        return card;
    }
    if !compare && node.roll.main().is_some_and(|main| main.id != t.take) {
        let badge =
            paida_ui::paint::center("候选预览", tone::font::CAPTION, tone::ON_MEDIA, 76., 25.)
                .key(format!("audition-{name}"))
                .radius(tone::radius::ELEMENT)
                .fill(c(tone::MEDIA).alpha(0.68));
        card = card.child(badge.absolute(tone::space::XS, tone::space::XS));
    }
    if !large && !compare && node.roll.len() > 1 {
        // Only warm the first alternative of the focused card. Its first
        // paint in the comparison should not race a file read or upload.
        if (s.over == Some(t) || s.session.selected.as_slice() == [t.node])
            && let Some(other) = node.roll.iter().find(|c| c.id != t.take)
        {
            s.warm_candidate(other);
        }
        card = card.child(
            action(
                format!("open-history-{}", t.node),
                "展开视频候选",
                51.,
                move |s| {
                    s.compare = Some((t.node, 0));
                    s.deck.stop();
                    s.reconcile();
                },
            )
            .radius(9.)
            .child(label(node.roll.len().to_string(), 14., tone::ON_MEDIA))
            .child(glyph("down", 14., tone::ON_MEDIA))
            .absolute(w - 62., 11.),
        );
    }
    if unavailable {
        let why = if missing {
            "视频文件缺失"
        } else if cfg!(target_os = "linux")
            && failure.as_ref().is_some_and(|e| {
                let e = e.to_lowercase();
                e.contains("plugin") || e.contains("gstreamer") || e.contains("decoder")
            })
        {
            if cfg!(feature = "bundled-media") {
                "内置解码组件异常，请重新安装拍嗒"
            } else {
                "请检查 GStreamer 解码插件"
            }
        } else {
            "视频解码失败"
        };
        let mut message = col()
            .key(format!("missing-{name}"))
            .size(w, h)
            .center()
            .gap(9.)
            .child(label(why, 15., tone::ON_MEDIA));
        if let Some(error) = failure {
            message = message.child(
                label(
                    error.chars().take(46).collect::<String>(),
                    12.,
                    tone::MEDIA_DIM,
                )
                .truncate(),
            );
        }
        let buttons = row()
            .gap(8.)
            .child(button(
                format!("retry-{name}"),
                "重新检查",
                86.,
                move |s| s.retry(t),
            ))
            .child(
                el().key(format!("relink-{name}"))
                    .button_role()
                    .label("导入新候选")
                    .size(110., 30.)
                    .center()
                    .fill(c(tone::MEDIA_BUTTON))
                    .radius(8.)
                    .cursor(Cursor::Pointer)
                    .child(label("导入新候选", 13., tone::ON_MEDIA))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| s.pick(Some(t.node), tx)),
            );
        message = message.child(buttons);
        if large {
            message = message.child(button("collapse", "返回", 72., |s| s.deck.collapse()));
        }
        return card.child(message.absolute(0., 0.));
    }
    if player.is_none() && s.over != Some(t) && !selected && !large {
        return card.child(
            el().size(42., 42.)
                .radius(21.)
                .center()
                .fill(c(tone::SHADE).alpha(0.32))
                .child(glyph("play", 22., tone::ON_MEDIA))
                .absolute(w / 2. - 21., h / 2. - 21.),
        );
    }
    let len = player
        .and_then(|p| p.duration())
        .unwrap_or(clip.duration)
        .max(0.001);
    let at = player
        .map(|p| s.scrub.unwrap_or_else(|| p.time()))
        .unwrap_or(0.);
    let playing = player.is_some_and(|p| p.is_playing());
    let tiny = w < 236.;
    let mut controls = el()
        .key(format!("controls-{name}"))
        .size(w, 72.)
        .absolute(0., h - 72.)
        .opacity(if player.is_some() && s.controls_dimmed && playing {
            0.10
        } else {
            1.
        })
        .child(
            el().size(w, 72.)
                .absolute(0., 0.)
                .gradient(c(tone::SHADE).alpha(0.), c(tone::SHADE).alpha(0.45)),
        );
    let mut toggle = action(
        format!("toggle-{name}"),
        if playing { "暂停" } else { "播放" },
        if tiny { 32. } else { 127. },
        move |s| s.play(t),
    )
    .child(glyph(
        if playing { "pause" } else { "play" },
        15.,
        tone::ON_MEDIA,
    ));
    if !tiny {
        toggle = toggle.child(label(
            format!("{}  /  {}", code(at), code(len)),
            12.5,
            tone::ON_MEDIA,
        ));
    }
    controls = controls.child(toggle.absolute(12., 26.));
    let sound = player.and_then(|p| p.has_sound());
    let quiet = s.deck.muted() || sound == Some(false);
    controls = controls.child(
        action(
            format!("mute-{name}"),
            if sound == Some(false) {
                "没有音轨"
            } else if quiet {
                "开启声音"
            } else {
                "静音"
            },
            32.,
            move |s| {
                if sound == Some(false) {
                    s.session.jobs.note("这个视频没有音轨");
                    return;
                }
                s.deck.silence(t);
                s.reconcile();
            },
        )
        .child(glyph(
            if quiet { "mute" } else { "speaker" },
            16.,
            if sound == Some(false) {
                tone::MEDIA_DIM
            } else {
                tone::ON_MEDIA
            },
        ))
        .absolute(w - 82., 26.),
    );
    controls = controls.child(
        action(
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
            32.,
            move |s| {
                if large {
                    s.deck.collapse()
                } else {
                    s.deck.enlarge(t);
                    s.reconcile();
                }
            },
        )
        .child(glyph(
            if large { "collapse" } else { "expand" },
            17.,
            tone::ON_MEDIA,
        ))
        .absolute(w - 43., 26.),
    );
    let progress = (at / len).clamp(0., 1.) as f32 * w;
    let mut scrub = el()
        .key(format!("scrub-{name}"))
        .role("slider")
        .label("播放进度")
        .range_value(at, 0., len)
        .range_step(1. / 24.)
        .on_set_value(move |s: &mut Studio, value, _| {
            s.deck.pause(t);
            s.reconcile();
            s.seek_media(t, value.clamp(0., len), false);
        })
        .size(w, 14.)
        .absolute(0., 58.)
        .cursor(Cursor::Pointer)
        .child(
            el().size(w, 3.)
                .absolute(0., 10.)
                .fill(c(tone::ON_MEDIA).alpha(0.33)),
        )
        .child(
            el().size(progress, 3.)
                .absolute(0., 10.)
                .fill(c(tone::ON_MEDIA)),
        )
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
            let position = (d.x / w).clamp(0., 1.) as f64 * len;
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
    if player.is_some() && s.scrub.is_some() {
        scrub = scrub.child(
            el().size(10., 10.)
                .radius(5.)
                .fill(c(tone::ON_MEDIA))
                .absolute((progress - 5.).clamp(0., w - 10.), 4.),
        );
    }
    card.child(controls.child(scrub))
}
