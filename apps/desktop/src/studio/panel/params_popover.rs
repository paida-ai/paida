//! In-place upward-anchored parameter, duration, and audio-option popovers for
//! selected canvas nodes (Jimeng Screenshot 2 & video duration popover).
use super::composer::{resolve_audio, resolve_media};
use super::panel_backing;
use crate::canvas::{Kind, Node};
use crate::studio::controls::glyph;
use crate::studio::services::MediaConstraints;
use crate::studio::*;
use paida_feature_audio::AudioCapabilityKind;
use paida_ui::{appearance::Elevation, paint::caption};
use rune::{Cursor, col, row};

const DEFAULT_RATIOS: &[&str] = &["1:1", "9:16", "16:9", "3:4", "4:3", "2:3", "3:2"];
const DEFAULT_AUDIO_DURS: &[u32] = &[5, 8, 10, 15, 30];

pub(super) fn pop_y(py: f32, pop_h: f32, h: f32, top_safe: f32) -> f32 {
    let above = py - pop_h - 8.;
    if above >= top_safe {
        above
    } else {
        top_safe.min((h - pop_h - 8.).max(top_safe))
    }
}

fn ratio_glyph(ratio: Option<&str>, active: bool) -> El {
    let tone = if active { tone::INK } else { tone::LESS };
    let Some(r) = ratio else {
        return el().size(16., 16.).center().child(glyph("frame", 15., tone));
    };
    let (rw, rh) = match r {
        "1:1" => (12., 12.),
        "9:16" => (8., 14.),
        "16:9" => (15., 9.),
        "21:9" => (16., 7.5),
        "3:4" => (10., 13.),
        "4:3" => (13., 10.),
        "2:3" => (9., 13.5),
        "3:2" => (13.5, 9.),
        _ => (12., 10.),
    };
    el().size(16., 16.)
        .center()
        .child(el().size(rw, rh).radius(2.2).border(1.5, c(tone)))
}

fn derived_dimensions(
    ratio: Option<&str>,
    resolution: Option<&str>,
    fallback: Option<paida_generation::Dimensions>,
) -> Option<(u32, u32)> {
    let base: f32 = match resolution.map(|r| r.to_ascii_uppercase()).as_deref() {
        Some("4K") => 4096.,
        Some("2K") => 2048.,
        Some("1.5K") => 1536.,
        Some("1080P") => 1920.,
        Some("720P") => 1280.,
        Some("480P") => 854.,
        _ => {
            if let Some(sz) = fallback {
                return Some((sz.width, sz.height));
            }
            1280.
        }
    };
    let (rw, rh): (f32, f32) = match ratio {
        Some("1:1") => (1., 1.),
        Some("9:16") => (9., 16.),
        Some("16:9") => (16., 9.),
        Some("21:9") => (21., 9.),
        Some("3:4") => (3., 4.),
        Some("4:3") => (4., 3.),
        Some("2:3") => (2., 3.),
        Some("3:2") => (3., 2.),
        None if resolution.is_some() => (16., 9.),
        _ => return fallback.map(|sz| (sz.width, sz.height)),
    };
    let (w, h) = if rw >= rh {
        (base, (base * rh / rw).round())
    } else {
        ((base * rw / rh).round(), base)
    };
    Some(((w as u32 / 8) * 8, (h as u32 / 8) * 8))
}

