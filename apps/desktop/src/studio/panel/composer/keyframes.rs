//! Jimeng-style VideoMode selector (`首尾帧` / `全能参考`) and `[首帧] ⇄ [尾帧]`
//! keyframe slot strip for canvas Video nodes.
use super::super::params_popover::pop_y;
use super::super::{NodePopover, panel_backing};
use super::ref_picker::downstream_ids;
use super::references::text_ref_thumb;
use crate::canvas::{Id, Kind, Node};
use crate::studio::*;
use paida_core::{jobs::FrameRole, render::VideoMode};
use paida_service::{Operation, operations::Link};
use paida_ui::{
    appearance::Elevation,
    controls::{self as kit, Style},
    glyph::scaled as glyph,
    paint::caption,
    tokens::{font, metrics, radius, space},
};
use rune::{Cursor, FileDialogOptions, col, row};

const STRIP_LEFT: f32 = space::MD;
const RIGHT_ACTIONS_INSET: f32 = 64.;
const STRIP_RIGHT_GAP: f32 = space::SM;
const SLOT_GAP: f32 = space::XS;
const SWAP_W: f32 = 28.;
const PAD_X: f32 = 10.;
const ROW_H: f32 = 42.;
const THUMB: f32 = 28.;

/// Resolve active `(first_frame, last_frame)` slots for a video node against its
/// currently connected image inputs.
pub(in crate::studio) fn resolve_keyframes(s: &Studio, id: Id) -> (Option<Id>, Option<Id>) {
    if let Some(prefs) = s.draft.prefs_for(id)
        && let Some((first, last)) = prefs.keyframes
    {
        // Director submissions can reference a thumbnail explicitly. Keep
        // it in its own slot, while ordinary generation remains image-only.
        let valid = |source: &Id| {
            s.board.has_link(*source, id)
                && s.board.get(*source).is_some_and(|node| {
                    node.image.is_some()
                        || (prefs.director_sources.contains(source)
                            && matches!(node.kind, Kind::Stage3D | Kind::Video))
                })
        };
        let a = first.filter(valid);
        let b = last.filter(|x| valid(x) && Some(*x) != a);
        return (a, b);
    }
    if let Some(prefs) = s.draft.prefs_for(id)
        && prefs.video_mode == VideoMode::FirstLastFrame
        && prefs
            .service_id
            .as_deref()
            .zip(prefs.model_id.as_deref())
            .is_some_and(|(sid, model)| {
                s.session
                    .services
                    .profiles()
                    .iter()
                    .any(|p| p.id == sid && p.has_model_routes(model))
            })
    {
        return (None, None);
    }
    let linked = s.session.linked_images(id);
    let first = linked.first().copied();
    let last = linked.get(1).copied().filter(|x| Some(*x) != first);
    (first, last)
}

/// Ordered image IDs to send in `FirstLastFrame` mode. Never promotes a lone
/// end-frame `(None, Some(b))` into a start frame.
pub(in crate::studio) fn keyframe_uploads(s: &Studio, id: Id) -> Vec<Id> {
    match resolve_keyframes(s, id) {
        (Some(a), Some(b)) => vec![a, b],
        (Some(a), None) => vec![a],
        (None, _) => Vec::new(),
    }
}

pub(in crate::studio) fn has_missing_first_frame(s: &Studio, id: Id) -> bool {
    matches!(resolve_keyframes(s, id), (None, _))
}

pub(in crate::studio) fn invalid_frame(s: &Studio, id: Id) -> Option<&'static str> {
    let prefs = s.draft.prefs_for(id)?;
    if prefs.video_mode == VideoMode::Reference {
        let expected = prefs.keyframes?;
        if expected.0.is_none() && expected.1.is_some() {
            return Some("全能参考模式下请先指定起幅，再指定收幅");
        }
        let active = super::anchors::resolve_reference_anchors(s, id);
        if expected.0 != active.0 {
            return Some("起幅锚点图片已失效，请清除或重新选择起幅");
        }
        if expected.1 != active.1 {
            return Some("收幅锚点图片已失效，请清除或重新选择收幅");
        }
        return None;
    }
    if prefs.video_mode != VideoMode::FirstLastFrame {
        return None;
    }
    if s.session.pending_keyframe(id, FrameRole::First)
        || s.session.pending_keyframe(id, FrameRole::Last)
    {
        return Some("首尾帧图片正在导入，请稍后预检");
    }
    let expected = prefs.keyframes?;
    let active = resolve_keyframes(s, id);
    if expected.0 != active.0 {
        Some("首帧连接已失效，请清除或重新选择首帧")
    } else if expected.1 != active.1 {
        Some("尾帧连接已失效，请清除或重新选择尾帧")
    } else {
        None
    }
}

