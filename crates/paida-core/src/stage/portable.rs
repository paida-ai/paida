//! A project copy includes scene dependencies even if an object only exists
//! in an earlier shot. Never copy the model library directory recursively.
use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct StageCopy {
    models: BTreeSet<PathBuf>,
    // Keep the exact mutable documents we inspected while deriving dependencies.
    documents: BTreeMap<PathBuf, Vec<u8>>,
}

fn read_document(root: &Path, rel: &Path) -> Result<Vec<u8>> {
    let full = check_safe_existing_file(root, rel)?.ok_or("缺少片场文件")?;
    read_bounded(&full, MAX_STAGE_JSON_BYTES)
}

pub(super) fn read_snapshot(root: &Path, stage_id: &str, id: &str) -> Result<StageSnapshot> {
    if !is_safe_stage_id(stage_id) || !is_safe_stage_id(id) {
        return Err("无效的片场快照编号".into());
    }
    let path = stage_snapshot_rel(stage_id, id);
    let data = read_document(root, &path)?;
    let snap: StageSnapshot = serde_json::from_slice(&data).map_err(|_| "片场快照损坏")?;
    if snap.id != id {
        return Err("片场快照编号不匹配".into());
    }
    Ok(snap)
}

fn include_media(root: &Path, files: &mut BTreeSet<PathBuf>, rel: &Path) -> Result<()> {
    if !contained(rel) || !(rel.starts_with(MEDIA) || rel.starts_with("samples")) {
        return Err("片场媒体路径无效".into());
    }
    if files.insert(rel.to_path_buf()) && check_safe_existing_file(root, rel)?.is_none() {
        return Err("片场引用的媒体文件缺失".into());
    }
    Ok(())
}

impl StageCopy {
    pub(super) fn verify_scene(root: &Path, scene: &StageScene) -> Result<()> {
        let mut plan = Self::default();
        let mut files = BTreeSet::new();
        plan.include_scene(root, scene, &mut files)?;
        plan.finish(root, &mut files)?;
        Ok(())
    }

    /// Validate all dependencies before creating any new stage files.
    /// Retain only names so long histories never buffer every scene in RAM.
    pub(super) fn fork_snapshots(root: &Path, stage: &StageRef) -> Result<Vec<String>> {
        let mut plan = Self::default();
        let mut files = BTreeSet::new();
        plan.collect(root, stage, &mut files)?;
        plan.finish(root, &mut files)?;
        let dir = stage_dir(&stage.stage_id).join("snapshots");
        Ok(files
            .into_iter()
            .filter(|path| path.starts_with(&dir))
            .filter_map(|path| path.file_stem()?.to_str().map(str::to_owned))
            .collect())
    }

    fn include_scene(
        &mut self,
        root: &Path,
        scene: &StageScene,
        files: &mut BTreeSet<PathBuf>,
    ) -> Result<()> {
        scene.validate()?;
        if let Some(path) = &scene.environment.bg_image {
            include_media(root, files, path)?;
        }
        for model in scene
            .actors
            .iter()
            .filter_map(|a| a.model_asset.as_ref())
            .chain(scene.props.iter().filter_map(|p| p.model_asset.as_ref()))
        {
            if !contained(model)
                || model.parent() != Some(Path::new(MODELS_DIR))
                || model.extension().is_none_or(|ext| ext != "glb")
            {
                return Err("片场引用了无效的模型路径".into());
            }
            self.models.insert(model.clone());
        }
        Ok(())
    }

    pub(crate) fn collect(
        &mut self,
        root: &Path,
        stage: &StageRef,
        files: &mut BTreeSet<PathBuf>,
    ) -> Result<()> {
        let id = &stage.stage_id;
        let scene_path = stage_scene_rel(id);
        let scene_bytes = read_document(root, &scene_path)?;
        let scene: StageScene = serde_json::from_slice(&scene_bytes).map_err(|_| "片场数据损坏")?;
        if scene.id != *id {
            return Err("片场与节点编号不匹配".into());
        }
        self.include_scene(root, &scene, files)?;
        self.documents.insert(scene_path, scene_bytes);

        let mut required: BTreeSet<String> = stage.latest_snapshot.iter().cloned().collect();
        let history = stage_history_rel(id);
        if check_safe_existing_file(root, &history)?.is_some() {
            let data = read_document(root, &history)?;
            let entries: Vec<StageHistoryEntry> =
                serde_json::from_slice(&data).map_err(|_| "片场拍摄记录损坏")?;
            for entry in entries {
                include_media(root, files, &entry.file)?;
                required.insert(entry.snapshot_id);
            }
            self.documents.insert(history, data);
        }

        // Older snapshots remain independently addressable after history trims.
        let dir = stage_dir(id).join("snapshots");
        let full_dir = root.join(&dir);
        match full_dir.symlink_metadata() {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Ok(meta) if meta.is_dir() => {
                for entry in fs::read_dir(full_dir).map_err(|_| "无法读取快照目录")? {
                    let name = entry.map_err(|_| "无法读取快照文件")?.file_name();
                    let Some(stem) = name.to_str().and_then(|n| n.strip_suffix(".json")) else {
                        continue;
                    };
                    if !stem.starts_with("snap-") || !is_safe_stage_id(stem) {
                        continue;
                    }
                    let path = dir.join(&name);
                    let snap = read_snapshot(root, id, stem)?;
                    self.include_scene(root, &snap.scene, files)?;
                    required.remove(stem);
                    files.insert(path);
                }
            }
            _ => return Err("快照目录无效".into()),
        }
        if !required.is_empty() {
            return Err("缺少拍摄快照，未创建副本".into());
        }
        Ok(())
    }

    pub(crate) fn finish(
        mut self,
        root: &Path,
        files: &mut BTreeSet<PathBuf>,
    ) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
        if !self.models.is_empty() {
            let mut index = Vec::new();
            for model in load_model_index(root)? {
                if !self.models.remove(&model.file) {
                    continue;
                }
                let full =
                    check_safe_existing_file(root, &model.file)?.ok_or("片场模型文件缺失")?;
                let data = read_bounded(&full, MAX_GLB_BYTES as usize)?;
                let hash = sha256_hex(&data);
                let expected = Path::new(MODELS_DIR).join(format!("model-{}.glb", &hash[..16]));
                if model.sha256 != hash || model.file != expected {
                    return Err("片场模型内容与登记信息不符".into());
                }
                files.insert(model.file.clone());
                index.push(model);
            }
            if !self.models.is_empty() {
                return Err("片场模型没有登记".into());
            }
            let bytes = serde_json::to_vec_pretty(&index).map_err(|_| "模型索引无法保存")?;
            self.documents.insert(PathBuf::from(MODELS_INDEX), bytes);
        }
        Ok(self.documents)
    }
}
