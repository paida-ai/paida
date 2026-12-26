//! Synthesize structured Chinese cinematography prompts & Director Assistant summaries
//! directly from evaluated 3D stage geometry, camera lens, and bound references.
use crate::{
    math::Vec3,
    rig::{END_PHONE_CALL, action_presets, pose_presets},
    scene::StageScene,
    timeline::{EvaluatedFrame, evaluate_frame},
};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize)]
pub struct ShotSummary {
    pub prompt: String,
    pub shot_scale: &'static str,
    pub camera_angle: &'static str,
    pub focal_mm: u32,
}

pub fn describe_shot(
    scene: &StageScene,
    eval: &EvaluatedFrame,
    camera_id: Option<&str>,
    frame_range: Option<[u32; 2]>,
) -> ShotSummary {
    describe_shot_at_fps(scene, eval, camera_id, frame_range, scene.timeline.fps)
}

/// A preview may play the same inclusive frame range at a different export rate.
pub fn describe_shot_at_fps(
    scene: &StageScene,
    eval: &EvaluatedFrame,
    camera_id: Option<&str>,
    frame_range: Option<[u32; 2]>,
    fps: u32,
) -> ShotSummary {
    let Some(cam) = eval.camera(camera_id) else {
        return ShotSummary {
            prompt: "参考 3D 导演台构图与空间关系。".into(),
            shot_scale: "中景",
            camera_angle: "平视",
            focal_mm: 35,
        };
    };

    // Approximate 35mm full-frame equivalent focal length from vertical FOV (24 mm sensor height).
    let focal_mm = (12.0 / (cam.fov_deg.to_radians() * 0.5).tan().max(0.05))
        .round()
        .clamp(14.0, 200.0) as u32;

    let view_dir = (cam.target - cam.eye).normalized();
    let pitch_deg = view_dir.y.clamp(-1.0, 1.0).asin().to_degrees();
    let camera_angle = if pitch_deg < -18.0 {
        "俯拍"
    } else if pitch_deg > 12.0 {
        "仰拍"
    } else {
        "平视"
    };

    let vp = cam
        .proj_matrix(cam.aspect.ratio())
        .mul_mat4(cam.view_matrix());
    let mut visible_actors: Vec<(f32, f32, String)> = Vec::new();
    let mut closest_dist = f32::MAX;

    for a in &eval.actors {
        if !a.entity.visible {
            continue;
        }
        let center = a.transform.pos() + Vec3::new(0.0, a.entity.preset.height_m() * 0.55, 0.0);
        if let Some([sx, _sy, depth]) = vp.project_point(center, 1.0, 1.0)
            && (-0.15..=1.15).contains(&sx)
            && (0.0..=1.0).contains(&depth)
        {
            let dist = cam.eye.distance(center);
            closest_dist = closest_dist.min(dist);
            let pose_name = pose_presets()
                .iter()
                .find(|p| p.id == a.pose.preset_id)
                .map(|p| p.name)
                .or_else(|| action_name(&a.pose.preset_id))
                .unwrap_or("站立");
            let side = if sx < 0.36 {
                "画面左侧"
            } else if sx > 0.64 {
                "画面右侧"
            } else {
                "画面中央"
            };
            let outfit = a
                .entity
                .outfit_label
                .as_deref()
                .map(|o| format!("（{o}）"))
                .unwrap_or_default();
            visible_actors.push((
                sx,
                dist,
                format!("{}{outfit}位于{side}、{pose_name}", a.entity.name),
            ));
        }
    }
    visible_actors.sort_by(|a, b| a.0.total_cmp(&b.0));

    let shot_scale = if closest_dist < 1.8 {
        "特写"
    } else if closest_dist < 3.0 {
        "近景"
    } else if closest_dist < 5.0 {
        "中景"
    } else {
        "全景"
    };

    let mut parts = vec![format!(
        "参考 3D 导演台构图，机位「{}」，{}、{}，等效焦距约 {}mm（画幅 {}）",
        cam.entity.name,
        shot_scale,
        camera_angle,
        focal_mm,
        cam.aspect.label()
    )];

    if !visible_actors.is_empty() {
        let desc: Vec<_> = visible_actors.into_iter().map(|(_, _, s)| s).collect();
        parts.push(format!("人物站位与姿态：{}", desc.join("；")));
    }

    let mat_refs: Vec<String> = eval
        .props
        .iter()
        .filter(|p| p.entity.visible)
        .filter_map(|p| {
            p.entity
                .material_label
                .as_deref()
                .map(|m| format!("{}采用「{}」材质参考", p.entity.name, m))
        })
        .collect();
    if !mat_refs.is_empty() {
        parts.push(format!("材质参考：{}", mat_refs.join("；")));
    }

    if let Some([f0, f1]) = frame_range
        && f1 > f0
    {
        let e0 = evaluate_frame(scene, f0);
        let e1 = evaluate_frame(scene, f1);
        let move_desc = match (e0.camera(camera_id), e1.camera(camera_id)) {
            (Some(c0), Some(c1)) => {
                let d0 = c0.eye.distance(c0.target);
                let d1 = c1.eye.distance(c1.target);
                let delta = c1.eye.distance(c0.eye);
                if delta < 0.08 {
                    "固定机位"
                } else if d1 + 0.35 < d0 {
                    "镜头推进"
                } else if d1 > d0 + 0.35 {
                    "镜头拉远"
                } else {
                    "动态跟拍/移镜"
                }
            }
            _ => "动态运镜",
        };
        let frames = u64::from(f1 - f0) + 1;
        let fps = fps.max(1);
        let secs = frames as f64 / fps as f64;
        let timing = format!("{frames} 帧，{fps} 帧/秒，{secs:.2} 秒");
        if scene.timeline.shot_cuts.len() > 1 {
            parts.push(format!(
                "参考动态预演视频（{timing}，含 {} 段分镜切镜与人物走位节奏）",
                scene.timeline.shot_cuts.len()
            ));
        } else {
            parts.push(format!(
                "参考动态预演视频（{timing}，{move_desc}，严格保持白模走位与遮挡关系）"
            ));
        }
        parts.extend(action_summary(scene, f0, f1));
    }

    ShotSummary {
        prompt: format!("{}。", parts.join("。")),
        shot_scale,
        camera_angle,
        focal_mm,
    }
}

