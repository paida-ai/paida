//! In-place upward-anchored parameter, duration, and audio-option popovers for
//! selected canvas nodes (Jimeng Screenshot 2 & video duration popover).
use super::composer::{resolve_audio, resolve_media};
use super::panel_backing;
use crate::canvas::{Kind, Node};
use crate::studio::controls::glyph;
use crate::studio::services::shot_ui;
use crate::studio::*;
use paida_feature_audio::AudioCapabilityKind;
use paida_ui::{appearance::Elevation, paint::caption};
use rune::{Cursor, col, row};
use tone::{font, metrics, radius, space};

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
        return el()
            .size(16., 16.)
            .center()
            .child(glyph("frame", 15., tone));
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

/// Keep every legal choice reachable, including models with more ratios or
/// resolutions than the current panel can fit in a single row.
fn grid_size(inner: f32, count: usize, minimum: f32) -> (usize, usize, f32) {
    let usable = inner - 2. * space::XXS;
    let across = ((usable + space::XXS) / (minimum + space::XXS))
        .floor()
        .max(1.) as usize;
    let rows = count.div_ceil(across).max(1);
    let columns = count.div_ceil(rows).max(1);
    let cell = (usable - space::XXS * (columns - 1) as f32) / columns as f32;
    (rows, columns, cell)
}

fn choice_section(
    title: &str,
    inner: f32,
    total: usize,
    item_h: f32,
    min_w: f32,
    render: impl Fn(usize, f32) -> El,
) -> (f32, El) {
    let (rows, columns, width) = grid_size(inner, total, min_w);
    let height = rows as f32 * (item_h + space::XXS) + space::XXS;
    let mut grid = col()
        .size(inner, height)
        .padding(space::XXS)
        .gap(space::XXS)
        .radius(radius::CONTROL)
        .fill(c(tone::INPUT));
    for r in 0..rows {
        let mut line = row().h(item_h).gap(space::XXS).shrink_by(0.);
        for i in r * columns..((r + 1) * columns).min(total) {
            line = line.child(render(i, width));
        }
        grid = grid.child(line);
    }
    let section_h = height + space::XL;
    (
        section_h,
        col()
            .size(inner, section_h)
            .shrink_by(0.)
            .child(caption(title, font::CAPTION, font::NORMAL, tone::LESS).h(space::XL))
            .child(grid),
    )
}

fn choice(key: String, name: String, active: bool, w: f32, h: f32) -> El {
    col()
        .key(key)
        .button_role()
        .label(name)
        .a11y_selected(active)
        .size(w, h)
        .shrink_by(0.)
        .center()
        .gap(space::XXS)
        .radius(radius::ELEMENT)
        .fill(c(if active { tone::SELECTED } else { tone::INPUT }))
        .hover(c(tone::ROW.hover))
        .press(c(tone::ROW.pressed))
        .cursor(Cursor::Pointer)
}