pub(in crate::studio) fn swap_keyframes(s: &mut Studio, id: Id) {
    let (a, b) = resolve_keyframes(s, id);
    if let (Some(first), Some(last)) = (a, b) {
        s.draft.prefs_mut(id).keyframes = Some((Some(last), Some(first)));
    }
}

pub(in crate::studio) fn set_keyframe(s: &mut Studio, id: Id, is_first: bool, source: Option<Id>) {
    if let Some(src) = source
        && !s.board.has_link(src, id)
    {
        s.edit(Operation::Connect(Link { from: src, to: id }));
        if !s.board.has_link(src, id) {
            return;
        }
    }
    let is_ref_mode = s
        .draft
        .prefs_for(id)
        .is_none_or(|p| p.video_mode == VideoMode::Reference);
    let (mut a, mut b) = if is_ref_mode {
        super::anchors::resolve_reference_anchors(s, id)
    } else {
        s.draft
            .prefs_for(id)
            .and_then(|p| p.keyframes)
            .unwrap_or_else(|| resolve_keyframes(s, id))
    };
    if is_first {
        a = source;
        if a.is_some() && a == b {
            b = None;
        }
    } else {
        b = source;
        if b.is_some() && b == a {
            a = None;
        }
    }
    let prefs = s.draft.prefs_mut(id);
    prefs.keyframes = if is_ref_mode && a.is_none() && b.is_none() {
        None
    } else {
        Some((a, b))
    };
    if is_ref_mode
        && let Some(src) = source
        && let Some(refs) = prefs.image_reference_ids.as_mut()
    {
        refs.retain(|x| *x != src);
    }
    s.pin_node_model(id);
}

fn open_keyframe_file(id: Id, is_first: bool, studio: &mut Studio, tx: &mut Tx) {
    studio.sync_text();
    let source = studio.session.root.clone();
    let canvas = studio.board.active_canvas_id();
    let role = if is_first {
        FrameRole::First
    } else {
        FrameRole::Last
    };
    let snapshot = move |s: &Studio| {
        let shot = s.board.get(id)?.shot.as_deref()?;
        let pair = shot.keyframes.unwrap_or_default();
        Some((
            shot.video_mode,
            shot.service_id.clone(),
            shot.model_id.clone(),
            if is_first { pair.0 } else { pair.1 },
        ))
    };
    let original = snapshot(studio);
    let title = if is_first {
        "导入首帧图片并连接到节点"
    } else {
        "导入尾帧图片并连接到节点"
    };
    tx.open_file(
        FileDialogOptions {
            title: title.into(),
            filters: super::references::image_filters(),
            ..Default::default()
        },
        move |s: &mut Studio, result, tx| {
            let file = match result {
                Ok(Some(path)) => path,
                Ok(None) => return,
                Err(e) => return s.session.jobs.note(format!("选择文件失败 · {e}")),
            };
            if !s.accepts_picker(&source) {
                return;
            }
            s.sync_text();
            if canvas != s.board.active_canvas_id() || original.is_none() || original != snapshot(s)
            {
                return s.session.jobs.note("目标画布、镜头或帧已更改，本次未导入");
            }
            // The role travels with the job. Reading the current selection or
            // looking for the next linked image here races decoding.
            match s.session.queue_keyframe(id, role, file) {
                Ok(_) => tx.wake_after(Duration::from_millis(50)),
                Err(reason) => s.session.jobs.note(reason),
            }
        },
    );
}

fn text_slot_budget(pw: f32, side: f32) -> usize {
    let limit = pw - RIGHT_ACTIONS_INSET - STRIP_RIGHT_GAP;
    let keyframe_w = 2. * side + SWAP_W + 2. * SLOT_GAP;
    let avail = limit - STRIP_LEFT - keyframe_w;
    if avail < side + SLOT_GAP {
        return 0;
    }
    (avail / (side + SLOT_GAP)).floor() as usize
}

