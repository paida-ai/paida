//! Interactive audio canvas card with real waveform scrubbing, transport
//! controls, status/error plates, and strict pointer/wheel isolation.
use crate::{
    AudioAction, AudioAssetView, AudioHost, AudioNodeView, AudioPlayState, AudioStatus,
    AudioTarget, format_time_ms, resample_peaks, retry_playback, toggle_playback,
};
use paida_ui::{
    Window,
    appearance::Elevation,
    controls::{self as kit, Style},
    glyph::icon,
    paint::{c, label},
    tokens::{self as tone, font, radius, space},
};
use rune::{Cursor, Drag, El, Phase, Shape, Tx, canvas, col, el, row};

/// Compact fallback card rendered when zoom makes full controls too small.
pub fn compact_card_view(node: &AudioNodeView, nw: f32, nh: f32) -> El {
    let tint = match &node.status {
        AudioStatus::Error(_) => tone::DANGER,
        AudioStatus::Generating { .. } | AudioStatus::Importing => tone::BLUE,
        AudioStatus::NeedsReconcile { .. } => tone::WARNING,
        AudioStatus::Ready => tone::TAGS[0],
        AudioStatus::Empty => tone::SUBTLE,
    };
    let r = radius::node(nw, nh);
    let mut card = el()
        .key(format!("node-body-{}", node.id))
        .size(nw, nh)
        .radius(r)
        .clip_rounded(r)
        .fill(c(tone::CANVAS_CARD))
        .border(space::HAIR, c(tone::EDGE));
    if nw >= 18. && nh >= 9. {
        if let Some(asset) = &node.asset {
            let pitch = (nh * 0.06).clamp(1.5, 4.);
            let bars = ((nw * 0.88) / pitch).floor().clamp(4., 96.) as usize;
            let step = nw * 0.88 / bars as f32;
            let mut wave = Shape::new();
            for (i, amp) in resample_peaks(&asset.peaks, bars).into_iter().enumerate() {
                let h = (nh * 0.7 * amp).max(nh * 0.08);
                let x = nw * 0.06 + (i as f32 + 0.22) * step;
                wave = wave.rounded_rect([x, (nh - h) * 0.5, step * 0.56, h], step * 0.28, c(tint));
            }
            card = card.child(
                canvas(wave)
                    .key(format!("audio-preview-{}", node.id))
                    .size(nw, nh),
            );
        } else {
            card = card
                .center()
                .child(icon("wave", (nh * 0.6).min(space::XL), tint));
        }
    }
    card
}

