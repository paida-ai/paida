//! Hybrid ReferenceToVideo `[起幅]`/`[收幅]` anchor slots and project-wide
//! `ContinuityPack` cross-canvas read-only thumbnails for `edit-panel`.
use super::super::NodePopover;
use crate::canvas::{Id, Kind, Node};
use crate::studio::*;
use paida_core::render::VideoMode;
use paida_generation::RefImageRole;
use paida_ui::{
    controls::{self as kit, Style},
    glyph::scaled as glyph,
    paint::caption,
    tokens::{font, metrics, radius, space},
};

fn role_label(role: RefImageRole) -> &'static str {
    match role {
        RefImageRole::Character => "角色",
        RefImageRole::Scene => "场景",
        RefImageRole::Prop => "道具",
        RefImageRole::General => "参考",
    }
}

/// Resolve explicit `(first_frame, last_frame)` anchors in `VideoMode::Reference`.
/// Unlike `FirstLastFrame`, never auto-assigns arbitrary linked images.
pub(in crate::studio) fn resolve_reference_anchors(s: &Studio, id: Id) -> (Option<Id>, Option<Id>) {
    let Some(prefs) = s.draft.prefs_for(id) else {
        return (None, None);
    };
    if prefs.video_mode != VideoMode::Reference {
        return (None, None);
    }
    let Some((first, last)) = prefs.keyframes else {
        return (None, None);
    };
    let valid = |source: &Id| {
        s.board
            .get(*source)
            .is_some_and(|node| node.kind == Kind::Image && node.image.is_some())
    };
    let a = first.filter(valid);
    let b = last.filter(|x| valid(x) && Some(*x) != a);
    (a, b)
}

/// Ordered deduplicated asset IDs from the node's bound `ContinuityPack`, if any.
pub(in crate::studio) fn pack_assets(s: &Studio, id: Id) -> Vec<(Id, RefImageRole)> {
    let Some(pack_id) = s.draft.prefs_for(id).and_then(|p| p.continuity_pack_id) else {
        return Vec::new();
    };
    s.board
        .continuity_packs
        .get(&pack_id)
        .map(paida_core::continuity::ContinuityPack::ordered_assets)
        .unwrap_or_default()
}

/// True when the video node is in `Reference` mode and either the active model
/// declares `supports_anchored_reference` or the node already carries anchors.
pub(in crate::studio) fn supports_anchored_reference(s: &Studio, n: &Node) -> bool {
    if n.kind != Kind::Video {
        return false;
    }
    let prefs = s.draft.prefs_for(n.id);
    if prefs.is_some_and(|p| p.video_mode != VideoMode::Reference) {
        return false;
    }
    if prefs
        .and_then(|p| p.keyframes)
        .is_some_and(|(a, b)| a.is_some() || b.is_some())
    {
        return true;
    }
    super::resolve_media(s, n)
        .spec
        .is_some_and(|sp| sp.supports_anchored_reference)
}

/// Compact `[起幅]`/`[收幅]` controls shown at the left of the Reference strip.
/// Collapses to a single compact button when unset to preserve the 05 baseline.
pub(super) fn anchor_slots(
    s: &Studio,
    n: &Node,
    side: f32,
    large: bool,
    k_count: usize,
) -> Vec<El> {
    if !supports_anchored_reference(s, n) {
        return Vec::new();
    }
    let id = n.id;
    let (first, last) = resolve_reference_anchors(s, id);
    let stored = s.draft.prefs_for(id).and_then(|p| p.keyframes);
    let has_any = first.is_some()
        || last.is_some()
        || stored.is_some_and(|(a, b)| a.is_some() || b.is_some());

    if !has_any {
        let open = s.draft.popover == Some(NodePopover::FrameSlot(true));
        let tip = "锚定起/收幅（全能参考可同时锁起幅与收幅，点击选择起幅）";
        let btn = kit::scaled_tool(
            "slot-anchor-toggle",
            "pin",
            tip,
            [side; 2],
            if large { 18. } else { metrics::LABEL_ICON },
            if open { Style::Selected } else { Style::Plain },
            move |studio: &mut Studio, tx| {
                studio.draft.toggle_popover(NodePopover::FrameSlot(true));
                tx.instant();
            },
        )
        .shrink_by(0.)
        .a11y_selected(open)
        .radius(radius::ELEMENT)
        .fill(c(if open {
            tone::ACCENT_SOFT
        } else {
            tone::HOVER_SOFT
        }))
        .border(
            space::HAIR,
            c(if open { tone::BLUE } else { tone::SLOT }),
        );
        return vec![btn];
    }

    vec![
        anchor_slot(s, id, true, first, side, large, k_count + 1, true),
        anchor_slot(
            s,
            id,
            false,
            last,
            side,
            large,
            k_count + 2,
            first.is_some() || last.is_some(),
        ),
    ]
}

