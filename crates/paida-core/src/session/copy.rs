//! Copy existing nodes into another canvas of the same open project.
//! This is intentionally separate from same-page clone and project duplication:
//! media stays immutable, selection and undo belong to their respective pages.
use super::*;
use crate::{
    canvas::{Group, ProjectKind},
    imagery::Operation as PictureOp,
    render::{Origin, ShotSettings, mentions},
    stage::{check_safe_existing_file, stage_dir},
    video::Roll,
};
use serde::Serialize;
use std::collections::{BTreeSet, VecDeque};

const LIMIT: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CanvasCopy {
    pub source_canvas_id: Id,
    pub target_canvas_id: Id,
    /// Original -> copy. These are project node IDs, never media paths.
    pub node_map: BTreeMap<Id, Id>,
    pub node_ids: Vec<Id>,
    pub group_ids: Vec<Id>,
    /// Source IDs added with explicit permission.
    pub included_upstream: Vec<Id>,
}

fn mentioned(text: &str, refs: &mut BTreeSet<Id>) {
    refs.extend(
        mentions::image_mentions(text)
            .chain(mentions::video_mentions(text))
            .chain(mentions::audio_mentions(text))
            .map(|(_, id)| id),
    );
}

fn shot_sources(shot: &ShotSettings, refs: &mut BTreeSet<Id>) {
    refs.extend(shot.image_reference_ids.iter().flatten().copied());
    refs.extend(shot.video_reference_ids.iter().copied());
    refs.extend(shot.audio_reference_ids.iter().copied());
    refs.extend(shot.director_sources.iter().copied());
    if let Some((first, last)) = shot.keyframes {
        refs.extend([first, last].into_iter().flatten());
    }
    if let Some(draft) = &shot.alternate {
        mentioned(&draft.prompt, refs);
        shot_sources(&draft.settings, refs);
    }
}

fn origin_sources(origin: &Origin, refs: &mut BTreeSet<Id>) {
    refs.extend(origin.references.iter().copied());
    refs.extend(origin.text_reference_ids.iter().copied());
    if let Some(trace) = &origin.workflow {
        refs.extend(trace.video_reference_ids.iter().copied());
        refs.extend(trace.audio_reference_ids.iter().copied());
        refs.extend(trace.source_fingerprints.keys().copied());
    }
    if let Some(cont) = origin.continuity.as_deref() {
        refs.extend(
            [cont.first_frame_id, cont.last_frame_id]
                .into_iter()
                .flatten(),
        );
    }
}

fn collect_pack_assets(s: &Session, n: &Node) -> BTreeSet<Id> {
    let mut ids = BTreeSet::new();
    if let Some(pid) = n.shot.as_deref().and_then(|v| v.continuity_pack_id)
        && let Some(pack) = s.board.continuity_packs.get(&pid)
    {
        ids.extend(pack.ordered_assets().into_iter().map(|(id, _)| id));
    }
    if let Some(cont) = n.generation.as_ref().and_then(|o| o.continuity.as_deref()) {
        ids.extend(cont.pack_asset_ids.iter().copied());
    }
    for take in n.roll.iter() {
        if let Some(cont) = take.generation.as_ref().and_then(|o| o.continuity.as_deref()) {
            ids.extend(cont.pack_asset_ids.iter().copied());
        }
    }
    ids
}

