//! Atomic graph editing operations: groups, multi-node clone, arrangement,
//! structured templates, and wire reconnect.
use super::{Change, Result, Session, valid};
use crate::{
    canvas::{
        ArrangeMode, Group, Id, Point, compute_arrangement, validate_group_color,
        validate_group_title,
    },
    template::{TemplateKind, TemplateResult},
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CloneResult {
    pub node_ids: Vec<Id>,
    pub group_ids: Vec<Id>,
}

impl Session {
    pub(super) fn detach_members_delta(
        &mut self,
        members: &BTreeSet<Id>,
    ) -> Vec<(Id, Option<Group>)> {
        let touched: Vec<Id> = self
            .board
            .groups
            .iter()
            .filter(|(_, g)| g.members.iter().any(|id| members.contains(id)))
            .map(|(&gid, _)| gid)
            .collect();
        let mut before = Vec::with_capacity(touched.len());
        for gid in touched {
            let prev = self.board.groups.get(&gid).cloned().unwrap();
            before.push((gid, Some(prev.clone())));
            let remaining: BTreeSet<Id> = prev.members.difference(members).copied().collect();
            if remaining.is_empty() {
                self.board.groups.remove(&gid);
            } else if let Some(group) = self.board.groups.get_mut(&gid) {
                group.members = remaining;
            }
        }
        before
    }

    pub fn group_nodes(
        &mut self,
        node_ids: &[Id],
        title: Option<String>,
        color: Option<u8>,
    ) -> Result<Id> {
        let members: BTreeSet<Id> = node_ids.iter().copied().collect();
        if !(1..=200).contains(&members.len()) {
            return Err("编组需包含 1 至 200 个节点".into());
        }
        for &id in &members {
            self.node(id)?;
        }
        let color = color.map(validate_group_color).transpose()?;
        let checked_title = match title {
            Some(raw) => Some(validate_group_title(&raw)?),
            None => None,
        };
        self.transaction(|s| {
            let detached = s.detach_members_delta(&members);
            if !detached.is_empty() {
                s.record(Change::GroupState(detached));
            }
            let gid = s.board.alloc_id();
            let title = checked_title.unwrap_or_else(|| format!("编组 {gid:02}"));
            let group = Group {
                id: gid,
                title,
                color,
                members,
            };
            s.board.groups.insert(gid, group);
            s.record(Change::GroupState(vec![(gid, None)]));
            Ok(gid)
        })
    }

    pub fn update_group(
        &mut self,
        group_id: Id,
        title: Option<String>,
        color: Option<u8>,
        clear_color: bool,
    ) -> Result<()> {
        if color.is_some() && clear_color {
            return Err("不能同时设置与清除编组颜色".into());
        }
        let old = self
            .board
            .groups
            .get(&group_id)
            .cloned()
            .ok_or_else(|| format!("找不到编组 {group_id}"))?;
        let mut next = old.clone();
        if let Some(raw) = title {
            next.title = validate_group_title(&raw)?;
        }
        if clear_color {
            next.color = None;
        } else if let Some(c) = color {
            next.color = Some(validate_group_color(c)?);
        }
        if next == old {
            return Ok(());
        }
        self.board.groups.insert(group_id, next);
        self.record(Change::GroupState(vec![(group_id, Some(old))]));
        Ok(())
    }

    pub fn ungroup(&mut self, group_id: Id) -> Result<()> {
        let old = self
            .board
            .groups
            .remove(&group_id)
            .ok_or_else(|| format!("找不到编组 {group_id}"))?;
        self.record(Change::GroupState(vec![(group_id, Some(old))]));
        Ok(())
    }

    pub fn clone_nodes(
        &mut self,
        node_ids: &[Id],
        offset: Option<Point>,
        anchor: Option<Point>,
        keep_external_inputs: bool,
    ) -> Result<CloneResult> {
        let unique: BTreeSet<Id> = node_ids.iter().copied().collect();
        if !(1..=64).contains(&unique.len()) {
            return Err("单次克隆需包含 1 至 64 个节点".into());
        }
        if offset.is_some_and(|d| !valid(d)) || anchor.is_some_and(|p| !valid(p)) {
            return Err("克隆位置或偏移无效".into());
        }
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        for &id in &unique {
            let n = self.node(id)?;
            min_x = min_x.min(n.pos[0]);
            min_y = min_y.min(n.pos[1]);
        }
        let delta = if let Some(target) = anchor {
            [target[0] - min_x, target[1] - min_y]
        } else {
            offset.unwrap_or([48., 48.])
        };
        if !valid(delta) {
            return Err("克隆偏移超出画布范围".into());
        }
        self.transaction(|s| {
            let mut map = BTreeMap::new();
            let mut new_ids = Vec::with_capacity(unique.len());
            for &old_id in &unique {
                let mut cloned = s.node(old_id)?.clone();
                if let Some(ref stage) = cloned.stage {
                    cloned.stage = Some(s.stage_clone_ref(stage)?);
                }
                let target_pos = [cloned.pos[0] + delta[0], cloned.pos[1] + delta[1]];
                if !valid(target_pos) {
                    return Err("克隆位置超出画布范围".into());
                }
                cloned.pos = target_pos;
                cloned.id = s.board.alloc_id();
                cloned.title.push_str(" · 副本");
                let new_id = cloned.id;
                s.board.put(cloned);
                map.insert(old_id, new_id);
                new_ids.push(new_id);
            }
            for &new_id in &new_ids {
                let node = s.board.nodes.get_mut(&new_id).ok_or("副本节点不可用")?;
                let kind = node.kind;
                let role = node.role();
                if matches!(
                    kind,
                    crate::canvas::Kind::Image | crate::canvas::Kind::Video
                ) {
                    node.prompt = crate::render::mentions::remap(&node.prompt, &map);
                    if let Some(shot) = &mut node.shot {
                        shot.remap(&map);
                    }
                    if let Some(card) = &mut node.asset_card {
                        card.remap_copy(&map);
                        card.validate(kind, role, new_id)?;
                    }
                    if let Some(dialogue) = &mut node.dialogue {
                        dialogue.remap_copy(&map);
                        dialogue.validate()?;
                    }
                }
            }
            let links_to_add: Vec<(Id, Id)> = s
                .board
                .stored_touching(&unique)
                .filter_map(|(a, b)| {
                    if let (Some(&na), Some(&nb)) = (map.get(&a), map.get(&b)) {
                        Some((na, nb))
                    } else if keep_external_inputs && !unique.contains(&a) {
                        map.get(&b).map(|&nb| (a, nb))
                    } else {
                        None
                    }
                })
                .collect();
            for (a, b) in links_to_add {
                s.board.connect(a, b);
            }
            s.record(Change::Remove(new_ids.clone()));
            let full_groups: Vec<Group> = s
                .board
                .groups
                .values()
                .filter(|g| g.members.is_subset(&unique))
                .cloned()
                .collect();
            let mut group_ids = Vec::with_capacity(full_groups.len());
            let mut group_delta = Vec::with_capacity(full_groups.len());
            for g in full_groups {
                let new_gid = s.board.alloc_id();
                let mapped_members: BTreeSet<Id> = g.members.iter().map(|id| map[id]).collect();
                s.board.groups.insert(
                    new_gid,
                    Group {
                        id: new_gid,
                        title: g.title,
                        color: g.color,
                        members: mapped_members,
                    },
                );
                group_ids.push(new_gid);
                group_delta.push((new_gid, None));
            }
            if !group_delta.is_empty() {
                s.record(Change::GroupState(group_delta));
            }
            s.selected = new_ids.clone();
            Ok(CloneResult {
                node_ids: new_ids,
                group_ids,
            })
        })
    }

    pub fn arrange_nodes(
        &mut self,
        node_ids: &[Id],
        mode: ArrangeMode,
        gap: Option<f32>,
        columns: Option<usize>,
    ) -> Result<Vec<Id>> {
        let unique: BTreeSet<Id> = node_ids.iter().copied().collect();
        let mut refs = Vec::with_capacity(unique.len());
        for &id in &unique {
            refs.push(self.node(id)?);
        }
        let moves = compute_arrangement(&refs, mode, gap, columns)?;
        if moves.is_empty() {
            return Ok(vec![]);
        }
        let mut before = Vec::with_capacity(moves.len());
        let mut moved_ids = Vec::with_capacity(moves.len());
        for (id, pos) in moves {
            let mut node = self.node(id)?.clone();
            before.push((id, node.pos));
            node.pos = pos;
            self.board.put(node);
            moved_ids.push(id);
        }
        self.record(Change::Move(before));
        Ok(moved_ids)
    }

    pub fn reconnect(&mut self, old_from: Id, old_to: Id, new_from: Id, new_to: Id) -> Result<()> {
        self.node(old_from)?;
        self.node(old_to)?;
        self.node(new_from)?;
        self.node(new_to)?;
        if !self.board.has_link(old_from, old_to) {
            return Err("原连线不存在".into());
        }
        if (old_from, old_to) == (new_from, new_to) {
            return Ok(());
        }
        self.transaction(|s| {
            s.link(old_from, old_to, false)?;
            s.link(new_from, new_to, true)?;
            Ok(())
        })
    }

    pub fn apply_template(
        &mut self,
        kind: TemplateKind,
        anchor: Option<Point>,
    ) -> Result<TemplateResult> {
        if anchor.is_some_and(|p| !valid(p)) {
            return Err("模板位置超出画布范围".into());
        }
        let center = anchor.unwrap_or_else(|| self.board.view.world(self.viewport.center()));
        let [bw, bh] = kind.bounds();
        let origin = [center[0] - bw * 0.5, center[1] - bh * 0.5];
        if !valid(origin) {
            return Err("模板位置超出画布范围".into());
        }
        let bp = kind.blueprint();
        self.transaction(|s| {
            let mut node_ids = Vec::with_capacity(bp.nodes.len());
            for spec in bp.nodes {
                let pos = [origin[0] + spec.offset[0], origin[1] + spec.offset[1]];
                let id = s.create(spec.kind, pos, spec.title, spec.prompt)?;
                node_ids.push(id);
            }
            for &(from, to) in bp.links {
                s.link(node_ids[from], node_ids[to], true)?;
            }
            let mut group_ids = Vec::with_capacity(bp.groups.len());
            for group in bp.groups {
                let members: Vec<Id> = group.members.iter().map(|&idx| node_ids[idx]).collect();
                let gid = s.group_nodes(&members, Some(group.title.to_owned()), group.color)?;
                group_ids.push(gid);
            }
            s.selected = node_ids.clone();
            Ok(TemplateResult {
                node_ids,
                group_ids,
            })
        })
    }
}