pub(super) fn media_params_popover(
    s: &Studio,
    n: &Node,
    px: f32,
    anchor_y: f32,
    w: f32,
    h: f32,
    left_safe: f32,
    top_safe: f32,
) -> El {
    let id = n.id;
    let rm = resolve_media(s, n);
    let (legal_ratios, constrained) = rm
        .constraints
        .as_ref()
        .map(|mc| mc.legal_ratios(rm.tuple.seconds, rm.tuple.resolution.as_deref()))
        .unwrap_or_default();
    let ratio_list: Vec<String> = if constrained && !legal_ratios.is_empty() {
        legal_ratios.into_iter().take(7).collect()
    } else {
        DEFAULT_RATIOS.iter().map(|s| (*s).to_owned()).collect()
    };
    let res_list: Vec<String> = rm
        .constraints
        .as_ref()
        .map(|mc| mc.legal_resolutions(rm.tuple.seconds))
        .unwrap_or_default();
    let dims = derived_dimensions(
        rm.tuple.aspect_ratio.as_deref(),
        rm.tuple.resolution.as_deref(),
        rm.profile.and_then(|p| p.size),
    );
    let pending_v = s.session.jobs.generating_all(id).len() as u32;
    let max_count = if n.kind == Kind::Video {
        4u32.saturating_sub(pending_v).max(1)
    } else {
        1
    };

    let pop_w = 412_f32.min(w - left_safe - 12.);
    let inner_w = pop_w - 28.;
    let mut sections: Vec<(f32, El)> = Vec::new();

    let tile_count = (ratio_list.len() + 1).min(8);
    let tile_gap = 4.;
    let tile_w = ((inner_w - 8. - tile_gap * (tile_count.saturating_sub(1) as f32))
        / tile_count as f32)
        .clamp(36., 58.);
    let mut ratio_row = row()
        .size(inner_w, 56.)
        .padding(4.)
        .gap(tile_gap)
        .radius(tone::radius::CONTROL)
        .fill(c(tone::INPUT))
        .border(1., c(tone::EDGE_SOFT));
    for slot in 0..tile_count {
        let opt = if slot == 0 {
            None
        } else {
            ratio_list.get(slot - 1).cloned()
        };
        let active = rm.tuple.aspect_ratio == opt;
        let lbl = opt.clone().unwrap_or_else(|| "智能".to_owned());
        let val = opt.clone();
        ratio_row = ratio_row.child(
            col()
                .key(format!("node-ratio-{slot}"))
                .button_role()
                .label(format!("画面比例 {lbl}"))
                .size(tile_w, 48.)
                .center()
                .gap(4.)
                .radius(tone::radius::ELEMENT)
                .fill(c(if active {
                    tone::SELECTED
                } else {
                    tone::INPUT
                }))
                .border(
                    1.,
                    c(if active {
                        tone::EDGE_STRONG
                    } else {
                        tone::INPUT
                    }),
                )
                .hover(c(tone::ROW.hover))
                .cursor(Cursor::Pointer)
                .child(ratio_glyph(opt.as_deref(), active))
                .child(caption(
                    lbl,
                    tone::font::DETAIL,
                    if active {
                        tone::font::MEDIUM
                    } else {
                        tone::font::NORMAL
                    },
                    if active { tone::INK } else { tone::LESS },
                ))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.draft.prefs_mut(id).aspect_ratio = val.clone();
                    tx.instant();
                }),
        );
    }
    sections.push((
        78.,
        col()
            .size(inner_w, 78.)
            .gap(6.)
            .child(caption(
                "画面比例",
                tone::font::CAPTION,
                tone::font::NORMAL,
                tone::MUTED,
            ))
            .child(ratio_row),
    ));

    if !res_list.is_empty() {
        let count = res_list.len().min(5);
        let seg_w =
            ((inner_w - 8. - 4. * (count.saturating_sub(1) as f32)) / count as f32).max(52.);
        let mut res_row = row()
            .size(inner_w, 40.)
            .padding(4.)
            .gap(4.)
            .radius(tone::radius::CONTROL)
            .fill(c(tone::INPUT))
            .border(1., c(tone::EDGE_SOFT));
        for (i, res) in res_list.into_iter().take(count).enumerate() {
            let active = rm.tuple.resolution.as_deref() == Some(res.as_str());
            let val = res.clone();
            res_row = res_row.child(
                el().key(format!("node-res-{i}"))
                    .button_role()
                    .label(format!("分辨率 {res}"))
                    .size(seg_w, 32.)
                    .center()
                    .radius(tone::radius::ELEMENT)
                    .fill(c(if active {
                        tone::SELECTED
                    } else {
                        tone::INPUT
                    }))
                    .hover(c(tone::ROW.hover))
                    .cursor(Cursor::Pointer)
                    .child(caption(
                        res,
                        tone::font::CAPTION,
                        if active {
                            tone::font::MEDIUM
                        } else {
                            tone::font::NORMAL
                        },
                        if active { tone::INK } else { tone::LESS },
                    ))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        s.draft.prefs_mut(id).resolution = Some(val.clone());
                        tx.instant();
                    }),
            );
        }
        sections.push((
            62.,
            col()
                .size(inner_w, 62.)
                .gap(6.)
                .child(caption(
                    "分辨率",
                    tone::font::CAPTION,
                    tone::font::NORMAL,
                    tone::MUTED,
                ))
                .child(res_row),
        ));
    }

    if let Some((dw, dh)) = dims {
        let box_w = (inner_w - 30.) * 0.5;
        let dim_box = |axis: &'static str, v: u32| {
            row()
                .size(box_w, 34.)
                .px(10.)
                .items_center()
                .radius(tone::radius::ELEMENT)
                .fill(c(tone::INPUT))
                .border(1., c(tone::EDGE_SOFT))
                .child(caption(
                    axis,
                    tone::font::CAPTION,
                    tone::font::NORMAL,
                    tone::MUTED,
                ))
                .child(
                    el().size((box_w - 58.).max(32.), 20.)
                        .px(8.)
                        .center_y()
                        .child(caption(
                            v.to_string(),
                            tone::font::BODY,
                            tone::font::MEDIUM,
                            tone::INK,
                        )),
                )
                .child(caption(
                    "PX",
                    tone::font::DETAIL,
                    tone::font::NORMAL,
                    tone::MUTED,
                ))
        };
        let dim_row = row()
            .size(inner_w, 34.)
            .items_center()
            .gap(8.)
            .child(dim_box("W", dw))
            .child(glyph("link", 14., tone::MUTED))
            .child(dim_box("H", dh));
        sections.push((
            56.,
            col()
                .size(inner_w, 56.)
                .gap(6.)
                .child(caption(
                    "尺寸",
                    tone::font::CAPTION,
                    tone::font::NORMAL,
                    tone::MUTED,
                ))
                .child(dim_row),
        ));
    }

    let seg_w = (inner_w - 8. - 12.) / 4.;
    let mut cnt_row = row()
        .size(inner_w, 38.)
        .padding(4.)
        .gap(4.)
        .radius(tone::radius::CONTROL)
        .fill(c(tone::INPUT))
        .border(1., c(tone::EDGE_SOFT));
    for c_num in 1..=4u32 {
        let allowed = c_num <= max_count;
        let active = rm.count == c_num;
        let base = el()
            .key(format!("node-count-{c_num}"))
            .button_role()
            .disabled(!allowed)
            .label(format!("生成 {c_num} 份"))
            .size(seg_w, 30.)
            .center()
            .radius(tone::radius::ELEMENT)
            .fill(c(if active {
                tone::SELECTED
            } else {
                tone::INPUT
            }))
            .child(caption(
                c_num.to_string(),
                tone::font::BODY,
                if active {
                    tone::font::MEDIUM
                } else {
                    tone::font::NORMAL
                },
                if !allowed {
                    tone::DISABLED
                } else if active {
                    tone::INK
                } else {
                    tone::LESS
                },
            ));
        let item = if allowed {
            base.hover(c(tone::ROW.hover))
                .cursor(Cursor::Pointer)
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.draft.prefs_mut(id).count = c_num;
                    tx.instant();
                })
        } else {
            base
        };
        cnt_row = cnt_row.child(item);
    }
    sections.push((
        60.,
        col()
            .size(inner_w, 60.)
            .gap(6.)
            .child(caption(
                if n.kind == Kind::Video {
                    "选择生成数量"
                } else {
                    "选择生成数量（图片单次 1 张）"
                },
                tone::font::CAPTION,
                tone::font::NORMAL,
                tone::MUTED,
            ))
            .child(cnt_row),
    ));

    let total_h = sections.iter().map(|(sh, _)| *sh).sum::<f32>()
        + 12. * sections.len().saturating_sub(1) as f32
        + 28.;
    let x = (px + 48.).clamp(left_safe, (w - pop_w - 12.).max(left_safe));
    let y = pop_y(anchor_y, total_h, h, top_safe);
    let mut body = col()
        .size(inner_w, total_h - 28.)
        .gap(12.)
        .absolute(14., 14.);
    for (_, sec) in sections {
        body = body.child(sec);
    }
    el().key("node-params-popover")
        .role("dialog")
        .label("生成参数设置")
        .size(pop_w, total_h)
        .absolute(x, y)
        .radius(tone::radius::TILE)
        .fill(c(tone::MENU))
        .border(1., c(tone::EDGE))
        .elevation(tone::POPOVER_SHADOW)
        .on_wheel_any(|_, _| true)
        .on_magnify(|_: &mut Studio, _, _| true)
        .child(panel_backing(pop_w, total_h))
        .child(body)
}

