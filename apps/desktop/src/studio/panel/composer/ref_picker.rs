//! Acyclic canvas text/image reference picker and local import action for
//! Image and Video node composers (`+` and `@`).
use super::super::params_popover::pop_y;
use super::super::{NodePopover, panel_backing};
use super::references::open_files;
use super::shot;
use crate::canvas::{Id, Kind, Node};
use crate::studio::*;
use paida_service::{Operation, operations::Link};
use paida_ui::{
    appearance::Elevation,
    glyph::scaled as glyph,
    paint::caption,
    tokens::{font, metrics, radius, space},
};
use rune::{Cursor, col, row};
use std::collections::BTreeSet;

const PAD_X: f32 = 10.;
const HEADER_H: f32 = 34.;
const FOOTER_GAP: f32 = 6.;
const FOOTER_H: f32 = 48.;
const SECTION_H: f32 = 22.;
const ROW_H: f32 = 40.;
const ROW_GAP: f32 = 2.;
const THUMB: f32 = 28.;
const CHECK_W: f32 = 18.;
const MAX_BODY_H: f32 = 236.;

/// Collect `target` and every downstream node reachable via outgoing edges so
/// callers can exclude self-loops and cycle-forming candidates in one pass.
pub(in crate::studio::panel) fn downstream_ids(board: &Board, target: Id) -> BTreeSet<Id> {
    let mut blocked = BTreeSet::new();
    let mut stack = vec![target];
    while let Some(cur) = stack.pop() {
        if blocked.insert(cur) {
            stack.extend(board.outputs(cur));
        }
    }
    blocked
}

fn text_snippet(raw: &str) -> String {
    let mut out = String::new();
    let mut last_space = false;
    let mut count = 0usize;
    for ch in raw.trim().chars() {
        if ch.is_whitespace() {
            if !out.is_empty() && !last_space {
                out.push(' ');
                count += 1;
                last_space = true;
            }
        } else {
            out.push(ch);
            count += 1;
            last_space = false;
        }
        if count >= 48 {
            out.push('…');
            break;
        }
    }
    out
}

fn section_header(text: String, width: f32) -> El {
    row()
        .size(width, SECTION_H)
        .px(space::XS)
        .items_center()
        .shrink_by(0.)
        .child(
            caption(text, font::DETAIL, font::MEDIUM, tone::LESS)
                .max_w((width - 2. * space::XS).max(20.))
                .single_line()
                .truncate_fade(),
        )
}

pub(super) fn insert_picture(s: &mut Studio, source: Id, tx: &mut Tx) {
    let Some(target) = s.draft.owner else {
        return;
    };
    if s.current() != Some(target)
        || !s.board.has_link(source, target)
        || s.board.get(source).is_none_or(|n| n.image.is_none())
        || s.draft.input.is_composing()
    {
        return;
    }
    if let Some(ids) = s.draft.prefs_mut(target).image_reference_ids.as_mut()
        && !ids.contains(&source)
    {
        ids.push(source);
    }
    let label = paida_core::render::image_mention(source);
    s.draft
        .input
        .insert_pill(format!("picture-{source}"), &label);
    s.sync_text();
    s.draft.close_popover();
    tx.focus("node-prompt", false);
    tx.instant();
}