fn sources(s: &Session, n: &Node) -> Result<BTreeSet<Id>> {
    let mut refs = s.board.inputs(n.id).into_iter().collect();
    if matches!(n.kind, Kind::Image | Kind::Video) {
        mentioned(&n.prompt, &mut refs);
    }
    if let Some(settings) = n.shot.as_deref() {
        settings.validate(n.kind)?;
        shot_sources(settings, &mut refs);
    }
    if let Some(origin) = &n.generation {
        origin_sources(origin, &mut refs);
    }
    if let Some(origin) = n.audio.as_ref().and_then(|a| a.generation.as_ref()) {
        refs.extend(origin.references.iter().copied());
    }
    if let Some(PictureOp::StageShot {
        stage_node_id,
        stage_id,
        ..
    }) = n.recipe.as_ref().map(|r| &r.operation)
    {
        if !s
            .board
            .get(*stage_node_id)
            .and_then(|v| v.stage.as_ref())
            .is_some_and(|stage| stage.stage_id == *stage_id)
        {
            return Err(format!(
                "节点 {} 缺少原片场 {}，请先恢复对应的 3D 节点",
                n.id, stage_node_id
            ));
        }
        refs.insert(*stage_node_id);
    }
    if let Some(stage) = &n.stage {
        refs.extend(s.stage_copy_sources(stage)?);
    }
    for take in n.roll.iter() {
        if let Some(prompt) = take.prompt.as_deref() {
            mentioned(prompt, &mut refs);
        }
        if let Some(origin) = &take.generation {
            origin_sources(origin, &mut refs);
        }
        if let Some(edit) = &take.recut {
            refs.insert(edit.ambience_node_id);
        }
        if let Some(edit) = &take.retake {
            refs.insert(edit.patch_node_id);
        }
    }
    // Cross-canvas continuity pack assets live on another page and stay
    // shared project-wide instead of being duplicated onto the target canvas.
    let pack_assets = collect_pack_assets(s, n);
    refs.retain(|id| {
        !(pack_assets.contains(id)
            && s.board.get(*id).is_none()
            && s.board.project_node(*id).is_some())
    });
    Ok(refs)
}

fn rewrite_ids(ids: &mut [Id], map: &BTreeMap<Id, Id>) {
    for id in ids {
        if let Some(&mapped) = map.get(id) {
            *id = mapped;
        }
    }
}

fn rewrite_origin(origin: &mut Origin, map: &BTreeMap<Id, Id>) {
    rewrite_ids(&mut origin.references, map);
    rewrite_ids(&mut origin.text_reference_ids, map);
    if let Some(trace) = &mut origin.workflow {
        rewrite_ids(&mut trace.video_reference_ids, map);
        rewrite_ids(&mut trace.audio_reference_ids, map);
        trace.source_fingerprints = std::mem::take(&mut trace.source_fingerprints)
            .into_iter()
            .map(|(old, data)| (map.get(&old).copied().unwrap_or(old), data))
            .collect();
    }
    if let Some(cont) = origin.continuity.as_deref_mut() {
        rewrite_ids(&mut cont.pack_asset_ids, map);
        if let Some(first) = &mut cont.first_frame_id
            && let Some(&mapped) = map.get(first)
        {
            *first = mapped;
        }
        if let Some(last) = &mut cont.last_frame_id
            && let Some(&mapped) = map.get(last)
        {
            *last = mapped;
        }
    }
}

fn remap(n: &mut Node, map: &BTreeMap<Id, Id>) -> Result<()> {
    n.id = map[&n.id];
    // A copied draft remains usable without the original feature-length clip.
    // A missing source must not accidentally address a like-numbered node.
    if let Some(link) = &mut n.retake_plan {
        if let Some(&dest) = map.get(&link.node_id) {
            link.node_id = dest;
        } else {
            n.retake_plan = None;
        }
    }
    if matches!(n.kind, Kind::Image | Kind::Video) {
        n.prompt = mentions::remap(&n.prompt, map);
        if n.prompt.len() > 32768 {
            return Err("重映射后的提示词过长，请精简再复制".into());
        }
    }
    if let Some(shot) = &mut n.shot {
        shot.remap(map);
        shot.validate(n.kind)?;
    }
    let role = n.role();
    let kind = n.kind;
    let id = n.id;
    if let Some(card) = &mut n.asset_card {
        card.remap_copy(map);
        card.validate(kind, role, id)?;
    }
    if let Some(dialogue) = &mut n.dialogue {
        dialogue.remap_copy(map);
        dialogue.validate()?;
    }
    if let Some(origin) = &mut n.generation {
        rewrite_origin(origin, map);
    }
    if let Some(origin) = n.audio.as_mut().and_then(|a| a.generation.as_mut()) {
        rewrite_ids(&mut origin.references, map);
    }
    if !n.roll.is_empty() {
        let mut roll = Roll::default();
        let main = n.roll.main().map(|v| v.id);
        for mut take in n.roll.iter().cloned() {
            if let Some(origin) = &mut take.generation {
                rewrite_origin(origin, map);
            }
            if let Some(prompt) = &mut take.prompt {
                *prompt = mentions::remap(prompt, map);
            }
            if let Some(edit) = &mut take.recut {
                edit.ambience_node_id = map[&edit.ambience_node_id];
            }
            if let Some(edit) = &mut take.retake {
                edit.patch_node_id = map[&edit.patch_node_id];
            }
            if let Some(mix) = &mut take.dialogue_mix {
                if let Some(amb) = &mut mix.ambience_node_id
                    && let Some(&mapped) = map.get(amb)
                {
                    *amb = mapped;
                }
                for line in &mut mix.lines {
                    if let Some(sid) = &mut line.speaker_node_id
                        && let Some(&mapped) = map.get(sid)
                    {
                        *sid = mapped;
                    }
                    if let Some(&mapped) = map.get(&line.audio_node_id) {
                        line.audio_node_id = mapped;
                    }
                }
            }
            if !roll.receive(take) {
                return Err("视频候选编号重复，无法复制".into());
            }
        }
        if let Some(id) = main {
            roll.choose(id);
        }
        n.roll = roll;
    }
    Ok(())
}

