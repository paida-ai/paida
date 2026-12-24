//! In-place upward-anchored model picker (Jimeng Screenshot 3) and canvas
//! reference picker (`@`) for selected canvas nodes.
use super::composer::{provider_mark, resolve_audio, resolve_media, to_gen_audio_cap};
use super::params_popover::{
    audio_params_popover, duration_popover, media_params_popover, pop_y,
};
use super::{NodePopover, panel_backing};
use crate::canvas::{Kind, Node};
use crate::studio::controls::glyph;
use crate::studio::services::SettingsSection;
use crate::studio::*;
use paida_generation::{ModelEntry, Profile};
use paida_service::{Operation, operations::Link};
use paida_ui::{appearance::Elevation, paint::caption};
use rune::{Cursor, TextStyle, col, row, text_input};

pub(super) fn overlay(
    s: &Studio,
    n: &Node,
    px: f32,
    py: f32,
    _pw: f32,
    ph: f32,
    w: f32,
    h: f32,
    stage: El,
) -> El {
    let Some(which) = s.draft.popover else {
        return stage;
    };
    let top_safe = if s.shell.enabled { 96. } else { 12. };
    let left_safe = if s.shell.enabled {
        s.shell.left(w) + 68.
    } else {
        12.
    };
    // Anchor directly above the bottom control bar (Jimeng Screenshots 2 & 3),
    // keeping the trigger pills visible underneath and giving generous headroom
    // below the top window header bar.
    let anchor_y = py + ph - 48.;
    let pop = match which {
        NodePopover::Model => model_popover(s, n, px, anchor_y, w, h, left_safe, top_safe),
        NodePopover::Params if n.kind == Kind::Audio => {
            audio_params_popover(s, n, px, anchor_y, w, h, left_safe, top_safe)
        }
        NodePopover::Params => media_params_popover(s, n, px, anchor_y, w, h, left_safe, top_safe),
        NodePopover::Duration => duration_popover(s, n, px, anchor_y, w, h, left_safe, top_safe),
        NodePopover::RefPicker => ref_popover(s, n, px, anchor_y, w, h, left_safe, top_safe),
    };
    stage.child(
        el().size(w, h)
            .absolute(0., 0.)
            .child(
                el().key("dismiss-node-popover")
                    .size(w, h)
                    .absolute(0., 0.)
                    .on_wheel_any(|_, _| true)
                    .on_magnify(|_: &mut Studio, _, _| true)
                    .on_press(|s: &mut Studio, tx: &mut Tx| {
                        s.draft.close_popover();
                        tx.instant();
                    })
                    .on_secondary_press_local(|s: &mut Studio, _, tx| {
                        s.draft.close_popover();
                        tx.instant();
                    }),
            )
            .child(pop),
    )
}