fn action_name(id: &str) -> Option<&'static str> {
    action_presets().iter().find(|a| a.id == id).map(|a| a.name)
}

/// Use scene frame numbers in both the assistant context and the exported take.
/// A phone release supersedes the old call, even when the old clip is longer.
fn action_summary(scene: &StageScene, first: u32, last: u32) -> Option<String> {
    action_summary_from(scene, first, last, 0)
}

/// All guide timings start at the first chosen photo, even for an excerpt.
pub fn guide_actions(scene: &StageScene, first: u32, last: u32) -> Option<String> {
    action_summary_from(scene, first, last, first)
}

fn action_summary_from(scene: &StageScene, first: u32, last: u32, origin: u32) -> Option<String> {
    let clips = &scene.timeline.action_clips;
    let releases: BTreeSet<_> = clips
        .iter()
        .filter(|c| c.action_id == END_PHONE_CALL)
        .map(|c| (&c.actor_id, c.start_frame))
        .collect();
    let mut cues = Vec::new();
    for clip in clips {
        let start = clip.start_frame.max(first);
        let mut end = clip.end_frame.min(last);
        if start > end {
            continue;
        }
        let Some(action) = action_name(&clip.action_id) else {
            continue;
        };
        let Some(actor) = scene
            .actors
            .iter()
            .find(|a| a.id == clip.actor_id && a.visible && a.model_asset.is_none())
        else {
            continue;
        };
        if clip.action_id == "phone_call"
            && let Some(&(_, cut)) = releases
                .range((&actor.id, clip.start_frame)..=(&actor.id, end))
                .next()
        {
            end = cut;
        }
        if start <= end {
            cues.push((start - origin, end - origin, &actor.name, action));
        }
    }
    if cues.is_empty() {
        return None;
    }
    cues.sort_unstable();
    let lines: Vec<_> = cues
        .into_iter()
        .take(8)
        .map(|(start, end, name, action)| {
            if start == end {
                format!("第 {start} 帧，{name}{action}")
            } else {
                format!("第 {start}–{end} 帧，{name}{action}")
            }
        })
        .collect();
    Some(format!("片场动作时序：{}", lines.join("；")))
}

/// Concise read-only text summary fed to Director Assistant when a 3D stage node is `@`-referenced.
pub fn summarize_scene_for_director(scene: &StageScene) -> String {
    let mut lines = vec![format!(
        "3D片场「{}」：{} 位角色、{} 件道具、{} 个机位、时间轴 {}–{} 帧（{} fps）",
        scene.title,
        scene.actors.len(),
        scene.props.len(),
        scene.cameras.len(),
        scene.timeline.start_frame,
        scene.timeline.end_frame,
        scene.timeline.fps
    )];
    if let Some(r) = &scene.calibration.room {
        lines.push(format!(
            "房间尺寸：{:.2}m × {:.2}m × 高 {:.2}m（{:?}）",
            r.width_m, r.depth_m, r.height_m, r.source
        ));
    }
    if !scene.calibration.measurements.is_empty() {
        let ms: Vec<_> = scene
            .calibration
            .measurements
            .iter()
            .take(8)
            .map(|m| format!("{}={:.2}m", m.label, m.distance_m))
            .collect();
        lines.push(format!("实测约束：{}", ms.join("，")));
    }
    if !scene.actors.is_empty() {
        let ac: Vec<_> = scene
            .actors
            .iter()
            .take(8)
            .map(|a| {
                format!(
                    "{}[id={}, pos=({:.1},{:.1},{:.1}), pose={}]",
                    a.name,
                    a.id,
                    a.transform.position[0],
                    a.transform.position[1],
                    a.transform.position[2],
                    a.pose.preset_id
                )
            })
            .collect();
        lines.push(format!("角色：{}", ac.join("；")));
    }
    if !scene.cameras.is_empty() {
        let cs: Vec<_> = scene
            .cameras
            .iter()
            .take(8)
            .map(|c| format!("{}[id={}, fov={:.0}°]", c.name, c.id, c.fov_deg))
            .collect();
        lines.push(format!("机位：{}", cs.join("；")));
    }
    lines.extend(action_summary(
        scene,
        scene.timeline.start_frame,
        scene.timeline.end_frame,
    ));
    lines.join("\n")
}
