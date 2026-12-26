//! High-level Stage3D user actions (drop-to-ground, XZ keyboard nudge, interactive
//! ground placement, camera-from-current-view, and visual test scene presets).
use crate::studio::Studio;
use paida_core::stage::StageCaptureOptions;
use paida_core::stage3d::{ActorPreset, GeometrySource, PropShape, StageAspect, StageOp, Vec3};
use paida_feature_stage3d::{ActorInspectorTab, GizmoTool, PlacementKind, StageMode, ViewMode};
use std::path::PathBuf;

pub const ACTOR_PRESETS: &[(ActorPreset, &str, &str)] = &[
    (ActorPreset::AdultMale, "男性 · 标准", "预设"),
    (ActorPreset::AdultFemale, "女性 · 标准", "预设"),
    (ActorPreset::Boy, "男性 · 少年", "预设"),
    (ActorPreset::Girl, "女性 · 少年", "预设"),
    (ActorPreset::ChildMale, "男性 · 儿童", "预设"),
    (ActorPreset::ChildFemale, "女性 · 儿童", "预设"),
    (ActorPreset::SlimMale, "男性 · 纤瘦", "预设"),
    (ActorPreset::SlimFemale, "女性 · 纤瘦", "预设"),
    (ActorPreset::AthleticMale, "男性 · 健壮", "预设"),
    (ActorPreset::AthleticFemale, "女性 · 健壮", "预设"),
    (ActorPreset::HeavyMale, "男性 · 丰腴", "预设"),
    (ActorPreset::HeavyFemale, "女性 · 丰腴", "预设"),
];

/// `(shape, name, tag, default_dims, is_geometry)` matching Jimeng `物体` catalog.
pub const PROP_PRESETS: &[(PropShape, &str, &str, [f32; 3], bool)] = &[
    (PropShape::Box, "立方体", "几何体", [0.85, 0.85, 0.85], true),
    (
        PropShape::Sphere,
        "球体",
        "几何体",
        [0.85, 0.85, 0.85],
        true,
    ),
    (
        PropShape::Cuboid,
        "长方体",
        "几何体",
        [1.3, 0.75, 0.75],
        true,
    ),
    (
        PropShape::Cylinder,
        "圆柱体",
        "几何体",
        [0.65, 1.15, 0.65],
        true,
    ),
    (PropShape::Cone, "圆锥体", "几何体", [0.8, 1.1, 0.8], true),
    (
        PropShape::Pyramid,
        "四棱锥",
        "几何体",
        [0.9, 1.05, 0.9],
        true,
    ),
    (
        PropShape::Torus,
        "圆环体",
        "几何体",
        [0.95, 0.34, 0.95],
        true,
    ),
    (
        PropShape::Plane,
        "基础平面",
        "几何体",
        [1.8, 0.04, 1.8],
        true,
    ),
    (
        PropShape::Capsule,
        "胶囊体",
        "几何体",
        [0.5, 1.25, 0.5],
        true,
    ),
    (PropShape::Disc, "圆盘", "几何体", [1.2, 0.08, 1.2], true),
    (PropShape::Arch, "半圆弧", "几何体", [1.4, 1.35, 0.32], true),
    (
        PropShape::Chair,
        "椅子",
        "家具 · 0.88m",
        [0.55, 0.88, 0.55],
        false,
    ),
    (
        PropShape::Sofa,
        "沙发",
        "家具 · 0.88m",
        [2.1, 0.88, 0.92],
        false,
    ),
    (
        PropShape::Desk,
        "长桌",
        "家具 · 0.75m",
        [1.6, 0.75, 0.8],
        false,
    ),
    (
        PropShape::RoundTable,
        "圆桌",
        "家具 · 0.75m",
        [1.1, 0.75, 1.1],
        false,
    ),
    (
        PropShape::Bed,
        "床",
        "家具 · 0.58m",
        [1.8, 0.58, 2.1],
        false,
    ),
    (
        PropShape::Pillar,
        "立柱",
        "建筑 · 2.8m",
        [0.48, 2.8, 0.48],
        false,
    ),
    (
        PropShape::Wall,
        "墙面",
        "建筑 · 2.8m",
        [3.0, 2.8, 0.16],
        false,
    ),
    (
        PropShape::Door,
        "门",
        "建筑 · 2.1m",
        [0.95, 2.1, 0.14],
        false,
    ),
    (
        PropShape::Window,
        "窗户",
        "建筑 · 1.2m",
        [1.4, 1.2, 0.14],
        false,
    ),
    (
        PropShape::Stairs,
        "台阶",
        "建筑 · 1.0m",
        [1.4, 1.0, 1.8],
        false,
    ),
    (
        PropShape::Tree,
        "小树",
        "自然 · 3.5m",
        [1.8, 3.5, 1.8],
        false,
    ),
    (
        PropShape::Car,
        "轿车",
        "街道 · 1.5m",
        [1.85, 1.48, 4.3],
        false,
    ),
    (
        PropShape::Bench,
        "长椅",
        "街道 · 0.85m",
        [1.65, 0.85, 0.62],
        false,
    ),
];