/// Renders the interactive `Kind::Audio` node card on the canvas.
/// Consumes clicks and wheel events on waveform/transport controls so canvas
/// pan/zoom and node dragging never interfere with playback scrubbing.
pub fn card_view<H: AudioHost + Window + 'static>(
    host: &H,
    node: &AudioNodeView,
    nw: f32,
    nh: f32,
    on_drag: impl Fn(&mut H, &mut Drag, &mut Tx) + 'static,
    on_menu: impl Fn(&mut H, [f32; 2], &mut Tx) + 'static,
) -> El {
    if nw < 140. || nh < 72. {
        return compact_card_view(node, nw, nh)
            .on_drag(on_drag)
            .on_secondary_press_local(move |h: &mut H, p, tx| on_menu(h, [p.x, p.y], tx));
    }

    let id = node.id;
    let engine = host.audio_engine();
    let asset = node.asset.as_ref();
    let play_state = asset
        .map(|a| engine.state_for(id, a.id))
        .unwrap_or(AudioPlayState::Idle);
    let playback_err = match &play_state {
        AudioPlayState::Failed(msg) => Some(msg.as_str()),
        _ => None,
    };
    let status_err = match &node.status {
        AudioStatus::Error(msg) => Some(msg.as_str()),
        _ => playback_err,
    };
    let is_playing = matches!(play_state, AudioPlayState::Playing);
    let muted = engine.muted();
    let tight = nh < 104. || nw < 220.;
    let pad_x = if tight { 8. } else { 12. };

    let border_tone = if status_err.is_some() {
        tone::DANGER
    } else if is_playing {
        tone::BLUE
    } else if node.selected {
        tone::EDGE_STRONG
    } else {
        tone::EDGE
    };

    let mut card = el()
        .key(format!("node-body-{id}"))
        .size(nw, nh)
        .radius(radius::node(nw, nh))
        .clip_rounded(radius::node(nw, nh))
        .fill(c(tone::CANVAS_CARD))
        .border(1., c(border_tone))
        .elevation(tone::BUTTON_SHADOW)
        // Keep node drag & context menu on a background sibling (matching `movie.rs`)
        // so child transport buttons and waveform scrubbers always receive clicks directly.
        .child(
            el().key(format!("audio-drag-{id}"))
                .size(nw, nh)
                .absolute(0., 0.)
                .on_drag(on_drag)
                .on_secondary_press_local(move |h: &mut H, p, tx| on_menu(h, [p.x, p.y], tx)),
        );

    let badge_text = match &node.status {
        AudioStatus::Importing => Some(("导入中".to_owned(), tone::BLUE)),
        AudioStatus::Generating { count, percent } => {
            let txt = if let Some(p) = percent {
                if *count > 1 {
                    format!("生成中 {count} · {p}%")
                } else {
                    format!("生成中 {p}%")
                }
            } else if *count > 1 {
                format!("生成中 {count}")
            } else {
                "生成中".into()
            };
            Some((txt, tone::BLUE))
        }
        AudioStatus::NeedsReconcile { count } => Some((format!("待核对 {count}"), tone::WARNING)),
        AudioStatus::Error(_) => Some(("异常".into(), tone::DANGER)),
        AudioStatus::Ready | AudioStatus::Empty => asset.map(|a| {
            let tag = a
                .capability
                .map(|cap| format!("{} · {}", cap.label(), format_time_ms(a.duration_ms)))
                .unwrap_or_else(|| format_time_ms(a.duration_ms));
            (tag, tone::MUTED)
        }),
    };

    // Empty audio card (no imported/generated asset and no error): stay as calm
    // and uncluttered as Image/Video/Text empty cards — the node title already
    // sits in `handle-{id}` above and generation lives in the bottom composer.
    if asset.is_none() && status_err.is_none() {
        let wave_w = (nw - pad_x * 2.).max(40.);
        let wave_h = (nh - 16.).max(44.);
        card = card.child(
            empty_waveform(id, &node.status, &node.prompt, wave_w, wave_h).absolute(pad_x, 8.),
        );
        if let Some((btext, bcolor)) = badge_text {
            card = card.child(status_badge(btext, bcolor, nw, pad_x));
        }
        if matches!(node.status, AudioStatus::Generating { .. }) {
            card = card.child(
                kit::tool::<H>(
                    format!("audio-cancel-{id}"),
                    "close",
                    "取消生成",
                    24.,
                    24.,
                    Style::Plain,
                    move |h: &mut H, _| h.on_audio_action(AudioAction::CancelGeneration(id)),
                )
                .absolute(nw - pad_x - 24., nh - 30.),
            );
        } else if matches!(node.status, AudioStatus::NeedsReconcile { .. }) {
            card = card.child(
                kit::tool::<H>(
                    format!("audio-reconcile-{id}"),
                    "task",
                    "查看待核对任务",
                    24.,
                    24.,
                    Style::Plain,
                    move |h: &mut H, _| h.on_audio_action(AudioAction::OpenReconcile(id)),
                )
                .absolute(nw - pad_x - 24., nh - 30.),
            );
        }
        return card;
    }

    let footer_h = if tight { 28. } else { 32. };
    let top_pad = if badge_text.is_some() { 26. } else { 8. };
    let wave_h = (nh - top_pad - footer_h - if tight { 4. } else { 8. }).max(26.);
    let wave_w = (nw - pad_x * 2.).max(40.);

    // Optional compact capability/status badge (never repeating the node title).
    if let Some((btext, bcolor)) = badge_text {
        let cap_glyph = asset
            .and_then(|a| a.capability)
            .map_or("wave", |cap| cap.glyph());
        card = card
            .child(
                icon(
                    cap_glyph,
                    13.,
                    if status_err.is_some() {
                        tone::DANGER
                    } else if is_playing {
                        tone::BLUE
                    } else {
                        tone::TAGS[0]
                    },
                )
                .absolute(pad_x, 7.),
            )
            .child(status_badge(btext, bcolor, nw, pad_x));
    }

    // Middle interactive waveform / error plate (always consumes wheel events).
    let middle = if let Some(err) = status_err {
        error_waveform(id, err, wave_w, wave_h)
    } else if let Some(a) = asset {
        let progress = engine.progress_ratio(id, a.id, a.duration_ms);
        let hover = engine.hover_ratio(id, a.id);
        let busy = matches!(
            node.status,
            AudioStatus::Importing | AudioStatus::Generating { .. }
        );
        interactive_waveform(
            host, id, a, wave_w, wave_h, progress, hover, is_playing, busy,
        )
    } else {
        empty_waveform(id, &node.status, &node.prompt, wave_w, wave_h)
    };
    card = card.child(middle.absolute(pad_x, top_pad));

    // Bottom transport bar (always consumes wheel events).
    let footer_y = nh - footer_h - if tight { 2. } else { 4. };
    let footer = transport_bar::<H>(
        id,
        asset,
        &node.status,
        status_err.is_some(),
        is_playing,
        muted,
        asset
            .map(|a| engine.position_ms(id, a.id, a.duration_ms))
            .unwrap_or(0),
        nw - pad_x * 2.,
        footer_h,
        tight,
    );
    card = card.child(footer.absolute(pad_x, footer_y));
    card
}

