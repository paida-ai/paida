//! In-place upward-anchored model picker (Jimeng Screenshot 3) and canvas
//! reference picker (`@`) for selected canvas nodes.
use super::composer::{provider_mark, resolve_audio, resolve_media, to_gen_audio_cap};
use super::params_popover::{audio_params_popover, media_params_popover, pop_y};
use super::{NodePopover, panel_backing};
use crate::canvas::{Id, Kind, Node};
use crate::studio::controls::glyph;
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
    [bar_x, bar_y]: [f32; 2],
    ph: f32,
    w: f32,
    h: f32,
    stage: El,
) -> El {
    let Some(which) = s.draft.popover else {
        return stage;
    };
    if let NodePopover::TextReference(from) = which
        && (!s.board.has_link(from, n.id)
            || s.board
                .get(from)
                .is_none_or(|node| node.kind != Kind::Text || node.prompt.trim().is_empty()))
    {
        return stage;
    }
    let top_safe = if s.shell.enabled { 96. } else { 12. };
    let avoiding = s.director_obstacle(w, h).is_some();
    let lane = super::placement::Lane::for_node(s, w, h, px);
    let left_safe = if avoiding {
        lane.left
    } else if s.shell.enabled {
        s.shell.left(w) + 68.
    } else {
        12.
    };
    let right_safe = if avoiding {
        lane.right + tone::space::SM
    } else {
        w
    };
    // Anchor directly above the bottom control bar (Jimeng Screenshots 2 & 3),
    // keeping the trigger pills visible underneath and giving generous headroom
    // below the top window header bar.
    let drama = s.drama_canvas();
    let anchor_y = py + ph
        - if drama {
            tone::metrics::HIT + super::drama::gap(ph)
        } else if ph >= 180. {
            50.
        } else {
            44.
        };
    // The dock is drawn after the inspector. Constrain both sizing and Rune's
    // final anchor flip to the same space; a menu that fits the window could
    // otherwise put its last item under a clickable dock button.
    let viewport_h = h;
    let (boundary, h) = if drama {
        (super::drama::MENU_FRAME, h - super::drama::FRAME_BOTTOM)
    } else {
        ("surface", h)
    };
    let bounds = [left_safe, top_safe, right_safe, h];
    let pop = match which {
        NodePopover::Drama(which) => super::drama::menu(s, n, which, bounds),
        NodePopover::Character => super::drama::character_sheet(s, bounds),
        NodePopover::AssetCard | NodePopover::Dialogue => return stage,
        NodePopover::TextReference(source) => super::composer::ref_picker::preview(
            s,
            n.id,
            source,
            [px, py, left_safe, right_safe, top_safe, h],
        ),
        NodePopover::Paper => {
            let left = bar_x.clamp(left_safe, (right_safe - 204.).max(left_safe));
            let below = bar_y + tone::metrics::COMMAND + tone::space::XXS;
            let top = if below + 60. <= h { below } else { bar_y - 52. };
            super::writing::paper_menu(n, left, top.max(top_safe))
        }
        NodePopover::Model if matches!(n.kind, Kind::Text | Kind::Stage3D) => s.writing_model_menu(
            n.id,
            [
                px + tone::space::MD + if drama { 68. } else { 0. },
                anchor_y,
            ],
            [
                left_safe,
                top_safe,
                right_safe - tone::space::SM,
                h - tone::space::XS,
            ],
        ),
        NodePopover::Model => {
            let menu = model_popover(s, n, px, anchor_y, right_safe, h, left_safe, top_safe);
            if drama && !avoiding {
                menu.anchored(
                    "pick-provider",
                    rune::Side::Top,
                    rune::Align::Start,
                    tone::space::SM,
                )
                .anchored_in(boundary)
                .anchored_round()
            } else {
                menu
            }
        }
        NodePopover::Params if n.kind == Kind::Audio => {
            audio_params_popover(s, n, px, anchor_y, right_safe, h, left_safe, top_safe)
        }
        NodePopover::Params if drama => super::drama::options(s, n, bounds),
        NodePopover::Params => {
            media_params_popover(s, n, px, anchor_y, right_safe, h, left_safe, top_safe)
        }
        NodePopover::VideoMode if drama => super::drama::mode_menu(s, n, anchor_y, h),
        NodePopover::VideoMode => {
            let menu = super::composer::keyframes::mode_popover(
                s, n, px, anchor_y, right_safe, h, left_safe, top_safe,
            );
            if !avoiding {
                menu.anchored(
                    "node-video-mode-trigger",
                    rune::Side::Top,
                    rune::Align::Start,
                    tone::space::XS,
                )
                .anchored_in(boundary)
                .anchored_round()
            } else {
                menu
            }
        }
        NodePopover::FrameSlot(is_first) => {
            let y = if py - top_safe > 160. { py } else { anchor_y };
            let menu = super::composer::keyframes::slot_popover(
                s, n, is_first, px, y, right_safe, h, left_safe, top_safe,
            );
            if !avoiding && y == py {
                let ref_mode = s
                    .draft
                    .prefs_for(n.id)
                    .is_none_or(|p| p.video_mode == paida_core::render::VideoMode::Reference);
                let anchor_key = if ref_mode {
                    let (a, b) = super::composer::anchors::resolve_reference_anchors(s, n.id);
                    if a.is_none() && b.is_none() {
                        "slot-anchor-toggle"
                    } else if is_first {
                        "slot-anchor-first"
                    } else {
                        "slot-anchor-last"
                    }
                } else if is_first {
                    "slot-first-frame"
                } else {
                    "slot-last-frame"
                };
                menu.anchored(anchor_key, rune::Side::Top, rune::Align::Start, tone::space::XS)
                    .anchored_in(boundary)
                    .anchored_round()
            } else {
                menu
            }
        }
        NodePopover::Duration => {
            super::duration::popover(s, n, px, anchor_y, right_safe, h, left_safe, top_safe)
        }
        NodePopover::RefPicker | NodePopover::AddReference
            if matches!(n.kind, Kind::Image | Kind::Video) =>
        {
            let add = which == NodePopover::AddReference;
            let y = if add && py - top_safe > 160. {
                py
            } else {
                anchor_y
            };
            let menu = super::composer::ref_picker::media_popover(
                s, n, px, y, right_safe, h, left_safe, top_safe,
            );
            // Use the actual trigger, not a fixed model title width. The
            // director can reserve a narrower lane than the window.
            if !avoiding && (!add || y == py) {
                menu.anchored(
                    if add { "add-ref" } else { "node-ref-mention" },
                    rune::Side::Top,
                    rune::Align::Start,
                    tone::space::XS,
                )
                .anchored_in(boundary)
                .anchored_round()
            } else {
                menu
            }
        }
        NodePopover::RefPicker | NodePopover::AddReference | NodePopover::LinkedInputs => {
            ref_popover(s, n, px, anchor_y, right_safe, h, left_safe, top_safe)
        }
        NodePopover::InputPort if avoiding => {
            ref_popover(s, n, px, anchor_y, right_safe, h, left_safe, top_safe)
        }
        NodePopover::InputPort => {
            ref_popover(s, n, px, anchor_y, right_safe, h, left_safe, top_safe)
                .anchored(
                    format!("port-{}-false", n.id),
                    rune::Side::Left,
                    rune::Align::Center,
                    tone::space::XS,
                )
                .anchored_in(boundary)
                .anchored_round()
        }
    };
    let stage = if keep_tools_live(s, n) {
        stage
    } else {
        stage.child(dismiss(w, viewport_h))
    };
    let mut overlay = el().size(w, viewport_h).absolute(0., 0.);
    if drama {
        // Rune already insets keyed anchor boundaries by eight points.
        let margin = tone::space::XS;
        overlay = overlay.child(
            el().key(boundary)
                .absolute(lane.left - margin, top_safe - margin)
                .size(lane.width() + 2. * margin, h - top_safe + 2. * margin),
        );
    }
    stage.child(overlay.child(pop))
}