impl Studio {
    pub(crate) fn stage_drop_selected_to_ground(&mut self) {
        let Some(sel) = self.stage3d.ui.selected_entity.clone() else {
            return;
        };
        let Some(scene) = self.stage3d.scene.as_ref() else {
            return;
        };
        let gy = scene.environment.ground_height;
        if let Some(a) = scene.actors.iter().find(|a| a.id == sel) {
            let mut p = a.transform.position;
            p[1] = gy;
            self.stage_apply_ops(
                &[StageOp::UpdateActor {
                    id: sel,
                    name: None,
                    position: Some(p),
                    rotation_deg: None,
                    scale: None,
                    color_index: None,
                    character_node: None,
                    outfit_label: None,
                    model_asset: None,
                    visible: None,
                    locked: None,
                }],
                false,
            );
            self.stage3d.set_notice("已落到地面 (G)");
        } else if let Some(prop) = scene.props.iter().find(|p| p.id == sel) {
            let mut p = prop.transform.position;
            p[1] = gy;
            self.stage_apply_ops(
                &[StageOp::UpdateProp {
                    id: sel,
                    name: None,
                    position: Some(p),
                    rotation_deg: None,
                    scale: None,
                    dimensions: None,
                    source: None,
                    material_node: None,
                    material_label: None,
                    color_index: None,
                    visible: None,
                    locked: None,
                }],
                false,
            );
            self.stage3d.set_notice("已落到地面 (G)");
        }
    }

    pub(crate) fn stage_nudge_selected(&mut self, dxz: [f32; 2]) {
        let Some(sel) = self.stage3d.ui.selected_entity.clone() else {
            return;
        };
        let Some(scene) = self.stage3d.scene.as_ref() else {
            return;
        };
        if let Some(a) = scene.actors.iter().find(|a| a.id == sel) {
            let mut p = a.transform.position;
            p[0] += dxz[0];
            p[2] += dxz[1];
            self.stage_apply_ops(
                &[StageOp::UpdateActor {
                    id: sel,
                    name: None,
                    position: Some(p),
                    rotation_deg: None,
                    scale: None,
                    color_index: None,
                    character_node: None,
                    outfit_label: None,
                    model_asset: None,
                    visible: None,
                    locked: None,
                }],
                false,
            );
        } else if let Some(prop) = scene.props.iter().find(|p| p.id == sel) {
            let mut p = prop.transform.position;
            p[0] += dxz[0];
            p[2] += dxz[1];
            self.stage_apply_ops(
                &[StageOp::UpdateProp {
                    id: sel,
                    name: None,
                    position: Some(p),
                    rotation_deg: None,
                    scale: None,
                    dimensions: None,
                    source: None,
                    material_node: None,
                    material_label: None,
                    color_index: None,
                    visible: None,
                    locked: None,
                }],
                false,
            );
        } else if let Some(cam) = scene.cameras.iter().find(|c| c.id == sel) {
            let p = [
                cam.position[0] + dxz[0],
                cam.position[1],
                cam.position[2] + dxz[1],
            ];
            let t = [
                cam.target[0] + dxz[0],
                cam.target[1],
                cam.target[2] + dxz[1],
            ];
            self.stage_apply_ops(
                &[StageOp::UpdateCamera {
                    id: sel,
                    name: None,
                    position: Some(p),
                    target: Some(t),
                    look_at_actor: None,
                    fov_deg: None,
                    roll_deg: None,
                    aspect: None,
                    visible: None,
                    locked: None,
                }],
                false,
            );
        }
    }