struct Selection {
    nodes: Vec<Node>,
    groups: Vec<Group>,
    links: Vec<(Id, Id)>,
    upstream: Vec<Id>,
}

impl Session {
    /// List every extra node before displaying a confirmation, including
    /// alternate shot bindings, recut audio, and archived stage snapshots.
    pub fn copy_upstream(&self, ids: &[Id]) -> Result<Vec<Id>> {
        if self.board.project_kind() != ProjectKind::Drama
            || self.storage.project.is_none()
            || self.collecting
        {
            return Err("仅可在当前可写短剧项目内复制节点".into());
        }
        let chosen: BTreeSet<_> = ids.iter().copied().collect();
        if ids.len() != chosen.len() || !(1..=LIMIT).contains(&ids.len()) {
            return Err("请选择 1 至 64 个不重复的节点".into());
        }
        let mut all = chosen.clone();
        let mut work: VecDeque<_> = ids.iter().copied().collect();
        while let Some(id) = work.pop_front() {
            let node = self.node(id)?;
            if node.kind == Kind::Timeline {
                return Err("多轨剪辑器共享项目剪辑序列，请在目标画布新建剪辑器".into());
            }
            if self.jobs.waiting(id) || !self.jobs.recoverable_for(id).is_empty() {
                return Err(format!("节点 {id} 有未完成或待核对任务，请处理后再复制"));
            }
            for file in node.asset_paths() {
                if check_safe_existing_file(&self.root, file)?.is_none() {
                    return Err(format!("节点 {id} 的素材文件缺失，请恢复后再复制"));
                }
            }
            for upstream in sources(self, node)? {
                if self.board.get(upstream).is_none() {
                    return Err(format!(
                        "节点 {id} 缺少当前画布上的引用 {upstream}，请先恢复或修正引用"
                    ));
                }
                if all.insert(upstream) {
                    if all.len() > LIMIT {
                        return Err("连同上游引用后超过 64 个节点，请缩小选择范围".into());
                    }
                    work.push_back(upstream);
                }
            }
        }
        Ok(all.difference(&chosen).copied().collect())
    }

    pub fn copy_to_canvas(
        &mut self,
        ids: &[Id],
        target: Id,
        include_upstream: bool,
        anchor: Option<Point>,
    ) -> Result<CanvasCopy> {
        let source = self.board.active_canvas_id();
        if source == target {
            return Err("请选择另一张画布".into());
        }
        self.board.require_live_page(target)?;
        if anchor.is_some_and(|p| !valid(p)) {
            return Err("目标位置超出画布范围".into());
        }
        let upstream = self.copy_upstream(ids)?;
        if !upstream.is_empty() && !include_upstream {
            return Err(format!(
                "还需复制引用节点 {upstream:?}，请一并选择或显式设置 include_upstream"
            ));
        }
        let all: BTreeSet<Id> = ids.iter().chain(&upstream).copied().collect();
        let bundle = Selection {
            nodes: all.iter().map(|id| self.board.nodes[id].clone()).collect(),
            groups: self
                .board
                .groups
                .values()
                .filter(|v| v.members.is_subset(&all))
                .cloned()
                .collect(),
            links: self
                .board
                .stored_touching(&all)
                .filter(|(a, b)| all.contains(a) && all.contains(b))
                .collect(),
            upstream,
        };
        let mut reserved = Vec::new();
        let result = self.on_origin_canvas(target, |s| {
            s.transaction(|s| bundle.place(s, source, anchor, &mut reserved))
        });
        if result.is_err() {
            // Only directories exclusively created for this attempt. The
            // original stage, shared models and source media are untouched.
            for id in reserved {
                let _ = std::fs::remove_dir_all(self.root.join(stage_dir(&id)));
            }
        }
        result
    }
}