pub(super) fn strip(s: &Studio, n: &Node, pw: f32, side: f32, large: bool, compact: bool) -> El {
    let id = n.id;
    let y = if large {
        16.
    } else if compact {
        6.
    } else {
        12.
    };
    let (first, last) = resolve_keyframes(s, id);
    let mut items = row()
        .key("node-reference-strip")
        .gap(SLOT_GAP)
        .items_center()
        .absolute(if s.drama_canvas() { 21. } else { STRIP_LEFT }, y);

    let texts = s.session.linked_texts(id);
    let width = if s.drama_canvas() {
        if large { 80. } else { 62. }
    } else {
        side
    };
    let cap = if s.drama_canvas() {
        // Keep space for both named frames, the optional swap and the +.
        let free = (pw - 68. - 2. * width - side - 3. * SLOT_GAP - SWAP_W).max(0.);
        (free / (side + SLOT_GAP)).floor() as usize
    } else {
        text_slot_budget(pw, side)
    };
    if cap > 0 && !texts.is_empty() {
        let (visible, hidden) = if texts.len() <= cap {
            (texts.len(), 0)
        } else {
            (cap - 1, texts.len() - (cap - 1))
        };
        for &tid in texts.iter().take(visible) {
            if let Some(src) = s.session.board.get(tid) {
                items = items.child(text_ref_thumb(s, src, side));
            }
        }
        if hidden > 0 {
            let key = "node-ref-overflow";
            let tip = format!("查看全部 {} 条文字参考（其余 {} 条）", texts.len(), hidden);
            let open = s.draft.popover == Some(NodePopover::LinkedInputs);
            let btn = kit::action(key, &tip, side, side, |studio: &mut Studio, tx| {
                studio.draft.toggle_popover(NodePopover::LinkedInputs);
                tx.instant();
            })
            .shrink_by(0.)
            .a11y_selected(open)
            .radius(radius::ELEMENT)
            .fill(c(if open {
                tone::TOOL.active
            } else {
                tone::HOVER_SOFT
            }))
            .hover(c(tone::TOOL.hover))
            .press(c(tone::TOOL.pressed))
            .border(space::HAIR, c(if open { tone::BLUE } else { tone::SLOT }))
            .center()
            .child(caption(
                format!("+{hidden}"),
                if side < 36. {
                    font::DETAIL
                } else {
                    font::CAPTION
                },
                font::MEDIUM,
                if open { tone::BLUE } else { tone::INK },
            ));
            items = items.child(paida_ui::hint::<Studio>(btn, key, &tip));
        }
    }

    let swap_enabled = first.is_some() && last.is_some();
    let swap_btn = kit::scaled_tool(
        "swap-keyframes",
        "swap",
        if swap_enabled {
            "交换首尾帧"
        } else {
            "同时选择首帧和尾帧后可交换"
        },
        [SWAP_W; 2],
        metrics::LABEL_ICON,
        if swap_enabled {
            Style::Plain
        } else {
            Style::Disabled
        },
        move |studio: &mut Studio, tx| {
            swap_keyframes(studio, id);
            tx.instant();
        },
    )
    .shrink_by(0.)
    .radius(radius::SMALL);

    if s.drama_canvas() {
        let mut row = items
            .child(frame_slot(s, id, true, first, side, large))
            .child(frame_slot(s, id, false, last, side, large));
        if swap_enabled {
            row = row.child(swap_btn);
        }
        row.child(
            kit::scaled_tool(
                "add-ref",
                "plus",
                "选择或更换首尾帧素材",
                [side; 2],
                if large { 22. } else { metrics::TOOL_ICON },
                Style::Plain,
                move |s: &mut Studio, tx| s.open_card_references(id, tx),
            )
            .radius(radius::ELEMENT)
            .fill(c(tone::drama::ADD))
            .border(space::HAIR, c(tone::drama::TRACK)),
        )
    } else {
        items
            .child(frame_slot(s, id, true, first, side, large))
            .child(swap_btn)
            .child(frame_slot(s, id, false, last, side, large))
    }
}

