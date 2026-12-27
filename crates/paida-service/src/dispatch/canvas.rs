//! Canvas structure dispatch helpers for groups, cloning, arrangement,
//! templates, and wire reconnect.
use crate::operations::{
    ApplyTemplate, ArrangeNodes, CloneNodes, CopyToCanvas, GroupNodes, GroupUpdate, Reconnect,
    Ungroup,
};
use paida_core::Session;
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, String>;

pub(super) fn groups_json(s: &Session) -> Vec<Value> {
    s.board
        .groups
        .values()
        .map(|g| {
            let node_ids: Vec<_> = g.members.iter().copied().collect();
            json!({
                "group_id": g.id,
                "title": g.title,
                "color": g.color,
                "node_ids": node_ids,
                "bounds": s.board.group_bounds(g.id),
            })
        })
        .collect()
}

pub(super) fn group_nodes(s: &mut Session, a: GroupNodes) -> Result<Value> {
    let group_id = s.group_nodes(&a.node_ids, a.title, a.color)?;
    let g = &s.board.groups[&group_id];
    Ok(json!({
        "group_id": group_id,
        "title": g.title,
        "color": g.color,
        "node_ids": g.members,
    }))
}

pub(super) fn update_group(s: &mut Session, a: GroupUpdate) -> Result<Value> {
    s.update_group(a.group_id, a.title, a.color, a.clear_color)?;
    let g = &s.board.groups[&a.group_id];
    Ok(json!({
        "group_id": g.id,
        "title": g.title,
        "color": g.color,
        "node_ids": g.members,
    }))
}

pub(super) fn ungroup(s: &mut Session, a: Ungroup) -> Result<Value> {
    s.ungroup(a.group_id)?;
    Ok(json!({"ungrouped": a.group_id}))
}

pub(super) fn clone_nodes(s: &mut Session, a: CloneNodes) -> Result<Value> {
    let res = s.clone_nodes(&a.node_ids, a.offset, a.anchor, a.keep_external_inputs)?;
    Ok(json!({
        "node_ids": res.node_ids,
        "group_ids": res.group_ids,
    }))
}

pub(super) fn arrange_nodes(s: &mut Session, a: ArrangeNodes) -> Result<Value> {
    let moved = s.arrange_nodes(&a.node_ids, a.mode.into(), a.gap, a.columns)?;
    Ok(json!({"moved": moved}))
}

pub(super) fn copy_to_canvas(s: &mut Session, a: CopyToCanvas) -> Result<Value> {
    let copied = s.copy_to_canvas(
        &a.node_ids,
        a.target_canvas_id,
        a.include_upstream,
        a.anchor,
    )?;
    Ok(json!(copied))
}

pub(super) fn reconnect(s: &mut Session, a: Reconnect) -> Result<Value> {
    s.reconnect(a.old_from, a.old_to, a.new_from, a.new_to)?;
    Ok(json!({
        "from": a.new_from,
        "to": a.new_to,
        "connected": true,
    }))
}

pub(super) fn apply_template(s: &mut Session, a: ApplyTemplate) -> Result<Value> {
    let res = s.apply_template(a.template.into(), a.anchor)?;
    Ok(json!({
        "node_ids": res.node_ids,
        "group_ids": res.group_ids,
    }))
}