fn status_badge(btext: String, bcolor: tone::Swatch, nw: f32, pad_x: f32) -> El {
    let badge_w = (btext.chars().count() as f32 * 8.2 + 12.).min(nw * 0.56);
    let mut badge = el()
        .size(badge_w, 18.)
        .radius(radius::SMALL)
        .center()
        .absolute(nw - pad_x - badge_w, 5.);
    if bcolor == tone::WARNING {
        badge = badge.fill(c(tone::WARNING_BG));
    } else if bcolor == tone::DANGER {
        badge = badge.fill(c(tone::DANGER_BG));
    } else if bcolor == tone::BLUE {
        badge = badge.fill(c(tone::ACCENT_SOFT));
    } else {
        badge = badge.fill(c(tone::CARD));
    }
    badge.child(
        label(btext, font::DETAIL, bcolor)
            .max_w((badge_w - 6.).max(16.))
            .single_line()
            .truncate(),
    )
}

fn empty_waveform(node_id: u64, status: &AudioStatus, prompt: &str, w: f32, h: f32) -> El {
    let hint_text = match status {
        AudioStatus::Importing => "正在导入音频…",
        AudioStatus::Generating { .. } => "正在生成音频…",
        AudioStatus::NeedsReconcile { .. } => "存在待核对任务，请打开任务中心",
        _ if !prompt.trim().is_empty() => prompt.trim(),
        _ => "拖入音频文件或点击下方生成",
    };
    let active = matches!(
        status,
        AudioStatus::Importing | AudioStatus::Generating { .. }
    );
    let mut wave = Shape::new();
    let count = ((w / 7.).floor() as usize).clamp(10, 44);
    let step = w / count as f32;
    let mid = h * 0.5;
    for i in 0..count {
        let phase = (i as f32 * 0.65).sin().abs() * 0.65 + (i as f32 * 0.25).cos().abs() * 0.35;
        let bh = if active {
            (h * (0.14 + phase * 0.36)).max(4.)
        } else {
            (h * (0.06 + phase * 0.14)).max(3.)
        };
        let x = i as f32 * step + (step - 2.5).max(0.) * 0.5;
        let tint = if active {
            c(tone::BLUE).alpha(0.28)
        } else {
            c(tone::EDGE_STRONG).alpha(0.28)
        };
        wave = wave.rounded_rect([x, mid - bh * 0.5, 2.5, bh], 1.25, tint);
    }
    el().key(format!("audio-wave-empty-{node_id}"))
        .size(w, h)
        .radius(radius::SMALL)
        .on_wheel_any(|_, _| true)
        .child(canvas(wave).size(w, h).absolute(0., 0.))
        .child(
            col()
                .size(w - 16., h)
                .absolute(8., 0.)
                .center()
                .gap(space::XS)
                .child(icon(
                    "wave",
                    22.,
                    if active { tone::BLUE } else { tone::TAGS[0] },
                ))
                .child(
                    label(hint_text, font::CAPTION, tone::MUTED)
                        .max_w((w - 20.).max(24.))
                        .single_line()
                        .truncate_fade(),
                ),
        )
}