    /// Commits a pending left-catalog asset placement at the clicked 3D ground coordinate.
    pub(crate) fn stage_place_at_ground(&mut self, world: Vec3) {
        let Some(kind) = self.stage3d.ui.pending_placement.take() else {
            return;
        };
        let gy = self
            .stage3d
            .scene
            .as_ref()
            .map_or(0.0, |sc| sc.environment.ground_height);
        let pos = [world.x, gy, world.z];
        match kind {
            PlacementKind::Actor { preset_index, name } => {
                let preset = ACTOR_PRESETS
                    .get(preset_index)
                    .map_or(ActorPreset::AdultMale, |p| p.0);
                let idx = self
                    .stage3d
                    .scene
                    .as_ref()
                    .map_or(0, |sc| sc.actors.len() as u8);
                self.stage_apply_ops(
                    &[StageOp::AddActor {
                        id: None,
                        name,
                        preset,
                        position: pos,
                        rotation_deg: [0.0, 0.0, 0.0],
                        color_index: Some(idx % 6),
                        character_node: None,
                        outfit_label: None,
                        pose_preset: Some("idle".into()),
                    }],
                    false,
                );
                self.stage3d.ui.tool = GizmoTool::Move;
            }
            PlacementKind::Prop {
                shape_index,
                name,
                dims,
            } => {
                let shape = PROP_PRESETS
                    .get(shape_index)
                    .map_or(PropShape::Box, |p| p.0);
                self.stage_apply_ops(
                    &[StageOp::AddProp {
                        id: None,
                        name,
                        shape,
                        dimensions: Some(dims),
                        position: pos,
                        rotation_deg: [0.0, 0.0, 0.0],
                        source: GeometrySource::Manual,
                        model_asset: None,
                        material_node: None,
                        material_label: None,
                    }],
                    false,
                );
                self.stage3d.ui.tool = GizmoTool::Move;
            }
        }
    }

    /// Creates a new camera matching the current interactive director viewpoint (`当前视角`).
    pub(crate) fn stage_create_camera_from_view(&mut self) {
        let Some(scene) = self.stage3d.scene.as_ref() else {
            return;
        };
        let eye = scene.director_view.eye().to_array();
        let target = scene.director_view.target;
        let fov = scene.director_view.fov_deg;
        let n = scene.cameras.len() + 1;
        self.stage_apply_ops(
            &[StageOp::AddCamera {
                id: None,
                name: format!("当前视角 {n}"),
                position: eye,
                target,
                look_at_actor: None,
                fov_deg: Some(fov),
                aspect: Some(StageAspect::Wide),
                preset_id: None,
            }],
            false,
        );
    }

