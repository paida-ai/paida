//! A fork owns a new scene, history and poster. Project models remain shared.
use super::*;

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
