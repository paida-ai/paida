//! Input reference thumbnail strip and overflow handling for the node composer.
use super::super::NodePopover;
use crate::canvas::{Id, Kind, Node};
use crate::studio::*;
use paida_ui::{
    controls::{self as kit, Style},
    glyph::scaled as glyph,
    paint::caption,
};
use rune::{FileDialogOptions, row};

const STRIP_LEFT: f32 = tone::space::MD;
const RIGHT_ACTIONS_INSET: f32 = 64.;
const STRIP_RIGHT_GAP: f32 = tone::space::SM;
const SLOT_GAP: f32 = tone::space::XS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct StripPlan {
    pub capacity: usize,
    pub visible: usize,
    pub hidden: usize,
}

impl StripPlan {
    #[cfg(test)]
    pub(super) fn slots_rendered(self) -> usize {
        self.visible + usize::from(self.hidden > 0)
    }
}

/// Exact number of reference slots (after `add-ref`) that fit to the left of
/// `node-copy-prompt` and `node-expand` without clipping or overlap.
pub(super) fn slot_capacity(pw: f32, side: f32) -> usize {
    if !pw.is_finite() || !side.is_finite() || side <= 0. {
        return 0;
    }
    let limit = pw - RIGHT_ACTIONS_INSET - STRIP_RIGHT_GAP;
    let avail = limit - STRIP_LEFT;
    if avail <= side {
        return 0;
    }
    let step = side + SLOT_GAP;
    ((avail - side) / step).floor() as usize
}

/// Partition `total_refs` valid incoming edges into directly visible thumbnails
/// and an optional last-slot `+N` overflow trigger.
#[cfg(test)]
pub(super) fn plan_strip(pw: f32, side: f32, total_refs: usize) -> StripPlan {
    let capacity = slot_capacity(pw, side);
    if capacity == 0 {
        return StripPlan {
            capacity: 0,
            visible: 0,
            hidden: 0,
        };
    }
    if total_refs <= capacity {
        StripPlan {
            capacity,
            visible: total_refs,
            hidden: 0,
        }
    } else {
        let visible = capacity - 1;
        StripPlan {
            capacity,
            visible,
            hidden: total_refs - visible,
        }
    }
}