fn frame_slot(
    s: &Studio,
    target: Id,
    is_first: bool,
    assigned: Option<Id>,
    side: f32,
    large: bool,
) -> El {
    let key = if is_first {
        "slot-first-frame"
    } else {
        "slot-last-frame"
    };
    let tag = if is_first { "首" } else { "尾" };
    let name = if is_first { "首帧" } else { "尾帧" };
    let open = s.draft.popover == Some(NodePopover::FrameSlot(is_first));
    let stored = s
        .draft
        .prefs_for(target)
        .and_then(|p| p.keyframes)
        .and_then(|pair| if is_first { pair.0 } else { pair.1 });
    let enabled = stored.is_some()
        || is_first
        || s.board
            .get(target)
            .map(|n| super::resolve_media(s, n))
            .is_none_or(|media| {
                !media.typed()
                    || media
                        .profile
                        .zip(media.model.as_ref())
                        .is_some_and(|(p, m)| {
                            p.supports_model_route(
                                &m.id,
                                paida_generation::Capability::FirstLastFrame,
                            )
                        })
            });
    let tip = match assigned.and_then(|aid| s.session.board.get(aid)) {
        None if !enabled => "当前模型不支持尾帧".into(),
        None if stored.is_some() => format!("{name}素材失效 · 请点击清除或更换"),
        Some(node) if matches!(node.kind, Kind::Stage3D | Kind::Video) => {
            format!(
                "{name} · {} · 封面参考，重新生成请换图或回导演台提案",
                node.title
            )
        }
        Some(node) => format!("{name} · {}（点击更换或清除）", node.title),
        None => format!("选择或导入{name}图片"),
    };
    let drama = s.drama_canvas();
    let width = if drama {
        if large { 80. } else { 62. }
    } else {
        side
    };
    let mut btn = kit::action(key, &tip, width, side, move |studio: &mut Studio, tx| {
        studio
            .draft
            .toggle_popover(NodePopover::FrameSlot(is_first));
        tx.instant();
    })
    .shrink_by(0.)
    .a11y_selected(open)
    .disabled(!enabled)
    .radius(radius::ELEMENT)
    .clip_rounded(radius::ELEMENT)
    .border(
        space::HAIR,
        c(if open {
            tone::BLUE
        } else if assigned.is_some() {
            tone::EDGE_SOFT
        } else {
            tone::SLOT
        }),
    )
    .press_scale(tone::duration::PRESS_SCALE);

    let picture = assigned.and_then(|aid| {
        let node = s.session.board.get(aid)?;
        match node.kind {
            Kind::Video => s.video_poster(node.roll.main()?),
            Kind::Stage3D => Some(
                s.source_picture(node.stage.as_ref()?.poster.as_ref()?, 160.)
                    .pixels()
                    .clone(),
            ),
            _ => Some(s.still_card(aid, node.image.as_ref()?, 360.)),
        }
    });
    if let Some(picture) = picture {
        btn = btn
            .fill(c(tone::MEDIA_TILE))
            .child(
                el().size(width, side)
                    .pixels_fit(&picture, SurfaceFit::Fill),
            )
            .child(
                el().size(18., 15.)
                    .radius(4.)
                    .fill(c(tone::MEDIA).alpha(0.84))
                    .center()
                    .absolute(2., side - 17.)
                    .child(caption(tag, font::MICRO, font::MEDIUM, tone::ON_MEDIA)),
            );
    } else if drama {
        let color = if enabled {
            tone::drama::MUTED
        } else {
            tone::drama::PLACEHOLDER
        };
        let mut body = col()
            .size(width, side)
            .center()
            .gap(if large { space::XXS } else { 0. });
        if side >= 36. {
            body = body.child(glyph("image", font::SECTION, color));
        }
        body = body.child(caption(
            format!("{name}图"),
            font::MICRO,
            font::NORMAL,
            color,
        ));
        btn = btn
            .fill(c(if open {
                tone::drama::SELECTED
            } else {
                tone::drama::ADD
            }))
            .border(space::HAIR, c(tone::drama::TRACK))
            .hover_fill(c(tone::ROW.hover))
            .press_fill(c(tone::ROW.pressed))
            .child(body);
    } else {
        btn = btn
            .fill(c(if open {
                tone::TOOL.active
            } else {
                tone::HOVER_SOFT
            }))
            .hover(c(tone::TOOL.hover))
            .press(c(tone::TOOL.pressed))
            .center()
            .child(
                col()
                    .center()
                    .gap(if large { 2. } else { 0. })
                    .child(glyph(
                        "plus",
                        if large { 15. } else { 13. },
                        if open { tone::BLUE } else { tone::SECONDARY },
                    ))
                    .child(caption(
                        name,
                        font::MICRO,
                        font::NORMAL,
                        if open { tone::BLUE } else { tone::LESS },
                    )),
            );
    }
    paida_ui::hint::<Studio>(btn, key, &tip)
}