pub(super) fn duration_popover(
    s: &Studio,
    n: &Node,
    px: f32,
    anchor_y: f32,
    w: f32,
    h: f32,
    left_safe: f32,
    top_safe: f32,
) -> El {
    let id = n.id;
    let rm = resolve_media(s, n);
    let mut durs = rm
        .constraints
        .as_ref()
        .map(MediaConstraints::legal_durations)
        .unwrap_or_default();
    if durs.is_empty() {
        durs = vec![5, 8, 10];
    }
    let pop_w = 276_f32.min(w - left_safe - 12.);
    let inner_w = pop_w - 28.;
    let pop_h = 84.;
    let x = (px + 180.).clamp(left_safe, (w - pop_w - 12.).max(left_safe));
    let y = pop_y(anchor_y, pop_h, h, top_safe);

    let count = durs.len().min(6);
    let seg_w = ((inner_w - 8. - 4. * (count.saturating_sub(1) as f32)) / count as f32).max(36.);
    let mut bar = row()
        .size(inner_w, 38.)
        .padding(4.)
        .gap(4.)
        .radius(tone::radius::CONTROL)
        .fill(c(tone::INPUT))
        .border(1., c(tone::EDGE_SOFT));
    for sec in durs.into_iter().take(count) {
        let active = rm.tuple.seconds == Some(sec);
        bar = bar.child(
            el().key(format!("node-dur-{sec}"))
                .button_role()
                .label(format!("{sec} 秒"))
                .size(seg_w, 30.)
                .center()
                .radius(tone::radius::ELEMENT)
                .fill(c(if active {
                    tone::SELECTED
                } else {
                    tone::INPUT
                }))
                .hover(c(tone::ROW.hover))
                .cursor(Cursor::Pointer)
                .child(caption(
                    format!("{sec}s"),
                    tone::font::CAPTION,
                    if active {
                        tone::font::MEDIUM
                    } else {
                        tone::font::NORMAL
                    },
                    if active { tone::INK } else { tone::LESS },
                ))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.draft.prefs_mut(id).seconds = Some(sec);
                    s.draft.close_popover();
                    tx.instant();
                }),
        );
    }

    el().key("node-duration-popover")
        .role("dialog")
        .label("选择视频生成时长")
        .size(pop_w, pop_h)
        .absolute(x, y)
        .radius(tone::radius::TILE)
        .fill(c(tone::MENU))
        .border(1., c(tone::EDGE))
        .elevation(tone::POPOVER_SHADOW)
        .on_wheel_any(|_, _| true)
        .on_magnify(|_: &mut Studio, _, _| true)
        .child(panel_backing(pop_w, pop_h))
        .child(
            col()
                .size(inner_w, 60.)
                .gap(6.)
                .absolute(14., 12.)
                .child(caption(
                    "选择视频生成时长",
                    tone::font::CAPTION,
                    tone::font::NORMAL,
                    tone::MUTED,
                ))
                .child(bar),
        )
}