pub(super) fn strip(s: &Studio, n: &Node, pw: f32, side: f32, large: bool, compact: bool) -> El {
    let id = n.id;
    if n.kind == Kind::Video
        && s.draft
            .prefs_for(id)
            .is_some_and(|p| p.video_mode == paida_core::render::VideoMode::FirstLastFrame)
    {
        return super::keyframes::strip(s, n, pw, side, large, compact);
    }
    let y = if large {
        16.
    } else if compact {
        6.
    } else {
        12.
    };
    let media_target = matches!(n.kind, Kind::Image | Kind::Video);
    let refs_first = s.ordinary_media(n);
    let mut refs = row()
        .key("node-reference-strip")
        .instant_changes()
        .gap(SLOT_GAP)
        .items_center()
        .absolute(if s.drama_canvas() { 21. } else { STRIP_LEFT }, y);
    if !refs_first && !(s.drama_canvas() && matches!(n.kind, Kind::Text | Kind::Stage3D)) {
        refs = refs.child(add_button(id, media_target, side, large, s.drama_canvas()));
    }

    let pack_items = if media_target {
        super::anchors::pack_thumbs(s, n, side)
    } else {
        Vec::new()
    };
    let pack_ids: Vec<Id> = pack_items.iter().map(|(pid, _)| *pid).collect();
    let (anchor_first, anchor_last) = if n.kind == Kind::Video {
        super::anchors::resolve_reference_anchors(s, id)
    } else {
        (None, None)
    };
    let mut valid_refs = s.session.board.inputs(id);
    valid_refs.retain(|from| {
        !pack_ids.contains(from)
            && Some(*from) != anchor_first
            && Some(*from) != anchor_last
    });
    let manual_img_count = valid_refs
        .iter()
        .filter(|fid| s.board.get(**fid).is_some_and(|v| v.kind == Kind::Image))
        .count();
    let anchor_els = super::anchors::anchor_slots(
        s,
        n,
        side,
        large,
        pack_items.len() + manual_img_count,
    );
    let anchor_count = anchor_els.len();
    let total_cap = slot_capacity(pw, side);
    for ael in anchor_els {
        refs = refs.child(ael);
    }
    let show_packs = pack_items
        .len()
        .min(total_cap.saturating_sub(anchor_count));
    let hidden_packs = pack_items.len().saturating_sub(show_packs);
    for (_, pel) in pack_items.into_iter().take(show_packs) {
        refs = refs.child(pel);
    }
    let remaining_cap = total_cap.saturating_sub(anchor_count + show_packs);
    let plan = if remaining_cap == 0 {
        StripPlan {
            capacity: 0,
            visible: 0,
            hidden: valid_refs.len() + hidden_packs,
        }
    } else if valid_refs.len() + hidden_packs <= remaining_cap {
        StripPlan {
            capacity: remaining_cap,
            visible: valid_refs.len(),
            hidden: hidden_packs,
        }
    } else {
        let visible = remaining_cap - 1;
        StripPlan {
            capacity: remaining_cap,
            visible,
            hidden: valid_refs.len().saturating_sub(visible) + hidden_packs,
        }
    };
    let ordered = if refs_first {
        super::shot::ordered_references(s, n)
    } else {
        Vec::new()
    };
    if !ordered.is_empty() {
        valid_refs.sort_by_key(|id| {
            ordered
                .iter()
                .position(|(source, _)| source == id)
                .unwrap_or(usize::MAX)
        });
    } else if refs_first && !s.draft.order_director_sources(id, &mut valid_refs) {
        // Group visible thumbnails without moving a currently visible source
        // into overflow when another reference is connected.
        valid_refs[..plan.visible].sort_by_key(|&from| match s.board.get(from).map(|v| v.kind) {
            Some(Kind::Text) => 0,
            Some(Kind::Image) => 1,
            _ => 2,
        });
    }
    for &from in valid_refs.iter().take(plan.visible) {
        if let Some(source) = s.session.board.get(from) {
            let order = ordered.iter().find(|(id, _)| *id == from).map(|(_, i)| *i);
            refs = refs.child(ref_thumb(s, source, side, order));
        }
    }
    if plan.hidden > 0 {
        refs = refs.child(overflow_button(
            s.draft.popover == Some(NodePopover::LinkedInputs),
            side,
            valid_refs.len(),
            plan.hidden,
        ));
    }
    if refs_first {
        refs = refs.child(add_button(id, media_target, side, large, s.drama_canvas()));
    }
    refs
}

const IMAGES: &[&str] = &["png", "jpg", "jpeg", "webp"];
const VIDEOS: &[&str] = &["mp4", "m4v", "mov", "webm", "mkv"];
fn filters(name: &str, extensions: &[&str]) -> Vec<(String, Vec<String>)> {
    vec![(
        name.into(),
        extensions.iter().map(|&value| value.to_owned()).collect(),
    )]
}
pub(super) fn image_filters() -> Vec<(String, Vec<String>)> {
    filters("参考图片", IMAGES)
}
pub(in crate::studio::panel) fn open_reference_files(id: Id, studio: &mut Studio, tx: &mut Tx) {
    open_files(id, studio, tx, false)
}
pub(super) fn open_files(id: Id, studio: &mut Studio, tx: &mut Tx, video_only: bool) {
    let source = studio.session.root.clone();
    let canvas = studio.board.active_canvas_id();
    let image_only = studio
        .board
        .get(id)
        .is_some_and(|n| matches!(n.kind, Kind::Stage3D | Kind::Text));
    let (title, filters) = if video_only {
        ("添加参考视频并连接到节点", filters("参考视频", VIDEOS))
    } else if image_only {
        ("添加参考图并连接到节点", image_filters())
    } else {
        ("添加参考素材并连接到节点", vec![])
    };
    tx.open_files(
        FileDialogOptions {
            title: title.into(),
            filters,
            ..Default::default()
        },
        move |s: &mut Studio, result, tx| {
            if !s.accepts_picker(&source) {
                return;
            }
            if s.board.active_canvas_id() != canvas || s.board.get(id).is_none() {
                return s.session.jobs.note("画布或目标已更改，本次未导入素材");
            }
            match result {
                Ok(Some(files)) => {
                    if video_only
                        && files.iter().any(|f| {
                            f.extension()
                                .and_then(|ext| ext.to_str())
                                .is_none_or(|ext| {
                                    !VIDEOS.contains(&ext.to_ascii_lowercase().as_str())
                                })
                        })
                    {
                        return s
                            .session
                            .jobs
                            .note("参考视频仅支持 MP4、M4V、MOV、WebM 或 MKV");
                    }
                    for file in files {
                        if let Err(reason) = s.session.queue_reference(id, file) {
                            s.session.jobs.note(reason);
                            break;
                        }
                    }
                }
                Err(e) => s.session.jobs.note(format!("选择文件失败 · {e}")),
                Ok(None) => (),
            }
            tx.wake_after(Duration::from_millis(50));
        },
    );
}

