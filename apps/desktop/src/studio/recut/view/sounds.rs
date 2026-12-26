use super::*;
use paida_core::audio::AUDIO_EXTENSIONS;
use paida_feature_audio::resample_peaks;
use sound::{PAGE, list, long_enough, resolve};

fn item(s: &Studio, ed: &Editor, draft: &Draft, sound: Sound, w: f32, h: f32) -> El {
    let Some(asset) = resolve(s, sound) else {
        return el();
    };
    let Some(node) = s.board.get(sound.node) else {
        return el();
    };
    let picked = draft.sound == Some(sound);
    let playing = s.audio.engine.is_playing_asset(sound.node, sound.asset);
    let valid_length = long_enough(asset, &draft.timing);
    let short = if valid_length { "" } else { "过短 · " };
    let time = format!("{short}{:.2} s", asset.duration_ms as f64 / 1000.);
    let name = format!("选用环境声 · {} · {time}", node.title);
    let color = if picked { tone::BLUE } else { tone::INK };
    let bg = if picked {
        tone::TOOL.active
    } else {
        tone::ROW.normal
    };
    let unmute = s.audio.engine.muted() && !playing;
    let listen_w = if unmute { 78. } else { 54. };
    let hit_w = w - listen_w - space::XS;
    let key = format!("recut-sound-{}", sound.node);
    let mut tile = if ed.editable() {
        kit::action(key, name, hit_w, h, move |s: &mut Studio, _| {
            s.recut_pick_sound(sound)
        })
        .hover(c(if picked {
            tone::ACCENT_ACTIVE
        } else {
            tone::ROW.hover
        }))
        .press(c(tone::ROW.pressed))
    } else {
        el().size(hit_w, h)
            .role("button")
            .disabled(true)
            .label(name)
    }
    .radius(radius::CONTROL)
    .fill(c(bg))
    .checked(picked);
    let icon_y = 0.5 * (h - 14.);
    tile = tile.child(
        rect(space::XS, icon_y, 14., 14., 7., bg)
            .border(1., c(if picked { color } else { tone::MUTED })),
    );
    if picked {
        tile = tile.child(rect(space::XS + 3., icon_y + 3., 8., 8., 4., color));
    }
    let ascent = if h > 52. { space::XS } else { space::XXS };
    let time_w = if valid_length { 60. } else { 92. };
    let left = 30.;
    let wave_w = hit_w - left - space::XS;
    tile = tile
        .child(text(&node.title, font::BODY, color, wave_w - time_w).absolute(left, ascent))
        .child(
            center(
                time,
                font::CAPTION,
                if valid_length {
                    tone::SECONDARY
                } else {
                    tone::WARNING
                },
                time_w,
                18.,
            )
            .absolute(hit_w - time_w - 3., ascent),
        );
    let progress = s
        .audio
        .engine
        .progress_ratio(sound.node, sound.asset, asset.duration_ms);
    let bars = (wave_w / 4.).floor() as usize;
    let peaks = resample_peaks(&asset.peaks, bars);
    let height = (h - 22. - 2. * ascent).clamp(10., 22.);
    let cy = h - ascent - 0.5 * height;
    for (i, amp) in peaks.iter().enumerate() {
        let ink = if i as f32 / (bars as f32) < progress || picked {
            tone::BLUE
        } else {
            tone::MUTED
        };
        let bar_h = (amp * height).max(2.);
        tile = tile.child(rect(
            left + i as f32 * 4.,
            cy - bar_h * 0.5,
            2.,
            bar_h,
            1.,
            ink,
        ));
    }
    if progress > 0. {
        tile = tile.child(rect(
            left + progress * wave_w,
            cy - height * 0.5,
            1.5,
            height,
            0.,
            tone::INK,
        ));
    }
    let action = if playing {
        "暂停"
    } else if unmute {
        "开声试听"
    } else {
        "试听"
    };
    let listen = small(
        format!("recut-preview-{}", sound.node),
        action,
        listen_w,
        ed.editable(),
        move |s| s.recut_listen(sound, unmute),
    )
    .label(format!("{action} · {}", node.title));
    el().size(w, h)
        .child(tile)
        .child(listen.absolute(w - listen_w, (h - metrics::PROMPT_TOOL) * 0.5))
}