fn model_popover(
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
    let is_audio = n.kind == Kind::Audio;
    let query = s.draft.model_search.text.trim().to_lowercase();

    let (active_sid, active_mid, items): (
        Option<String>,
        Option<String>,
        Vec<(&Profile, ModelEntry)>,
    ) = if is_audio {
        let ra = resolve_audio(s, n);
        let gen_cap = to_gen_audio_cap(ra.cap);
        let mut list = Vec::new();
        for p in s.session.services.profiles() {
            if !p.enabled {
                continue;
            }
            for m in p.models_for(gen_cap) {
                list.push((p, m));
            }
        }
        (
            ra.profile.map(|p| p.id.clone()),
            ra.model.map(|m| m.id),
            list,
        )
    } else {
        let rm = resolve_media(s, n);
        let cap = rm.cap;
        let mut list = Vec::new();
        for p in s.session.services.profiles() {
            if !p.enabled || !p.supports(cap) {
                continue;
            }
            let models = p.models_for(cap);
            if models.is_empty() {
                let fallback_id = if !p.model.trim().is_empty() {
                    p.model.clone()
                } else {
                    p.name.clone()
                };
                let mut entry = ModelEntry::new(
                    fallback_id,
                    if cap.video() {
                        paida_generation::ModelModality::Video
                    } else {
                        paida_generation::ModelModality::Image
                    },
                );
                entry.label = p.name.clone();
                list.push((p, entry));
            } else {
                for m in models {
                    list.push((p, m));
                }
            }
        }
        (
            rm.profile.map(|p| p.id.clone()),
            rm.model.map(|m| m.id),
            list,
        )
    };

    let filtered: Vec<_> = items
        .into_iter()
        .filter(|(p, m)| {
            if query.is_empty() {
                return true;
            }
            m.display_name().to_lowercase().contains(&query)
                || m.id.to_lowercase().contains(&query)
                || p.name.to_lowercase().contains(&query)
        })
        .collect();

    let pop_w = 348_f32.min(w - left_safe - 12.);
    let row_h = 52.;
    let body_h = (filtered.len().max(1) as f32 * row_h).clamp(row_h, 286.);
    let avail_h = (anchor_y - top_safe - 6.).clamp(156., (h - top_safe - 16.).max(156.));
    let pop_h = (body_h + 98.).min(avail_h);
    let x = px.clamp(left_safe, (w - pop_w - 12.).max(left_safe));
    let y = pop_y(anchor_y, pop_h, h, top_safe);
    let inner_w = pop_w - 20.;

    let search = text_input(
        &s.draft.model_search,
        TextStyle::new(tone::font::BODY, tone::font::NORMAL),
    )
    .key("node-model-search")
    .label("搜索模型")
    .color(c(tone::INK))
    .placeholder("搜索模型", c(tone::PLACEHOLDER))
    .caret(c(tone::BLUE), c(tone::SELECTION))
    .on_edit(|s: &mut Studio| &mut s.draft.model_search)
    .size(inner_w - 34., 22.);

    let mut list = col()
        .size(inner_w, (pop_h - 94.).max(row_h))
        .gap(2.)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(tone::radius::ELEMENT);

    if filtered.is_empty() {
        list = list.child(el().size(inner_w, 56.).center().child(label(
            if query.is_empty() {
                "暂无可用模型，请先在媒体模型设置中配置"
            } else {
                "没有匹配的模型"
            },
            tone::font::CAPTION,
            tone::MUTED,
        )));
    } else {
        for (idx, (p, m)) in filtered.into_iter().enumerate() {
            let selected = active_sid.as_deref() == Some(p.id.as_str())
                && active_mid.as_deref() == Some(m.id.as_str());
            let sid = p.id.clone();
            let mid = m.id.clone();
            let tags = m.media_modality_labels();
            let sub = if tags.is_empty() {
                format!("{} · {}", p.name, p.driver.label())
            } else {
                format!("{} · {}", p.name, tags.join(" / "))
            };
            let mut item = el()
                .key(format!("node-model-opt-{idx}"))
                .button_role()
                .label(format!("{} {}", p.name, m.display_name()))
                .size(inner_w, row_h)
                .shrink_by(0.)
                .radius(tone::radius::CONTROL)
                .fill(c(if selected {
                    tone::SELECTED
                } else {
                    tone::MENU
                }))
                .hover(c(tone::ROW.hover))
                .cursor(Cursor::Pointer)
                .child(
                    el().size(34., 34.)
                        .radius(tone::radius::ELEMENT)
                        .fill(c(tone::CARD))
                        .border(1., c(tone::EDGE_SOFT))
                        .center()
                        .absolute(8., 9.)
                        .child(provider_mark(
                            Some(p),
                            Some(m.id.as_str()),
                            if is_audio { "wave" } else { "star" },
                            18.,
                            if is_audio { tone::TAGS[0] } else { tone::BLUE },
                        )),
                )
                .child(
                    caption(
                        m.display_name().to_owned(),
                        tone::font::BODY,
                        tone::font::MEDIUM,
                        tone::INK,
                    )
                    .max_w(inner_w - 82.)
                    .single_line()
                    .truncate_fade()
                    .absolute(50., 8.),
                )
                .child(
                    label(sub, tone::font::DETAIL, tone::LESS)
                        .max_w(inner_w - 82.)
                        .single_line()
                        .truncate_fade()
                        .absolute(50., 28.),
                )
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    let prefs = s.draft.prefs_mut(id);
                    prefs.service_id = Some(sid.clone());
                    prefs.model_id = Some(mid.clone());
                    s.draft.close_popover();
                    tx.instant();
                });
            if selected {
                item = item.child(glyph("check", 15., tone::BLUE).absolute(inner_w - 26., 18.));
            }
            list = list.child(item);
        }
    }

    el().key("node-model-popover")
        .role("menu")
        .label("选择生成模型")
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
            row()
                .size(inner_w, 34.)
                .absolute(10., 10.)
                .px(10.)
                .gap(7.)
                .items_center()
                .radius(tone::radius::CONTROL)
                .fill(c(tone::INPUT))
                .border(1., c(tone::EDGE_SOFT))
                .child(glyph("search", 14., tone::MUTED))
                .child(search),
        )
        .child(list.absolute(10., 50.))
        .child(
            el().key("node-open-media-settings")
                .button_role()
                .label("管理媒体模型")
                .size(inner_w, 30.)
                .absolute(10., pop_h - 38.)
                .radius(tone::radius::ELEMENT)
                .fill(c(tone::CARD))
                .hover(c(tone::ROW.hover))
                .cursor(Cursor::Pointer)
                .center()
                .child(caption(
                    "管理媒体模型…",
                    tone::font::CAPTION,
                    tone::font::MEDIUM,
                    tone::SECONDARY,
                ))
                .on_press(|s: &mut Studio, tx: &mut Tx| {
                    s.draft.close_popover();
                    s.open_settings(SettingsSection::MediaModels);
                    tx.instant();
                }),
        )
}