pub(super) fn audio_params_popover(
    s: &Studio,
    n: &Node,
    px: f32,
    anchor_y: f32,
    w: f32,
    h: f32,
    left_safe: f32,
    top_safe: f32,
) -> El {
    let id = n.id;
    let ra = resolve_audio(s, n);
    let pop_w = 340_f32.min(w - left_safe - 12.);
    let inner_w = pop_w - 28.;
    let mut sections: Vec<(f32, El)> = Vec::new();

    let seg_w = (inner_w - 8. - 8.) / 3.;
    let mut cap_bar = row()
        .size(inner_w, 38.)
        .padding(4.)
        .gap(4.)
        .radius(tone::radius::CONTROL)
        .fill(c(tone::INPUT))
        .border(1., c(tone::EDGE_SOFT));
    for (cap, name) in [
        (AudioCapabilityKind::Speech, "人声合成"),
        (AudioCapabilityKind::Music, "背景音乐"),
        (AudioCapabilityKind::SoundEffect, "音效"),
    ] {
        let active = ra.cap == cap;
        cap_bar = cap_bar.child(
            el().key(format!("node-audio-cap-{}", cap.as_str()))
                .button_role()
                .label(name)
                .size(seg_w, 30.)
                .center()
                .radius(tone::radius::ELEMENT)
                .fill(c(if active {
                    tone::SELECTED
                } else {
                    tone::INPUT
                }))
                .hover(c(tone::ROW.hover))
                .cursor(Cursor::Pointer)
                .child(caption(
                    name,
                    tone::font::CAPTION,
                    if active {
                        tone::font::MEDIUM
                    } else {
                        tone::font::NORMAL
                    },
                    if active { tone::INK } else { tone::LESS },
                ))
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    let prefs = s.draft.prefs_mut(id);
                    prefs.audio_cap = Some(cap);
                    prefs.model_id = None;
                    tx.instant();
                }),
        );
    }
    sections.push((
        60.,
        col()
            .size(inner_w, 60.)
            .gap(6.)
            .child(caption(
                "音频类型",
                tone::font::CAPTION,
                tone::font::NORMAL,
                tone::MUTED,
            ))
            .child(cap_bar),
    ));

    if ra.cap == AudioCapabilityKind::Speech
        && let Some(voices) = ra.model.as_ref().map(|m| &m.voices)
        && !voices.is_empty()
    {
        let count = voices.len().min(5);
        let vw =
            ((inner_w - 8. - 4. * (count.saturating_sub(1) as f32)) / count as f32).max(48.);
        let mut v_row = row()
            .size(inner_w, 36.)
            .padding(4.)
            .gap(4.)
            .radius(tone::radius::CONTROL)
            .fill(c(tone::INPUT))
            .border(1., c(tone::EDGE_SOFT));
        for (i, voice) in voices.iter().take(count).enumerate() {
            let active = ra.voice.as_deref() == Some(voice.as_str());
            let val = voice.clone();
            v_row = v_row.child(
                el().key(format!("node-audio-voice-{i}"))
                    .button_role()
                    .label(format!("音色 {voice}"))
                    .size(vw, 28.)
                    .center()
                    .radius(tone::radius::ELEMENT)
                    .fill(c(if active {
                        tone::SELECTED
                    } else {
                        tone::INPUT
                    }))
                    .hover(c(tone::ROW.hover))
                    .cursor(Cursor::Pointer)
                    .child(
                        caption(
                            voice.clone(),
                            tone::font::DETAIL,
                            tone::font::MEDIUM,
                            if active { tone::INK } else { tone::LESS },
                        )
                        .max_w((vw - 8.).max(24.))
                        .single_line()
                        .truncate_fade(),
                    )
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        s.draft.prefs_mut(id).audio_voice = Some(val.clone());
                        tx.instant();
                    }),
            );
        }
        sections.push((
            58.,
            col()
                .size(inner_w, 58.)
                .gap(6.)
                .child(caption(
                    "音色",
                    tone::font::CAPTION,
                    tone::font::NORMAL,
                    tone::MUTED,
                ))
                .child(v_row),
        ));
    } else if ra.cap.uses_duration() {
        let count = DEFAULT_AUDIO_DURS.len();
        let dw = (inner_w - 8. - 4. * (count.saturating_sub(1) as f32)) / count as f32;
        let mut d_row = row()
            .size(inner_w, 36.)
            .padding(4.)
            .gap(4.)
            .radius(tone::radius::CONTROL)
            .fill(c(tone::INPUT))
            .border(1., c(tone::EDGE_SOFT));
        for &sec in DEFAULT_AUDIO_DURS {
            let active = ra.seconds == Some(sec);
            d_row = d_row.child(
                el().key(format!("node-audio-dur-{sec}"))
                    .button_role()
                    .label(format!("{sec} 秒"))
                    .size(dw, 28.)
                    .center()
                    .radius(tone::radius::ELEMENT)
                    .fill(c(if active {
                        tone::SELECTED
                    } else {
                        tone::INPUT
                    }))
                    .hover(c(tone::ROW.hover))
                    .cursor(Cursor::Pointer)
                    .child(caption(
                        format!("{sec}s"),
                        tone::font::CAPTION,
                        tone::font::NORMAL,
                        if active { tone::INK } else { tone::LESS },
                    ))
                    .on_press(move |s: &mut Studio, tx: &mut Tx| {
                        s.draft.prefs_mut(id).audio_seconds = Some(sec);
                        tx.instant();
                    }),
            );
        }
        sections.push((
            58.,
            col()
                .size(inner_w, 58.)
                .gap(6.)
                .child(caption(
                    "目标时长",
                    tone::font::CAPTION,
                    tone::font::NORMAL,
                    tone::MUTED,
                ))
                .child(d_row),
        ));
    }

    let total_h = sections.iter().map(|(sh, _)| *sh).sum::<f32>()
        + 12. * sections.len().saturating_sub(1) as f32
        + 28.;
    let x = (px + 48.).clamp(left_safe, (w - pop_w - 12.).max(left_safe));
    let y = pop_y(anchor_y, total_h, h, top_safe);
    let mut body = col()
        .size(inner_w, total_h - 28.)
        .gap(12.)
        .absolute(14., 14.);
    for (_, sec) in sections {
        body = body.child(sec);
    }
    el().key("node-params-popover")
        .role("dialog")
        .label("音频参数设置")
        .size(pop_w, total_h)
        .absolute(x, y)
        .radius(tone::radius::TILE)
        .fill(c(tone::MENU))
        .border(1., c(tone::EDGE))
        .elevation(tone::POPOVER_SHADOW)
        .on_wheel_any(|_, _| true)
        .on_magnify(|_: &mut Studio, _, _| true)
        .child(panel_backing(pop_w, total_h))
        .child(body)
}
