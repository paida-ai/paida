//! Read-only continuity metadata exposed to Director Assistant context and
//! reference revision fingerprints. Never exposes host paths or credentials.
use crate::canvas::{Board, Node};
use serde_json::{Map, Value, json};

pub(crate) fn ref_continuity_fingerprint(node: &Node) -> Value {
    let pack = node
        .shot
        .as_deref()
        .and_then(|s| s.continuity_pack_id);
    if node.asset_card.is_none() && pack.is_none() {
        return Value::Null;
    }
    json!({
        "asset_card": node.asset_card,
        "continuity_pack_id": pack,
    })
}

pub(crate) fn append_ref_continuity(node: &Node, board: &Board, obj: &mut Map<String, Value>) {
    if let Some(card) = node.asset_card.as_deref() {
        obj.insert("asset_card".into(), json!(card));
    }
    if let Some(pack_id) = node.shot.as_deref().and_then(|s| s.continuity_pack_id)
        && let Some(pack) = board.continuity_packs.get(&pack_id)
    {
        obj.insert(
            "continuity_pack".into(),
            json!({
                "id": pack.id,
                "name": pack.name,
                "character_node_ids": pack.character_node_ids,
                "scene_node_id": pack.scene_node_id,
                "prop_node_ids": pack.prop_node_ids,
                "style_constraints": pack.style_constraints,
                "no_onscreen_text": pack.no_onscreen_text,
            }),
        );
    }
}