fn ref_row(s: &Studio, target: Id, other: &Node, linked: bool, inner_w: f32) -> El {
    let oid = other.id;
    let is_text = other.kind == Kind::Text;
    let motion = other.kind == Kind::Video;
    let av = motion || other.kind == Kind::Audio;
    let linked = if av {
        shot::selected(s, target, other.kind).contains(&oid)
    } else {
        linked
    };
    let mention = s.draft.popover == Some(NodePopover::RefPicker);
    let insert = mention && !is_text && (other.image.is_some() || av);
    let inspect = mention && linked && is_text && !other.prompt.trim().is_empty();
    let action_label = if insert {
        "插入"
    } else if inspect {
        "预览"
    } else if linked {
        "取消引用"
    } else {
        "引用"
    };
    let aria = if av {
        format!(
            "{action_label}{}参考 {}",
            if motion { "视频" } else { "音频" },
            other.title
        )
    } else if is_text {
        format!("{action_label}文本参考 {}", other.title)
    } else {
        format!("{action_label}图片参考 {}", other.title)
    };
    let preview = el()
        .size(THUMB, THUMB)
        .shrink_by(0.)
        .radius(radius::SMALL)
        .clip_rounded(radius::SMALL)
        .border(space::HAIR, c(tone::EDGE_SOFT))
        .center();
    let preview = if av {
        preview.fill(c(tone::PAPER)).child(glyph(
            if motion { "video" } else { "volume" },
            metrics::LABEL_ICON,
            tone::LESS,
        ))
    } else if is_text {
        preview
            .fill(c(if linked {
                tone::ACCENT_SOFT
            } else {
                tone::PAPER
            }))
            .child(glyph(
                "text",
                metrics::LABEL_ICON,
                if linked { tone::BLUE } else { tone::INK },
            ))
    } else if let Some(path) = other.image.as_ref() {
        preview.fill(c(tone::MEDIA_TILE)).child(
            el().size(THUMB, THUMB)
                .pixels_fit(&s.still_card(oid, path, 360.), SurfaceFit::Fill),
        )
    } else {
        preview
            .fill(c(tone::PAPER))
            .child(glyph("image", metrics::LABEL_ICON, tone::MUTED))
    };
    let subtitle = if motion {
        "视频 · 只发送画面".into()
    } else if av {
        "音频 · 作为参考".into()
    } else if is_text && other.prompt.trim().is_empty() {
        "空文本 · 未发送".to_owned()
    } else if is_text {
        text_snippet(&other.prompt)
    } else if other.image.is_some() {
        "图片".to_owned()
    } else {
        "空图片 · 未发送".to_owned()
    };
    // Padding (2 * XS) + preview + two gaps (2 * XS) + trailing check slot.
    let fixed = 4. * space::XS + THUMB + CHECK_W;
    let text_w = (inner_w - fixed).max(40.);
    let mut item = row()
        .key(format!("node-ref-opt-{oid}"))
        .button_role()
        .label(aria)
        .a11y_selected(linked)
        .size(inner_w, ROW_H)
        .items_center()
        .gap(space::XS)
        .px(space::XS)
        .shrink_by(0.)
        .radius(radius::ELEMENT)
        .fill(c(if linked { tone::SELECTED } else { tone::MENU }))
        .hover(c(tone::ROW.hover))
        .press(c(tone::ROW.pressed))
        .cursor(Cursor::Pointer)
        .child(preview)
        .child(
            col()
                .w(text_w)
                .gap(1.)
                .child(
                    caption(
                        other.title.clone(),
                        font::CAPTION,
                        if linked { font::MEDIUM } else { font::NORMAL },
                        tone::INK,
                    )
                    .max_w(text_w)
                    .single_line()
                    .truncate_fade(),
                )
                .child(
                    label(subtitle, font::DETAIL, tone::MUTED)
                        .max_w(text_w)
                        .single_line()
                        .truncate_fade(),
                ),
        )
        .child(if linked {
            el().size(CHECK_W, CHECK_W)
                .shrink_by(0.)
                .center()
                .child(glyph("check", metrics::LABEL_ICON, tone::BLUE))
        } else {
            el().size(CHECK_W, CHECK_W).shrink_by(0.)
        })
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            if av {
                shot::choose_media(s, target, oid, insert, tx);
                return;
            }
            if inspect {
                s.draft.toggle_popover(NodePopover::TextReference(oid));
                tx.instant();
                return;
            }
            if insert && linked {
                insert_picture(s, oid, tx);
                return;
            }
            let link = Link {
                from: oid,
                to: target,
            };
            let op = if linked {
                Operation::Disconnect(link)
            } else {
                Operation::Connect(link)
            };
            s.edit(op);
            let now = s.board.has_link(oid, target);
            if !is_text && let Some(ids) = &mut s.draft.prefs_mut(target).image_reference_ids {
                if now && !ids.contains(&oid) {
                    ids.push(oid);
                }
                if !now {
                    ids.retain(|v| *v != oid);
                }
            }
            if !is_text {
                s.pin_node_model(target);
            }
            if insert {
                insert_picture(s, oid, tx);
            }
            s.draft.close_popover();
            tx.instant();
        });
    if linked {
        item = item.border(space::HAIR, c(tone::EDGE_SOFT));
    }
    item
}