fn generation_details(id: crate::canvas::Id, width: f32) -> El {
    paida_ui::controls::action(
        "node-generation-options",
        "生成参数与费用",
        width,
        metrics::HIT,
        move |s: &mut Studio, _| s.open_generation_options(id),
    )
    .focus_ring(1.5, 1., c(tone::ROW.focus))
    .hover_fill(c(tone::ROW.hover))
    .press_fill(c(tone::ROW.pressed))
    .radius(radius::CONTROL)
    .shrink_by(0.)
    .center()
    .child(caption(
        "生成参数与费用",
        font::CAPTION,
        font::MEDIUM,
        tone::INK,
    ))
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
    if rm.typed()
        && let Some((p, m)) = rm.profile.zip(rm.model.as_ref())
    {
        let width = 340_f32.min((w - left_safe - space::LG).max(192.));
        let height = 416_f32
            .min((anchor_y - top_safe - space::SM).max(184.))
            .min((h - top_safe - space::LG).max(144.));
        let x = px.clamp(left_safe, (w - width - space::SM).max(left_safe));
        let y = pop_y(anchor_y, height, h, top_safe);
        let is_video = n.kind == Kind::Video;
        let has_anchors = is_video
            && (s
                .draft
                .prefs_for(id)
                .is_some_and(|pr| pr.video_mode == paida_core::render::VideoMode::FirstLastFrame)
                && super::composer::keyframes::resolve_keyframes(s, id).0.is_some()
                || super::composer::anchors::resolve_reference_anchors(s, id)
                    .0
                    .is_some());
        let has_videos = is_video
            && s.draft
                .prefs_for(id)
                .is_some_and(|pr| !pr.video_reference_ids.is_empty());
        let ctx = shot_ui::ContinuityContext::for_canvas(s, id, is_video, has_anchors, has_videos);
        let body = shot_ui::panel_with_continuity(
            p,
            &m.id,
            rm.cap,
            rm.counts,
            rm.values,
            width - space::XL,
            height - space::XL - metrics::HIT - space::XXS,
            true,
            Some(ctx),
            move |s, v| {
                s.pin_node_model(id);
                s.set_node_values(id, v);
            },
        );
        return el()
            .key("node-params-popover")
            .role("dialog")
            .label("镜头参数")
            .size(width, height)
            .absolute(x, y)
            .radius(radius::TILE)
            .fill(c(tone::MENU))
            .elevation(tone::POPOVER_SHADOW)
            .on_wheel_any(|_, _| true)
            .on_magnify(|_: &mut Studio, _, _| true)
            .child(panel_backing(width, height))
            .child(generation_details(id, width - space::XL).absolute(space::SM, space::SM))
            .child(body.absolute(space::SM, space::SM + metrics::HIT + space::XXS));
    }
    let (legal, constrained) = rm
        .constraints
        .as_ref()
        .map(|mc| mc.legal_ratios(rm.tuple.seconds, rm.tuple.resolution.as_deref()))
        .unwrap_or_default();
    let ratios: Vec<String> = if constrained && !legal.is_empty() {
        legal
    } else {
        DEFAULT_RATIOS.iter().map(|s| (*s).to_owned()).collect()
    };
    let resolutions = rm
        .constraints
        .as_ref()
        .map(|mc| mc.legal_resolutions(rm.tuple.seconds))
        .unwrap_or_default();
    let max_count = if n.kind == Kind::Video {
        4u32.saturating_sub(s.session.jobs.generating_all(id).len() as u32)
    } else {
        1
    };

    let pop_w = metrics::MEDIA_PARAMETERS.min(w - left_safe - space::SM);
    let inner = pop_w - 2. * space::MD;
    let mut sections = vec![(metrics::HIT, generation_details(id, inner))];
    sections.push(choice_section(
        "画面比例",
        inner,
        ratios.len() + 1,
        48.,
        40.,
        |slot, width| {
            let value = slot.checked_sub(1).map(|i| ratios[i].clone());
            let active = rm.tuple.aspect_ratio == value;
            let name = value.as_deref().unwrap_or("智能");
            choice(
                format!("node-ratio-{slot}"),
                format!("画面比例 {name}"),
                active,
                width,
                48.,
            )
            .child(ratio_glyph(value.as_deref(), active))
            .child(
                caption(
                    name,
                    font::MICRO,
                    font::MEDIUM,
                    if active { tone::INK } else { tone::LESS },
                )
                .max_w(width - space::XXS)
                .single_line()
                .truncate_fade(),
            )
            .on_press(move |s: &mut Studio, tx: &mut Tx| {
                s.draft.prefs_mut(id).aspect_ratio = value.clone();
                tx.instant();
            })
        },
    ));
    if !resolutions.is_empty() {
        sections.push(choice_section(
            "分辨率",
            inner,
            resolutions.len(),
            metrics::HIT,
            52.,
            |i, width| {
                let resolution = resolutions[i].clone();
                let active = rm.tuple.resolution.as_deref() == Some(resolution.as_str());
                choice(
                    format!("node-res-{i}"),
                    format!("分辨率 {resolution}"),
                    active,
                    width,
                    metrics::HIT,
                )
                .child(
                    caption(
                        resolution.to_uppercase(),
                        font::CAPTION,
                        font::MEDIUM,
                        if active { tone::INK } else { tone::LESS },
                    )
                    .max_w(width - space::XS)
                    .single_line()
                    .truncate_fade(),
                )
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.draft.prefs_mut(id).resolution = Some(resolution.clone());
                    tx.instant();
                })
            },
        ));
    }
    // A profile can declare exact image dimensions. Do not invent a W/H
    // pair for auto ratios or video presets such as 720p.
    if n.kind == Kind::Image
        && let Some(model) = &rm.constraints
        && let (Some(ratio), Some(res)) = (&rm.tuple.aspect_ratio, &rm.tuple.resolution)
        && let Some(size) = model.dimensions_for(ratio, res)
    {
        sections.push((
            space::LG,
            caption(
                format!("输出尺寸    {} × {} px", size.width, size.height),
                font::CAPTION,
                font::NORMAL,
                tone::LESS,
            )
            .shrink_by(0.),
        ));
    }
    let title = if n.kind == Kind::Video {
        "选择生成数量"
    } else {
        "选择生成数量（图片单次 1 张）"
    };
    sections.push(choice_section(
        title,
        inner,
        4,
        metrics::HIT,
        44.,
        |i, width| {
            let count = i as u32 + 1;
            let active = count == rm.count;
            let allowed = count <= max_count;
            let key = format!("node-count-{count}");
            let name = format!("生成 {count} 份");
            let btn = if allowed {
                choice(key, name, active, width, metrics::HIT).on_press(
                    move |s: &mut Studio, tx: &mut Tx| {
                        s.draft.prefs_mut(id).count = count;
                        tx.instant();
                    },
                )
            } else {
                el().key(key)
                    .label(name)
                    .role("button")
                    .size(width, metrics::HIT)
                    .center()
                    .disabled(true)
            };
            let ink = if !allowed {
                tone::DISABLED
            } else if active {
                tone::INK
            } else {
                tone::LESS
            };
            btn.child(caption(count.to_string(), font::CAPTION, font::MEDIUM, ink))
        },
    ));

    let total_h =
        sections.iter().map(|(h, _)| *h).sum::<f32>() + space::MD * (sections.len() + 1) as f32;
    let above = anchor_y - top_safe - space::XS;
    let below = h - anchor_y - metrics::HIT - 2. * space::SM;
    let flip = total_h > above && below > above;
    let height = total_h.min(if flip { below } else { above }).max(94.);
    let x = (px + space::XXL * 2.).clamp(left_safe, (w - pop_w - space::SM).max(left_safe));
    let y = if flip {
        anchor_y + metrics::HIT + space::SM
    } else {
        pop_y(anchor_y, height, h, top_safe)
    };
    let mut body = col()
        .key("node-params-options")
        .size(inner, height - 2. * space::MD)
        .gap(space::MD)
        .absolute(space::MD, space::MD);
    if height < total_h {
        body = body
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .clip_rounded(radius::ELEMENT);
    }
    for (_, section) in sections {
        body = body.child(section);
    }
    el().key("node-params-popover")
        .role("dialog")
        .label("生成参数设置")
        .size(pop_w, height)
        .absolute(x, y)
        .radius(radius::TILE)
        .fill(c(tone::MENU))
        .border(space::HAIR, c(tone::EDGE_SOFT))
        .elevation(tone::POPOVER_SHADOW)
        .child(panel_backing(pop_w, height))
        .child(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grids_fit_without_dropping_extra_resolutions_or_ratios() {
        for width in [288., 296., 384.] {
            for min_width in [40., 52.] {
                for count in 1..=47 {
                    let (rows, columns, w) = grid_size(width, count, min_width);
                    assert!(rows * columns >= count);
                    assert!(w >= min_width);
                    assert!(
                        (w * columns as f32 + (columns + 1) as f32 * space::XXS - width).abs()
                            < 0.01
                    );
                }
            }
        }
    }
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
                .fill(c(if active { tone::SELECTED } else { tone::INPUT }))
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
        let vw = ((inner_w - 8. - 4. * (count.saturating_sub(1) as f32)) / count as f32).max(48.);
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
                    .fill(c(if active { tone::SELECTED } else { tone::INPUT }))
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
                    .fill(c(if active { tone::SELECTED } else { tone::INPUT }))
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