fn add_button(id: Id, media_target: bool, side: f32, large: bool, drama: bool) -> El {
    let tip = if media_target {
        "从画布选择或导入本机素材"
    } else {
        "添加参考素材"
    };
    kit::scaled_tool(
        "add-ref",
        "plus",
        tip,
        [side; 2],
        if large { 22. } else { tone::metrics::TOOL_ICON },
        Style::Plain,
        move |studio: &mut Studio, tx| {
            if studio
                .board
                .get(id)
                .is_some_and(|n| matches!(n.kind, Kind::Text | Kind::Image | Kind::Video))
            {
                studio.draft.toggle_popover(if media_target {
                    NodePopover::AddReference
                } else {
                    NodePopover::RefPicker
                });
                tx.instant();
                return;
            }
            open_reference_files(id, studio, tx);
        },
    )
    .shrink_by(0.)
    .radius(tone::radius::ELEMENT)
    .fill(c(if drama {
        tone::drama::ADD
    } else {
        tone::HOVER_SOFT
    }))
    .border(
        tone::space::HAIR,
        c(if drama {
            tone::drama::TRACK
        } else {
            tone::SLOT
        }),
    )
}

pub(super) fn text_ref_thumb(s: &Studio, r: &Node, side: f32) -> El {
    ref_thumb(s, r, side, None)
}