fn ref_popover(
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
    let connected = s.session.board.inputs(id);
    let candidates: Vec<&Node> = s
        .session
        .board
        .nodes
        .values()
        .rev()
        .filter(|other| other.id != id && other.kind == Kind::Image)
        .collect();
    let pop_w = 276_f32.min(w - left_safe - 12.);
    let inner_w = pop_w - 20.;
    let row_h = 38.;
    let body_h = (candidates.len().max(1) as f32 * row_h).clamp(row_h, 210.);
    let avail_h = (anchor_y - top_safe - 6.).clamp(96., (h - top_safe - 16.).max(96.));
    let pop_h = (body_h + 44.).min(avail_h);
    let x = (px + 140.).clamp(left_safe, (w - pop_w - 12.).max(left_safe));
    let y = pop_y(anchor_y, pop_h, h, top_safe);

    let mut list = col()
        .size(inner_w, (pop_h - 42.).max(row_h))
        .gap(2.)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(tone::radius::ELEMENT);

    if candidates.is_empty() {
        list = list.child(el().size(inner_w, 38.).center().child(label(
            "画布上暂无其他图片节点",
            tone::font::CAPTION,
            tone::MUTED,
        )));
    } else {
        for other in candidates {
            let oid = other.id;
            let linked = connected.contains(&oid);
            let mut item = el()
                .key(format!("node-ref-opt-{oid}"))
                .button_role()
                .label(format!("引用 {}", other.title))
                .size(inner_w, row_h)
                .shrink_by(0.)
                .radius(tone::radius::ELEMENT)
                .fill(c(if linked { tone::SELECTED } else { tone::MENU }))
                .hover(c(tone::ROW.hover))
                .cursor(Cursor::Pointer)
                .child(
                    glyph(
                        if linked { "check" } else { "image" },
                        14.,
                        if linked { tone::BLUE } else { tone::LESS },
                    )
                    .absolute(10., 12.),
                )
                .child(
                    caption(
                        other.title.clone(),
                        tone::font::CAPTION,
                        tone::font::NORMAL,
                        tone::INK,
                    )
                    .max_w(inner_w - 42.)
                    .single_line()
                    .truncate_fade()
                    .absolute(32., 10.),
                )
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    let link = Link { from: oid, to: id };
                    let op = if linked {
                        Operation::Disconnect(link)
                    } else {
                        Operation::Connect(link)
                    };
                    s.edit(op);
                    s.draft.close_popover();
                    tx.instant();
                });
            if linked {
                item = item.border(1., c(tone::EDGE_SOFT));
            }
            list = list.child(item);
        }
    }

    el().key("node-ref-popover")
        .role("listbox")
        .label("连接画布参考图")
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
            caption(
                "连接画布参考图",
                tone::font::CAPTION,
                tone::font::MEDIUM,
                tone::LESS,
            )
            .absolute(12., 10.),
        )
        .child(list.absolute(10., 34.))
}
