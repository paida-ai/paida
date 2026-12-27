//! Floating toolbar for multi-node selection (>= 2 nodes).
use super::super::controls::icon;
use super::super::*;
use crate::canvas::Id;
use paida_service::{
    Operation,
    operations::{ArrangeMode, ArrangeNodes, GroupNodes, Ungroup},
};
use paida_ui::{
    appearance::Elevation,
    controls::{self as kit, Style},
    tokens::{font, metrics, radius, space},
};
use rune::row;

fn shared_group(s: &Studio) -> Option<Id> {
    let first = *s.session.selected.first()?;
    let gid = s.session.board.group_of(first)?;
    s.session
        .selected
        .iter()
        .all(|&id| s.session.board.group_of(id) == Some(gid))
        .then_some(gid)
}

fn tool_btn(
    key: &str,
    glyph_name: &str,
    tip: &str,
    enabled: bool,
    act: impl Fn(&mut Studio, &mut Tx) + 'static,
) -> El {
    kit::tool(
        key,
        glyph_name,
        tip,
        30.,
        30.,
        if enabled {
            Style::Plain
        } else {
            Style::Disabled
        },
        act,
    )
}

pub(super) fn toolbar(s: &Studio, w: f32, h: f32, stage: El) -> El {
    let count = s.session.selected.len();
    if count < 2 {
        return stage;
    }
    let zoom = s.session.board.view.zoom;
    let mut l = f32::MAX;
    let mut t = f32::MAX;
    let mut r = f32::MIN;
    let mut b = f32::MIN;
    for &id in &s.session.selected {
        let Some(n) = s.session.board.get(id) else {
            continue;
        };
        let [x, y] = s.location(id);
        l = l.min(x);
        t = t.min(y);
        r = r.max(x + n.size[0] * zoom);
        b = b.max(y + n.size[1] * zoom);
    }
    if l == f32::MAX {
        return stage;
    }

    let can_dist = count >= 3;
    let group_id = shared_group(s);
    let summary = el().px(space::XS).h(26.).center().child(label(
        format!("已选 {count}"),
        font::CAPTION,
        tone::SECONDARY,
    ));
    let mut alignment = row().items_center().gap(2.);
    for (key, glyph_name, tip, mode, enabled) in [
        (
            "align-left",
            "align-left",
            "左对齐",
            ArrangeMode::AlignLeft,
            true,
        ),
        (
            "align-center",
            "align-center",
            "水平居中对齐",
            ArrangeMode::AlignCenterX,
            true,
        ),
        (
            "align-right",
            "align-right",
            "右对齐",
            ArrangeMode::AlignRight,
            true,
        ),
        (
            "align-top",
            "align-top",
            "顶对齐",
            ArrangeMode::AlignTop,
            true,
        ),
        (
            "align-middle",
            "align-middle",
            "垂直居中对齐",
            ArrangeMode::AlignCenterY,
            true,
        ),
        (
            "align-bottom",
            "align-bottom",
            "底对齐",
            ArrangeMode::AlignBottom,
            true,
        ),
        (
            "distribute-h",
            "distribute-h",
            "水平均匀分布（需 3+ 节点）",
            ArrangeMode::DistributeHorizontal,
            can_dist,
        ),
        (
            "distribute-v",
            "distribute-v",
            "垂直均匀分布（需 3+ 节点）",
            ArrangeMode::DistributeVertical,
            can_dist,
        ),
        (
            "tidy-grid",
            "tidy",
            "整理网格 · ⌥⇧F",
            ArrangeMode::TidyGrid,
            true,
        ),
    ] {
        alignment = alignment.child(tool_btn(key, glyph_name, tip, enabled, move |s, _| {
            s.edit(Operation::ArrangeNodes(ArrangeNodes {
                node_ids: s.session.selected.clone(),
                mode,
                gap: None,
                columns: None,
            }));
        }));
    }

    let mut actions = row().items_center().gap(2.).child(tool_btn(
        "multi-group",
        "group",
        "编组 · ⌘G",
        true,
        |s, _| {
            s.edit(Operation::GroupNodes(GroupNodes {
                node_ids: s.session.selected.clone(),
                title: None,
                color: None,
            }));
        },
    ));
    if let Some(gid) = group_id {
        actions = actions.child(tool_btn(
            "multi-ungroup",
            "ungroup",
            "解组 · ⇧⌘G",
            true,
            move |s, _| {
                s.edit(Operation::Ungroup(Ungroup { group_id: gid }));
            },
        ));
    }
    actions = actions
        .child(icon(
            "multi-clone",
            "copy",
            "克隆所选 · ⌘D",
            false,
            |s, _| {
                s.clone_ids(s.session.selected.clone());
            },
        ))
        .child(icon(
            "multi-delete",
            "trash",
            "删除所选 · Delete",
            false,
            |s, _| s.delete_selection(),
        ));

    let center = (l + r) * 0.5;
    let lane = super::placement::Lane::for_node(s, w, h, center);
    let mut full = if group_id.is_some() { 548. } else { 516. };
    if s.drama_canvas() {
        actions = actions.child(super::drama::send_selection(s, s.session.selected[0]));
        full += metrics::HIT;
    }
    let compact = lane.width() < full;
    let bar_w = if compact { 300. } else { full };
    let bar_h = if compact { 80. } else { 44. };
    let divider = || el().size(space::HAIR, space::MD).fill(c(tone::OUTLINE));
    let bar = if compact {
        rune::col()
            .items_center()
            .gap(space::XXS)
            .child(alignment)
            .child(
                row()
                    .items_center()
                    .gap(space::SM)
                    .child(summary)
                    .child(divider())
                    .child(actions),
            )
    } else {
        row()
            .items_center()
            .gap(2.)
            .child(summary)
            .child(divider())
            .child(alignment)
            .child(divider())
            .child(actions)
    }
    .key("multi-tools")
    .role("toolbar")
    .label("多选整理工具栏")
    .padding(5.)
    .radius(radius::MENU)
    .fill(c(tone::SURF))
    .border(space::HAIR, c(tone::EDGE_SOFT))
    .elevation(tone::BUTTON_SHADOW)
    .hit();
    let bar_x = (center - bar_w * 0.5).clamp(lane.left, (lane.right - bar_w).max(lane.left));
    let min_y = if s.shell.enabled {
        metrics::TITLE_BAR + 52.
    } else {
        16.
    };
    let bar_y = if t - bar_h - 46. >= min_y {
        t - bar_h - 46.
    } else if b + bar_h + 18. <= h - 60. {
        b + 18.
    } else {
        min_y
    };
    stage.child(
        el().size(bar_w, bar_h)
            .center()
            .absolute(bar_x, bar_y)
            .child(bar),
    )
}