fn ref_thumb(s: &Studio, r: &Node, side: f32, order: Option<usize>) -> El {
    let from = r.id;
    let key = format!("ref-{from}");
    let has_text = r.kind == Kind::Text && !r.prompt.trim().is_empty();
    let media = s
        .current()
        .and_then(|id| s.board.get(id))
        .is_some_and(|v| s.ordinary_media(v));
    let can_preview = has_text && media;
    let can_insert = media && r.kind == Kind::Image && r.image.is_some();
    let av_target = s.current().filter(|&id| {
        media
            && matches!(r.kind, Kind::Video | Kind::Audio)
            && super::shot::slot_available(s, id, r.kind) > 0
    });
    let tip = match r.kind {
        Kind::Text if can_preview => format!("预览文字参考 · {}", r.title),
        Kind::Text if has_text => format!("定位文字来源 · {}", r.title),
        Kind::Text => format!("空文本（不参与生成）· {}", r.title),
        Kind::Image if can_insert => format!("插入图片引用 · {}", r.title),
        Kind::Image if r.image.is_some() => format!("图片参考 · {}", r.title),
        Kind::Image => format!("空图片节点 · {}", r.title),
        Kind::Video if av_target.is_some() => format!("插入视频参考 · 仅发送画面 · {}", r.title),
        Kind::Audio if av_target.is_some() => format!("插入音频参考 · {}", r.title),
        Kind::Video => format!("视频参考 · {}", r.title),
        Kind::Audio => format!("音频参考 · {}", r.title),
        Kind::Stage3D => format!("定位 3D 导演台 · {}", r.title),
        Kind::Timeline => format!("定位多轨剪辑器 · {}", r.title),
    };
    let tip = if let Some(i) = order {
        format!("{tip} · 第 {i} 个 · Shift + 方向键排序")
    } else {
        tip
    };
    let icon_size = if side <= 28. { 14. } else { 16. };
    let thumb = kit::action(&key, &tip, side, side, move |s: &mut Studio, tx| {
        s.sync_text();
        if let Some(target) = av_target {
            super::shot::choose_media(s, target, from, true, tx);
            return;
        }
        if can_insert {
            super::ref_picker::insert_picture(s, from, tx);
            return;
        }
        if can_preview {
            s.draft.toggle_popover(NodePopover::TextReference(from));
            tx.instant();
            return;
        }
        let [w, h] = s.editor.viewport.get();
        s.locate_node(from, w, h);
        tx.instant();
    })
    .shrink_by(0.)
    .radius(tone::radius::ELEMENT)
    .clip_rounded(tone::radius::ELEMENT)
    .border(tone::space::HAIR, c(tone::EDGE_SOFT))
    .press_scale(tone::duration::PRESS_SCALE)
    .center();

    let thumb = match r.kind {
        Kind::Image => {
            if let Some(path) = r.image.as_ref() {
                thumb.fill(c(tone::MEDIA_TILE)).child(
                    el().size(side, side)
                        .pixels_fit(&s.still_card(from, path, 360.), SurfaceFit::Fill),
                )
            } else {
                thumb
                    .fill(c(tone::PAPER))
                    .hover(c(tone::ROW.hover))
                    .press(c(tone::ROW.pressed))
                    .child(glyph("image", icon_size, tone::MUTED))
            }
        }
        Kind::Video => {
            if let Some(clip) = r.roll.main()
                && let Some(image) = s.video_poster(clip)
            {
                thumb
                    .fill(c(tone::MEDIA_TILE))
                    .child(el().size(side, side).pixels_fit(&image, SurfaceFit::Fill))
            } else {
                thumb
                    .fill(c(tone::PAPER))
                    .hover(c(tone::ROW.hover))
                    .press(c(tone::ROW.pressed))
                    .child(glyph("video", icon_size, tone::SECONDARY))
            }
        }
        Kind::Timeline => thumb
            .fill(c(tone::PAPER))
            .hover(c(tone::ROW.hover))
            .press(c(tone::ROW.pressed))
            .child(glyph("filmstrip", icon_size, tone::SECONDARY)),
        Kind::Stage3D => thumb
            .fill(c(tone::PAPER))
            .hover(c(tone::ROW.hover))
            .press(c(tone::ROW.pressed))
            .child(glyph("stage3d", icon_size, tone::SECONDARY)),
        Kind::Audio => thumb
            .fill(c(tone::PAPER))
            .hover(c(tone::ROW.hover))
            .press(c(tone::ROW.pressed))
            .child(glyph("wave", icon_size, tone::TAGS[0])),
        Kind::Text if can_preview => thumb
            .fill(c(tone::TEXT_REF))
            .hover(c(tone::ROW.hover))
            .press(c(tone::ROW.pressed))
            .child(glyph("text-ref", icon_size, tone::TEXT_REF_INK)),
        Kind::Text => thumb
            .fill(c(tone::PAPER))
            .hover(c(tone::ROW.hover))
            .press(c(tone::ROW.pressed))
            .child(glyph(
                "text",
                icon_size,
                if has_text { tone::INK } else { tone::MUTED },
            )),
    };
    let thumb = if let Some(i) = order {
        thumb.child(
            el().size(15., 15.)
                .absolute((side - 16.).max(0.), 1.)
                .radius(tone::radius::SMALL)
                .center()
                .fill(c(tone::MEDIA).alpha(0.8))
                .child(label(i.to_string(), tone::font::MICRO, tone::ON_MEDIA)),
        )
    } else {
        thumb
    };
    paida_ui::hint::<Studio>(thumb, &key, &tip)
}

fn overflow_button(open: bool, side: f32, total: usize, hidden: usize) -> El {
    let key = "node-ref-overflow";
    let tip = format!("查看全部 {total} 个输入参考（其余 {hidden} 个）");
    let count_label = if hidden > 99 && side < 36. {
        "99+".to_owned()
    } else if hidden > 999 {
        "999+".to_owned()
    } else {
        format!("+{hidden}")
    };
    let text_size = if side < 36. || hidden > 99 {
        tone::font::DETAIL
    } else {
        tone::font::CAPTION
    };
    let btn = kit::action(key, &tip, side, side, move |studio: &mut Studio, tx| {
        studio.draft.toggle_popover(NodePopover::LinkedInputs);
        tx.instant();
    })
    .shrink_by(0.)
    .a11y_selected(open)
    .radius(tone::radius::ELEMENT)
    .fill(c(if open {
        tone::TOOL.active
    } else {
        tone::HOVER_SOFT
    }))
    .hover(c(tone::TOOL.hover))
    .press(c(tone::TOOL.pressed))
    .press_scale(tone::duration::PRESS_SCALE)
    .border(
        tone::space::HAIR,
        c(if open { tone::BLUE } else { tone::SLOT }),
    )
    .center()
    .child(
        caption(
            count_label,
            text_size,
            tone::font::MEDIUM,
            if open { tone::BLUE } else { tone::INK },
        )
        .single_line()
        .max_w((side - 4.).max(16.)),
    );
    paida_ui::hint::<Studio>(btn, key, &tip)
}