#[allow(clippy::too_many_arguments)]
pub(in crate::studio::panel) fn mode_popover(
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
    let current = s
        .draft
        .prefs_for(id)
        .map(|p| p.video_mode)
        .unwrap_or_default();
    let pop_w = 224_f32.min((right_safe - left_safe - 16.).max(180.));
    let inner_w = pop_w - 2. * PAD_X;
    let pop_h = 2. * ROW_H + space::XXS + 16.;
    let pop_x = px.clamp(left_safe, (right_safe - pop_w - 8.).max(left_safe));
    let py = pop_y(anchor_y, pop_h, h, top_safe);
    let mut list = col().gap(space::XXS).absolute(PAD_X, 8.);

    for mode in VideoMode::ALL {
        let active = current == mode;
        let media = super::resolve_media(s, n);
        let enabled = s
            .draft
            .prefs_for(id)
            .and_then(|p| p.alternate.as_ref())
            .is_some_and(|other| other.settings.video_mode == mode)
            || media
                .profile
                .zip(media.model.as_ref())
                .is_none_or(|(p, m)| {
                    !super::shot_ui::typed(p, &m.id)
                        || super::shot_ui::mode_available(p, &m.id, mode)
                });
        let (key, icon_name, sub) = match mode {
            VideoMode::FirstLastFrame => (
                "video-mode-first_last_frame",
                "compare",
                "指定起始与结束画面",
            ),
            VideoMode::Reference => ("video-mode-reference", "layers", "引用素材与 @ 标记"),
        };
        let sub = if enabled {
            sub
        } else {
            "当前模型不支持 · 请检查模型设置"
        };
        let label_text = mode.label();
        let text_w = (inner_w - 58.).max(60.);
        let item = row()
            .key(key)
            .button_role()
            .label(format!("{label_text} · {sub}"))
            .a11y_selected(active)
            .disabled(!enabled)
            .size(inner_w, ROW_H)
            .px(space::XS)
            .gap(space::XS)
            .items_center()
            .radius(radius::ELEMENT)
            .fill(c(if active { tone::SELECTED } else { tone::MENU }))
            .hover(c(tone::ROW.hover))
            .press(c(tone::ROW.pressed))
            .cursor(Cursor::Pointer)
            .child(
                glyph(
                    icon_name,
                    metrics::TOOL_ICON,
                    if active { tone::BLUE } else { tone::SECONDARY },
                )
                .shrink_by(0.),
            )
            .child(
                col()
                    .w(text_w)
                    .gap(1.)
                    .child(
                        caption(
                            label_text,
                            font::CAPTION,
                            if active { font::MEDIUM } else { font::NORMAL },
                            tone::INK,
                        )
                        .single_line(),
                    )
                    .child(
                        label(sub, font::MICRO, tone::MUTED)
                            .max_w(text_w)
                            .single_line()
                            .truncate_fade(),
                    ),
            )
            .child(if active {
                glyph("check", metrics::LABEL_ICON, tone::BLUE).shrink_by(0.)
            } else {
                el().size(metrics::LABEL_ICON, metrics::LABEL_ICON)
                    .shrink_by(0.)
            })
            .on_press(move |studio: &mut Studio, tx: &mut Tx| {
                studio.node_mode(id, mode);
                studio.draft.close_popover();
                tx.instant();
            });
        list = list.child(item);
    }

    el().key("node-video-mode-popover")
        .role("dialog")
        .label("选择视频生成模式")
        .size(pop_w, pop_h)
        .absolute(pop_x, py)
        .radius(radius::MENU)
        .fill(c(tone::MENU))
        .border(space::HAIR, c(tone::OUTLINE))
        .elevation(tone::POPOVER_SHADOW)
        .child(panel_backing(pop_w, pop_h).on_press(|_: &mut Studio| {}))
        .child(list)
}