#[allow(clippy::too_many_arguments)]
pub(in crate::studio::panel) fn media_popover(
    s: &Studio,
    n: &Node,
    px: f32,
    anchor_y: f32,
    right_safe: f32,
    h: f32,
    left_safe: f32,
    top_safe: f32,
) -> El {
    let id = n.id;
    let connected = s.session.board.inputs(id);
    let blocked = downstream_ids(&s.board, id);
    let mut text_nodes: Vec<&Node> = Vec::new();
    let mut image_nodes: Vec<&Node> = Vec::new();
    let video_only = s.draft.video_references_only;
    let videos = shot::slot_available(s, id, Kind::Video);
    let audios = shot::slot_available(s, id, Kind::Audio);
    for other in s.board.nodes.values().rev() {
        if blocked.contains(&other.id) || (video_only && other.kind != Kind::Video) {
            continue;
        }
        match other.kind {
            Kind::Text if !other.prompt.trim().is_empty() || s.board.has_link(other.id, id) => {
                text_nodes.push(other)
            }
            Kind::Video if videos > 0 && other.roll.main().is_some() => image_nodes.push(other),
            Kind::Audio if audios > 0 && other.audio.is_some() => image_nodes.push(other),
            Kind::Image if other.image.is_some() || s.board.has_link(other.id, id) => {
                image_nodes.push(other)
            }
            _ => {}
        }
    }

    let t = text_nodes.len();
    let m = image_nodes.len();
    let content_h = if t == 0 && m == 0 {
        44.
    } else if t > 0 && m > 0 {
        2. * SECTION_H + (t + m) as f32 * ROW_H + space::XS + (2 + t + m) as f32 * ROW_GAP
    } else {
        let count = t + m;
        SECTION_H + count as f32 * ROW_H + count as f32 * ROW_GAP
    };

    let pop_w = 296_f32.min((right_safe - left_safe - space::SM).max(168.));
    let inner_w = (pop_w - 2. * PAD_X).max(140.);
    let min_pop_h = HEADER_H + 32. + FOOTER_GAP + FOOTER_H;
    let avail_h = (anchor_y - top_safe - 6.)
        .min(h - top_safe - space::MD)
        .max(min_pop_h);
    let body_h = content_h.min(MAX_BODY_H);
    let pop_h = (HEADER_H + body_h + FOOTER_GAP + FOOTER_H).min(avail_h);
    let list_h = (pop_h - HEADER_H - FOOTER_GAP - FOOTER_H).max(32.);
    let offset = if s.draft.popover == Some(NodePopover::AddReference) {
        space::MD
    } else {
        140.
    };
    let x = (px + offset).clamp(left_safe, (right_safe - pop_w - space::SM).max(left_safe));
    let y = pop_y(anchor_y, pop_h, h, top_safe);

    let mut list = col()
        .size(inner_w, list_h)
        .gap(ROW_GAP)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        })
        .clip_rounded(radius::ELEMENT);

    if t == 0 && m == 0 {
        list = list.child(
            el().size(inner_w, 44.).center().child(
                label(
                    if video_only {
                        "请先导入视频，再选作画面参考"
                    } else {
                        "画布上暂无可用文字或图片"
                    },
                    font::CAPTION,
                    tone::MUTED,
                )
                .max_w((inner_w - space::MD).max(40.))
                .single_line()
                .truncate_fade(),
            ),
        );
    } else {
        if t > 0 {
            list = list.child(section_header(format!("文字 · {t}"), inner_w));
            for other in text_nodes {
                let linked = connected.binary_search(&other.id).is_ok();
                list = list.child(ref_row(s, id, other, linked, inner_w));
            }
        }
        if t > 0 && m > 0 {
            list = list.child(el().size(inner_w, space::XS).shrink_by(0.));
        }
        if m > 0 {
            let header = if video_only {
                format!("参考视频 · 仅发送画面 · 最多 {videos} 段")
            } else if videos + audios > 0 {
                format!("图片 · 视频上限 {videos} · 音频上限 {audios}")
            } else {
                format!("图片 · {m}")
            };
            list = list.child(section_header(header, inner_w));
            for other in image_nodes {
                let linked = connected.binary_search(&other.id).is_ok();
                list = list.child(ref_row(s, id, other, linked, inner_w));
            }
        }
    }

    let import_label = if video_only {
        "从本机导入参考视频"
    } else {
        "从本机导入素材"
    };
    let import_btn = row()
        .key("node-ref-import")
        .button_role()
        .label(import_label)
        .size(inner_w, metrics::HIT)
        .px(space::XS)
        .items_center()
        .gap(space::XS)
        .radius(radius::ELEMENT)
        .fill(c(tone::CARD))
        .hover(c(tone::ROW.hover))
        .press(c(tone::ROW.pressed))
        .cursor(Cursor::Pointer)
        .child(glyph("import", metrics::LABEL_ICON, tone::INK).shrink_by(0.))
        .child(
            caption(
                format!("{import_label}…"),
                font::CAPTION,
                font::MEDIUM,
                tone::INK,
            )
            .max_w((inner_w - 3. * space::XS - metrics::LABEL_ICON).max(40.))
            .single_line()
            .truncate_fade(),
        )
        .on_press(move |s: &mut Studio, tx: &mut Tx| {
            s.draft.close_popover();
            open_files(id, s, tx, video_only);
            tx.instant();
        });

    el().key("node-ref-popover")
        .role("group")
        .label("添加参考素材")
        .size(pop_w, pop_h)
        .absolute(x, y)
        .radius(radius::TILE)
        .fill(c(tone::MENU))
        .border(space::HAIR, c(tone::EDGE))
        .elevation(tone::POPOVER_SHADOW)
        .on_wheel_any(|_, _| true)
        .on_magnify(|_: &mut Studio, _, _| true)
        .child(panel_backing(pop_w, pop_h))
        .child(
            caption(
                if video_only {
                    "添加参考视频 · 仅发送画面"
                } else if s.draft.popover == Some(NodePopover::RefPicker) {
                    "引用文字或插入素材"
                } else {
                    "添加参考"
                },
                font::CAPTION,
                font::MEDIUM,
                tone::LESS,
            )
            .max_w((inner_w - 4.).max(40.))
            .single_line()
            .truncate_fade()
            .absolute(12., 10.),
        )
        .child(list.absolute(PAD_X, HEADER_H))
        .child(
            el().size(inner_w, space::HAIR)
                .fill(c(tone::EDGE_SOFT))
                .absolute(PAD_X, pop_h - FOOTER_H),
        )
        .child(import_btn.absolute(PAD_X, pop_h - metrics::HIT - space::XS))
}