impl Selection {
    fn place(
        mut self,
        s: &mut Session,
        source: Id,
        anchor: Option<Point>,
        stages: &mut Vec<String>,
    ) -> Result<CanvasCopy> {
        let target = s.board.active_canvas_id();
        let mut low = [f32::MAX; 2];
        let mut high = [f32::MIN; 2];
        for n in &self.nodes {
            for i in 0..2 {
                low[i] = low[i].min(n.pos[i]);
                high[i] = high[i].max(n.pos[i] + n.size[i]);
            }
        }
        let size = [high[0] - low[0], high[1] - low[1]];
        let origin = anchor
            .unwrap_or_else(|| s.centered_slot(size, s.board.view.world(s.viewport.center())));
        s.board
            .cursor()
            .checked_add((self.nodes.len() + self.groups.len()) as Id)
            .ok_or("节点编号已达到上限")?;
        let map: BTreeMap<Id, Id> = self
            .nodes
            .iter()
            .map(|n| (n.id, s.board.alloc_id()))
            .collect();
        let node_ids: Vec<Id> = map.values().copied().collect();
        for n in &mut self.nodes {
            n.pos = [
                origin[0] + (n.pos[0] - low[0]),
                origin[1] + (n.pos[1] - low[1]),
            ];
            if !valid(n.pos) {
                return Err("复制的位置超出画布范围".into());
            }
            remap(n, &map)?;
        }
        for n in self.nodes {
            s.board.put(n);
        }
        s.record(Change::Remove(node_ids.clone()));
        for (a, b) in self.links {
            if !s.board.connect(map[&a], map[&b]) {
                return Err("无法完整复制节点连线".into());
            }
        }
        let mut group_ids = Vec::new();
        for mut group in self.groups {
            group.id = s.board.alloc_id();
            group.members = group.members.iter().map(|id| map[id]).collect();
            group_ids.push(group.id);
            s.board.groups.insert(group.id, group);
        }
        if !group_ids.is_empty() {
            s.record(Change::GroupState(
                group_ids.iter().map(|&id| (id, None)).collect(),
            ));
        }
        for &id in &node_ids {
            if let Some(stage) = s.board.nodes[&id].stage.as_ref() {
                let fork = s.stage_copy_mapped(stage, &map, stages)?;
                s.board.nodes.get_mut(&id).unwrap().stage = Some(fork);
            }
        }
        for &id in &node_ids {
            if let Some(PictureOp::StageShot { stage_node_id, .. }) =
                s.board.nodes[&id].recipe.as_ref().map(|v| &v.operation)
            {
                let owner = map[stage_node_id];
                let mapped = s.board.nodes[&owner]
                    .stage
                    .as_ref()
                    .ok_or("片场副本不可用")?
                    .stage_id
                    .clone();
                if let Some(PictureOp::StageShot {
                    stage_node_id,
                    stage_id,
                    ..
                }) = s
                    .board
                    .nodes
                    .get_mut(&id)
                    .and_then(|v| v.recipe.as_mut())
                    .map(|v| &mut v.operation)
                {
                    *stage_node_id = owner;
                    *stage_id = mapped;
                }
            }
        }
        Ok(CanvasCopy {
            source_canvas_id: source,
            target_canvas_id: target,
            node_map: map,
            node_ids,
            group_ids,
            included_upstream: self.upstream,
        })
    }
}