#[allow(clippy::too_many_arguments)]
pub(in crate::studio::panel) fn slot_popover(
    s: &Studio,
    n: &Node,
    is_first: bool,
    px: f32,
    anchor_y: f32,
    right_safe: f32,
    h: f32,
    left_safe: f32,
    top_safe: f32,
) -> El {
    let id = n.id;
    let is_ref_mode = s
        .draft
        .prefs_for(id)
        .is_none_or(|p| p.video_mode == VideoMode::Reference);
    let slot_name = match (is_ref_mode, is_first) {
        (true, true) => "起幅",
        (true, false) => "收幅",
        (false, true) => "首帧",
        (false, false) => "尾帧",
    };
    let other_name = match (is_ref_mode, is_first) {
        (true, true) => "收幅",
        (true, false) => "起幅",
        (false, true) => "尾帧",
        (false, false) => "首帧",
    };
    let (first, last) = if is_ref_mode {
        super::anchors::resolve_reference_anchors(s, id)
    } else {
        resolve_keyframes(s, id)
    };
    let pack_ids: Vec<Id> = if is_ref_mode {
        super::anchors::pack_assets(s, id)
            .into_iter()
            .map(|(pid, _)| pid)
            .collect()
    } else {
        Vec::new()
    };
    let current = if is_first { first } else { last }.or_else(|| {
        s.draft
            .prefs_for(id)
            .and_then(|p| p.keyframes)
            .and_then(|pair| if is_first { pair.0 } else { pair.1 })
    });
    let opposite = if is_first { last } else { first };
    let blocked = downstream_ids(&s.board, id);
    let mut candidates: Vec<&Node> = s
        .board
        .nodes
        .values()
        .filter(|other| {
            !blocked.contains(&other.id)
                && !pack_ids.contains(&other.id)
                && other.kind == Kind::Image
                && other.image.is_some()
        })
        .collect();
    candidates.sort_by_key(|other| (!s.board.has_link(other.id, id), other.id));

    let pop_w = 276_f32.min((right_safe - left_safe - 16.).max(200.));
    let inner_w = pop_w - 2. * PAD_X;
    let clear_h = if current.is_some() { 34. } else { 0. };
    let header_h = 32.;
    let footer_h = 44.;
    let max_rows_h = (h - top_safe - header_h - clear_h - footer_h - 28.).clamp(44., 210.);
    let rows_h = if candidates.is_empty() {
        44.
    } else {
        (candidates.len() as f32 * 42.).min(max_rows_h)
    };
    let pop_h = header_h + clear_h + rows_h + footer_h + 12.;
    let pop_x = px.clamp(left_safe, (right_safe - pop_w - 8.).max(left_safe));
    let py = pop_y(anchor_y, pop_h, h, top_safe);

    let mut content = col().gap(4.).absolute(PAD_X, 6.);
    content = content.child(
        row()
            .size(inner_w, 26.)
            .px(space::XS)
            .items_center()
            .child(caption(
                format!("选择{slot_name}图片"),
                font::CAPTION,
                font::MEDIUM,
                tone::SECONDARY,
            )),
    );
    if current.is_some() {
        content = content.child(
            row()
                .key("clear-keyframe-slot")
                .button_role()
                .label(format!("清除{slot_name}"))
                .size(inner_w, 30.)
                .px(space::XS)
                .gap(space::XS)
                .items_center()
                .radius(radius::ELEMENT)
                .hover(c(tone::ROW.hover))
                .press(c(tone::ROW.pressed))
                .cursor(Cursor::Pointer)
                .child(glyph("close", 13., tone::WARNING))
                .child(label(
                    format!("清除{slot_name}"),
                    font::CAPTION,
                    tone::WARNING,
                ))
                .on_press(move |studio: &mut Studio, tx: &mut Tx| {
                    set_keyframe(studio, id, is_first, None);
                    studio.draft.close_popover();
                    tx.instant();
                }),
        );
    }

    let mut scroll = col().gap(2.);
    if candidates.is_empty() {
        scroll = scroll.child(el().size(inner_w, 40.).center().child(label(
            "当前画布暂无可用图片",
            font::CAPTION,
            tone::MUTED,
        )));
    } else {
        for other in candidates {
            let oid = other.id;
            let chosen = current == Some(oid);
            let is_other = opposite == Some(oid);
            let linked = s.board.has_link(oid, id);
            let sub = if chosen {
                format!("当前{slot_name}")
            } else if is_other {
                format!("当前为{other_name}（点击改作{slot_name}）")
            } else if linked {
                "已连接图片".to_owned()
            } else {
                "画布图片（点击连接并设为该帧）".to_owned()
            };
            let preview = if let Some(path) = other.image.as_ref() {
                el().size(THUMB, THUMB)
                    .shrink_by(0.)
                    .radius(radius::SMALL)
                    .clip_rounded(radius::SMALL)
                    .fill(c(tone::MEDIA_TILE))
                    .child(
                        el().size(THUMB, THUMB)
                            .pixels_fit(&s.still_card(oid, path, 360.), SurfaceFit::Fill),
                    )
            } else {
                el().size(THUMB, THUMB).shrink_by(0.)
            };
            let text_w = (inner_w - THUMB - 46.).max(60.);
            scroll = scroll.child(
                row()
                    .key(format!("keyframe-opt-{oid}"))
                    .button_role()
                    .label(format!("设为{slot_name} · {}", other.title))
                    .a11y_selected(chosen)
                    .size(inner_w, 40.)
                    .px(space::XS)
                    .gap(space::XS)
                    .items_center()
                    .radius(radius::ELEMENT)
                    .fill(c(if chosen { tone::SELECTED } else { tone::MENU }))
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
                                    if chosen { font::MEDIUM } else { font::NORMAL },
                                    tone::INK,
                                )
                                .max_w(text_w)
                                .single_line()
                                .truncate_fade(),
                            )
                            .child(
                                label(sub, font::MICRO, tone::MUTED)
                                    .max_w(text_w)
                                    .single_line()
                                    .truncate_fade(),
                            ),
                    )
                    .child(if chosen {
                        glyph("check", metrics::LABEL_ICON, tone::BLUE).shrink_by(0.)
                    } else {
                        el().size(metrics::LABEL_ICON, metrics::LABEL_ICON)
                            .shrink_by(0.)
                    })
                    .on_press(move |studio: &mut Studio, tx: &mut Tx| {
                        set_keyframe(studio, id, is_first, Some(oid));
                        studio.draft.close_popover();
                        tx.instant();
                    }),
            );
        }
    }
    content = content.child(
        el().size(inner_w, rows_h)
            .scroll(rune::ScrollSpec {
                stick_bottom: false,
            })
            .child(scroll),
    );
    content = content.child(
        row()
            .key("import-keyframe-file")
            .button_role()
            .label(format!("从本机导入{slot_name}图片并连接"))
            .size(inner_w, 34.)
            .px(space::XS)
            .gap(space::XS)
            .items_center()
            .radius(radius::ELEMENT)
            .hover(c(tone::ROW.hover))
            .press(c(tone::ROW.pressed))
            .cursor(Cursor::Pointer)
            .child(glyph("import", metrics::LABEL_ICON, tone::SECONDARY))
            .child(label("从本机导入图片…", font::CAPTION, tone::INK))
            .on_press(move |studio: &mut Studio, tx: &mut Tx| {
                studio.draft.close_popover();
                open_keyframe_file(id, is_first, studio, tx);
            }),
    );

    el().key("node-keyframe-slot-popover")
        .role("dialog")
        .label(format!("选择{slot_name}"))
        .size(pop_w, pop_h)
        .absolute(pop_x, py)
        .radius(radius::MENU)
        .fill(c(tone::MENU))
        .border(space::HAIR, c(tone::OUTLINE))
        .elevation(tone::POPOVER_SHADOW)
        .child(panel_backing(pop_w, pop_h).on_press(|_: &mut Studio| {}))
        .child(content)
}