/// Inspect what this input actually contributes without changing the selection.
pub(in crate::studio::panel) fn preview(
    s: &Studio,
    target: Id,
    source: Id,
    [px, py, left, right, top, h]: [f32; 6],
) -> El {
    use paida_ui::controls::{self as kit, Style};
    let Some(node) = s
        .board
        .get(source)
        .filter(|v| v.kind == Kind::Text && s.board.has_link(source, target))
    else {
        return el().size(0., 0.);
    };
    let w = (right - left - space::SM).clamp(196., 346.);
    let inner = w - 2. * space::MD;
    let x = (px + space::MD).clamp(left, (right - w - space::XS).max(left));
    let height = (h - top - space::LG).min(220.);
    let y = pop_y(py, height, h, top);
    let title = format!("{} · {} 字", node.title, node.prompt.trim().chars().count());
    let close = kit::scaled_tool(
        "text-reference-close",
        "close",
        "关闭预览",
        [metrics::HIT; 2],
        metrics::LABEL_ICON,
        Style::Plain,
        |s: &mut Studio, tx: &mut Tx| {
            s.draft.close_popover();
            tx.instant();
        },
    );
    let locate = kit::button(
        "text-reference-locate",
        "定位来源",
        80.,
        metrics::HIT,
        false,
        true,
        move |s: &mut Studio, tx: &mut Tx| {
            s.draft.close_popover();
            let [w, h] = s.editor.viewport.get();
            s.locate_node(source, w, h);
            tx.instant();
        },
    );
    let remove = kit::button(
        "text-reference-unlink",
        "移除引用",
        80.,
        metrics::HIT,
        false,
        true,
        move |s: &mut Studio, tx: &mut Tx| {
            s.draft.close_popover();
            s.edit(Operation::Disconnect(Link {
                from: source,
                to: target,
            }));
            tx.instant();
        },
    );
    let btn_y = height - metrics::HIT - space::SM;
    el().key("text-reference-preview")
        .role("group")
        .label("预览文字参考")
        .absolute(x, y)
        .size(w, height)
        .radius(radius::TILE)
        .fill(c(tone::MENU))
        .border(space::HAIR, c(tone::EDGE_SOFT))
        .elevation(tone::POPOVER_SHADOW)
        .on_wheel_any(|_, _| true)
        .on_magnify(|_: &mut Studio, _, _| true)
        .child(panel_backing(w, height))
        .child(
            caption(title, font::BODY, font::MEDIUM, tone::INK)
                .max_w(inner - 2. * metrics::HIT)
                .single_line()
                .truncate_fade()
                .absolute(space::MD, space::MD),
        )
        .child(close.absolute(w - space::XS - metrics::HIT, space::XS))
        .child(locate.absolute(space::SM, btn_y))
        .child(remove.absolute(w - space::SM - 80., btn_y))
        .child(
            col()
                .key("text-reference-scroll")
                .size(inner, btn_y - 3. * space::MD - space::SM)
                .absolute(space::MD, 3. * space::MD)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .clip_rounded(radius::ELEMENT)
                .child(
                    label(node.prompt.trim(), font::BODY, tone::SECONDARY)
                        .key("text-reference-content")
                        .wrap()
                        .max_w(inner - space::XXS)
                        .shrink_by(0.),
                ),
        )
}
