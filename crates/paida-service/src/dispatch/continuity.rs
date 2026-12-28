//! Safe project-scoped dispatch helpers for continuity packs and asset variants.
//! Responses never include host paths, service URLs, or credentials.
use crate::operations::{
    Access, ContinuityPackCreate, ContinuityPackDelete, ContinuityPackUpdate, VariantCreate,
};
use paida_core::{Session, canvas::Id};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, String>;

pub(super) fn check_pack_media(s: &Session, access: Access, pack_id: Option<Id>) -> Result<()> {
    if !access.read_media
        && let Some(pid) = pack_id
        && let Some(pack) = s.board.continuity_packs.get(&pid)
        && !pack.ordered_assets().is_empty()
    {
        return Err("使用含图片/媒体资产的一致性锁定包需要同时授权 --read-media".into());
    }
    Ok(())
}

pub(super) fn pack_summaries(s: &Session) -> Vec<Value> {
    s.continuity_pack_list()
        .into_iter()
        .map(|h| {
            json!({
                "id": h.pack.id,
                "name": h.pack.name,
                "character_count": h.pack.character_node_ids.len(),
                "has_scene": h.pack.scene_node_id.is_some(),
                "prop_count": h.pack.prop_node_ids.len(),
                "has_stage_anchor": h.pack.stage_anchor.is_some(),
                "no_onscreen_text": h.pack.no_onscreen_text,
                "healthy": h.healthy,
                "issue_count": h.issues.len(),
            })
        })
        .collect()
}

pub(super) fn list(s: &Session) -> Value {
    let packs = s.continuity_pack_list();
    json!({
        "packs": packs,
        "total": packs.len(),
    })
}

pub(super) fn create(s: &mut Session, a: ContinuityPackCreate) -> Result<Value> {
    let pack = s.continuity_pack_create(a)?;
    let health = s.continuity_pack_health(pack.id)?;
    Ok(json!({
        "pack_id": pack.id,
        "pack": health.pack,
        "healthy": health.healthy,
        "issues": health.issues,
        "assets": health.assets,
    }))
}

pub(super) fn update(s: &mut Session, a: ContinuityPackUpdate) -> Result<Value> {
    let pack = s.continuity_pack_update(a)?;
    let health = s.continuity_pack_health(pack.id)?;
    Ok(json!({
        "pack_id": pack.id,
        "pack": health.pack,
        "healthy": health.healthy,
        "issues": health.issues,
        "assets": health.assets,
    }))
}

pub(super) fn delete(s: &mut Session, a: ContinuityPackDelete) -> Result<Value> {
    s.continuity_pack_delete(a.pack_id)?;
    Ok(json!({
        "pack_id": a.pack_id,
        "deleted": true,
    }))
}

pub(super) fn variant_create(s: &mut Session, a: VariantCreate) -> Result<Value> {
    let target_canvas = a
        .target_canvas_id
        .unwrap_or_else(|| s.board.active_canvas_id());
    let base_node_id = a.base_node_id;
    let id = s.asset_variant_create(a)?;
    let node = s
        .board
        .project_node(id)
        .ok_or("找不到新建的变体节点")?;
    Ok(json!({
        "node_id": id,
        "base_node_id": base_node_id,
        "canvas_id": target_canvas,
        "title": node.title,
        "asset_role": node.role(),
        "asset_card": node.asset_card,
    }))
}
