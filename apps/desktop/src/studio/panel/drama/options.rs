//! Model-backed aspect, resolution and duration controls. Disabled positions
//! explain missing capabilities instead of inventing a supported format.
use super::*;
use crate::studio::services::shot_ui;
use composer::{ResolvedMedia, resolve_media};
use draw::{action, item_text, symbol};
use rune::col;

const RATIOS: [&str; 6] = ["21:9", "16:9", "4:3", "1:1", "3:4", "9:16"];
const PAD: f32 = 15.;

fn title(name: &str, width: f32) -> El {
    el().size(width, 16.)
        .items_center()
        .child(item_text(name, font::CAPTION, ink::CHOICE_LABEL).max_w(width))
}
fn output_title(key: &'static str, name: &str, value: Option<String>, width: f32) -> El {
    let Some(value) = value else {
        return title(name, width);
    };
    let full = format!("{name} · {value}");
    let short = if paida_ui::tabs::measure(&full) <= width {
        &full
    } else {
        &value
    };
    title(short, width).key(key).role("text").label(full)
}
fn glyph(name: &str, color: tone::Swatch) -> El {
    if name == "自动" {
        return symbol("ratio-auto", 15., color);
    }
    let (w, h) = name
        .split_once(':')
        .and_then(|(a, b)| Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?)))
        .unwrap_or((4., 3.));
    let scale = if w == h { 11. } else { 14. / w.max(h).max(1.) };
    let (w, h) = if w == h {
        (scale, scale)
    } else {
        (w * scale, h * scale)
    };
    el().size(w.clamp(5., 15.), h.clamp(5., 15.))
        .radius(1.8)
        .border(1.3, c(color))
}
fn segment(width: f32, height: f32) -> El {
    el().size(width, height)
        .radius(radius::MENU)
        .fill(c(ink::SEGMENTS))
}

/// Distribute the leftover options across rows instead of stretching a
/// single orphan segment to the entire width of the popover.
fn grid_cell(index: usize, count: usize, rows: usize, width: f32) -> (usize, usize, f32) {
    let row = index * rows / count;
    let start = (row * count).div_ceil(rows);
    let end = ((row + 1) * count).div_ceil(rows);
    (row, index - start, (width - 4.) / (end - start) as f32)
}
fn format_choices(m: &ResolvedMedia<'_>) -> (Vec<String>, Vec<String>) {
    if let Some(spec) = &m.spec {
        let mut ratios = Vec::new();
        let mut resolutions = Vec::new();
        for f in &spec.formats {
            if !ratios.contains(&f.ratio) {
                ratios.push(f.ratio.clone());
            }
            if !resolutions.contains(&f.resolution) {
                resolutions.push(f.resolution.clone());
            }
        }
        (ratios, resolutions)
    } else if let Some(mc) = m.constraints.as_ref().filter(|_| !m.typed()) {
        let (mut ratios, constrained) =
            mc.legal_ratios(m.tuple.seconds, m.tuple.resolution.as_deref());
        if !constrained && ratios.is_empty() {
            ratios = RATIOS.iter().map(|v| v.to_string()).collect();
        }
        (ratios, mc.legal_resolutions(m.tuple.seconds))
    } else {
        Default::default()
    }
}