#[allow(clippy::too_many_arguments)]
fn anchor_slot(
    s: &Studio,
    _target: Id,
    is_first: bool,
    assigned: Option<Id>,
    side: f32,
    large: bool,
    pic_ordinal: usize,
    enabled: bool,
) -> El {
    let key = if is_first {
        "slot-anchor-first"
    } else {
        "slot-anchor-last"
    };
    let badge = if is_first { "起" } else { "收" };
    let name = if is_first { "起幅" } else { "收幅" };
    let open = s.draft.popover == Some(NodePopover::FrameSlot(is_first));
    let tip = match assigned.and_then(|aid| s.board.get(aid)) {
        Some(node) => format!("{name}锚点 · <Picture {pic_ordinal}> · {}（点击更换或清除）", node.title),
        None if !enabled => "请先选择起幅锚点，再选择收幅".into(),
        None => format!("可选{name}锚点（点击选择图片）"),
    };
    let mut btn = kit::action(key, &tip, side, side, move |studio: &mut Studio, tx| {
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
        c(if open || assigned.is_some() {
            tone::BLUE
        } else {
            tone::SLOT
        }),
    )
    .press_scale(tone::duration::PRESS_SCALE);

    if let Some(aid) = assigned
        && let Some(node) = s.board.get(aid)
        && let Some(path) = node.image.as_ref()
    {
        btn = btn
            .fill(c(tone::MEDIA_TILE))
            .child(
                el().size(side, side)
                    .pixels_fit(&s.still_card(aid, path, 360.), SurfaceFit::Fill),
            )
            .child(
                el().size(16., 15.)
                    .radius(radius::SMALL)
                    .fill(c(tone::MEDIA).alpha(0.84))
                    .center()
                    .absolute(2., side - 17.)
                    .child(caption(badge, font::MICRO, font::MEDIUM, tone::ON_MEDIA)),
            );
    } else {
        let fg = if !enabled {
            tone::DISABLED
        } else if open {
            tone::BLUE
        } else {
            tone::LESS
        };
        btn = btn
            .fill(c(if open {
                tone::ACCENT_SOFT
            } else if enabled {
                tone::HOVER_SOFT
            } else {
                tone::SLOT
            }))
            .hover(c(tone::TOOL.hover))
            .press(c(tone::TOOL.pressed))
            .center()
            .child(
                rune::col()
                    .center()
                    .gap(if large { 1. } else { 0. })
                    .child(glyph("pin", if large { 13. } else { 11. }, fg))
                    .child(caption(name, font::MICRO, font::NORMAL, fg)),
            );
    }
    paida_ui::hint::<Studio>(btn, key, &tip)
}

/// Read-only cross-canvas thumbnails from the node's bound `ContinuityPack`,
/// ordered as `<Picture 1..K>` with a `"lock"` badge.
pub(super) fn pack_thumbs(s: &Studio, n: &Node, side: f32) -> Vec<(Id, El)> {
    let Some(pack_id) = s.draft.prefs_for(n.id).and_then(|p| p.continuity_pack_id) else {
        return Vec::new();
    };
    let Some(pack) = s.board.continuity_packs.get(&pack_id) else {
        return Vec::new();
    };
    let pack_name = pack.name.as_str();
    let icon_size = if side <= 28. { 13. } else { 15. };
    pack.ordered_assets()
        .into_iter()
        .enumerate()
        .map(|(idx, (asset_id, role))| {
            let ordinal = idx + 1;
            let key = format!("pack-ref-{asset_id}");
            let node = s.board.project_node(asset_id);
            let page = s.board.source_name(asset_id).unwrap_or("其他画布");
            let tip = match node {
                Some(src) => format!(
                    "锁定包「{pack_name}」 · <Picture {ordinal}> · {} · 来自「{page}」· {}（点击管理锁定包）",
                    role_label(role),
                    src.title
                ),
                None => format!(
                    "锁定包「{pack_name}」 · <Picture {ordinal}> · 资产 #{asset_id} 已移除（点击修复）"
                ),
            };
            let mut thumb = kit::action(&key, &tip, side, side, move |s: &mut Studio, tx| {
                s.open_continuity_drawer(Some(pack_id));
                tx.instant();
            })
            .shrink_by(0.)
            .radius(radius::ELEMENT)
            .clip_rounded(radius::ELEMENT)
            .border(
                space::HAIR,
                c(if node.is_some() {
                    tone::BLUE
                } else {
                    tone::WARNING
                }),
            )
            .center();
            if let Some(src) = node
                && let Some(path) = src.image.as_ref()
            {
                thumb = thumb.fill(c(tone::MEDIA_TILE)).child(
                    el().size(side, side)
                        .pixels_fit(&s.still_card(asset_id, path, 360.), SurfaceFit::Fill),
                );
            } else {
                thumb = thumb.fill(c(tone::PAPER)).child(glyph(
                    "image",
                    icon_size,
                    if node.is_some() {
                        tone::MUTED
                    } else {
                        tone::WARNING
                    },
                ));
            }
            let thumb = thumb
                .child(
                    el().size(14., 14.)
                        .absolute(1., 1.)
                        .radius(radius::SMALL)
                        .center()
                        .fill(c(tone::MEDIA).alpha(0.84))
                        .child(glyph("lock", 9., tone::ON_MEDIA)),
                )
                .child(
                    el().size(15., 15.)
                        .absolute((side - 16.).max(0.), 1.)
                        .radius(radius::SMALL)
                        .center()
                        .fill(c(tone::MEDIA).alpha(0.84))
                        .child(label(ordinal.to_string(), font::MICRO, tone::ON_MEDIA)),
                );
            (asset_id, paida_ui::hint::<Studio>(thumb, &key, &tip))
        })
        .collect()
}