fn error_waveform(node_id: u64, err: &str, w: f32, h: f32) -> El {
    let mut wave = Shape::new();
    let mid = h * 0.5;
    let count = ((w / 8.).floor() as usize).clamp(6, 42);
    let step = w / count as f32;
    for i in 0..count {
        let x = i as f32 * step + 1.;
        wave = wave.rounded_rect(
            [x, mid - 1., (step - 3.).max(2.), 2.],
            1.,
            c(tone::DANGER).alpha(0.45),
        );
    }
    el().key(format!("audio-wave-error-{node_id}"))
        .size(w, h)
        .radius(radius::SMALL)
        .fill(c(tone::DANGER_BG))
        .border(1., c(tone::DANGER).alpha(0.4))
        .on_wheel_any(|_, _| true)
        .child(canvas(wave).size(w, h).absolute(0., 0.))
        .child(
            row()
                .size(w - 12., h)
                .absolute(6., 0.)
                .center()
                .gap(4.)
                .child(icon("warning", 13., tone::DANGER))
                .child(
                    label(err, font::DETAIL, tone::DANGER)
                        .max_w((w - 38.).max(24.))
                        .single_line()
                        .truncate_fade(),
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn interactive_waveform<H: AudioHost + Window + 'static>(
    _host: &H,
    node_id: u64,
    asset: &AudioAssetView,
    w: f32,
    h: f32,
    progress: f32,
    hover: Option<f32>,
    is_playing: bool,
    busy: bool,
) -> El {
    let asset_id = asset.id;
    let duration_ms = asset.duration_ms;
    let bar_pitch = 4.5_f32;
    let bar_w = 2.5_f32;
    let bars = ((w - 8.) / bar_pitch).floor().clamp(8., 96.) as usize;
    let samples = resample_peaks(&asset.peaks, bars);
    let step = (w - 8.) / bars as f32;
    let mid = h * 0.5;
    let max_bar_h = (h - 8.).max(8.);

    let mut shape = Shape::new();
    let play_x = 4. + (w - 8.) * progress.clamp(0., 1.);
    for (i, amp) in samples.iter().enumerate() {
        let bx = 4. + i as f32 * step + (step - bar_w).max(0.) * 0.5;
        let bh = (max_bar_h * amp).max(3.);
        let played = bx + bar_w * 0.5 <= play_x;
        let tint = if played {
            c(tone::BLUE).alpha(if is_playing { 0.96 } else { 0.85 })
        } else if busy {
            c(tone::SUBTLE).alpha(0.42)
        } else {
            c(tone::SUBTLE).alpha(0.68)
        };
        shape = shape.rounded_rect([bx, mid - bh * 0.5, bar_w, bh], bar_w * 0.5, tint);
    }
    if let Some(hr) = hover {
        let hx = 4. + (w - 8.) * hr.clamp(0., 1.);
        shape = shape.rect(
            [hx - 0.5, 2., 1., (h - 4.).max(4.)],
            c(tone::MUTED).alpha(0.65),
        );
    }
    shape = shape.rounded_rect(
        [play_x - 1., 1., 2., (h - 2.).max(6.)],
        1.,
        c(if is_playing { tone::INK } else { tone::BLUE }),
    );

    let pct_text = format!(
        "波形进度 {} / {}",
        format_time_ms(((duration_ms as f64) * f64::from(progress)).round() as u64),
        format_time_ms(duration_ms)
    );
    el().key(format!("audio-wave-{node_id}"))
        .role("slider")
        .label(pct_text)
        .size(w, h)
        .radius(radius::SMALL)
        .fill(c(tone::CARD))
        .border(1., c(tone::EDGE_SOFT))
        .cursor(Cursor::Pointer)
        .child(canvas(shape).size(w, h).absolute(0., 0.))
        .on_wheel_any(|_, _| true)
        .on_hover_change(move |h: &mut H, over, tx| {
            if !over {
                h.audio_engine_mut().set_hover(node_id, asset_id, None);
                tx.instant();
            }
        })
        .on_pointer_move_local(move |h: &mut H, p, tx| {
            let ratio = ((p.x - 4.) / (p.w - 8.).max(1.)).clamp(0., 1.);
            h.audio_engine_mut()
                .set_hover(node_id, asset_id, Some(ratio));
            tx.instant();
        })
        .on_drag(move |h: &mut H, d, tx| {
            let ratio = ((d.x - 4.) / (d.w - 8.).max(1.)).clamp(0., 1.);
            let Some(path) = h.resolve_audio_path(node_id, asset_id) else {
                h.audio_engine_mut()
                    .record_error(node_id, asset_id, "找不到该音频文件");
                tx.instant();
                return;
            };
            let target = AudioTarget {
                node_id,
                asset_id,
                path,
            };
            let waker = h.audio_waker();
            match d.phase {
                Phase::Down => {
                    h.stop_competing_media();
                    h.audio_engine_mut()
                        .begin_scrub(target, duration_ms, ratio, waker);
                }
                Phase::Move => {
                    h.audio_engine_mut()
                        .move_scrub(target, duration_ms, ratio, waker);
                }
                Phase::Up => {
                    h.audio_engine_mut().end_scrub(
                        target,
                        duration_ms,
                        ratio,
                        d.cancelled(),
                        waker,
                    );
                }
            }
            tx.instant();
        })
}

#[allow(clippy::too_many_arguments)]
fn transport_bar<H: AudioHost + Window + 'static>(
    node_id: u64,
    asset: Option<&AudioAssetView>,
    status: &AudioStatus,
    has_err: bool,
    is_playing: bool,
    muted: bool,
    pos_ms: u64,
    w: f32,
    h: f32,
    tight: bool,
) -> El {
    let btn_s = if tight { 24. } else { 26. };
    let mut bar = row()
        .key(format!("audio-transport-{node_id}"))
        .size(w, h)
        .items_center()
        .gap(if tight { 2. } else { 4. })
        .on_wheel_any(|_, _| true);

    if let Some(a) = asset {
        let asset_id = a.id;
        let duration_ms = a.duration_ms;
        let play_btn = if has_err {
            kit::tool::<H>(
                format!("audio-retry-{node_id}"),
                "refresh",
                "重试加载音频",
                btn_s,
                btn_s,
                Style::Plain,
                move |h: &mut H, _| retry_playback(h, node_id, asset_id, duration_ms),
            )
        } else {
            kit::tool::<H>(
                format!("audio-play-{node_id}"),
                if is_playing { "pause" } else { "play" },
                if is_playing {
                    "暂停播放"
                } else {
                    "播放音频"
                },
                btn_s,
                btn_s,
                if is_playing {
                    Style::Selected
                } else {
                    Style::Plain
                },
                move |h: &mut H, _| toggle_playback(h, node_id, asset_id, duration_ms),
            )
        };
        bar = bar.child(play_btn);

        if w >= 180. {
            bar = bar.child(kit::tool::<H>(
                format!("audio-mute-{node_id}"),
                if muted { "mute" } else { "volume" },
                if muted { "取消静音" } else { "静音" },
                btn_s,
                btn_s,
                if muted { Style::Selected } else { Style::Plain },
                |h: &mut H, _| {
                    h.audio_engine_mut().toggle_mute();
                    h.emit(paida_kernel::HostEvent::RequestRedraw);
                },
            ));
        }

        if w >= 210. {
            bar = bar.child(
                label(
                    format!(
                        "{} / {}",
                        format_time_ms(pos_ms),
                        format_time_ms(duration_ms)
                    ),
                    font::DETAIL,
                    tone::MUTED,
                )
                .single_line(),
            );
        }
    } else if matches!(status, AudioStatus::Generating { .. }) {
        bar = bar.child(kit::tool::<H>(
            format!("audio-cancel-{node_id}"),
            "close",
            "取消生成",
            btn_s,
            btn_s,
            Style::Plain,
            move |h: &mut H, _| h.on_audio_action(AudioAction::CancelGeneration(node_id)),
        ));
    } else {
        bar = bar.child(kit::tool::<H>(
            format!("audio-import-{node_id}"),
            "import",
            "导入音频文件",
            btn_s,
            btn_s,
            Style::Plain,
            move |h: &mut H, _| h.on_audio_action(AudioAction::ImportInto(node_id)),
        ));
    }

    // Spacer + trailing action icons (Generate / Export / Reveal).
    let right_count = if asset.is_some() {
        if w >= 260. { 3 } else { 2 }
    } else if matches!(status, AudioStatus::NeedsReconcile { .. }) {
        2
    } else {
        1
    };
    let trailing_w = right_count as f32 * (btn_s + if tight { 2. } else { 4. });
    let used_left = match asset {
        Some(_) if w >= 210. => btn_s * 2. + 84.,
        Some(_) if w >= 180. => btn_s * 2. + 8.,
        _ => btn_s + 4.,
    };
    let gap_w = (w - used_left - trailing_w).max(2.);
    bar = bar.child(el().size(gap_w, 1.));

    if matches!(status, AudioStatus::NeedsReconcile { .. }) {
        bar = bar.child(kit::tool::<H>(
            format!("audio-reconcile-{node_id}"),
            "task",
            "查看待核对任务",
            btn_s,
            btn_s,
            Style::Plain,
            move |h: &mut H, _| h.on_audio_action(AudioAction::OpenReconcile(node_id)),
        ));
    }
    bar = bar.child(kit::tool::<H>(
        format!("audio-gen-open-{node_id}"),
        "sparkle",
        "打开音频参数",
        btn_s,
        btn_s,
        if matches!(
            status,
            AudioStatus::Generating { .. } | AudioStatus::Importing
        ) {
            Style::Disabled
        } else {
            Style::Plain
        },
        move |h: &mut H, _| h.on_audio_action(AudioAction::OpenGeneration(node_id)),
    ));
    if asset.is_some() {
        if w >= 260. {
            bar = bar.child(kit::tool::<H>(
                format!("audio-reveal-{node_id}"),
                "folder",
                "在文件夹中显示 WAV",
                btn_s,
                btn_s,
                Style::Plain,
                move |h: &mut H, _| h.on_audio_action(AudioAction::Reveal(node_id)),
            ));
        }
        bar = bar.child(kit::tool::<H>(
            format!("audio-export-{node_id}"),
            "export",
            "导出 WAV 音频",
            btn_s,
            btn_s,
            Style::Plain,
            move |h: &mut H, _| h.on_audio_action(AudioAction::Export(node_id)),
        ));
    }
    bar
}
