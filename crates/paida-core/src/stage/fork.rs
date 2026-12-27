//! A fork owns a new scene, history and poster. Project models remain shared.
use super::*;
use std::collections::BTreeMap;

fn copy_binding(id: Id, map: &BTreeMap<Id, Id>) -> Result<Id> {
    map.get(&id)
        .copied()
        .ok_or_else(|| format!("片场引用 {id} 未包含在副本中"))
}

fn copy_scene(scene: &mut StageScene, new_id: &str, map: &BTreeMap<Id, Id>) -> Result<()> {
    scene.id = new_id.into();
    let refs = scene
        .actors
        .iter_mut()
        .map(|a| &mut a.character_node)
        .chain(scene.props.iter_mut().map(|p| &mut p.material_node))
        .chain(std::iter::once(&mut scene.environment.bg_source_node));
    for id in refs.flatten() {
        *id = copy_binding(*id, map)?;
    }
    scene.validate()
}

fn rebind(scene: &mut StageScene, new_id: &str, board: &Board, across: bool) {
    scene.id = new_id.into();
    if !across {
        return;
    }
    // Canvas edges must not cross pages. Freeze the visible backdrop as media
    // and detach links to the first episode, including in restored snapshots.
    let env = &mut scene.environment;
    if let Some(source) = env.bg_source_node.take()
        && let Some(path) = board.project_node(source).and_then(|n| n.image.clone())
    {
        env.bg_image = Some(path);
    }
    for actor in &mut scene.actors {
        actor.character_node = None;
    }
    for prop in &mut scene.props {
        prop.material_node = None;
    }
}

impl Session {
    pub(crate) fn stage_copy_sources(&self, src: &StageRef) -> Result<BTreeSet<Id>> {
        let snapshots = StageCopy::fork_snapshots(&self.root, src)?;
        let scene = load_stage_scene_file(&self.root, &src.stage_id)?;
        let mut ids: BTreeSet<Id> = collect_bound_refs(&scene)
            .into_iter()
            .map(|v| v.node_id)
            .collect();
        for id in snapshots {
            let snap = portable::read_snapshot(&self.root, &src.stage_id, &id)?;
            ids.extend(
                collect_bound_refs(&snap.scene)
                    .into_iter()
                    .chain(snap.bound_refs)
                    .map(|v| v.node_id),
            );
        }
        ids.extend(
            load_stage_history_file(&self.root, &src.stage_id)?
                .into_iter()
                .filter_map(|v| v.node_id),
        );
        Ok(ids)
    }

    /// Copy scene and archived bindings to the already allocated destination IDs.
    /// This path never converts a character or prop reference into a detached asset.
    pub(crate) fn stage_copy_mapped(
        &self,
        src: &StageRef,
        map: &BTreeMap<Id, Id>,
        reserved: &mut Vec<String>,
    ) -> Result<StageRef> {
        self.require_writable_stage()?;
        let snapshots = StageCopy::fork_snapshots(&self.root, src)?;
        let mut scene = load_stage_scene_file(&self.root, &src.stage_id)?;
        let stage_id = format!("stage-{}", uid());
        copy_scene(&mut scene, &stage_id, map)?;
        checked_subdir(&self.root, Path::new(STAGES_DIR)).map_err(|_| "片场目录不可写")?;
        fs::create_dir(self.root.join(stage_dir(&stage_id))).map_err(|_| "无法创建独立片场目录")?;
        reserved.push(stage_id.clone());
        save_stage_scene_file(&self.root, &stage_id, &scene)?;
        let mut history = load_stage_history_file(&self.root, &src.stage_id)?;
        if !history.is_empty() {
            for entry in &mut history {
                if let Some(id) = &mut entry.node_id {
                    *id = copy_binding(*id, map)?;
                }
            }
            save_stage_history_file(&self.root, &stage_id, &history)?;
        }
        for id in snapshots {
            let mut snap = portable::read_snapshot(&self.root, &src.stage_id, &id)?;
            copy_scene(&mut snap.scene, &stage_id, map)?;
            for reference in &mut snap.bound_refs {
                reference.node_id = copy_binding(reference.node_id, map)?;
            }
            self.write_stage_snapshot(&snap)?;
        }
        let poster = src
            .poster
            .as_ref()
            .map(|_| render_stage_poster(&self.root, &self.board, &stage_id, &scene))
            .transpose()?;
        Ok(StageRef {
            stage_id,
            poster,
            active_camera: scene.active_camera_id.clone(),
            camera_count: scene.cameras.len() as u32,
            latest_snapshot: src.latest_snapshot.clone(),
        })
    }

    /// Fork an explicitly selected stage in this project onto the active canvas.
    pub fn stage_fork(&mut self, source: Id, pos: Point, title: Option<&str>) -> Result<Id> {
        let node = self.board.project_node(source).ok_or("找不到来源片场")?;
        let src = node.stage.as_ref().ok_or("复制来源必须是 3D 导演台")?;
        let name = title.map(str::to_owned).unwrap_or_else(|| {
            format!(
                "{} · 副本",
                node.title.chars().take(120).collect::<String>()
            )
        });
        if !crate::session::valid(pos) || name.len() > 512 {
            return Err("节点位置或文字超出范围".into());
        }
        let stage = self.fork_scene(src, self.board.get(source).is_none())?;
        let id = self.create_sized(
            Kind::Stage3D,
            pos,
            &name,
            "",
            None,
            Kind::Stage3D.default_size(),
        )?;
        self.board.nodes.get_mut(&id).unwrap().stage = Some(stage);
        Ok(id)
    }

    pub(crate) fn stage_clone_ref(&self, src: &StageRef) -> Result<StageRef> {
        self.fork_scene(src, false)
    }

    fn fork_scene(&self, src: &StageRef, across: bool) -> Result<StageRef> {
        self.require_writable_stage()?;
        let snapshots = StageCopy::fork_snapshots(&self.root, src)?;
        let mut scene = load_stage_scene_file(&self.root, &src.stage_id)?;
        let stage_id = format!("stage-{}", uid());
        rebind(&mut scene, &stage_id, &self.board, across);
        save_stage_scene_file(&self.root, &stage_id, &scene)?;

        let mut history = load_stage_history_file(&self.root, &src.stage_id)?;
        if !history.is_empty() {
            for entry in &mut history {
                entry.node_id = None;
            }
            save_stage_history_file(&self.root, &stage_id, &history)?;
        }
        for id in snapshots {
            let mut snap = portable::read_snapshot(&self.root, &src.stage_id, &id)?;
            rebind(&mut snap.scene, &stage_id, &self.board, across);
            if across {
                snap.bound_refs.clear();
            }
            self.write_stage_snapshot(&snap)?;
        }
        let poster = render_stage_poster(&self.root, &self.board, &stage_id, &scene)?;
        Ok(StageRef {
            stage_id,
            poster: Some(poster),
            active_camera: scene.active_camera_id.clone(),
            camera_count: scene.cameras.len() as u32,
            latest_snapshot: src.latest_snapshot.clone(),
        })
    }
}