pub(super) fn view(s: &Studio, ed: &Editor, draft: &Draft, w: f32, h: f32) -> El {
    let options = list(s);
    let pages = options.len().div_ceil(PAGE).max(1);
    let page = ed.sound_page.min(pages - 1);
    let airy = h > 212.;
    let pad = if airy { space::LG } else { space::SM };
    let inner = w - 2. * pad;
    let enabled = ed.editable();
    let right = w - pad;
    let mut panel = el()
        .key("recut-sounds")
        .size(w, h)
        .radius(radius::TILE)
        .fill(c(tone::PANEL))
        .child(caption("替换环境声", font::LEAD, font::MEDIUM, tone::INK).absolute(pad, pad + 3.))
        .child(
            kit::button(
                "recut-import",
                "导入音频",
                86.,
                metrics::PROMPT_TOOL,
                false,
                enabled,
                Studio::recut_import_dialog,
            )
            .radius(radius::MENU)
            .absolute(right - 86., pad),
        );
    if enabled {
        panel = panel
            .accepts_extensions(&AUDIO_EXTENSIONS)
            .on_drop_rejected(Studio::recut_import)
            .on_drop_files(Studio::recut_import);
    }
    if pages > 1 {
        panel = panel
            .child(
                arrow(
                    "recut-sounds-prev",
                    "上一页环境声",
                    false,
                    enabled && page > 0,
                    move |s| {
                        s.stop_audio_playback();
                        if let Some(ed) = &mut s.recut {
                            ed.sound_page = page.saturating_sub(1);
                        }
                    },
                )
                .absolute(right - 198., pad),
            )
            .child(
                center(
                    format!("{} / {pages}", page + 1),
                    font::CAPTION,
                    tone::LESS,
                    46.,
                    metrics::PROMPT_TOOL,
                )
                .absolute(right - 170., pad),
            )
            .child(
                arrow(
                    "recut-sounds-next",
                    "下一页环境声",
                    true,
                    enabled && page + 1 < pages,
                    move |s| {
                        s.stop_audio_playback();
                        if let Some(ed) = &mut s.recut {
                            ed.sound_page = page + 1;
                        }
                    },
                )
                .absolute(right - 124., pad),
            );
    }
    if options.is_empty() {
        let min = draft.timing.seconds(draft.timing.frames);
        return panel
            .child(
                center(
                    "拖入音频，或选「导入音频」添加到画布",
                    font::BODY,
                    tone::SECONDARY,
                    inner,
                    24.,
                )
                .absolute(pad, h * 0.5 - 10.),
            )
            .child(
                center(
                    format!("需要至少 {min:.3} 秒有持续声音的音频"),
                    font::CAPTION,
                    tone::LESS,
                    inner,
                    20.,
                )
                .absolute(pad, h * 0.5 + 16.),
            );
    }
    let top = pad + metrics::PROMPT_TOOL + if airy { space::SM } else { space::XXS };
    let bottom = if airy { 28. } else { 0. };
    let step = (h - top - pad - bottom) / PAGE as f32;
    for (i, sound) in options
        .iter()
        .skip(page * PAGE)
        .take(PAGE)
        .copied()
        .enumerate()
    {
        panel = panel.child(
            item(s, ed, draft, sound, inner, step - space::XXS)
                .absolute(pad, top + i as f32 * step),
        );
    }
    if airy || options.len() == 1 {
        let note = if let Some(sound) = draft.sound
            && let Some(node) = s.board.get(sound.node)
            && let Some(asset) = resolve(s, sound)
        {
            if long_enough(asset, &draft.timing) {
                format!("已选 {}，从头铺满整段", node.title)
            } else {
                format!("{} 时长不足，请换一条音频", node.title)
            }
        } else {
            "可拖入新音频，试听不会改变选择。".into()
        };
        panel =
            panel.child(text(note, font::CAPTION, tone::LESS, inner).absolute(pad, h - pad - 18.));
    }
    panel
}