    pub fn stage_scene_preset(&mut self, preset: &str) {
        if self.session.storage.project.is_none() {
            let dir = std::env::var_os("PAIDA_PROJECT_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    std::env::temp_dir()
                        .join(format!("paida-stage3d-snap-{}", paida_core::project::uid()))
                });
            let mut sess = paida_core::Session::open(dir).expect("open stage3d snap project");
            let _ = sess.flush();
            self.session = sess;
            self.shell = crate::studio::shell::Shell::project(self.shell.library.clone());
            self.shell.bind(Some(self.session.root.clone()));
        }
        self.shell.home_visible = false;
        let nid = self
            .session
            .stage_create(
                [140.0, 180.0],
                Some("片场 · 审讯室对峙".into()),
                Some("dialogue"),
            )
            .expect("create stage preset");
        let ops = vec![
            StageOp::SetCalibrationRoom {
                width_m: 6.2,
                depth_m: 4.5,
                height_m: 3.0,
                source: GeometrySource::Measured,
            },
            StageOp::SetMeasurement {
                id: None,
                label: "房间宽 6.2m".into(),
                from: [-3.1, 0.05, -2.25],
                to: [3.1, 0.05, -2.25],
                distance_m: 6.2,
                source: GeometrySource::Measured,
            },
            StageOp::UpdateCamera {
                id: "cam-1".into(),
                name: None,
                position: Some([-2.6, 1.68, 4.6]),
                target: Some([0.1, 0.98, -0.25]),
                look_at_actor: None,
                fov_deg: Some(46.0),
                roll_deg: None,
                aspect: None,
                visible: None,
                locked: None,
            },
            StageOp::AddProp {
                id: Some("prop-desk".into()),
                name: "长条审讯桌".into(),
                shape: PropShape::Desk,
                dimensions: Some([1.8, 0.76, 0.85]),
                position: [0.0, 0.0, 0.0],
                rotation_deg: [0.0, 0.0, 0.0],
                source: GeometrySource::Measured,
                model_asset: None,
                material_node: None,
                material_label: Some("深灰岩板".into()),
            },
            StageOp::AddActor {
                id: Some("actor-extra".into()),
                name: "旁听警员".into(),
                preset: ActorPreset::AdultMale,
                position: [1.65, 0.0, -1.1],
                rotation_deg: [0.0, -35.0, 0.0],
                color_index: Some(2),
                character_node: None,
                outfit_label: None,
                pose_preset: Some("arms_crossed".into()),
            },
            StageOp::AddActionClip {
                id: None,
                actor_id: "actor-1".into(),
                action_id: "phone_call".into(),
                start_frame: 0,
                end_frame: 90,
                speed: Some(1.0),
                loops: Some(true),
            },
            StageOp::SetShotCut {
                start_frame: 0,
                end_frame: 60,
                camera_id: "cam-1".into(),
            },
        ];
        let _ = self.session.stage_apply(nid, &ops, true);
        let _ = self.session.stage_capture(
            nid,
            StageCaptureOptions {
                camera_id: None,
                all_cameras: false,
                frame: 0,
                width: Some(640),
                height: Some(360),
                include_depth: false,
                show_labels: false,
            },
        );
        self.session.selected = vec![nid];
        self.after_edit();
        match preset {
            "stage3d-card" => {}
            "stage3d-editor" => {
                self.stage_open(nid);
                self.stage3d.ui.set_mode(StageMode::Static);
                self.stage3d.ui.select_entity(Some("actor-1".into()));
                self.stage3d.ui.tool = GizmoTool::Move;
                self.stage3d.ui.pip_open = true;
                self.stage3d.bump();
            }
            "stage3d-pose" => {
                self.stage_open(nid);
                self.stage3d.ui.set_mode(StageMode::Static);
                self.stage3d.ui.select_entity(Some("actor-1".into()));
                self.stage3d.ui.actor_tab = ActorInspectorTab::Pose;
                self.stage3d.ui.pip_open = true;
                self.stage3d.bump();
            }
            "stage3d-camview" => {
                self.stage_open(nid);
                self.stage3d.ui.set_mode(StageMode::Static);
                self.stage3d.ui.view_mode = ViewMode::Camera;
                self.stage3d.ui.show_camera_mask = true;
                self.stage3d.bump();
            }
            "stage3d-dynamic" => {
                self.stage_open(nid);
                self.stage3d.ui.set_mode(StageMode::Dynamic);
                self.stage3d.ui.select_entity(Some("actor-1".into()));
                self.stage3d.ui.tool = GizmoTool::Rotate;
                self.stage3d.ui.pip_open = true;
                self.stage3d.bump();
            }
            "stage3d-plan2d" => {
                self.stage_open(nid);
                self.stage3d.ui.view_mode = ViewMode::Plan2D;
                self.stage3d.ui.set_mode(StageMode::Static);
                self.stage3d.bump();
            }
            "stage3d-history" => {
                self.stage_open(nid);
                self.stage3d.ui.history_open = true;
                self.stage3d.bump();
            }
            "stage3d-env" => {
                self.stage_open(nid);
                self.stage3d.ui.set_mode(StageMode::Static);
                self.stage3d.ui.left_tab = paida_feature_stage3d::LeftTab::Cameras;
                self.stage3d.ui.select_entity(None);
                self.stage3d.ui.pip_open = true;
                self.stage3d.bump();
            }
            "stage3d-modal" => {
                self.stage_open(nid);
                self.stage3d.ui.set_mode(StageMode::Dynamic);
                self.stage3d.ui.left_tab = paida_feature_stage3d::LeftTab::Props;
                self.stage3d.ui.select_entity(Some("actor-1".into()));
                self.stage3d.ui.pose_modal_actor = Some("actor-1".into());
                self.stage3d.ui.pose_modal_tab = 0;
                self.stage3d.ui.pose_modal_open = true;
                self.stage3d.bump();
            }
            "stage3d-yunjing" => {
                self.stage_open(nid);
                self.stage3d.ui.set_mode(StageMode::Dynamic);
                self.stage3d.ui.left_tab = paida_feature_stage3d::LeftTab::Cameras;
                self.stage3d.ui.asset_subfilter = 1; // 运镜 tab (14 motions + 3 custom paths)
                self.stage3d.ui.display_menu_open = true; // [eye] 7-toggle popover
                self.stage3d.ui.shot_tray_open = true; // 镜头素材 tray
                self.stage3d.ui.select_entity(Some("cam-1".into()));
                self.stage3d.bump();
            }
            "stage3d-furniture" => {
                self.stage_open(nid);
                self.stage3d.ui.set_mode(StageMode::Static);
                self.stage3d.ui.left_tab = paida_feature_stage3d::LeftTab::Props;
                self.stage3d.ui.asset_subfilter = 2; // 简模物体 (沙发/圆桌/床/立柱/小树/轿车/长椅)
                self.stage3d.ui.view_menu_open = true; // per-camera 导演视角 v menu
                self.stage3d.ui.select_entity(Some("prop-desk".into()));
                self.stage3d.bump();
            }
            "stage3d-shortcuts" => {
                self.stage_open(nid);
                self.stage3d.ui.set_mode(StageMode::Static);
                self.stage3d.ui.select_entity(Some("actor-1".into()));
                self.stage3d.ui.shortcuts_open = true;
                self.stage3d.ui.shot_tray_open = true;
                self.stage3d.ui.shot_tray_collapsed = true;
                self.stage3d.bump();
            }
            _ => {}
        }
    }
}
