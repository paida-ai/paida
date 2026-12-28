//! Session operations for project-wide continuity packs and asset variant cards.
//! All mutations are undoable in one step and never touch external services.
use super::{
    AssetCard, ContinuityPack, StageAnchor, default_subject_key, validate_pack_name,
    validate_safe_line,
};
use crate::{
    Session,
    canvas::{AssetRole, Id, Kind, Point, ProjectKind},
    generation::{RefImageRole, validate_negative_prompt},
    session::{Change, Result},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PackAssetHealth {
    pub node_id: Id,
    pub role: RefImageRole,
    /// `"live"`, `"archived_canvas"`, or `"missing"`.
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canvas_id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asset_role: Option<AssetRole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant_label: Option<String>,
    pub has_image: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PackHealth {
    pub pack: ContinuityPack,
    pub healthy: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub issues: Vec<String>,
    pub assets: Vec<PackAssetHealth>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContinuityPackCreate {
    pub name: String,
    #[serde(default)]
    pub character_node_ids: Vec<Id>,
    pub scene_node_id: Option<Id>,
    #[serde(default)]
    pub prop_node_ids: Vec<Id>,
    /// Optional 3D stage node to auto-extract bound characters, props, background, and camera anchor.
    pub stage_node_id: Option<Id>,
    pub stage_anchor: Option<StageAnchor>,
    #[serde(default)]
    pub style_constraints: Vec<String>,
    pub negative_prompt: Option<String>,
    pub no_onscreen_text: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContinuityPackUpdate {
    pub pack_id: Id,
    pub name: Option<String>,
    pub character_node_ids: Option<Vec<Id>>,
    pub scene_node_id: Option<Id>,
    #[serde(default)]
    pub clear_scene: bool,
    pub prop_node_ids: Option<Vec<Id>>,
    pub stage_anchor: Option<StageAnchor>,
    #[serde(default)]
    pub clear_stage_anchor: bool,
    pub style_constraints: Option<Vec<String>>,
    pub negative_prompt: Option<String>,
    #[serde(default)]
    pub clear_negative_prompt: bool,
    pub no_onscreen_text: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VariantCreate {
    pub base_node_id: Id,
    pub title: Option<String>,
    pub variant_label: String,
    pub variable_traits: Option<Vec<String>>,
    pub locked_traits: Option<Vec<String>>,
    pub voice_node_id: Option<Id>,
    pub prompt: Option<String>,
    pub target_canvas_id: Option<Id>,
    pub position: Option<Point>,
}

fn trim_list(items: Vec<String>) -> Vec<String> {
    items.into_iter().map(|s| s.trim().to_owned()).collect()
}

struct StagePackDefaults {
    characters: Vec<Id>,
    scene: Option<Id>,
    props: Vec<Id>,
    anchor: StageAnchor,
}

impl Session {
    pub fn continuity_pack_list(&self) -> Vec<PackHealth> {
        self.board
            .continuity_packs
            .values()
            .map(|pack| self.pack_health_of(pack))
            .collect()
    }

    pub fn continuity_pack_health(&self, pack_id: Id) -> Result<PackHealth> {
        let pack = self
            .board
            .continuity_packs
            .get(&pack_id)
            .ok_or_else(|| format!("找不到一致性锁定包 {pack_id}"))?;
        Ok(self.pack_health_of(pack))
    }

    pub(crate) fn pack_health_of(&self, pack: &ContinuityPack) -> PackHealth {
        let mut issues = Vec::new();
        let mut assets = Vec::new();
        for (id, role) in pack.ordered_assets() {
            if let Some(node) = self.board.project_node(id) {
                let has_image = node.image.is_some();
                if node.kind != Kind::Image {
                    issues.push(format!("节点 {id} 不是图片资产"));
                } else if !has_image {
                    issues.push(format!("资产节点 {id} 尚未导入或生成图片"));
                }
                assets.push(PackAssetHealth {
                    node_id: id,
                    role,
                    status: "live".into(),
                    canvas_id: self.board.canvas_for_node(id),
                    title: Some(node.title.clone()),
                    asset_role: Some(node.role()),
                    variant_label: node
                        .asset_card
                        .as_deref()
                        .and_then(|c| c.variant_label.clone()),
                    has_image,
                });
            } else if self.board.stored_nodes().any(|n| n.id == id) {
                issues.push(format!(
                    "资产节点 {id} 所在画布已删除，请先还原画布或更新锁定包"
                ));
                assets.push(PackAssetHealth {
                    node_id: id,
                    role,
                    status: "archived_canvas".into(),
                    canvas_id: None,
                    title: None,
                    asset_role: None,
                    variant_label: None,
                    has_image: false,
                });
            } else {
                issues.push(format!("资产节点 {id} 已删除，请更新锁定包"));
                assets.push(PackAssetHealth {
                    node_id: id,
                    role,
                    status: "missing".into(),
                    canvas_id: None,
                    title: None,
                    asset_role: None,
                    variant_label: None,
                    has_image: false,
                });
            }
        }
        if let Some(anchor) = &pack.stage_anchor {
            match self.board.project_node(anchor.stage_node_id) {
                Some(n) if n.kind == Kind::Stage3D => {}
                _ => issues.push(format!(
                    "3D 片场节点 {} 已移除或类型不符",
                    anchor.stage_node_id
                )),
            }
        }
        PackHealth {
            pack: pack.clone(),
            healthy: issues.is_empty(),
            issues,
            assets,
        }
    }

    fn require_live_image_node(&self, id: Id, label: &str) -> Result<()> {
        let node = self
            .board
            .project_node(id)
            .ok_or_else(|| format!("找不到{label}节点 {id}（或所在画布已删除）"))?;
        if node.kind != Kind::Image {
            return Err(format!("{label}节点 {id} 必须是图片节点"));
        }
        Ok(())
    }

    fn validate_pack_refs(&self, pack: &ContinuityPack) -> Result<()> {
        for &id in &pack.character_node_ids {
            self.require_live_image_node(id, "角色资产")?;
        }
        if let Some(id) = pack.scene_node_id {
            self.require_live_image_node(id, "场景资产")?;
        }
        for &id in &pack.prop_node_ids {
            self.require_live_image_node(id, "道具资产")?;
        }
        if let Some(anchor) = &pack.stage_anchor {
            let stage = self
                .board
                .project_node(anchor.stage_node_id)
                .ok_or_else(|| format!("找不到 3D 片场节点 {}", anchor.stage_node_id))?;
            if stage.kind != Kind::Stage3D {
                return Err(format!("节点 {} 不是 3D 导演台", anchor.stage_node_id));
            }
        }
        Ok(())
    }

    pub(crate) fn validate_asset_card_links(&self, card: &AssetCard) -> Result<()> {
        if let Some(base) = card.base_node_id {
            self.require_live_image_node(base, "变体母资产")?;
        }
        if let Some(vid) = card.voice_node_id {
            let voice = self
                .board
                .project_node(vid)
                .ok_or_else(|| format!("找不到角色声线音频节点 {vid}"))?;
            if voice.kind != Kind::Audio {
                return Err(format!("角色声线节点 {vid} 必须是音频节点"));
            }
        }
        if let Some(anchor) = &card.stage_anchor {
            let stage = self
                .board
                .project_node(anchor.stage_node_id)
                .ok_or_else(|| format!("找不到 3D 片场节点 {}", anchor.stage_node_id))?;
            if stage.kind != Kind::Stage3D {
                return Err(format!("节点 {} 不是 3D 导演台", anchor.stage_node_id));
            }
        }
        Ok(())
    }

    fn extract_stage_pack_defaults(&self, stage_node_id: Id) -> Result<StagePackDefaults> {
        let node = self
            .board
            .project_node(stage_node_id)
            .ok_or_else(|| format!("找不到 3D 片场节点 {stage_node_id}"))?;
        if node.kind != Kind::Stage3D {
            return Err(format!("节点 {stage_node_id} 不是 3D 导演台"));
        }
        let stage = node.stage.as_ref().ok_or("3D 导演台缺少场景引用")?;
        let mut chars = Vec::new();
        let mut scene_id = None;
        let mut props = Vec::new();
        let mut anchor = StageAnchor {
            stage_node_id,
            snapshot_id: stage.latest_snapshot.clone(),
            camera_id: stage.active_camera.clone(),
            shot_scale: None,
            framing_note: None,
        };
        if !self.root.as_os_str().is_empty()
            && let Ok(scene) = crate::stage::load_stage_scene_file(&self.root, &stage.stage_id)
        {
            let mut seen_chars = BTreeSet::new();
            for actor in &scene.actors {
                if let Some(nid) = actor.character_node
                    && chars.len() < super::MAX_PACK_CHARACTERS
                    && seen_chars.insert(nid)
                    && self
                        .board
                        .project_node(nid)
                        .is_some_and(|n| n.kind == Kind::Image)
                {
                    chars.push(nid);
                }
            }
            if let Some(bg) = scene.environment.bg_source_node
                && self
                    .board
                    .project_node(bg)
                    .is_some_and(|n| n.kind == Kind::Image)
            {
                scene_id = Some(bg);
            }
            let mut seen_props = BTreeSet::new();
            for prop in &scene.props {
                if let Some(nid) = prop.material_node
                    && props.len() < super::MAX_PACK_PROPS
                    && seen_props.insert(nid)
                    && self
                        .board
                        .project_node(nid)
                        .is_some_and(|n| n.kind == Kind::Image)
                {
                    props.push(nid);
                }
            }
            let eval = paida_stage3d::evaluate_frame(&scene, scene.timeline.start_frame);
            let cam = scene.active_camera_id.as_deref();
            let summary = paida_stage3d::describe_shot(&scene, &eval, cam, None);
            anchor.camera_id = scene.active_camera_id.clone();
            anchor.shot_scale = Some(summary.shot_scale.to_owned());
            anchor.framing_note = Some(format!("{} · 约 {}mm", summary.camera_angle, summary.focal_mm));
        }
        Ok(StagePackDefaults {
            characters: chars,
            scene: scene_id,
            props,
            anchor,
        })
    }

    pub fn continuity_pack_create(
        &mut self,
        req: ContinuityPackCreate,
    ) -> Result<ContinuityPack> {
        let name = validate_pack_name(&req.name)?.to_owned();
        let mut character_node_ids = req.character_node_ids;
        let mut scene_node_id = req.scene_node_id;
        let mut prop_node_ids = req.prop_node_ids;
        let mut stage_anchor = req.stage_anchor;
        if let Some(stage_id) = req.stage_node_id {
            let defaults = self.extract_stage_pack_defaults(stage_id)?;
            if character_node_ids.is_empty() {
                character_node_ids = defaults.characters;
            }
            if scene_node_id.is_none() {
                scene_node_id = defaults.scene;
            }
            if prop_node_ids.is_empty() {
                prop_node_ids = defaults.props;
            }
            if stage_anchor.is_none() {
                stage_anchor = Some(defaults.anchor);
            }
        }
        let negative_prompt = validate_negative_prompt(req.negative_prompt.as_deref())?
            .map(str::to_owned);
        let id = self.board.cursor().checked_add(1).ok_or("编号已用尽")?;
        let pack = ContinuityPack {
            id,
            name,
            character_node_ids,
            scene_node_id,
            prop_node_ids,
            stage_anchor,
            style_constraints: trim_list(req.style_constraints),
            negative_prompt,
            no_onscreen_text: req.no_onscreen_text.unwrap_or(true),
        };
        pack.validate()?;
        self.validate_pack_refs(&pack)?;
        let allocated = self.board.alloc_id();
        debug_assert_eq!(allocated, id);
        self.board.continuity_packs.insert(id, pack.clone());
        self.record(Change::ContinuityPack(id, None));
        Ok(pack)
    }

    pub fn continuity_pack_update(
        &mut self,
        req: ContinuityPackUpdate,
    ) -> Result<ContinuityPack> {
        if req.scene_node_id.is_some() && req.clear_scene {
            return Err("不能同时设置与清除场景资产".into());
        }
        if req.stage_anchor.is_some() && req.clear_stage_anchor {
            return Err("不能同时设置与清除 3D 片场锚点".into());
        }
        if req.negative_prompt.is_some() && req.clear_negative_prompt {
            return Err("不能同时设置与清除负向提示词".into());
        }
        let prev = self
            .board
            .continuity_packs
            .get(&req.pack_id)
            .cloned()
            .ok_or_else(|| format!("找不到一致性锁定包 {}", req.pack_id))?;
        let mut next = prev.clone();
        if let Some(name) = req.name {
            next.name = validate_pack_name(&name)?.to_owned();
        }
        if let Some(chars) = req.character_node_ids {
            next.character_node_ids = chars;
        }
        if req.clear_scene {
            next.scene_node_id = None;
        } else if let Some(scene) = req.scene_node_id {
            next.scene_node_id = Some(scene);
        }
        if let Some(props) = req.prop_node_ids {
            next.prop_node_ids = props;
        }
        if req.clear_stage_anchor {
            next.stage_anchor = None;
        } else if let Some(anchor) = req.stage_anchor {
            next.stage_anchor = Some(anchor);
        }
        if let Some(styles) = req.style_constraints {
            next.style_constraints = trim_list(styles);
        }
        if req.clear_negative_prompt {
            next.negative_prompt = None;
        } else if let Some(neg) = req.negative_prompt {
            next.negative_prompt = validate_negative_prompt(Some(&neg))?.map(str::to_owned);
        }
        if let Some(flag) = req.no_onscreen_text {
            next.no_onscreen_text = flag;
        }
        next.validate()?;
        self.validate_pack_refs(&next)?;
        if next == prev {
            return Ok(next);
        }
        self.board.continuity_packs.insert(req.pack_id, next.clone());
        self.record(Change::ContinuityPack(req.pack_id, Some(Box::new(prev))));
        Ok(next)
    }

    pub fn continuity_pack_delete(&mut self, pack_id: Id) -> Result<()> {
        let prev = self
            .board
            .continuity_packs
            .remove(&pack_id)
            .ok_or_else(|| format!("找不到一致性锁定包 {pack_id}"))?;
        self.record(Change::ContinuityPack(pack_id, Some(Box::new(prev))));
        Ok(())
    }

    /// Create a linked variant of an existing Character, Scene, or Prop image
    /// card without modifying the mother card or its original episode (A7).
    pub fn asset_variant_create(&mut self, req: VariantCreate) -> Result<Id> {
        let variant_label = validate_safe_line(&req.variant_label, "变体标签", 64)?.to_owned();
        let base_canvas = self
            .board
            .canvas_for_node(req.base_node_id)
            .ok_or_else(|| format!("找不到母资产节点 {}", req.base_node_id))?;
        let base = self
            .board
            .project_node(req.base_node_id)
            .ok_or_else(|| format!("找不到母资产节点 {}", req.base_node_id))?
            .clone();
        let role = base.role();
        if base.kind != Kind::Image
            || !matches!(role, AssetRole::Character | AssetRole::Scene | AssetRole::Prop)
        {
            return Err("只能为角色、场景或道具图片节点创建变体卡".into());
        }
        let target_canvas = req
            .target_canvas_id
            .unwrap_or_else(|| self.board.active_canvas_id());
        if target_canvas != self.board.active_canvas_id() {
            if self.board.project_kind() != ProjectKind::Drama {
                return Err("跨画布创建变体卡仅适用于短剧项目".into());
            }
            self.board.require_live_page(target_canvas)?;
        }
        if let Some(pos) = req.position
            && !crate::session::valid(pos)
        {
            return Err("变体卡位置超出画布范围".into());
        }
        let inherited = base.asset_card.as_deref();
        let subject_key = inherited
            .map(|c| c.subject_key.clone())
            .unwrap_or_else(|| default_subject_key(role, base.id));
        let locked_traits = req
            .locked_traits
            .map(trim_list)
            .unwrap_or_else(|| inherited.map(|c| c.locked_traits.clone()).unwrap_or_default());
        let variable_traits = req.variable_traits.map(trim_list).unwrap_or_default();
        let voice_node_id = req
            .voice_node_id
            .or_else(|| inherited.and_then(|c| c.voice_node_id));
        if let Some(vid) = voice_node_id {
            if role != AssetRole::Character {
                return Err("参考声线节点仅适用于角色资产卡".into());
            }
            let voice = self
                .board
                .project_node(vid)
                .ok_or_else(|| format!("找不到角色声线音频节点 {vid}"))?;
            if voice.kind != Kind::Audio {
                return Err(format!("角色声线节点 {vid} 必须是音频节点"));
            }
        }
        let voice_label = inherited.and_then(|c| c.voice_label.clone());
        let voice_default_delivery = inherited.and_then(|c| c.voice_default_delivery);
        let voice_tts_preset = inherited.and_then(|c| c.voice_tts_preset.clone());
        let stage_anchor = inherited.and_then(|c| c.stage_anchor.clone());
        let card = AssetCard {
            subject_key,
            base_node_id: Some(req.base_node_id),
            variant_label: Some(variant_label.clone()),
            locked_traits,
            variable_traits,
            voice_node_id,
            voice_label,
            voice_default_delivery,
            voice_tts_preset,
            stage_anchor,
        };
        let title = match req.title {
            Some(t) => {
                if t.trim().is_empty() || t.len() > 512 {
                    return Err("变体卡标题长度无效".into());
                }
                t
            }
            None => format!("{} · {variant_label}", base.title),
        };
        let prompt = match req.prompt {
            Some(p) => {
                if p.len() > 32_768 {
                    return Err("变体卡提示词超过长度限制".into());
                }
                p
            }
            None => base.prompt.clone(),
        };
        let same_canvas_as_base = target_canvas == base_canvas;
        self.on_origin_canvas(target_canvas, |s| {
            s.transaction(|s| {
                let size = s.creative_size(Kind::Image, Some(role));
                let pos = match req.position {
                    Some(p) => p,
                    None if same_canvas_as_base => s.beside(req.base_node_id, size)?,
                    None => s.centered_slot(size, s.board.view.world(s.viewport.center())),
                };
                let id = s.create_sized(Kind::Image, pos, &title, &prompt, Some(role), size)?;
                card.validate(Kind::Image, role, id)?;
                s.board.nodes.get_mut(&id).unwrap().asset_card = Some(Box::new(card));
                if same_canvas_as_base {
                    s.link(req.base_node_id, id, true)?;
                }
                Ok(id)
            })
        })
    }
}