pub(in crate::studio::panel) fn panel(
    s: &Studio,
    n: &Node,
    [left, top, right, bottom]: [f32; 4],
) -> El {
    let id = n.id;
    let video = n.kind == Kind::Video;
    let m = resolve_media(s, n);
    let width = 434_f32.min((right - left - space::SM).max(218.));
    let inner = width - 2. * PAD;
    let (legal, mut resolutions) = format_choices(&m);
    let mut ratios = vec!["自动".to_string()];
    ratios.extend(RATIOS.iter().map(|v| v.to_string()));
    for value in &legal {
        if !ratios.contains(value) {
            ratios.push(value.clone());
        }
    }
    let columns = ((inner - 4.) / 48.).floor().clamp(1., 8.) as usize;
    let ratio_rows = ratios.len().div_ceil(columns);
    let rh = ratio_rows as f32 * 56. + space::XXS;
    let mut grid = segment(inner, rh).key("shot-ratios");
    let selected = m.values.aspect_ratio.as_deref().or(m.inherited_ratio);
    for (i, name) in ratios.iter().enumerate() {
        let (row, column, cell) = grid_cell(i, ratios.len(), ratio_rows, inner);
        let value = (i != 0).then(|| name.clone());
        let active = value.as_deref() == selected;
        let enabled = if i == 0 {
            m.model.is_some()
        } else {
            legal.contains(name)
                && m.spec.as_ref().is_none_or(|f| {
                    shot_ui::editable(f, "aspect_ratio")
                        && f.choose_format(Some(name), m.values.resolution.as_deref())
                            .is_some()
                })
        };
        let color = if enabled { ink::INK } else { ink::PLACEHOLDER };
        let tip = if i == 0 {
            "自动 · 跟随项目和当前模型".into()
        } else {
            format!("选择 {name} 画幅")
        };
        let item = action(
            &format!("node-ratio-{i}"),
            &tip,
            cell - 2.,
            56.,
            active,
            (!enabled).then_some("当前模型或规格不支持"),
            move |s, _| {
                if s.current() != Some(id) {
                    return;
                }
                s.pin_node_model(id);
                s.draft.prefs_mut(id).aspect_ratio = value.clone();
            },
        )
        .radius(radius::CONTROL)
        .child(
            el().size(cell - 2., 20.)
                .center()
                .absolute(0., 3.)
                .child(glyph(name, color)),
        )
        .child(
            el().size(cell - 2., 20.)
                .center()
                .absolute(0., 32.)
                .child(item_text(
                    name,
                    if cell < 44. {
                        font::MICRO
                    } else {
                        font::CAPTION
                    },
                    color,
                )),
        );
        grid = grid.child(item.absolute(2. + column as f32 * cell, 2. + row as f32 * 56.));
    }
    // Display numeric P/K tiers from low to high. The model keeps its
    // declared default independently of the order of the segmented control.
    resolutions.sort_by_key(|v| {
        let upper = v.to_ascii_uppercase();
        let factor = if upper.ends_with('K') { 1024 } else { 1 };
        upper
            .trim_end_matches(['K', 'P'])
            .parse::<u32>()
            .ok()
            .map(|n| n.saturating_mul(factor))
            .unwrap_or(u32::MAX)
    });
    let mut fixed = false;
    if resolutions.is_empty() {
        fixed = true;
        if let Some(dim) = m.spec.as_ref().and_then(|f| f.dimensions) {
            resolutions.push(format!("{} × {}", dim.width, dim.height));
        } else if m.model.is_some() {
            resolutions.push("随模型".into());
        } else {
            resolutions.extend(["480P".into(), "720P".into()]);
        }
    }
    let columns = ((inner - 4.) / 64.).floor().max(1.) as usize;
    let resolution_rows = resolutions.len().div_ceil(columns);
    let res_h = resolution_rows as f32 * 36. + 4.;
    let res_y = 87. + rh;
    let mut res = segment(inner, res_h).key("shot-resolutions");
    for (i, choice) in resolutions.iter().enumerate() {
        let (row, column, cell) = grid_cell(i, resolutions.len(), resolution_rows, inner);
        let on = m.tuple.resolution.as_ref() == Some(choice) || (fixed && m.model.is_some());
        let enabled = !fixed
            && m.spec.as_ref().is_none_or(|f| {
                shot_ui::editable(f, "resolution")
                    && f.choose_format(m.values.aspect_ratio.as_deref(), Some(choice))
                        .is_some()
            });
        let color = if on || enabled {
            ink::INK
        } else {
            ink::PLACEHOLDER
        };
        let value = choice.clone();
        let title = if fixed {
            "模型输出尺寸".into()
        } else {
            format!("分辨率 {choice}")
        };
        let option = action(
            &format!("node-res-{i}"),
            &title,
            cell - 2.,
            36.,
            on,
            (!enabled).then_some(if fixed {
                "由模型决定"
            } else {
                "当前画幅或模型不支持"
            }),
            move |s, _| {
                if on || s.current() != Some(id) {
                    return;
                }
                s.pin_node_model(id);
                s.draft.prefs_mut(id).resolution = Some(value.clone());
            },
        )
        .radius(radius::CONTROL)
        .center()
        .child(item_text(choice.to_uppercase(), font::CAPTION, color));
        res = res.child(option.absolute(2. + column as f32 * cell, 2. + row as f32 * 36.));
    }
    let dur_y = res_y + res_h + 21.;
    let natural = if video {
        dur_y + 76.
    } else {
        res_y + res_h + space::MD
    };
    let height = natural.min((bottom - top - space::LG).max(128.));
    let mut body = el()
        .size(width, natural)
        .shrink_by(0.)
        .child(title("选择比例", inner).absolute(PAD, 13.))
        .child(grid.absolute(PAD, 39.))
        .child(
            output_title(
                "shot-output-size",
                "选择分辨率",
                m.spec
                    .as_ref()
                    .filter(|_| !fixed)
                    .and_then(|spec| shot_ui::output_size(spec, &m.tuple)),
                inner - 104.,
            )
            .absolute(PAD, res_y - 26.),
        )
        .child(
            action(
                "node-generation-options",
                "查看生成参数与预计费用",
                100.,
                22.,
                false,
                s.checking_media(id).then_some("正在检查参考素材"),
                move |s, tx| {
                    if s.current() == Some(id) {
                        s.open_generation_options(id);
                        tx.instant();
                    }
                },
            )
            .center()
            .child(item_text("生成参数与费用", font::MICRO, ink::INK))
            .absolute(width - PAD - 100., res_y - 29.),
        )
        .child(res.absolute(PAD, res_y));
    if video {
        body = body
            .child(
                output_title(
                    "shot-output-timing",
                    "片段时长",
                    m.spec
                        .as_ref()
                        .and_then(|spec| shot_ui::output_timing(spec, &m.tuple)),
                    inner,
                )
                .absolute(PAD, dur_y),
            )
            .child(duration::section(s, n, inner).absolute(PAD, dur_y + 27.));
    }
    if m.values != Default::default() {
        body = body.child(
            action(
                "shot-defaults",
                "恢复模型默认",
                88.,
                23.,
                false,
                None,
                move |s, _| {
                    s.pin_node_model(id);
                    s.set_node_values(id, Default::default());
                    s.draft.duration_edit = None;
                },
            )
            .center()
            .child(item_text("恢复默认", font::MICRO, ink::MUTED))
            .absolute(width - PAD - 88., 9.),
        );
    }
    let has_anchors = video
        && (s
            .draft
            .prefs_for(id)
            .is_some_and(|pr| pr.video_mode == paida_core::render::VideoMode::FirstLastFrame)
            && composer::keyframes::resolve_keyframes(s, id).0.is_some()
            || composer::anchors::resolve_reference_anchors(s, id).0.is_some());
    let has_videos = video
        && s.draft
            .prefs_for(id)
            .is_some_and(|pr| !pr.video_reference_ids.is_empty());
    let ctx = shot_ui::ContinuityContext::for_canvas(s, id, video, has_anchors, has_videos);
    let cont_sections = shot_ui::continuity::sections(
        m.spec.as_ref(),
        &ctx,
        &m.values,
        inner,
        move |s, v| {
            s.pin_node_model(id);
            s.set_node_values(id, v);
        },
    );
    let dlg_sections = shot_ui::dialogue::sections(
        m.spec.as_ref(),
        &ctx,
        &m.values,
        inner,
        move |s, v| {
            s.pin_node_model(id);
            s.set_node_values(id, v);
        },
    );
    let mut cont_col = col().w(inner).gap(space::XS).shrink_by(0.);
    for block in cont_sections.into_iter().chain(dlg_sections) {
        cont_col = cont_col.child(block);
    }
    let bounds = col()
        .key("shot-parameters-list")
        .size(width, height)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::MENU)
        .child(body)
        .child(cont_col.px(PAD).py(space::XS));
    el().key("node-params-popover")
        .role("dialog")
        .label("镜头规格")
        .size(width, height)
        .radius(radius::MENU)
        .fill(c(ink::POPOVER))
        .elevation(tone::POPOVER_SHADOW)
        .child(panel_backing(width, height).on_press(|_: &mut Studio| {}))
        .child(bounds)
        .anchored(
            "node-params-trigger",
            rune::Side::Top,
            rune::Align::Start,
            space::SM,
        )
        .anchored_in(super::MENU_FRAME)
        .anchored_round()
}