/// Place the outside-click target beneath the two live command bars so that
/// moving directly from one picker to another takes a single press.
pub(super) fn keep_tools_live(s: &Studio, n: &Node) -> bool {
    s.drama_canvas()
        && matches!(
            n.kind,
            Kind::Image | Kind::Video | Kind::Audio | Kind::Text | Kind::Stage3D
        )
        && n.camera().is_none()
        && !s.draft.expanded
        && matches!(
            s.draft.popover,
            Some(which)
                if !matches!(
                    which,
                    NodePopover::Character | NodePopover::AssetCard | NodePopover::Dialogue
                )
        )
}
pub(super) fn dismiss(w: f32, h: f32) -> El {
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
        })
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
        let allow_i2v_fallback = n.kind == Kind::Video
            && s.draft
                .prefs_for(id)
                .map(|p| p.video_mode)
                .unwrap_or_default()
                == paida_core::render::VideoMode::Reference
            && s.session.linked_images(id).len() >= 2
            && matches!(
                cap,
                paida_generation::Capability::ReferenceToVideo
                    | paida_generation::Capability::ImageToVideo
            );
        let mut list = Vec::new();
        for p in s.session.services.profiles() {
            if !p.enabled {
                continue;
            }
            if p.effective_models()
                .iter()
                .any(|m| p.has_model_routes(&m.id))
            {
                for m in p.effective_models() {
                    if m.capabilities.iter().any(|candidate| {
                        candidate.video() == cap.video()
                            && !candidate.mask()
                            && (candidate.video() || candidate.image())
                    }) {
                        list.push((p, m));
                    }
                }
                continue;
            }
            let eff_cap = if p.supports(cap) {
                cap
            } else if allow_i2v_fallback && p.supports(paida_generation::Capability::ImageToVideo) {
                paida_generation::Capability::ImageToVideo
            } else if allow_i2v_fallback
                && p.supports(paida_generation::Capability::ReferenceToVideo)
            {
                paida_generation::Capability::ReferenceToVideo
            } else {
                continue;
            };
            let models = p.models_for(eff_cap);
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
                .fill(c(if selected { tone::SELECTED } else { tone::MENU }))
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
                    if prefs.model_id.as_deref() != Some(mid.as_str())
                        || prefs.service_id.as_deref() != Some(sid.as_str())
                    {
                        if !is_audio {
                            prefs.aspect_ratio = None;
                            prefs.resolution = None;
                            prefs.seconds = None;
                            prefs.generate_audio = None;
                        }
                        prefs.seed = None;
                    }
                    prefs.service_id = Some(sid.clone());
                    prefs.model_id = Some(mid.clone());
                    if !is_audio {
                        s.pin_node_model(id);
                    }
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
                .on_press(move |s: &mut Studio, tx: &mut Tx| {
                    s.draft.close_popover();
                    let prefs = s.draft.prefs_for(id);
                    s.open_media_model_settings(
                        prefs.and_then(|p| p.service_id.clone()),
                        prefs.and_then(|p| p.model_id.clone()),
                    );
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
    let any_kind = n.kind == Kind::Text || s.draft.popover == Some(NodePopover::InputPort);
    let linked_only = s.draft.popover == Some(NodePopover::LinkedInputs);
    let title = if linked_only {
        format!("输入参考 · {} 项", connected.len())
    } else if any_kind {
        "添加画布参考".to_owned()
    } else {
        "连接画布参考图".to_owned()
    };
    // The first rows under +N show the tail omitted by the strip. Do not
    // mix unconnected nodes into this list, even on a large project.
    let candidates: Vec<&Node> = if linked_only {
        connected
            .iter()
            .rev()
            .filter_map(|from| s.board.get(*from))
            .collect()
    } else {
        let blocked = super::composer::ref_picker::downstream_ids(&s.board, id);
        s.board
            .nodes
            .values()
            .rev()
            .filter(|other| {
                !blocked.contains(&other.id)
                    && other.kind != Kind::Timeline
                    && (n.kind != Kind::Timeline || matches!(other.kind, Kind::Video | Kind::Audio))
                    && (any_kind || other.kind == Kind::Image)
            })
            .collect()
    };
    let pop_w = 276_f32.min(w - left_safe - 12.);
    let inner_w = pop_w - 20.;
    let row_h = 38.;
    let row_gap = tone::space::XXS * 0.5;
    let count = candidates.len().max(1) as f32;
    let body_h = (count * row_h + (count - 1.) * row_gap).min(210.);
    let avail_h = (anchor_y - top_safe - 6.).clamp(96., (h - top_safe - 16.).max(96.));
    let pop_h = (body_h + 44.).min(avail_h);
    let x = (px + 140.).clamp(left_safe, (w - pop_w - 12.).max(left_safe));
    let y = pop_y(anchor_y, pop_h, h, top_safe);

    let mut list = col()
        .size(inner_w, (pop_h - 42.).max(row_h))
        .gap(row_gap)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(tone::radius::ELEMENT);

    if candidates.is_empty() {
        list = list.child(el().size(inner_w, 38.).center().child(label(
            if any_kind {
                "画布上暂无其他节点"
            } else {
                "画布上暂无其他图片节点"
            },
            tone::font::CAPTION,
            tone::MUTED,
        )));
    } else {
        for other in candidates {
            if linked_only {
                list = list.child(linked_reference(n.id, other, inner_w, row_h));
                continue;
            }
            let oid = other.id;
            let linked = connected.binary_search(&oid).is_ok();
            let mut item = row()
                .key(format!("node-ref-opt-{oid}"))
                .button_role()
                .label(format!(
                    "{} {}",
                    if linked { "取消引用" } else { "引用" },
                    other.title
                ))
                .a11y_selected(linked)
                .size(inner_w, row_h)
                .items_center()
                .gap(tone::space::XS)
                .px(10.)
                .shrink_by(0.)
                .radius(tone::radius::ELEMENT)
                .fill(c(if linked { tone::SELECTED } else { tone::MENU }))
                .hover(c(tone::ROW.hover))
                .press(c(tone::ROW.pressed))
                .cursor(Cursor::Pointer)
                .child(
                    paida_ui::glyph::scaled(
                        if linked {
                            "check"
                        } else {
                            match other.kind {
                                Kind::Image => "image",
                                Kind::Video => "video",
                                Kind::Audio => "wave",
                                Kind::Stage3D => "stage3d",
                                Kind::Timeline => "filmstrip",
                                Kind::Text => "text",
                            }
                        },
                        14.,
                        if linked { tone::BLUE } else { tone::LESS },
                    )
                    .shrink_by(0.),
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
                    .truncate_fade(),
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
        .role(if linked_only { "group" } else { "listbox" })
        .label(title.clone())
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
            caption(title, tone::font::CAPTION, tone::font::MEDIUM, tone::LESS).absolute(12., 10.),
        )
        .child(list.absolute(10., 34.))
}

/// Locating the source and removing the edge use independent hit targets.
fn linked_reference(target: Id, source: &Node, width: f32, height: f32) -> El {
    use paida_ui::controls::{Style, action, scaled_tool};
    use tone::{font, metrics, radius, space};
    let from = source.id;
    let key = format!("node-ref-locate-{from}");
    let hint = format!("定位 {}", source.title);
    let drawing = match source.kind {
        Kind::Text => "text",
        Kind::Image => "image",
        Kind::Video => "video",
        Kind::Audio => "wave",
        Kind::Stage3D => "stage3d",
        Kind::Timeline => "filmstrip",
    };
    let body_w = width - metrics::HIT - space::XXS;
    let locate = action(
        &key,
        &hint,
        body_w,
        metrics::HIT,
        move |s: &mut Studio, tx| {
            s.draft.close_popover();
            s.sync_text();
            let [w, h] = s.editor.viewport.get();
            s.locate_node(from, w, h);
            tx.instant();
        },
    )
    .radius(radius::ELEMENT)
    .hover(c(tone::ROW.hover))
    .press(c(tone::ROW.pressed))
    .child(
        row()
            .size(body_w, metrics::HIT)
            .px(space::XS)
            .items_center()
            .gap(space::XS)
            .child(paida_ui::glyph::scaled(
                drawing,
                metrics::LABEL_ICON,
                tone::LESS,
            ))
            .child(
                caption(source.title.clone(), font::BODY, font::NORMAL, tone::INK)
                    .max_w(body_w - 3. * space::XS - metrics::LABEL_ICON)
                    .single_line()
                    .truncate_fade(),
            ),
    );
    let remove = scaled_tool(
        format!("node-ref-opt-{from}"),
        "close",
        &format!("取消引用 {}", source.title),
        [metrics::HIT; 2],
        metrics::LABEL_ICON,
        Style::Plain,
        move |s: &mut Studio, tx| {
            s.edit(Operation::Disconnect(Link { from, to: target }));
            s.draft.close_popover();
            tx.instant();
        },
    );
    row()
        .size(width, height)
        .items_center()
        .gap(space::XXS)
        .shrink_by(0.)
        .child(paida_ui::hint::<Studio>(locate, &key, &hint))
        .child(remove)
}
